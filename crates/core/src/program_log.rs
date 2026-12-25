//! The log of the program (U41, docs/decisions/0191): what it told the person, which projects it opened and why a part of
//! it panicked, in `logs/webcyclone.log` of the directory of the data. Help shows it in Finder and packs it with the
//! facts about the build.
//!
//! One log for the process: whoever has something to say calls [`say`], from any thread. Until [`begin`] nobody listens,
//! so a test writes nothing. A thread of its own writes (AR-4); when it cannot, the lines are let go: a log never stops
//! the program.
//!
//! It has no text of a document, no keys and no arguments of commands. What looks like a password or a token is hidden
//! ([`without_secrets`], SEC-1), and only the person may read the files.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The directory of the logs in the directory of the data.
pub const DIRECTORY: &str = "logs";
/// The log that is written now; the older ones have a number, the oldest the greatest one.
pub const FILE: &str = "webcyclone.log";
/// How big a file grows before the next one begins.
const LARGEST: u64 = 2 * 1024 * 1024;
/// How many older files are kept.
const OLDER: u32 = 3;
/// The longest text of a line; an error with the output of a program may be megabytes.
const LONGEST: usize = 4000;
/// How many lines wait for the disk: more are let go.
const WAITING: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::Info => "INFO ",
            Self::Warning => "WARN ",
            Self::Error => "ERROR",
        }
    }
}

struct Line {
    at: SystemTime,
    level: Level,
    text: String,
}

/// What the thread that writes is asked.
enum Asked {
    Line(Line),
    /// Everything before it is on the disk.
    Written(SyncSender<()>),
}

/// The log of the process, once it began.
struct Log {
    directory: PathBuf,
    asks: SyncSender<Asked>,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// The log goes into this directory of the data from now on; the panics of every thread too.
pub fn begin(data: &Path) {
    let directory = data.join(DIRECTORY);
    let (asks, asked) = sync_channel(WAITING);
    let files = Files::new(directory.clone());
    let thread = std::thread::Builder::new().name("program log".into());
    if thread.spawn(move || write(files, &asked)).is_err() {
        return;
    }
    let is_first = {
        let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
        log.replace(Log { directory, asks }).is_none()
    };
    if is_first {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            say(Level::Error, &format!("{info}"));
            // The process may end right after it.
            flush(Duration::from_millis(500));
            before(info);
        }));
    }
}

/// Writes a line; nothing before [`begin`]. A text of several lines keeps them.
pub fn say(level: Level, text: &str) {
    if let Some(asks) = asks() {
        let _ = asks.try_send(Asked::Line(Line {
            at: SystemTime::now(),
            level,
            text: without_secrets(shortened(text)),
        }));
    }
}

/// The way to the thread that writes. Nothing is done under the lock: a panic there would wait for itself.
fn asks() -> Option<SyncSender<Asked>> {
    let log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    log.as_ref().map(|log| log.asks.clone())
}

/// Waits until what was said is on the disk, `limit` at most.
pub fn flush(limit: Duration) {
    let (done, is_done) = sync_channel(1);
    if asks().is_some_and(|asks| asks.try_send(Asked::Written(done)).is_ok()) {
        let _ = is_done.recv_timeout(limit);
    }
}

/// Where the log of the process is; `None` before [`begin`].
pub fn directory() -> Option<PathBuf> {
    let log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    log.as_ref().map(|log| log.directory.clone())
}

fn write(mut files: Files, asked: &Receiver<Asked>) {
    // The same line again and again, such as an error of each frame, is one line and a number.
    let mut last: Option<(Level, String)> = None;
    let mut again = 0;
    while let Ok(asked) = asked.recv() {
        match asked {
            Asked::Line(line) => {
                let is_same = last
                    .as_ref()
                    .is_some_and(|(level, text)| (*level, text) == (line.level, &line.text));
                if is_same {
                    again += 1;
                    continue;
                }
                files.repeated(line.at, &mut again);
                let _ = files.add(&written(&line));
                last = Some((line.level, line.text));
            }
            Asked::Written(done) => {
                files.repeated(SystemTime::now(), &mut again);
                let _ = done.try_send(());
            }
        }
    }
}

fn written(line: &Line) -> String {
    // A line of the text never looks like a line of the log.
    let text = line.text.trim_end().replace('\n', "\n    ");
    format!("{} {} {text}\n", moment(line.at), line.level.name())
}

/// The file that is written, and the ones before it.
struct Files {
    directory: PathBuf,
    open: Option<(File, u64)>,
    largest: u64,
}

impl Files {
    fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            open: None,
            largest: LARGEST,
        }
    }

    fn path(&self, number: u32) -> PathBuf {
        self.directory.join(match number {
            0 => FILE.to_owned(),
            number => format!("{FILE}.{number}"),
        })
    }

    fn repeated(&mut self, at: SystemTime, again: &mut u32) {
        let times = std::mem::take(again);
        if times > 0 {
            let _ = self.add(&format!(
                "{} {} the line before {times} more times\n",
                moment(at),
                Level::Info.name()
            ));
        }
    }

    fn add(&mut self, line: &str) -> io::Result<()> {
        if self.open.is_none() {
            self.open = Some(self.opened()?);
        }
        if self
            .open
            .as_ref()
            .is_some_and(|(_, size)| *size >= self.largest)
        {
            self.open = None;
            for number in (0..OLDER).rev() {
                // There may be none yet.
                let _ = fs::rename(self.path(number), self.path(number + 1));
            }
            self.open = Some(self.opened()?);
        }
        let Some((file, size)) = &mut self.open else {
            return Ok(());
        };
        let added = file.write_all(line.as_bytes());
        match added {
            Ok(()) => *size += line.len() as u64,
            // The disk was away or full: the next line looks for the file again.
            Err(_) => self.open = None,
        }
        added
    }

    fn opened(&self) -> io::Result<(File, u64)> {
        fs::create_dir_all(&self.directory)?;
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let file = options.open(self.path(0))?;
        let size = file.metadata()?.len();
        Ok((file, size))
    }
}

/// The start of a text that is too long, to the end of a character.
fn shortened(text: &str) -> &str {
    match text.char_indices().find(|(at, _)| *at >= LONGEST) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// `2026-12-25T09:41:07.123Z`, in UTC: the log of a computer that moved between two zones stays in order.
pub fn moment(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (days, seconds) = (since.as_secs() / 86_400, since.as_secs() % 86_400);
    let (year, month, day) = date(days as i64);
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!(
        "{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{:02}.{:03}Z",
        seconds % 60,
        since.subsec_millis()
    )
}

/// The date of a day after 1970-01-01, by the calendar with eras of 400 years that begin on the first of March.
fn date(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let from_march = (5 * of_year + 2) / 153;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let day = of_year - (153 * from_march + 2) / 5 + 1;
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// What the tokens of the services a developer has begin with.
const TOKENS: [&str; 12] = [
    "glpat-",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "sk-",
    "sqp_",
    "squ_",
    "xoxb-",
    "xoxp-",
    "npm_",
    "ATATT",
];
/// What stands before a secret.
const NAMES: [&str; 5] = ["bearer", "password", "passwd", "token", "secret"];
const HIDDEN: &str = "‹hidden›";

/// The text without what looks like a secret: a token by how it begins, what stands after `password=` or `Bearer `, the
/// name and the password in a link.
pub fn without_secrets(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut is_after_a_name = false;
    // The spaces stay with the word before them.
    for word in text.split_inclusive(char::is_whitespace) {
        let trimmed = word.trim_end();
        let space = &word[trimmed.len()..];
        if trimmed.is_empty() {
            clean.push_str(space);
            continue;
        }
        let bare = trimmed.trim_matches(|c: char| !c.is_alphanumeric());
        let lower = trimmed.to_lowercase();
        let named = NAMES.iter().find_map(|name| {
            let after = lower.find(name)? + name.len();
            let rest = trimmed.get(after..)?;
            let sign = rest.find(['=', ':'])?;
            // `token:` alone names the next word.
            (rest.len() > sign + 1 && sign <= 1).then_some(after + sign + 1)
        });
        if is_after_a_name || TOKENS.iter().any(|token| bare.starts_with(token)) {
            clean.push_str(HIDDEN);
        } else if let Some(at) = named {
            clean.push_str(&trimmed[..at]);
            clean.push_str(HIDDEN);
        } else {
            clean.push_str(&without_the_user(trimmed));
        }
        clean.push_str(space);
        is_after_a_name = lower.ends_with("bearer")
            || NAMES.iter().any(|name| {
                let is_name = |sign| lower.ends_with(&format!("{name}{sign}"));
                is_name(':') || is_name('=')
            });
    }
    clean
}

/// `https://name:password@host/path` without the name and the password.
fn without_the_user(word: &str) -> String {
    let Some(scheme) = word.find("://").map(|at| at + 3) else {
        return word.to_owned();
    };
    let end = word[scheme..]
        .find('/')
        .map_or(word.len(), |at| scheme + at);
    match word[scheme..end].rfind('@') {
        Some(at) => format!("{}{HIDDEN}{}", &word[..scheme], &word[scheme + at..]),
        None => word.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(directory: &Path, name: &str) -> String {
        fs::read_to_string(directory.join(name)).unwrap_or_default()
    }

    /// U41: the moments are the ones of the calendar.
    #[test]
    fn u41_the_moments_of_the_log() {
        let of = |seconds: u64, millis: u32| {
            moment(UNIX_EPOCH + Duration::new(seconds, millis * 1_000_000))
        };
        assert_eq!(of(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(of(951_782_399, 5), "2000-02-28T23:59:59.005Z");
        assert_eq!(of(951_782_400, 0), "2000-02-29T00:00:00.000Z");
        assert_eq!(of(1_798_191_667, 123), "2026-12-25T09:41:07.123Z");
        assert_eq!(of(4_107_542_399, 0), "2100-02-28T23:59:59.000Z");
        assert_eq!(of(4_107_542_400, 0), "2100-03-01T00:00:00.000Z");
    }

    /// U41, SEC-1: tokens, passwords and the user of a link do not get into the log.
    #[test]
    fn u41_sec1_the_log_has_no_secret() {
        for (text, clean) in [
            (
                "push to https://max:p4ss@git.host/a.git failed",
                "push to https://‹hidden›@git.host/a.git failed",
            ),
            (
                "the token glpat-abc123, is old",
                "the token ‹hidden› is old",
            ),
            ("(ghp_abc)", "‹hidden›"),
            (
                "Authorization: Bearer eyJhbGciOi",
                "Authorization: Bearer ‹hidden›",
            ),
            ("PASSWORD=hunter2 next", "PASSWORD=‹hidden› next"),
            ("password: hunter2\nnext", "password: ‹hidden›\nnext"),
            ("api_token=abc", "api_token=‹hidden›"),
        ] {
            assert_eq!(without_secrets(text), clean);
        }
        for text in [
            "plugin themes, command themes.toggle: a token of the grammar",
            "https://git.host/a@b/c",
            "  two  spaces\n\nand lines ",
            "src/token.ts:12:4 the secret is out",
            "",
        ] {
            assert_eq!(without_secrets(text), text);
        }
    }

    /// U41: the log goes on in the same file after a start, and begins a new one when it is big; the oldest goes.
    #[test]
    fn u41_a_big_log_begins_a_new_file() {
        let data = tempfile::tempdir().unwrap();
        let directory = data.path().join(DIRECTORY);
        let mut files = Files::new(directory.clone());
        files.add("first\n").unwrap();
        let mut files = Files::new(directory.clone());
        files.largest = 12;
        files.add("second\n").unwrap();
        assert_eq!(read(&directory, FILE), "first\nsecond\n");
        for number in 3..=7 {
            files.add(&format!("line number {number}\n")).unwrap();
        }
        let names = [
            FILE,
            "webcyclone.log.1",
            "webcyclone.log.2",
            "webcyclone.log.3",
            "webcyclone.log.4",
        ];
        let texts = names.map(|name| read(&directory, name));
        assert_eq!(
            texts,
            [
                "line number 7\n",
                "line number 6\n",
                "line number 5\n",
                "line number 4\n",
                ""
            ]
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(directory.join(FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    /// U41: what is said is written with its moment and its level, one line however often it is said, and what a text of
    /// several lines says does not look like a line of the log.
    #[test]
    fn u41_the_log_says_a_line_once_and_how_often() {
        let data = tempfile::tempdir().unwrap();
        let (asks, asked) = sync_channel(WAITING);
        let files = Files::new(data.path().to_owned());
        let writes = std::thread::spawn(move || write(files, &asked));
        let at = UNIX_EPOCH;
        let line = |level, text: &str| {
            Asked::Line(Line {
                at,
                level,
                text: text.into(),
            })
        };
        for asked in [
            line(Level::Info, "begins"),
            line(Level::Error, "failed\nwhy"),
            line(Level::Error, "failed\nwhy"),
            line(Level::Error, "failed\nwhy"),
            line(Level::Warning, "failed\nwhy"),
        ] {
            asks.send(asked).unwrap();
        }
        drop(asks);
        writes.join().unwrap();
        let moment = "1970-01-01T00:00:00.000Z";
        let wanted = format!(
            "{moment} INFO  begins\n{moment} ERROR failed\n    why\n{moment} INFO  the line before 2 more times\n\
             {moment} WARN  failed\n    why\n"
        );
        assert_eq!(read(data.path(), FILE), wanted);
        assert_eq!(shortened(&"ж".repeat(LONGEST)).len(), LONGEST);
    }
}
