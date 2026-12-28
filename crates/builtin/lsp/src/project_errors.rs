//! The errors of the whole project (N12, docs/decisions/0184). The server says only what is wrong in a document it is
//! asked about, so the same program checks the project as a compiler does: `tsc --noEmit -p <configuration>`, a process
//! that ends and leaves nothing in the memory but the errors. It reads the whole project, so it runs only when somebody
//! asks — the window Problems does while it shows the tab of the project — and only when a file changed since.
//!
//! What it finds is published for the files that are not open: the server knows more of the open ones, and sooner.

use std::collections::{BTreeMap, BTreeSet};

use webcyclone_plugin_api::{
    diagnostics::{Diagnostic, Severity},
    errors::ApiError,
    processes::{ProcessCommand, ProcessOutput},
    project::FileChange,
    status_bar::ProgressReport,
    text::{Position, Range},
    texts::{Label, Message},
    values::Value as SettingValue,
};

use crate::{Lsp, locate::Program};

/// The command that checks the project; with [`ONLY_STALE`] only when what is known is old. The window Problems looks for
/// a command of this name in every plugin.
pub const CHECK: &str = "lsp.check-project";
pub const ONLY_STALE: &str = "only-stale";
/// Whether the project is checked at all.
pub const SETTING: &str = "lsp.project-errors";
/// The task and the process of a check.
pub(crate) const TASK: &str = "lsp.project-check";
pub(crate) const PROCESS: &str = "lsp.checker";

/// How long the files stay unchanged before a check that nobody pressed a button for, in milliseconds.
const PAUSE: u32 = 1_500;
/// The longest check of one configuration, in milliseconds.
const LONGEST: u32 = 5 * 60 * 1_000;
/// More configurations than this are not checked.
const MOST_CONFIGS: usize = 50;
/// More files with errors than this are not published: the store of the core keeps as many of one provider.
const MOST_FILES: usize = 5_000;
/// Bytes of the message of one error that are kept.
const LONGEST_MESSAGE: usize = 4_096;
/// Bytes of the error output that a failure tells.
const LONGEST_REASON: usize = 300;

/// The errors about references between projects as `tsc --build` makes them (TS6304 … TS6310): here nothing is built.
const ABOUT_BUILDS: std::ops::RangeInclusive<u32> = 6304..=6310;

/// What is known of the errors of the project.
#[derive(Default)]
pub(crate) struct Known {
    /// The changes of the files that a check reads, counted.
    changes: u64,
    /// The count the last check that ended began with.
    checked: Option<u64>,
    /// Why the last check found nothing out.
    failed: Option<ApiError>,
    is_running: bool,
    /// Somebody asked while a check ran.
    again: bool,
    /// The files whose errors are published.
    published: BTreeSet<String>,
    /// The open documents whose text is not the one on the disk.
    unsaved: BTreeSet<String>,
}

/// The end of the task, also when a person stopped it: the next one may start.
struct Running<'a> {
    lsp: &'a Lsp,
    process: Option<u32>,
    /// The count of the changes the check began with; `None` once it ended by itself.
    began: Option<u64>,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            let _ = self.lsp.host.processes.kill(process);
        }
        let Some(began) = self.began else {
            return;
        };
        // Stopped by a person: it does not start again by itself until a file changes.
        let why = self
            .lsp
            .not_checked("the check was stopped", "a check that ends");
        let known = &mut self.lsp.state().errors;
        known.is_running = false;
        known.checked = Some(began);
        known.failed = Some(why);
    }
}

impl Lsp {
    /// [`CHECK`]: starts a check unless what is known is of the files as they are. The error says why nothing can be
    /// checked: the one who asked shows it.
    pub(crate) async fn check_project(&self, only_stale: bool) -> Result<(), ApiError> {
        if let Some(why) = self.forbids_checks() {
            self.take_back_errors();
            return Err(self.not_checked(why, "a project that is checked"));
        }
        {
            let mut state = self.state();
            let known = &mut state.errors;
            if known.is_running {
                known.again = true;
                return Ok(());
            }
            if only_stale && known.checked == Some(known.changes) {
                return known.failed.clone().map_or(Ok(()), Err);
            }
            known.is_running = true;
        }
        let started = self.host.background.start(TASK.into());
        if started.is_err() {
            self.state().errors.is_running = false;
        }
        started
    }

    /// Why no check may run now.
    fn forbids_checks(&self) -> Option<&'static str> {
        if self.is_off() {
            return Some(
                "the setting `lsp.typescript-server` turned the program of TypeScript off",
            );
        }
        let setting = self.host.settings.get(SETTING.into());
        matches!(setting, Ok(SettingValue::Boolean(false)))
            .then_some("the setting `lsp.project-errors` turned the check of the whole project off")
    }

    fn not_checked(&self, why: impl Into<String>, expected: &str) -> ApiError {
        ApiError {
            code: "lsp.project-not-checked".into(),
            place: "plugin lsp, the errors of the project".into(),
            message: why.into(),
            expected: expected.into(),
            fix: "do what the message names, then run `lsp.check-project`".into(),
            source: None,
        }
    }

    /// The task [`TASK`]: checks until nothing changed meanwhile that somebody waits for.
    pub(crate) async fn check_until_fresh(&self) -> Result<(), ApiError> {
        let mut running = Running {
            lsp: self,
            process: None,
            began: Some(self.state().errors.changes),
        };
        loop {
            // The files are written one after another, by a person who saves or by a checkout.
            if self.state().errors.checked.is_some() {
                self.wait_for_a_pause().await;
            }
            let began = {
                let known = &mut self.state().errors;
                known.again = false;
                known.changes
            };
            running.began = Some(began);
            let outcome = self.check_once(&mut running).await;
            let _ = self.host.status_bar.progress(None);
            let is_over = {
                let known = &mut self.state().errors;
                known.checked = Some(began);
                known.failed = outcome.as_ref().err().cloned();
                let is_over = !(known.again && known.changes != began);
                // Before anybody hears of it: one who asks then is answered, not told to wait.
                known.is_running = !is_over;
                is_over
            };
            if is_over {
                running.began = None;
                // Whoever shows the errors asks again, and learns how it ended.
                self.touch();
                return outcome;
            }
        }
    }

    async fn wait_for_a_pause(&self) {
        loop {
            let seen = self.state().errors.changes;
            self.host.background.sleep(PAUSE).await;
            if self.state().errors.changes == seen {
                return;
            }
        }
    }

    /// Every configuration of the project, one after another; then the errors of the ones before are replaced.
    async fn check_once(&self, running: &mut Running<'_>) -> Result<(), ApiError> {
        let Some(usual) = self.program().await? else {
            return Err(self.not_checked(
                "there is no TypeScript that may run here: the project has none or is not trusted, and none is \
                 downloaded",
                "TypeScript of a trusted project, or the downloaded one",
            ));
        };
        let configs = self.projects().await.configs;
        if configs.is_empty() {
            return Err(self.not_checked(
                "the project has no `tsconfig.json` and no `jsconfig.json`",
                "a configuration that says which files belong together",
            ));
        }
        // It reads as much as a server that starts (docs/decisions/0119).
        self.host.background.take_turn(TASK.into()).await?;
        let mut found: BTreeMap<String, Vec<Diagnostic>> = BTreeMap::new();
        let mut to_check = Vec::new();
        for directory in &configs {
            to_check.push(self.config_in(directory).await);
        }
        let mut number = 0;
        // A configuration may name more of them: they come to the end of the list.
        while let Some(config) = to_check.get(number).cloned() {
            if number == MOST_CONFIGS {
                break;
            }
            self.tell_check(&config, number, to_check.len().min(MOST_CONFIGS));
            number += 1;
            let text = self.host.documents.read(config.clone()).await;
            for other in references(&config, &text.unwrap_or_default()) {
                if !to_check.contains(&other) {
                    to_check.push(other);
                }
            }
            let directory = config
                .rsplit_once('/')
                .map_or("", |(directory, _)| directory);
            // In a repository of several packages each is checked by the version that builds it.
            let own = self.program_for(&config).await;
            let program = own.as_ref().unwrap_or(&usual);
            let errors = self.compile(program, &config, running).await?;
            for (path, errors) in errors {
                // The nearest configuration above a file says how it is checked; another one may take it in too.
                let nearest = owner(&path, &configs).map_or(directory, String::as_str);
                if !is_of_the_project(&path) || nearest != directory {
                    continue;
                }
                let of_file = found.entry(path).or_default();
                for error in errors {
                    if !of_file.contains(&error) {
                        of_file.push(error);
                    }
                }
            }
        }
        let _ = self.host.background.end_turn(TASK.into());
        self.publish_errors(found);
        Ok(())
    }

    fn tell_check(&self, config: &str, number: usize, count: usize) {
        let _ = self.host.status_bar.progress(Some(ProgressReport {
            title: Some(Label::Message(Message::new("status.checking"))),
            detail: Some(Label::Data(config.to_owned())),
            // One configuration says nothing of how far it is.
            fraction: (count > 1).then(|| number as f64 / count as f64),
            stoppable: true,
        }));
    }

    async fn config_in(&self, directory: &str) -> String {
        let inside = |name: &str| match directory.is_empty() {
            true => name.to_owned(),
            false => format!("{directory}/{name}"),
        };
        let config = inside("tsconfig.json");
        match self.host.documents.read(config.clone()).await {
            Ok(_) => config,
            Err(_) => inside("jsconfig.json"),
        }
    }

    /// Runs the compiler over one configuration and reads its errors, by file.
    async fn compile(
        &self,
        program: &Program,
        config: &str,
        running: &mut Running<'_>,
    ) -> Result<BTreeMap<String, Vec<Diagnostic>>, ApiError> {
        let processes = &self.host.processes;
        let (compiler, script) = program.compiler();
        let arguments = script.into_iter().chain(arguments(config)).collect();
        let command = self.under_python(compiler, arguments);
        let process = processes.start(PROCESS.into(), command).await?;
        running.process = Some(process);
        processes.close_input(process)?;
        let mut parser = Parser::new(config);
        let mut said = Vec::new();
        let reading = async {
            loop {
                match processes.read(process).await? {
                    ProcessOutput::Standard(bytes) => parser.push(&bytes),
                    ProcessOutput::Error(bytes) => {
                        let room = LONGEST_REASON.saturating_sub(said.len());
                        said.extend(bytes.into_iter().take(room));
                    }
                    ProcessOutput::Exited(code) => return Ok::<_, ApiError>(code),
                }
            }
        };
        let limit = async { self.host.background.sleep(LONGEST).await };
        let code = crate::diagnostics::first(reading, limit).await;
        let Some(code) = code.transpose()? else {
            // `running` ends the process.
            return Err(self.not_checked(
                format!(
                    "TypeScript did not end the check of {config} within {} minutes",
                    LONGEST / 60_000
                ),
                "a check that ends",
            ));
        };
        running.process = None;
        let found = parser.finish();
        // 0: no errors; 1 and 2: there are some, and they were told.
        match code {
            Some(0) => Ok(found),
            Some(1 | 2) if !found.is_empty() => Ok(found),
            code => {
                let code = code.map_or("killed".to_owned(), |code| format!("exit code {code}"));
                let said = String::from_utf8_lossy(&said);
                Err(self.not_checked(
                    format!(
                        "TypeScript did not check {config} ({code}): {}",
                        said.trim()
                    ),
                    "errors, or the exit code 0",
                ))
            }
        }
    }

    /// The new errors take the place of the ones of the check before.
    fn publish_errors(&self, found: BTreeMap<String, Vec<Diagnostic>>) {
        let (gone, open) = {
            let open = self.given_documents();
            let mut state = self.state();
            let published = found.keys().filter(|path| !open.contains(*path));
            let published = published.take(MOST_FILES).cloned().collect();
            let before = std::mem::replace(&mut state.errors.published, published);
            let gone: Vec<String> = before
                .difference(&state.errors.published)
                .cloned()
                .collect();
            (gone, open)
        };
        // What went first: there is room for the new ones then.
        for path in gone.into_iter().filter(|path| !open.contains(path)) {
            self.publish_known(path, Vec::new());
        }
        let of_closed = found.into_iter().filter(|(path, _)| !open.contains(path));
        for (path, errors) in of_closed.take(MOST_FILES) {
            self.publish_known(path, errors);
        }
    }

    /// The open documents that a server has: it says itself what is wrong in them.
    fn given_documents(&self) -> BTreeSet<String> {
        let given = self.servers().flat_map(|server| {
            let given = server.state().sent.keys().cloned().collect::<Vec<_>>();
            given
        });
        given.collect()
    }

    /// The errors of a file that is not open: they belong to no version.
    fn publish_known(&self, path: String, errors: Vec<Diagnostic>) {
        let provider = self.ids.provider.clone();
        let _ = self.host.diagnostics.publish(provider, path, None, errors);
    }

    fn take_back_errors(&self) {
        let open = self.given_documents();
        let published = {
            let known = &mut self.state().errors;
            known.checked = None;
            std::mem::take(&mut known.published)
        };
        for path in published {
            if !open.contains(&path) {
                self.publish_known(path, Vec::new());
            }
        }
    }

    /// Says that what is shown may be old, without another word: nothing is published about a configuration of npm, and
    /// the ones who show the errors hear of every publication.
    fn touch(&self) {
        self.publish_known("package-lock.json".into(), Vec::new());
    }

    /// Files changed on the disk.
    pub(crate) fn errors_are_old(&self, changes: &[FileChange]) {
        if changes.iter().any(|change| is_read(&change.path)) {
            self.count_a_change();
        }
    }

    /// What is known of the errors is old: files changed, or another program may check them now.
    pub(crate) fn count_a_change(&self) {
        let was_fresh = {
            let known = &mut self.state().errors;
            let was_fresh = known.checked == Some(known.changes);
            known.changes += 1;
            was_fresh
        };
        if was_fresh {
            self.touch();
        }
    }

    pub(crate) fn text_changed(&self, path: &str) {
        self.state().errors.unsaved.insert(path.to_owned());
    }

    /// The open documents whose text is not the one on the disk.
    pub(crate) fn unsaved_documents(&self) -> BTreeSet<String> {
        self.state().errors.unsaved.clone()
    }

    pub(crate) fn text_saved(&self, path: &str) {
        self.state().errors.unsaved.remove(path);
    }

    /// A document closed, and `said` is what the server said of it last. Once the project was checked, its errors stay
    /// among the ones of the project, if they are of the text on the disk; whether they did.
    pub(crate) fn keep_errors(&self, path: &str, said: Vec<Diagnostic>) -> bool {
        let is_kept = {
            let known = &mut self.state().errors;
            let is_unsaved = known.unsaved.remove(path);
            let is_kept = known.checked.is_some() && !is_unsaved;
            if is_kept {
                known.published.insert(path.to_owned());
            }
            is_kept
        };
        if is_kept {
            let errors = said.into_iter();
            let errors = errors.filter(|found| found.severity == Severity::Error);
            self.publish_known(path.to_owned(), errors.collect());
        }
        is_kept
    }

    /// The command line of a program of TypeScript, under the python the person named (docs/decisions/0122).
    pub(crate) fn under_python(&self, program: &str, arguments: Vec<String>) -> ProcessCommand {
        match self.python() {
            // It is the child of the python and talks through the same pipes.
            Some(python) => {
                let code = ["-c".to_owned(), crate::UNDER_PYTHON.to_owned()];
                let program = std::iter::once(program.to_owned()).chain(arguments);
                ProcessCommand::new(python, code.into_iter().chain(program))
            }
            None => ProcessCommand::new(program.to_owned(), arguments),
        }
    }
}

/// Only the errors are asked for: no output, and no file of an incremental build among the ones of the person.
fn arguments(config: &str) -> Vec<String> {
    let flags = [
        "-p",
        config,
        "--noEmit",
        "--pretty",
        "false",
        "--incremental",
        "false",
        "--composite",
        "false",
    ];
    flags.map(str::to_owned).to_vec()
}

/// The configurations inside the project that this one refers to (`references`): `tsc -p` does not look into them, and
/// the one at the root of a project of Vite has nothing else.
fn references(config: &str, text: &str) -> Vec<String> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&without_comments(text)) else {
        return Vec::new();
    };
    let directory = config
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory);
    let references = json["references"].as_array().into_iter().flatten();
    references
        .filter_map(|reference| {
            let path = inside(directory, reference["path"].as_str()?)?;
            Some(match path.as_str() {
                "" => "tsconfig.json".to_owned(),
                path if path.ends_with(".json") => path.to_owned(),
                path => format!("{path}/tsconfig.json"),
            })
        })
        .collect()
}

/// A relative path from a directory of the project; `None` when it leads out of the project.
fn inside(directory: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = directory
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The JSON of a configuration as TypeScript reads it: with comments and with commas before a closing bracket.
fn without_comments(text: &str) -> String {
    let mut json = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(char) = chars.next() {
        match char {
            '\\' if in_string => {
                json.push(char);
                json.extend(chars.next());
            }
            '"' => {
                in_string = !in_string;
                json.push(char);
            }
            _ if in_string => json.push(char),
            '/' if chars.peek() == Some(&'/') => {
                while chars.next_if(|char| *char != '\n').is_some() {}
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut before = ' ';
                for char in chars.by_ref() {
                    if before == '*' && char == '/' {
                        break;
                    }
                    before = char;
                }
            }
            ']' | '}' => {
                let end = json.trim_end().len();
                if json[..end].ends_with(',') {
                    json.truncate(end - 1);
                }
                json.push(char);
            }
            _ => json.push(char),
        }
    }
    json
}

/// Whether a check reads the file: a source, or what says how they are checked.
fn is_read(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let extensions = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];
    let is_config = name == "package.json"
        || (name.ends_with(".json")
            && (name.starts_with("tsconfig") || name.starts_with("jsconfig")));
    is_config || extensions.iter().any(|extension| name.ends_with(extension))
}

fn is_of_the_project(path: &str) -> bool {
    !path.starts_with("../") && !path.starts_with('/') && path.as_bytes().get(1) != Some(&b':')
}

/// The directory of the configuration a file belongs to: the deepest one above it.
pub(crate) fn owner<'a>(path: &str, configs: &'a [String]) -> Option<&'a String> {
    let above = configs
        .iter()
        .filter(|config| crate::navigation::is_inside(path, config));
    above.max_by_key(|config| config.len())
}

/// Reads what `tsc --pretty false` writes: `src/a.ts(3,7): error TS2322: Type …` for an error, then the lines of its
/// message that go on, which begin with a space; `error TS5083: …` for one of the configuration.
struct Parser {
    config: String,
    /// The bytes after the last line break.
    rest: Vec<u8>,
    found: BTreeMap<String, Vec<Diagnostic>>,
    /// The file of the last error: its message may go on.
    last: Option<String>,
}

impl Parser {
    fn new(config: &str) -> Self {
        Self {
            config: config.to_owned(),
            rest: Vec::new(),
            found: BTreeMap::new(),
            last: None,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        self.rest.extend_from_slice(bytes);
        let Some(end) = self.rest.iter().rposition(|byte| *byte == b'\n') else {
            return;
        };
        let rest = self.rest.split_off(end + 1);
        let lines = std::mem::replace(&mut self.rest, rest);
        for line in String::from_utf8_lossy(&lines).lines() {
            self.line(line);
        }
    }

    fn finish(mut self) -> BTreeMap<String, Vec<Diagnostic>> {
        let rest = std::mem::take(&mut self.rest);
        self.line(&String::from_utf8_lossy(&rest));
        self.found
    }

    fn line(&mut self, line: &str) {
        if line.starts_with(' ') {
            let last = self.last.as_ref().and_then(|path| self.found.get_mut(path));
            if let Some(error) = last.and_then(|errors| errors.last_mut())
                && error.message.len() + line.len() < LONGEST_MESSAGE
            {
                error.message.push('\n');
                error.message.push_str(line.trim_end());
            }
            return;
        }
        self.last = None;
        let Some((path, at, code, message)) = error_of(line) else {
            return;
        };
        if ABOUT_BUILDS.contains(&code) {
            return;
        }
        let path = path.map_or_else(|| self.config.clone(), |path| path.replace('\\', "/"));
        self.found
            .entry(path.clone())
            .or_default()
            .push(Diagnostic {
                range: Range::at(at),
                severity: Severity::Error,
                message: message.to_owned(),
                code: Some(code.to_string()),
                source: Some("ts".into()),
                tags: Vec::new(),
                related: Vec::new(),
            });
        self.last = Some(path);
    }
}

/// The file, the place, the code and the message of a line with an error.
fn error_of(line: &str) -> Option<(Option<&str>, Position, u32, &str)> {
    const ERROR: &str = "error TS";
    let (place, said) = match line.strip_prefix(ERROR) {
        Some(said) => (None, said),
        // A name of a file may have brackets of its own: `app/(shop)/page.tsx(3,7): error TS…`.
        None => {
            let (place, said) = line.split_once("): error TS")?;
            (Some(place), said)
        }
    };
    let (code, message) = said.split_once(": ")?;
    let code = code.parse().ok()?;
    let Some(place) = place else {
        return Some((None, Position::new(0, 0), code, message));
    };
    let (path, at) = place.rsplit_once('(')?;
    let (line, character) = at.split_once(',')?;
    let number = |text: &str| text.parse::<u32>().ok()?.checked_sub(1);
    let at = Position::new(number(line)?, number(character)?);
    Some((Some(path), at, code, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with the places and the messages of its errors.
    type Read = (String, Vec<(u32, u32, String)>);

    fn read(parts: &[&str]) -> Vec<Read> {
        let mut parser = Parser::new("tsconfig.json");
        for part in parts {
            parser.push(part.as_bytes());
        }
        let found = parser.finish().into_iter();
        found
            .map(|(path, errors)| {
                let errors = errors.into_iter().map(|error| {
                    let at = error.range.start;
                    (at.line, at.character, error.message)
                });
                (path, errors.collect())
            })
            .collect()
    }

    /// N12: an error is its line and the lines after it that go on, whatever pieces they come in.
    #[test]
    fn n12_the_errors_of_the_compiler_are_read() {
        let parts = [
            "src/a.ts(3,7): error TS2322: Type 'string' is not assignable to type 'num",
            "ber'.\n  Types of property 'имя' are incompatible.\n    More.\nsrc/a.ts(1,1): error TS1005: ';' expected.\n",
            "app/(shop)/page.tsx(10,20): error TS2304: Cannot find name 'x'.",
        ];
        let first = "Type 'string' is not assignable to type 'number'.\n  Types of property 'имя' are \
                     incompatible.\n    More.";
        assert_eq!(
            read(&parts),
            [
                (
                    "app/(shop)/page.tsx".to_owned(),
                    vec![(9, 19, "Cannot find name 'x'.".to_owned())]
                ),
                (
                    "src/a.ts".to_owned(),
                    vec![(2, 6, first.to_owned()), (0, 0, "';' expected.".to_owned())]
                ),
            ]
        );
    }

    /// N12: an error without a file is the configuration's; the ones about builds of references are not errors of the
    /// code, and other lines say nothing.
    #[test]
    fn n12_what_is_not_an_error_of_a_file() {
        let text = "error TS5083: Cannot read file 'base.json'.\nsrc/a.ts(1,20): error TS6305: Output file 'x' has \
                    not been built.\n  From here.\nFound 2 errors.\nsrc/b.ts(0,1): error TS1: No such line.\n";
        assert_eq!(
            read(&[text]),
            [(
                "tsconfig.json".to_owned(),
                vec![(0, 0, "Cannot read file 'base.json'.".to_owned())]
            )]
        );
    }

    /// N12: the configurations a configuration refers to are checked too, however its JSON is written; the ones outside of
    /// the project are not.
    #[test]
    fn n12_a_configuration_refers_to_others() {
        let text = r#"{
            // The root of a project of Vite: "references": [{"path": "no"}]
            "files": [], /* and "this" */
            "a//b": "\"//",
            "references": [
                { "path": "./tsconfig.app.json" }, { "path": "../lib/", },
                { "path": "../../outside" }, { "path": "/etc" }, { "path": ".." },
            ],
        }"#;
        assert_eq!(
            references("packages/tsconfig.json", text),
            [
                "packages/tsconfig.app.json",
                "lib/tsconfig.json",
                "tsconfig.json"
            ]
        );
        assert!(references("tsconfig.json", "{").is_empty());
    }

    /// N12: a file is checked by the nearest configuration above it, and a change of what no check reads is none.
    #[test]
    fn n12_the_nearest_configuration_has_a_file() {
        let configs = [
            "".to_owned(),
            "packages/a".to_owned(),
            "packages/ab".to_owned(),
        ];
        let owner = |path| owner(path, &configs).map(String::as_str);
        assert_eq!(owner("src/x.ts"), Some(""));
        assert_eq!(owner("packages/a/src/x.ts"), Some("packages/a"));
        assert_eq!(owner("packages/ab/x.ts"), Some("packages/ab"));
        for path in ["a.ts", "src/b.cjs", "package.json", "x/tsconfig.build.json"] {
            assert!(is_read(path), "{path}");
        }
        for path in ["README.md", "data.json", "a.tsv", "src"] {
            assert!(!is_read(path), "{path}");
        }
        assert!(is_of_the_project("src/x.ts"));
        for path in ["../x.ts", "/x.ts", "C:/x.ts"] {
            assert!(!is_of_the_project(path), "{path}");
        }
    }
}
