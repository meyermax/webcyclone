//! ESLint of the project over the files a person chose (N44, NV-119, docs/decisions/0184): Inspect Code… of the editor
//! runs it, nobody else does. It runs as `node <eslint> --format json <files>` through the service `processes`, ends and
//! leaves its problems, which are published for a provider of their own. A file that changes loses them, since their
//! places are the ones of the text on the disk; once it is saved, it alone is looked at again.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use webcyclone_plugin_api::{
    diagnostics::{Diagnostic, Severity},
    documents::{Document, DocumentEdits},
    errors::ApiError,
    languages::{CodeAction, CodeActionKind},
    positions::Lines,
    processes::{ProcessCommand, ProcessOutput},
    project::FileChange,
    status_bar::ProgressReport,
    text::{Position, Range, TextEdit},
    texts::{Label, Message},
    values::Value as SettingValue,
};

use crate::{Lsp, prettier::NODE};

/// The command that looks at the files. The editor looks for a command of this name in every plugin.
pub const INSPECT: &str = "lsp.inspect-code";
/// The files and the directories, one in a line; an empty text is the whole project.
pub const PATHS: &str = "paths";
/// Absent: the command only says how the last run over these files ended, and starts one when there was none.
pub const AGAIN: &str = "again";
/// The provider of the problems and of their fixes.
pub(crate) const PROVIDER: &str = "lsp.eslint";
/// The task and the process.
pub(crate) const TASK: &str = "lsp.inspection";
pub(crate) const PROCESS: &str = "lsp.eslint-run";

const PACKAGE: &str = "node_modules/eslint/package.json";
const SOURCE: &str = "eslint";
/// How long the files stay unchanged before the ones that were saved are looked at again, in milliseconds.
const PAUSE: u32 = 1_000;
/// The longest run, in milliseconds.
const LONGEST: u32 = 10 * 60 * 1_000;
/// Bytes of the paths of one run: the command line of a system has an end.
const LONGEST_COMMAND: usize = 24 * 1_024;
/// Bytes of the answer of one run.
const MOST_OUTPUT: usize = 128 * 1_024 * 1_024;
/// The store of the core keeps the problems of as many files of one provider.
const MOST_FILES: usize = 5_000;
/// Bytes of the error output that a failure tells.
const LONGEST_REASON: usize = 300;
/// What is looked at. ESLint 8 without `eslint.config.js` takes only `.js` of a directory by itself.
const EXTENSIONS: [&str; 8] = ["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts"];

/// What ESLint said last.
#[derive(Default)]
pub(crate) struct Inspection {
    /// The files somebody asked about; `None`: nobody did.
    paths: Option<Vec<String>>,
    /// The runs over [`Self::paths`] that somebody asked for, counted.
    asked: u64,
    /// The count of the last one that ended.
    ended: u64,
    failed: Option<ApiError>,
    is_running: bool,
    found: BTreeMap<String, Vec<Problem>>,
    /// The files of the inspection that were written since.
    changed: BTreeSet<String>,
}

/// A problem with the edit that ESLint has for it, and the ones that it offers to choose from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Problem {
    pub(crate) of: Diagnostic,
    fix: Option<Fix>,
    /// The checker corrects it with the whole file only.
    fixed_with_the_file: bool,
    suggestions: Vec<(String, Fix)>,
}

impl Problem {
    pub(crate) fn new(of: Diagnostic) -> Self {
        Self {
            of,
            fix: None,
            fixed_with_the_file: false,
            suggestions: Vec::new(),
        }
    }

    pub(crate) fn is_fixable(&self) -> bool {
        self.fix.is_some() || self.fixed_with_the_file
    }

    pub(crate) fn is_at(&self, at: Range) -> bool {
        self.of.range.start <= at.end && at.start <= self.of.range.end
    }
}

impl Inspection {
    pub(crate) fn of(&self, path: &str) -> &[Problem] {
        self.found.get(path).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn put(&mut self, path: &str, problems: Vec<Problem>) {
        self.found.insert(path.to_owned(), problems);
    }
}

/// Offsets in UTF-16 of the text without the mark of the order of bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fix {
    start: usize,
    end: usize,
    text: String,
}

/// How ESLint of the project is started.
struct Program {
    node: String,
    /// The script and its first arguments.
    arguments: Vec<String>,
}

/// The end of the task, also when a person stopped it.
struct Running<'a> {
    lsp: &'a Lsp,
    process: Option<u32>,
    /// It ended by itself.
    is_over: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            let _ = self.lsp.host.processes.kill(process);
        }
        if self.is_over {
            return;
        }
        let why = not_inspected("the inspection was stopped", "an inspection that ends");
        let state = &mut self.lsp.state().inspection;
        state.is_running = false;
        state.ended = state.asked;
        state.changed.clear();
        state.failed = Some(why);
    }
}

impl Lsp {
    /// [`INSPECT`]: the error says why the files were not looked at.
    pub(crate) fn inspect(&self, paths: &str, again: bool) -> Result<(), ApiError> {
        let paths = paths.lines().filter(|path| !path.is_empty());
        let paths: Vec<String> = paths.map(str::to_owned).collect();
        {
            let mut state = self.state();
            let state = &mut state.inspection;
            if !again && state.paths.as_ref() == Some(&paths) {
                let is_known = state.ended == state.asked;
                return match state.failed.clone().filter(|_| is_known) {
                    Some(why) => Err(why),
                    None => Ok(()),
                };
            }
            state.paths = Some(paths);
            state.asked += 1;
            state.failed = None;
        }
        self.start_inspecting()
    }

    fn start_inspecting(&self) -> Result<(), ApiError> {
        if std::mem::replace(&mut self.state().inspection.is_running, true) {
            // The task looks for more work before it ends.
            return Ok(());
        }
        let started = self.host.background.start(TASK.into());
        if started.is_err() {
            self.state().inspection.is_running = false;
        }
        started
    }

    /// The task [`TASK`].
    pub(crate) async fn run_inspections(&self) -> Result<(), ApiError> {
        let mut running = Running {
            lsp: self,
            process: None,
            is_over: false,
        };
        loop {
            let (asked, paths) = {
                let state = self.state();
                let state = &state.inspection;
                let is_asked = state.asked != state.ended;
                (state.asked, state.paths.clone().filter(|_| is_asked))
            };
            if let Some(paths) = paths {
                // A run over everything takes what was written before it, too.
                self.state().inspection.changed.clear();
                self.tell_inspection();
                let outcome = self.look_through(&paths, &mut running).await;
                let _ = self.host.status_bar.progress(None);
                {
                    let state = &mut self.state().inspection;
                    state.ended = asked;
                    state.failed = outcome.as_ref().err().cloned();
                }
                self.take_problems(outcome.unwrap_or_default(), None);
                // Whoever shows the problems asks again, and learns why there are none.
                self.publish_problems("package-lock.json", None, &[]);
                continue;
            }
            if !self.state().inspection.changed.is_empty() {
                self.host.background.sleep(PAUSE).await;
                let changed = std::mem::take(&mut self.state().inspection.changed);
                let paths: Vec<String> = changed.into_iter().collect();
                // What fails now failed for a file that is half written; the next save asks again.
                if let Ok(found) = self.look_through(&paths, &mut running).await {
                    self.take_problems(found, Some(&paths));
                }
                continue;
            }
            let state = &mut self.state().inspection;
            if state.asked == state.ended && state.changed.is_empty() {
                state.is_running = false;
                running.is_over = true;
                return Ok(());
            }
        }
    }

    fn tell_inspection(&self) {
        let _ = self.host.status_bar.progress(Some(ProgressReport {
            title: Some(Label::Message(Message::new("status.inspecting"))),
            detail: None,
            fraction: None,
            stoppable: true,
        }));
    }

    /// Runs ESLint over the files, in portions that a command line has room for.
    async fn look_through(
        &self,
        paths: &[String],
        running: &mut Running<'_>,
    ) -> Result<BTreeMap<String, Vec<Problem>>, ApiError> {
        let program = self.eslint().await?;
        let root = self.host.project.root().await;
        let mut found = BTreeMap::new();
        for portion in portions(paths) {
            let output = self.lint(&program, portion, running).await?;
            found.extend(read(&output, &root).ok_or_else(|| {
                not_inspected("ESLint did not answer with JSON", "the format `json`")
            })?);
        }
        // ESLint 8 reads whatever file it is given, such as a changed README, as JavaScript.
        found.retain(|path, _| is_source(path));
        Ok(found)
    }

    async fn eslint(&self) -> Result<Program, ApiError> {
        if !self.host.project.is_trusted() {
            return Err(not_inspected(
                "the project is not trusted, and its ESLint is a program of the project",
                "a trusted project",
            ));
        }
        let documents = &self.host.documents;
        let package = documents.read(PACKAGE.into()).await;
        let package = package.ok().and_then(|package| package_of(&package));
        let Some((script, major)) = package else {
            return Err(not_inspected(
                "the project has no ESLint in `node_modules/eslint`",
                "a project with ESLint that is installed",
            ));
        };
        let mut has_flat_config = major >= 9;
        for extension in ["js", "mjs", "cjs"] {
            has_flat_config = has_flat_config
                || documents
                    .read(format!("eslint.config.{extension}"))
                    .await
                    .is_ok();
        }
        let root = self.host.project.root().await;
        let mut arguments = vec![
            format!("{root}/node_modules/eslint/{script}"),
            "--format".into(),
            "json".into(),
            "--no-error-on-unmatched-pattern".into(),
        ];
        if !has_flat_config {
            let extensions = EXTENSIONS.map(|extension| format!(".{extension}"));
            arguments.extend(["--ext".into(), extensions.join(",")]);
        }
        let node = match self.host.settings.get(NODE.into()) {
            Ok(SettingValue::Text(node)) if !node.trim().is_empty() => node,
            _ => "node".to_owned(),
        };
        Ok(Program { node, arguments })
    }

    async fn lint(
        &self,
        program: &Program,
        paths: &[String],
        running: &mut Running<'_>,
    ) -> Result<Vec<u8>, ApiError> {
        let mut arguments = program.arguments.clone();
        // What follows is no flag, whatever a file is called.
        arguments.push("--".into());
        match paths {
            [] => arguments.push(".".into()),
            paths => arguments.extend_from_slice(paths),
        }
        let processes = &self.host.processes;
        let command = ProcessCommand::new(program.node.clone(), arguments);
        let process = processes.start(PROCESS.into(), command).await?;
        running.process = Some(process);
        processes.close_input(process)?;
        let (mut output, mut said) = (Vec::new(), Vec::new());
        let reading = async {
            loop {
                match processes.read(process).await? {
                    ProcessOutput::Standard(bytes) => {
                        output.extend(bytes);
                        if output.len() > MOST_OUTPUT {
                            return Err(not_inspected(
                                "ESLint found too much to keep",
                                "fewer files at a time",
                            ));
                        }
                    }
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
        // `running` ends a process that did not end itself.
        let code = code.ok_or_else(|| {
            let minutes = LONGEST / 60_000;
            not_inspected(
                format!("ESLint did not end within {minutes} minutes"),
                "an inspection that ends",
            )
        })??;
        running.process = None;
        // 0: nothing is an error; 1: something is. 2: ESLint itself failed, such as over its configuration.
        if let Some(0 | 1) = code {
            return Ok(output);
        }
        let code = code.map_or("killed".to_owned(), |code| format!("exit code {code}"));
        let said = String::from_utf8_lossy(&said);
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        Err(not_inspected(
            format!("ESLint failed ({code}): {said}"),
            "the exit code 0 or 1",
        ))
    }

    /// The new problems take the place of the ones before: of all the files, or of `only` these.
    fn take_problems(&self, found: BTreeMap<String, Vec<Problem>>, only: Option<&[String]>) {
        let unsaved = self.unsaved_documents();
        let found = found.into_iter().filter(|(path, problems)| {
            // Their places are not the ones of the text that a person sees.
            !problems.is_empty() && !unsaved.contains(path) && !self.is_looked_at(path)
        });
        let found: BTreeMap<_, _> = found.take(MOST_FILES).collect();
        let gone: Vec<String> = {
            let state = &mut *self.state();
            let (known, live) = (&mut state.inspection.found, &state.live.versions);
            // An open document has the problems of its text, whatever is on the disk.
            let is_replaced = |path: &String| {
                only.is_none_or(|only| only.contains(path)) && !live.contains_key(path)
            };
            let gone = known
                .keys()
                .filter(|path| is_replaced(path) && !found.contains_key(*path));
            let gone = gone.cloned().collect();
            known.retain(|path, _| !is_replaced(path));
            known.extend(found.clone());
            gone
        };
        for path in &gone {
            self.publish_problems(path, None, &[]);
        }
        for (path, problems) in &found {
            self.publish_problems(path, None, problems);
        }
    }

    /// `version`: of the open document whose text ESLint read; `None`: it read the file.
    pub(crate) fn publish_problems(&self, path: &str, version: Option<u32>, problems: &[Problem]) {
        let problems = problems.iter().map(|problem| problem.of.clone());
        let diagnostics = &self.host.diagnostics;
        let _ = diagnostics.publish(PROVIDER.into(), path.into(), version, problems.collect());
    }

    /// The text of a document is not the one ESLint read any more. The one that it looks at all the time keeps its problems
    /// until the next look: they go with the text.
    pub(crate) fn lose_problems(&self, path: &str) {
        if self.is_looked_at(path) {
            return;
        }
        let lost = self.state().inspection.found.remove(path);
        if lost.is_some() {
            self.publish_problems(path, None, &[]);
        }
    }

    /// Files were written: the ones of the inspection are looked at again.
    pub(crate) fn inspect_changed(&self, changes: &[FileChange]) {
        let is_wanted = {
            let state = &mut *self.state();
            // Nobody inspected anything, or could not.
            let inspection = &state.inspection;
            let paths = inspection.paths.clone();
            let Some(paths) = paths.filter(|_| inspection.failed.is_none()) else {
                return;
            };
            let changed = changes.iter().map(|change| &change.path);
            let live = &state.live.versions;
            let changed = changed
                .filter(|path| is_of(path, &paths) && is_source(path) && !live.contains_key(*path));
            let state = &mut state.inspection;
            let before = state.changed.len();
            state.changed.extend(changed.cloned());
            state.changed.len() > before
        };
        for change in changes {
            self.lose_problems(&change.path);
        }
        if is_wanted {
            let _ = self.start_inspecting();
        }
    }

    /// The fixes of ESLint for a place: each is an edit of the text it read, which is the one of the document.
    pub(crate) fn fixes_at(&self, path: &str, at: Range) -> Vec<CodeAction> {
        let state = self.state();
        let checker = state.live.checker_of(path);
        let problems = state.inspection.of(path).iter().enumerate();
        let mut actions = Vec::new();
        for (number, problem) in problems.filter(|(_, problem)| problem.is_at(at)) {
            let action = |title: String, preferred: bool, data: String| CodeAction {
                title,
                kind: CodeActionKind::QuickFix,
                preferred,
                data,
            };
            let rule = problem.of.code.as_deref().unwrap_or_default();
            if problem.fix.is_some() {
                let title = format!("{checker}: fix '{rule}'");
                actions.push(action(title, true, number.to_string()));
            }
            let suggestions = problem.suggestions.iter().enumerate();
            actions.extend(suggestions.map(|(which, (title, _))| {
                action(
                    format!("{checker}: {title}"),
                    false,
                    format!("{number}.{which}"),
                )
            }));
        }
        drop(state);
        actions.extend(self.actions_about(path, at));
        actions
    }

    /// The edit of a fix.
    pub(crate) fn fix_of(
        &self,
        document: &Document,
        data: &str,
    ) -> Result<Vec<DocumentEdits>, ApiError> {
        let path = &document.path;
        let (number, which) = match data.split_once('.') {
            Some((number, which)) => (number, which.parse::<usize>().ok()),
            None => (data, None),
        };
        let number: usize = number.parse().map_err(|_| self.stale(path))?;
        let fix = {
            let state = self.state();
            // The offsets are the ones of the text that ESLint read.
            let version = state.live.versions.get(path);
            let is_fresh = version.is_none_or(|version| *version == document.version);
            let problem = state.inspection.of(path).get(number).filter(|_| is_fresh);
            problem.and_then(|problem| match which {
                Some(which) => problem.suggestions.get(which).map(|(_, fix)| fix.clone()),
                None => problem.fix.clone(),
            })
        };
        let text = self.host.documents.text(path.clone());
        let text = text.filter(|text| text.version == document.version);
        let (Some(fix), Some(text)) = (fix, text) else {
            return Err(self.stale(path));
        };
        let (start, end) = (offset(&text.text, fix.start), offset(&text.text, fix.end));
        let lines = Lines::new(&text.text);
        let range = lines.range(&text.text, start..end.max(start));
        Ok(vec![DocumentEdits {
            path: path.clone(),
            version: Some(document.version),
            edits: vec![TextEdit::new(range, fix.text)],
        }])
    }
}

pub(crate) fn not_inspected(why: impl Into<String>, expected: &str) -> ApiError {
    ApiError {
        code: "lsp.not-inspected".into(),
        place: "plugin lsp, ESLint of the project".into(),
        message: why.into(),
        expected: expected.into(),
        fix: "do what the message names, then run `lsp.inspect-code` with an empty `paths` for the whole project and \
              `again` = true"
            .into(),
        source: None,
    }
}

/// The script of the package and the first number of its version.
fn package_of(package: &str) -> Option<(String, u32)> {
    let package: Value = serde_json::from_str(package).ok()?;
    let bin = &package["bin"];
    let script = bin.as_str().or(bin["eslint"].as_str())?;
    let script = script.trim_start_matches("./");
    // Inside of the package.
    let is_inside = !script.contains("..") && !script.starts_with('/');
    let major = package["version"].as_str()?.split('.').next()?;
    is_inside.then_some((script.to_owned(), major.parse().ok()?))
}

/// The paths of each run; one run without paths for the whole project.
fn portions(paths: &[String]) -> Vec<&[String]> {
    let mut portions = Vec::new();
    let (mut start, mut length) = (0, 0);
    for (at, path) in paths.iter().enumerate() {
        if at > start && length + path.len() > LONGEST_COMMAND {
            portions.push(&paths[start..at]);
            (start, length) = (at, 0);
        }
        length += path.len() + 1;
    }
    portions.push(&paths[start..]);
    portions
}

/// Whether a file is one of the paths or in one of them.
fn is_of(path: &str, paths: &[String]) -> bool {
    let is_in = |of: &String| path == of || crate::navigation::is_inside(path, of);
    paths.is_empty() || paths.iter().any(is_in)
}

fn is_source(path: &str) -> bool {
    let extension = path.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| EXTENSIONS.contains(&extension))
}

/// The byte of a text at an offset in UTF-16 units, which does not count the mark of the order of bytes.
fn offset(text: &str, units: usize) -> usize {
    let mark = text.len() - text.trim_start_matches('\u{feff}').len();
    let mut left = units;
    for (at, character) in text[mark..].char_indices() {
        if left == 0 {
            return mark + at;
        }
        left = left.saturating_sub(character.len_utf16());
    }
    text.len()
}

/// Reads the format `json`: a list of files with their messages. `None` when it is something else.
fn read(output: &[u8], root: &str) -> Option<BTreeMap<String, Vec<Problem>>> {
    let output: Value = serde_json::from_slice(output).ok()?;
    let mut found = BTreeMap::new();
    for file in output.as_array()? {
        let path = file["filePath"].as_str()?.replace('\\', "/");
        let root = root.replace('\\', "/");
        let inside = path.strip_prefix(root.trim_end_matches('/'));
        let Some(path) = inside.and_then(|path| path.strip_prefix('/')) else {
            continue;
        };
        let messages = file["messages"].as_array().into_iter().flatten();
        let problems = messages.filter_map(|message| problem(message, SOURCE));
        let problems: Vec<Problem> = problems.collect();
        found.insert(path.to_owned(), problems);
    }
    Some(found)
}

/// A message in the form of ESLint, which the script gives the ones of the other checkers too. `source`: whose it is.
pub(crate) fn problem(message: &Value, source: &str) -> Option<Problem> {
    let rule = message["ruleId"].as_str();
    let line = message["line"].as_u64();
    // «File ignored because …» has no rule and no place: it is about the question and not about the file.
    if rule.is_none() && line.is_none() {
        return None;
    }
    let place = |line: &Value, column: &Value| {
        let number = |value: &Value| u32::try_from(value.as_u64()?.saturating_sub(1)).ok();
        Some(Position::new(number(line)?, number(column)?))
    };
    let start = place(&message["line"], &message["column"]).unwrap_or(Position::new(0, 0));
    let end = place(&message["endLine"], &message["endColumn"]).filter(|end| *end >= start);
    let suggestions = message["suggestions"].as_array().into_iter().flatten();
    let suggestions =
        suggestions.filter_map(|it| Some((it["desc"].as_str()?.to_owned(), fix_in(&it["fix"])?)));
    Some(Problem {
        fix: fix_in(&message["fix"]),
        fixed_with_the_file: message["fixable"] == true,
        suggestions: suggestions.collect(),
        of: Diagnostic {
            range: Range::new(start, end.unwrap_or(start)),
            severity: match message["severity"].as_u64() {
                Some(1) => Severity::Warning,
                _ => Severity::Error,
            },
            message: message["message"].as_str()?.to_owned(),
            code: rule.map(str::to_owned),
            source: Some(source.into()),
            tags: Vec::new(),
            related: Vec::new(),
        },
    })
}

fn fix_in(fix: &Value) -> Option<Fix> {
    let number = |value: &Value| usize::try_from(value.as_u64()?).ok();
    Some(Fix {
        start: number(&fix["range"][0])?,
        end: number(&fix["range"][1])?,
        text: fix["text"].as_str()?.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N44: the messages of ESLint are problems with their places, rules and fixes; the ones about files that ESLint was
    /// told to leave alone are none, and neither is a file outside of the project.
    #[test]
    fn n44_the_answer_of_eslint_is_read() {
        let output = r#"[
            {"filePath": "/work/app/src/a.ts", "messages": [
                {"ruleId": "semi", "severity": 2, "message": "Missing semicolon.", "line": 2, "column": 6,
                 "endLine": 3, "endColumn": 1, "fix": {"range": [11, 11], "text": ";"}},
                {"ruleId": "no-console", "severity": 1, "message": "No console.", "line": 1, "column": 1},
                {"ruleId": null, "fatal": true, "severity": 2, "message": "Parsing error", "line": 4, "column": 3},
                {"ruleId": null, "severity": 1, "message": "File ignored by default."}
            ]},
            {"filePath": "/work/app/src/b.ts", "messages": []},
            {"filePath": "/work/application/c.ts", "messages": []}
        ]"#;
        let found = read(output.as_bytes(), "/work/app").expect("the format");
        let paths: Vec<&str> = found.keys().map(String::as_str).collect();
        assert_eq!(paths, ["src/a.ts", "src/b.ts"]);
        let of_a = &found["src/a.ts"];
        let said = of_a.iter().map(|problem| {
            let (of, Range { start, end }) = (&problem.of, problem.of.range);
            let place = (start.line, start.character, end.line, end.character);
            (of.code.as_deref(), of.severity, place)
        });
        let expected = [
            (Some("semi"), Severity::Error, (1, 5, 2, 0)),
            (Some("no-console"), Severity::Warning, (0, 0, 0, 0)),
            (None, Severity::Error, (3, 2, 3, 2)),
        ];
        assert_eq!(said.collect::<Vec<_>>(), expected);
        let fix = Fix {
            start: 11,
            end: 11,
            text: ";".into(),
        };
        assert_eq!(of_a[0].fix, Some(fix));
        assert_eq!(of_a[1].fix, None);
        let offered = r#"{"ruleId": "eqeqeq", "severity": 2, "message": "Use ===.", "line": 1, "column": 1, "suggestions": [
            {"desc": "Use '===' instead of '=='.", "fix": {"range": [2, 4], "text": "==="}}, {"desc": "no fix"}]}"#;
        let offered = problem(&serde_json::from_str(offered).unwrap(), SOURCE).unwrap();
        assert_eq!(offered.suggestions.len(), 1);
        assert_eq!(offered.suggestions[0].0, "Use '===' instead of '=='.");
        assert_eq!(read(b"Oops!", "/work/app"), None);
    }

    #[test]
    fn n44_the_places_of_the_fixes_are_counted_in_utf16() {
        assert_eq!(offset("a😀b", 3), 5);
        assert_eq!(offset("ééb", 2), 4);
        assert_eq!(offset("\u{feff}ab", 1), 4);
        assert_eq!(offset("ab", 9), 2);
        assert_eq!(offset("", 0), 0);
    }

    #[test]
    fn n44_many_files_are_several_runs() {
        assert_eq!(portions(&[]), [&[] as &[String]]);
        let paths: Vec<String> = (0..5)
            .map(|_| "a".repeat(LONGEST_COMMAND / 2 - 1))
            .collect();
        let lengths: Vec<usize> = portions(&paths).iter().map(|one| one.len()).collect();
        assert_eq!(lengths, [2, 2, 1]);
    }

    #[test]
    fn n44_which_files_are_of_the_inspection() {
        let paths = ["src/a.ts".to_owned(), "lib".to_owned()];
        assert!(is_of("src/a.ts", &paths) && is_of("lib/deep/b.ts", &paths));
        assert!(!is_of("src/b.ts", &paths) && !is_of("library/b.ts", &paths));
        assert!(is_of("any.ts", &[]));
        assert!(is_source("src/a.tsx") && !is_source("src/a.css") && !is_source("ts"));
    }

    #[test]
    fn n44_the_script_of_eslint_is_inside_of_its_package() {
        let of = |bin: &str| package_of(&format!(r#"{{"version": "9.1.0", "bin": {bin}}}"#));
        let script = Some(("bin/eslint.js".to_owned(), 9));
        assert_eq!(of(r#"{"eslint": "./bin/eslint.js"}"#), script);
        assert_eq!(of(r#""bin/eslint.js""#), script);
        assert_eq!(of(r#""../evil.js""#), None);
        assert_eq!(package_of("{}"), None);
    }
}
