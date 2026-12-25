//! The console of the window Git (UI-25, decision 48 of docs/plans/stage-6b.md, docs/decisions/0150): every run of
//! the program `git` that the plugin starts in this project — a line with the time, the folder of the repository and
//! the command, then what the run writes as it comes, and how it ended when it failed. No GPUI: the view reads it
//! (`views/console.rs`), the queue of the runs writes it ([`crate::run`]).
//!
//! - In memory only, one for the project (the plugin is one for a project), at most [`MAX_LINES`] lines: the oldest
//!   go first. Nothing of it goes to the disk, and nothing to the agents: the control API reads no window of a
//!   built-in plugin (`tool-windows.content` refuses them).
//! - What the plugin reads without the program — the log, the statuses, the branches, the bases (`gix`) — is not
//!   here: no program runs for it.
//! - The standard output of a read is not written, only its line, its error output and its end: it is what the
//!   plugin reads — the texts of files (`cat-file`), the lines of blame, lists of names —, which may hold the secrets
//!   of a file of the project and would push every command out of the console. Writes and the network write all.
//! - Secrets are not written: the name and the password in an address (`https://name:password@host`), the values of
//!   options and settings whose names say password, token, secret, key, credential, authorization or cookie, the
//!   value of a header `Authorization:`. The environment of a run and its input (the message of a commit) are never
//!   written at all.
//! - The options of every run (`-c color.ui=false …`) are one `-c …` in the line; the whole command, with the secrets
//!   closed, is the tooltip of the line.

use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

use webcyclone_plugin_api::{
    commands::{Argument, Command},
    errors::ApiError,
    keymap::{KeyBinding, Platform},
    manifest::Contribution,
    texts::Message,
};

use crate::{Git, keys::NOT_IN_THE_TERMINAL, log::commands::WINDOW};

/// Shows the window Git with the tab of the console, and the focus in it.
pub const SHOW_CONSOLE: &str = "git.show-console";
/// The commands of the tab of the console: its buttons, and Cmd+C in it.
pub const SOFT_WRAP: &str = "git.console-soft-wrap";
pub const SCROLL_TO_END: &str = "git.console-scroll-to-end";
pub const CLEAR: &str = "git.console-clear";
pub const COPY: &str = "git.console-copy";

/// The ids of the tabs of the window Git: what the core keeps and the conditions see as `tool-window-tab`.
pub const LOG_TAB: &str = "log";
pub const CONSOLE_TAB: &str = "console";

/// Where the commands of the tab work: the focus in the window Git with the console in front.
pub const IN_THE_CONSOLE: &str = "tool-window == git.log && tool-window-tab == console";

/// How many lines the console keeps: the oldest go when more come.
pub const MAX_LINES: usize = 10_000;

/// A longer line is cut, with `…` at its end: one line of a run that writes no new lines cannot take the memory.
pub const MAX_LINE_CHARS: usize = 4_000;

/// More bytes of one stream without a new line than this are written as a line of their own.
const MAX_PENDING: usize = 64 * 1024;

/// What stands for a secret.
pub const HIDDEN: &str = "***";

/// The words in the name of an option or a setting whose value is not written, in lower case.
const SECRET_NAMES: [&str; 9] = [
    "password",
    "passwd",
    "token",
    "secret",
    "key",
    "credential",
    "auth",
    "cookie",
    "extraheader",
];

/// What a line of the console is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// The line of a run: `14:30:05.123: [shop] git -c … fetch origin`.
    Command,
    /// What a run wrote: its standard output, its error output that says no error.
    Output,
    /// A line of the error output that `git` starts with `fatal:` or `error:`, and the end of a run that failed: in
    /// the color of an error of the theme.
    Error,
}

/// One line of the console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Grows by one with every line of the console, also over a clearing.
    pub number: u64,
    pub kind: LineKind,
    /// With the secrets closed. Empty for the end of a run: [`Line::ending`] says it.
    pub text: String,
    /// The bytes at the start of a command line that are the time and the folder: drawn muted.
    pub muted: usize,
    /// The whole command of a command line, every option, with the secrets closed: the tooltip of the line.
    pub whole: Option<String>,
    /// How a run ended, in the words of the interface: the view writes it.
    pub ending: Option<Message>,
}

/// How a run ended, when it did not end well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    /// `git` ended with this code.
    Exit(i32),
    /// A signal ended the process.
    Signal,
    /// The process did not start.
    CannotStart(String),
    /// The plugin ended it or could not read it.
    Failed(String),
    /// It was dropped before its end: the operation was cancelled or the project closed.
    Stopped,
}

impl Ending {
    fn line(&self) -> (LineKind, Message) {
        match self {
            Self::Exit(code) => (
                LineKind::Error,
                Message::new("console.exit-code").with("code", code.to_string()),
            ),
            Self::Signal => (LineKind::Error, Message::new("console.signal")),
            Self::CannotStart(reason) => (
                LineKind::Error,
                Message::new("console.cannot-start").with("reason", mask_line(reason)),
            ),
            Self::Failed(reason) => (
                LineKind::Error,
                Message::new("console.failed").with("reason", mask_line(reason)),
            ),
            Self::Stopped => (LineKind::Output, Message::new("console.stopped")),
        }
    }
}

/// The news of the console since a generation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub generation: u64,
    /// The lines changed: they came, went or were cleared.
    pub lines: bool,
    /// `git.show-console` asked for the tab of the console.
    pub show: bool,
}

/// The console of one project.
#[derive(Default)]
pub struct Console {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    lines: VecDeque<Arc<Line>>,
    /// The number of the next line.
    next: u64,
    /// Grows with every news.
    generation: u64,
    /// When the lines changed last.
    changed: u64,
    /// When the console was asked to be shown last.
    show: u64,
    /// What the runs that write their output have not ended with a new line yet, by run.
    pending: HashMap<u64, Pending>,
    next_run: u64,
    wakers: Vec<Waker>,
}

#[derive(Default)]
struct Pending {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Inner {
    fn push(&mut self, kind: LineKind, text: String, muted: usize, whole: Option<String>) {
        self.push_line(Line {
            number: self.next,
            kind,
            text,
            muted,
            whole,
            ending: None,
        });
    }

    fn push_line(&mut self, line: Line) {
        self.next += 1;
        self.lines.push_back(Arc::new(line));
        while self.lines.len() > MAX_LINES {
            self.lines.pop_front();
        }
    }
}

impl Console {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn bump(&self, change: impl FnOnce(&mut Inner, u64)) {
        let mut inner = self.lock();
        inner.generation += 1;
        let generation = inner.generation;
        change(&mut inner, generation);
        let wakers = std::mem::take(&mut inner.wakers);
        drop(inner);
        for waker in wakers {
            waker.wake();
        }
    }

    /// A run starts: its line comes now. `directory` is where it runs, the root of the working tree; `arguments` are
    /// the ones after `git`. The output of the run is written when `writes_output`, its error output always.
    pub fn begin(
        self: &Arc<Self>,
        directory: &Path,
        arguments: &[String],
        writes_output: bool,
    ) -> RunLog {
        let folder = directory.file_name().unwrap_or(directory.as_os_str());
        let prefix = format!("{}: [{}] ", now(), folder.to_string_lossy());
        let (shown, whole) = command_text(arguments);
        let mut run = 0;
        self.bump(|inner, generation| {
            inner.changed = generation;
            inner.next_run += 1;
            run = inner.next_run;
            inner.pending.insert(run, Pending::default());
            let text = cut(format!("{prefix}{shown}"));
            inner.push(LineKind::Command, text, prefix.len(), Some(whole));
        });
        RunLog {
            console: self.clone(),
            run,
            writes_output,
            ended: false,
        }
    }

    /// Every line there is now, the oldest first.
    pub fn lines(&self) -> Vec<Arc<Line>> {
        self.lock().lines.iter().cloned().collect()
    }

    /// The lines after the line `after` (all of them for `None`), and the number of the oldest line there is: a view
    /// that has lines before it drops them.
    pub fn since(&self, after: Option<u64>) -> (u64, Vec<Arc<Line>>) {
        let inner = self.lock();
        let oldest = inner.lines.front().map_or(inner.next, |line| line.number);
        let newer = inner
            .lines
            .iter()
            .filter(|line| after.is_none_or(|after| line.number > after));
        (oldest, newer.cloned().collect())
    }

    /// Clear: the lines there are go; the runs that run go on writing theirs.
    pub fn clear(&self) {
        self.bump(|inner, generation| {
            inner.changed = generation;
            inner.lines.clear();
        });
    }

    /// `git.show-console`: the view shows the tab of the console.
    pub fn ask_to_show(&self) {
        self.bump(|inner, generation| inner.show = generation);
    }

    /// The generation now: the news after it come with [`Self::after`].
    pub fn seen(&self) -> u64 {
        self.lock().generation
    }

    /// What happened since `seen`, without waiting.
    pub fn news(&self, seen: u64) -> News {
        let inner = self.lock();
        News {
            generation: inner.generation,
            lines: inner.changed > seen,
            show: inner.show > seen,
        }
    }

    /// Ends once there is news after `seen`.
    pub fn after(&self, seen: u64) -> After<'_> {
        After {
            console: self,
            seen,
        }
    }

    fn output(&self, run: u64, error: bool, bytes: &[u8]) {
        let mut inner = self.lock();
        let Some(pending) = inner.pending.get_mut(&run) else {
            return;
        };
        let buffer = match error {
            true => &mut pending.stderr,
            false => &mut pending.stdout,
        };
        buffer.extend_from_slice(bytes);
        let mut complete = Vec::new();
        while let Some(end) = buffer.iter().position(|byte| *byte == b'\n') {
            complete.push(buffer.drain(..=end).collect::<Vec<u8>>());
        }
        if buffer.len() > MAX_PENDING {
            complete.push(std::mem::take(buffer));
        }
        drop(inner);
        if complete.is_empty() {
            return;
        }
        self.bump(|inner, generation| {
            inner.changed = generation;
            for line in complete {
                let text = clean(&line);
                inner.push(kind_of(&text, error), text, 0, None);
            }
        });
    }

    fn end(&self, run: u64, ending: Option<Ending>) {
        self.bump(|inner, generation| {
            inner.changed = generation;
            let pending = inner.pending.remove(&run).unwrap_or_default();
            for (bytes, error) in [(pending.stdout, false), (pending.stderr, true)] {
                if !bytes.is_empty() {
                    let text = clean(&bytes);
                    inner.push(kind_of(&text, error), text, 0, None);
                }
            }
            if let Some(ending) = ending {
                let (kind, message) = ending.line();
                let number = inner.next;
                inner.push_line(Line {
                    number,
                    kind,
                    text: String::new(),
                    muted: 0,
                    whole: None,
                    ending: Some(message),
                });
            }
        });
    }
}

/// See [`Console::after`].
pub struct After<'a> {
    console: &'a Console,
    seen: u64,
}

impl Future for After<'_> {
    type Output = u64;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        let mut inner = self.console.lock();
        if inner.generation > self.seen {
            return Poll::Ready(inner.generation);
        }
        inner.wakers.push(cx.waker().clone());
        Poll::Pending
    }
}

/// What one run writes into the console. Dropped before [`RunLog::end`], the run was stopped: the console says so.
pub struct RunLog {
    console: Arc<Console>,
    run: u64,
    writes_output: bool,
    ended: bool,
}

impl RunLog {
    /// A part of the standard output, as it comes.
    pub fn stdout(&self, bytes: &[u8]) {
        if self.writes_output {
            self.console.output(self.run, false, bytes);
        }
    }

    /// A part of the error output, as it comes.
    pub fn stderr(&self, bytes: &[u8]) {
        self.console.output(self.run, true, bytes);
    }

    /// The run ended: the rest of its output, and how it ended when it did not end well (`None` for an exit with 0).
    pub fn end(mut self, ending: Option<Ending>) {
        self.ended = true;
        self.console.end(self.run, ending);
    }
}

impl Drop for RunLog {
    fn drop(&mut self) {
        if !self.ended {
            self.console.end(self.run, Some(Ending::Stopped));
        }
    }
}

/// The time of the line, in the time zone of the user: `14:30:05.123`.
fn now() -> String {
    let now = jiff::ZonedDateTime::now();
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        now.hour(),
        now.minute(),
        now.second(),
        now.millisecond()
    )
}

/// The command as the line shows it, the options of every run as one `-c …`, and the whole of it; the secrets closed
/// in both.
pub fn command_text(arguments: &[String]) -> (String, String) {
    let words: Vec<String> = arguments
        .iter()
        .map(|argument| quoted(&mask_argument(argument)))
        .collect();
    let whole = format!("git {}", words.join(" "));
    // The pairs `-c name=value` before the command of git.
    let mut options = 0;
    while words.get(options).is_some_and(|word| word == "-c") && options + 1 < words.len() {
        options += 2;
    }
    let mut shown = vec!["git".to_owned()];
    if options > 0 {
        shown.push("-c …".to_owned());
    }
    shown.extend(words[options..].iter().cloned());
    (shown.join(" "), whole)
}

/// An argument as a shell would read it back: in quotes when it has spaces or is empty.
fn quoted(argument: &str) -> String {
    let plain = !argument.is_empty()
        && !argument
            .chars()
            .any(|char| char.is_whitespace() || matches!(char, '\'' | '"' | '\\' | '$' | '`'));
    match plain {
        true => argument.to_owned(),
        false => format!("'{}'", argument.replace('\'', "'\\''")),
    }
}

/// An argument with its secrets closed: an address, a header, and the value of an option or a setting whose name says
/// it is a secret (`-c http.extraHeader=…`, `--password=…`, `--push-option=token=…`), spaces and all.
pub fn mask_argument(argument: &str) -> String {
    mask_word(&mask_header(&mask_addresses(argument)))
}

/// A line of output with its secrets closed: addresses, headers, and every word `name=value` whose name says it is
/// a secret.
pub fn mask_line(line: &str) -> String {
    let text = mask_header(&mask_addresses(line));
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let space = rest
            .find(|char: char| !char.is_whitespace())
            .unwrap_or(rest.len());
        out.push_str(&rest[..space]);
        rest = &rest[space..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        out.push_str(&mask_word(&rest[..end]));
        rest = &rest[end..];
    }
    out
}

/// A word with the value after the first `name=` whose name says it is a secret closed to its end: the name is what is
/// between that `=` and the `=`, `&`, `?`, `,` or `;` before it, so `--push-option=token=…` and `?access_token=…` are
/// closed too.
fn mask_word(word: &str) -> String {
    let mut name_start = 0;
    for (at, char) in word.char_indices() {
        match char {
            '=' => {
                let value = &word[at + 1..];
                if !value.is_empty() && is_secret_name(&word[name_start..at]) {
                    return format!("{}={HIDDEN}", &word[..at]);
                }
                name_start = at + 1;
            }
            '&' | '?' | ',' | ';' => name_start = at + 1,
            _ => {}
        }
    }
    word.to_owned()
}

fn is_secret_name(name: &str) -> bool {
    let name = name.trim_start_matches('-').to_lowercase();
    SECRET_NAMES.iter().any(|secret| name.contains(secret))
}

/// The name and the password of every address: `https://name:password@host/…` is `https://***@host/…`.
pub(crate) fn mask_addresses(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("://") {
        let (before, after) = rest.split_at(start + 3);
        out.push_str(before);
        let end = after
            .find(|char: char| {
                char.is_whitespace()
                    || matches!(char, '/' | '?' | '#' | '\'' | '"' | '<' | '>' | '`')
            })
            .unwrap_or(after.len());
        let authority = &after[..end];
        match authority.rfind('@') {
            Some(at) if at > 0 => {
                out.push_str(HIDDEN);
                out.push_str(&authority[at..]);
            }
            _ => out.push_str(authority),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// The value of a header `Authorization:`, to the end of the text.
fn mask_header(text: &str) -> String {
    const HEADER: &str = "authorization:";
    let lower = text.to_ascii_lowercase();
    match lower.find(HEADER) {
        Some(at) if text[at + HEADER.len()..].trim().is_empty() => text.to_owned(),
        Some(at) => format!("{} {HIDDEN}", &text[..at + HEADER.len()]),
        None => text.to_owned(),
    }
}

/// The text of a line of output: what is after its last carriage return, as a terminal shows the progress of `git`,
/// without the end of the line, with the secrets closed, cut when it is too long.
fn clean(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches(['\n', '\r']);
    let text = text.rsplit('\r').next().unwrap_or_default();
    let text: String = text
        .chars()
        .map(|char| match char {
            '\t' => ' ',
            char if char.is_control() => '\u{fffd}',
            char => char,
        })
        .collect();
    cut(mask_line(&text))
}

fn cut(text: String) -> String {
    match text.char_indices().nth(MAX_LINE_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

/// A line of the error output is an error when `git` says so at its start.
fn kind_of(text: &str, error: bool) -> LineKind {
    let start = text.trim_start();
    match error && (start.starts_with("fatal:") || start.starts_with("error:")) {
        true => LineKind::Error,
        false => LineKind::Output,
    }
}

/// The contributions of the console: its commands and the keys of Copy.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: Vec::new(),
        }
        .into()
    };
    // Copy: the convention of the systems, as Copy in the editor (`editor.copy`) and in the terminal; the editor and
    // the terminal have the same keys, which the condition keeps apart.
    let copy = |keys: &str, platforms: Vec<Platform>| -> Contribution {
        KeyBinding {
            command: COPY.into(),
            keys: keys.into(),
            platforms,
            context: Some(format!(
                "({IN_THE_CONSOLE}) && !editor && {NOT_IN_THE_TERMINAL}"
            )),
        }
        .into()
    };
    vec![
        command(SHOW_CONSOLE, "commands.show-console", None),
        command(
            SOFT_WRAP,
            "commands.console-soft-wrap",
            Some(IN_THE_CONSOLE),
        ),
        command(
            SCROLL_TO_END,
            "commands.console-scroll-to-end",
            Some(IN_THE_CONSOLE),
        ),
        command(CLEAR, "commands.console-clear", Some(IN_THE_CONSOLE)),
        command(COPY, "commands.console-copy", Some(IN_THE_CONSOLE)),
        copy("cmd-c", vec![Platform::Macos]),
        copy("ctrl-c", vec![Platform::Windows, Platform::Linux]),
    ]
}

impl Git {
    /// Does a command of the console; `None` for another command. The plugin has one handler of commands
    /// (`actions.rs`), which asks this too.
    pub(crate) async fn console_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            SHOW_CONSOLE => {
                self.queue.console().ask_to_show();
                self.host.tool_windows.show(WINDOW.into(), true)
            }
            // What the tab does, when another plugin or an agent runs it: the window of the tab does it.
            SOFT_WRAP | SCROLL_TO_END | CLEAR | COPY => match &self.main_thread {
                Some(main_thread) => main_thread.run(command.to_owned(), args.to_vec()).await,
                None => Err(crate::diff::commands::no_views(command)),
            },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(console: &Console) -> Vec<(LineKind, String)> {
        let lines = console.lines().into_iter();
        let lines = lines.map(|line| {
            let text = match &line.ending {
                Some(message) => format!("<{}>", message.key),
                None => line.text.clone(),
            };
            (line.kind, text)
        });
        lines.collect()
    }

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    /// UI-25: a run is its line — the time, the folder of the repository, `git` and the command with the options of
    /// every run as one `-c …` —, then what it writes line by line as it comes, a line cut in two parts too, and the
    /// rest when it ends. The whole command is kept for the tooltip.
    #[test]
    fn ui25_a_run_is_its_line_then_its_output() {
        let console = Console::new();
        let words = arguments(&[
            "-c",
            "color.ui=false",
            "-c",
            "core.quotepath=false",
            "fetch",
            "origin",
        ]);
        let run = console.begin(Path::new("/work/shop"), &words, true);
        run.stdout(b"first line\nsecond ");
        run.stderr(b"From /remote/shop\n");
        run.stdout(b"part\nlast without a new line");
        run.end(None);
        let lines = console.lines();
        let command = &lines[0];
        assert_eq!(command.kind, LineKind::Command);
        let (time, rest) = command.text.split_at(12);
        let digits = time.chars().filter(char::is_ascii_digit).count();
        assert_eq!(digits, 9, "{time}");
        assert_eq!(&time[2..3], ":");
        assert_eq!(&time[8..9], ".");
        assert_eq!(rest, ": [shop] git -c … fetch origin");
        assert_eq!(command.muted, "00:00:00.000: [shop] ".len());
        assert_eq!(
            command.whole.as_deref(),
            Some("git -c color.ui=false -c core.quotepath=false fetch origin")
        );
        let output: Vec<_> = texts(&console).into_iter().skip(1).collect();
        assert_eq!(
            output,
            [
                (LineKind::Output, "first line".to_owned()),
                (LineKind::Output, "From /remote/shop".to_owned()),
                (LineKind::Output, "second part".to_owned()),
                (LineKind::Output, "last without a new line".to_owned()),
            ]
        );
    }

    /// UI-25: the output of a read is not written, its error output is; `fatal:` and `error:` lines and the end of a run
    /// that failed are errors; a run that is dropped says that it stopped; progress keeps what is after its last
    /// carriage return.
    #[test]
    fn ui25_errors_ends_and_reads() {
        let console = Console::new();
        let read = console.begin(
            Path::new("/work/shop"),
            &arguments(&["cat-file", "blob", "abc"]),
            false,
        );
        read.stdout(b"API_TOKEN=abc\n");
        read.stderr(b"fatal: not a valid object name abc\n");
        read.end(Some(Ending::Exit(128)));
        let fetch = console.begin(Path::new("/work/shop"), &arguments(&["fetch"]), true);
        fetch.stderr(b"Receiving objects:  50% (1/2)\rReceiving objects: 100% (2/2), done.\n");
        fetch.stderr(b"error: some refs were not updated\nhint: pull first\n");
        drop(fetch);
        let lines = texts(&console);
        let kinds: Vec<_> = lines.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            [
                LineKind::Command,
                LineKind::Error,
                LineKind::Error,
                LineKind::Command,
                LineKind::Output,
                LineKind::Error,
                LineKind::Output,
                LineKind::Output,
            ],
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|(_, text)| text.contains("API_TOKEN")),
            "{lines:?}"
        );
        assert_eq!(lines[2].1, "<console.exit-code>");
        assert_eq!(lines[4].1, "Receiving objects: 100% (2/2), done.");
        assert_eq!(lines[7].1, "<console.stopped>");
        let exit = console.lines()[2].ending.clone().unwrap();
        assert_eq!(exit.arguments[0].value, "128");
    }

    /// UI-25: the console keeps [`MAX_LINES`] lines, the newest; the numbers go on, so a view knows which it has;
    /// Clear empties it and the next run writes again.
    #[test]
    fn ui25_the_console_has_a_limit_and_clears() {
        let console = Console::new();
        let run = console.begin(Path::new("/work/shop"), &arguments(&["log"]), true);
        let many: String = (0..MAX_LINES + 10).map(|n| format!("line {n}\n")).collect();
        run.stdout(many.as_bytes());
        run.end(None);
        let lines = console.lines();
        assert_eq!(lines.len(), MAX_LINES);
        assert_eq!(
            lines.last().unwrap().text,
            format!("line {}", MAX_LINES + 9)
        );
        assert_eq!(
            lines[0].text, "line 10",
            "the command line and the first lines went"
        );
        let (oldest, newer) = console.since(Some(lines[MAX_LINES - 2].number));
        assert_eq!(oldest, lines[0].number);
        assert_eq!(newer.len(), 1);
        let seen = console.seen();
        console.clear();
        assert!(console.news(seen).lines);
        assert!(console.lines().is_empty());
        let (oldest, newer) = console.since(None);
        assert!(newer.is_empty());
        assert_eq!(oldest, lines.last().unwrap().number + 1);
        let next = console.begin(Path::new("/work/shop"), &arguments(&["status"]), true);
        next.end(None);
        assert_eq!(console.lines().len(), 1);
        let long = "x".repeat(MAX_LINE_CHARS + 5);
        let run = console.begin(Path::new("/work/shop"), &arguments(&["fetch"]), true);
        run.stdout(long.as_bytes());
        run.end(None);
        let last = console.lines().last().unwrap().text.clone();
        assert_eq!(last.chars().count(), MAX_LINE_CHARS + 1);
        assert!(last.ends_with('…'));
    }

    /// UI-25 (decision 48): the names and the passwords of addresses, the values of options and settings with the names
    /// of secrets and of a header `Authorization:` are never in the console, in a command, in its tooltip or in what a
    /// run writes; the input and the environment of a run are not given to the console at all.
    #[test]
    fn ui25_secrets_are_not_written() {
        let console = Console::new();
        let words = arguments(&[
            "-c",
            "http.extraHeader=Authorization: Bearer sekret-bearer",
            "-c",
            "credential.helper=store --file=/home/me/.sekret-store",
            "push",
            "https://name:sekret-password@example.org/shop.git",
            "--push-option=token=sekret-token",
            "--password=sekret-flag",
            "ssh://deploy@example.org:22/shop.git",
        ]);
        let run = console.begin(Path::new("/work/shop"), &words, true);
        run.stderr(b"remote: To https://name:sekret-out@example.org/shop.git\n");
        run.stdout(b"key=sekret-word api_token=sekret-api Authorization: Basic sekret-basic\n");
        run.end(Some(Ending::CannotStart(
            "git -c user.password=sekret-reason".into(),
        )));
        let lines = console.lines();
        let mut everything = String::new();
        for line in &lines {
            everything.push_str(&line.text);
            everything.push('\n');
            everything.push_str(line.whole.as_deref().unwrap_or_default());
            everything.push('\n');
            for argument in line.ending.iter().flat_map(|message| &message.arguments) {
                everything.push_str(&argument.value);
            }
        }
        assert!(!everything.contains("sekret"), "{everything}");
        assert!(
            !everything.contains("deploy@"),
            "the name of an address: {everything}"
        );
        let whole = lines[0].whole.as_deref().unwrap();
        assert!(
            whole.contains("https://***@example.org/shop.git"),
            "{whole}"
        );
        assert!(whole.contains("http.extraHeader=***"), "{whole}");
        assert!(whole.contains("--password=***"), "{whole}");
        assert!(
            lines[0]
                .text
                .contains("git -c … push https://***@example.org"),
            "{}",
            lines[0].text
        );
        assert!(
            lines[1].text.contains("https://***@example.org"),
            "{}",
            lines[1].text
        );
        assert_eq!(lines[2].text, "key=*** api_token=*** Authorization: ***");
        // Nothing that is not a secret is closed.
        assert_eq!(
            mask_line("Switched to branch 'main'"),
            "Switched to branch 'main'"
        );
        assert_eq!(
            mask_argument("core.quotepath=false"),
            "core.quotepath=false"
        );
        assert_eq!(
            mask_line("git@example.org:shop.git"),
            "git@example.org:shop.git"
        );
    }

    /// UI-25: `git.show-console` and new lines are news for the view; reading the news does not wait.
    #[test]
    fn ui25_the_view_hears_of_new_lines_and_of_show() {
        let console = Console::new();
        let seen = console.seen();
        assert_eq!(
            console.news(seen),
            News {
                generation: seen,
                ..News::default()
            }
        );
        console.ask_to_show();
        let news = console.news(seen);
        assert!(news.show && !news.lines, "{news:?}");
        let run = console.begin(Path::new("/work/shop"), &arguments(&["status"]), true);
        let news = console.news(news.generation);
        assert!(news.lines && !news.show, "{news:?}");
        drop(run);
    }
}
