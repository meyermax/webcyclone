//! What is looked at before a commit (G40, GT-52–GT-54, docs/decisions/0196).
//!
//! The person turns some [`Step`]s on, and the core does them ([`PREPARE`]): the imports and the format of the files the
//! commit takes whole, the errors that are known of the files, the notes in the lines that are new, the tests. The core
//! answers with [`PREPARED`], and the commit goes on. The rest is about what git would keep, so it is read from the index
//! of the commit (`write.rs`): line breaks of Windows, large files, names that other systems do not have, a commit on no
//! branch. What is found is said in the window, and nothing is committed until the person says Commit Anyway.

use std::collections::BTreeSet;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    manifest::Contribution,
    settings::Setting,
    storage::Store,
    texts::Message,
    values::{Value, ValueKind},
};

use super::{
    Change, Commit, Kind, Plan, Planned, Resolved, Said, commands::IN_THE_COMMIT_TAB, group_keys,
    resolve,
};
use crate::{
    Git,
    diff::{DiffKey, Difference},
    failure::{Failure, Reason},
    repository::{Head, Operation, Snapshot},
    run::{Access, GitRun, Target, WriteTurn},
};

/// Shows the flags of the steps in the window, or hides them.
pub const SHOW: &str = "git.show-commit-checks";
/// Commits what was refused for what the checks found.
pub const ANYWAY: &str = "git.commit-anyway";
/// The core did what it was asked.
pub const PREPARED: &str = "git.commit-prepared";
/// The command of the core, with the files, the steps and what the answer names.
const PREPARE: &str = "editor.prepare-files";
const PATHS: &str = "paths";
/// The files that are only read.
const PARTLY: &str = "partly";
const STEPS: &str = "steps";
const REQUEST: &str = "request";
const FOUND: &str = "found";

pub const WARN_CRLF: &str = "git.warn-crlf";
pub const WARN_NO_BRANCH: &str = "git.warn-no-branch";
pub const WARN_NAMES: &str = "git.warn-names";
/// In megabytes; 0: of any size.
pub const WARN_LARGE: &str = "git.warn-large-files";
const LARGE: i64 = 50;
const MEGABYTE: u64 = 1024 * 1024;

/// The key of the store of the plugin (the project): the ids of the steps that are on.
const KEPT: &str = "commit.checks";
/// So many paths go to git at once: the arguments of a process have a limit.
const PATHS_AT_ONCE: usize = 500;

/// What is done with the files before a commit, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Imports,
    Format,
    /// The errors that the servers of the languages know of.
    Errors,
    /// TODO and the like in the new lines.
    Notes,
    /// The tests that the files have to do with, or the run that the person chose (RN-81, docs/decisions/0201).
    Tests,
}

impl Step {
    pub const ALL: [Self; 5] = [
        Self::Imports,
        Self::Format,
        Self::Errors,
        Self::Notes,
        Self::Tests,
    ];

    /// What the core and the store call it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Imports => "imports",
            Self::Format => "format",
            Self::Errors => "errors",
            Self::Notes => "notes",
            Self::Tests => "tests",
        }
    }

    /// The command that turns it on and off.
    pub fn command(self) -> &'static str {
        match self {
            Self::Imports => "git.check-imports",
            Self::Format => "git.check-format",
            Self::Errors => "git.check-errors",
            Self::Notes => "git.check-notes",
            Self::Tests => "git.check-tests",
        }
    }

    /// The key of the title of the command.
    pub fn title_key(self) -> &'static str {
        match self {
            Self::Imports => "commands.check-imports",
            Self::Format => "commands.check-format",
            Self::Errors => "commands.check-errors",
            Self::Notes => "commands.check-notes",
            Self::Tests => "commands.check-tests",
        }
    }

    /// The key of its flag in the window.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Imports => "commit.checks.imports",
            Self::Format => "commit.checks.format",
            Self::Errors => "commit.checks.errors",
            Self::Notes => "commit.checks.notes",
            Self::Tests => "commit.checks.tests",
        }
    }

    fn changes_the_files(self) -> bool {
        matches!(self, Self::Imports | Self::Format)
    }

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.id() == id)
    }
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// In the project; empty: it is about the commit.
    pub path: String,
    /// From one.
    pub line: Option<usize>,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// An error of the code, a note in it: what they say.
    Error(String),
    Note(String),
    /// A test that failed, or what was to run before the commit and did not end well.
    Test(String),
    /// A step the core could not do, and why.
    NotPrepared(String),
    /// Git would keep line breaks of Windows that the file did not have there.
    WindowsLineBreaks,
    /// Its size in megabytes.
    Large(u64),
    /// Another system does not have files with this name.
    Name,
    NoBranch,
    InRebase,
}

impl Finding {
    fn of_the_commit(what: What) -> Self {
        Self {
            path: String::new(),
            line: None,
            what,
        }
    }

    /// A line of the answer of the core: the kind, the path, the line and the words, with a tab between them.
    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.splitn(4, '\t');
        let (kind, path, line) = (parts.next()?, parts.next()?, parts.next()?);
        let words = parts.next()?.to_owned();
        let what = match kind {
            "error" => What::Error(words),
            "note" => What::Note(words),
            "test" => What::Test(words),
            "failed" => What::NotPrepared(words),
            _ => return None,
        };
        Some(Self {
            path: path.to_owned(),
            line: line.parse().ok().filter(|line| *line > 0),
            what,
        })
    }

    /// Whether it is about the whole of what is committed, whatever file it names: a test that failed is seldom one of the
    /// files of the commit.
    pub(super) fn is_of_the_commit(&self) -> bool {
        self.path.is_empty() || matches!(self.what, What::Test(_))
    }

    /// Where it is, as people write it: `src/a.ts:12`; nothing when it is about the commit.
    pub fn place(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{line}", self.path),
            None => self.path.clone(),
        }
    }

    pub fn message(&self) -> Message {
        let (key, words) = match &self.what {
            What::Error(words) => ("commit.found.error", words.clone()),
            What::Note(words) => ("commit.found.note", words.clone()),
            What::Test(words) => ("commit.found.test", words.clone()),
            What::NotPrepared(words) => ("commit.found.not-prepared", words.clone()),
            What::WindowsLineBreaks => ("commit.found.crlf", String::new()),
            What::Large(size) => ("commit.found.large", size.to_string()),
            What::Name => ("commit.found.name", String::new()),
            What::NoBranch => ("commit.found.no-branch", String::new()),
            What::InRebase => ("commit.found.in-rebase", String::new()),
        };
        Message::new(key).with("words", words)
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, condition: Option<&str>| Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    };
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: true,
    };
    let setting = |key: &str, default: Value, description_key: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind: match default {
                Value::Integer(_) => ValueKind::Integer,
                _ => ValueKind::Boolean,
            },
            default,
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    let steps = Step::ALL.map(|step| {
        let command = command(step.command(), step.title_key(), Some(IN_THE_COMMIT_TAB));
        Contribution::from(command)
    });
    let mut contributions = vec![
        command(SHOW, "commands.show-commit-checks", Some(IN_THE_COMMIT_TAB)).into(),
        command(ANYWAY, "commands.commit-anyway", Some(IN_THE_COMMIT_TAB)).into(),
        Command {
            parameters: vec![
                parameter(REQUEST, ValueKind::Text),
                parameter(FOUND, ValueKind::Texts),
            ],
            ..command(PREPARED, "commands.commit-prepared", None)
        }
        .into(),
        setting(WARN_CRLF, Value::Boolean(true), "settings.warn-crlf"),
        setting(
            WARN_NO_BRANCH,
            Value::Boolean(true),
            "settings.warn-no-branch",
        ),
        setting(WARN_NAMES, Value::Boolean(true), "settings.warn-names"),
        setting(
            WARN_LARGE,
            Value::Integer(LARGE),
            "settings.warn-large-files",
        ),
    ];
    contributions.extend(steps);
    contributions
}

/// Whether a name of a file or of a directory is one that Windows does not have.
fn is_bad_name(name: &str) -> bool {
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let is_bad = |letter: char| r#"<>:"\|?*"#.contains(letter) || letter.is_control();
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_lowercase();
    let is_port = |of: &str| {
        let number = stem.strip_prefix(of);
        number.is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
    };
    name.contains(is_bad)
        || name.ends_with(['.', ' '])
        || DEVICES.contains(&stem.as_str())
        || is_port("com")
        || is_port("lpt")
}

/// A file as the index of the commit has it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    path: String,
    id: String,
    /// It has line breaks of Windows there, and no attribute says that this is meant.
    has_crlf: bool,
}

impl Entry {
    /// A record of `git ls-files -s --eol`: `100644 <id> 0\ti/crlf  w/crlf  attr/  \tpath`.
    fn parse(record: &str) -> Option<Self> {
        let mut parts = record.splitn(3, '\t');
        let (stage, eol, path) = (parts.next()?, parts.next()?, parts.next()?);
        let mut stage = stage.split(' ');
        let (mode, id) = (stage.next()?, stage.next()?);
        // A submodule is not a file.
        if mode == "160000" {
            return None;
        }
        let mut eol = eol.split_whitespace();
        let in_index = eol.next()?;
        let attributes = eol.find_map(|word| word.strip_prefix("attr/"));
        Some(Self {
            path: path.to_owned(),
            id: id.to_owned(),
            has_crlf: matches!(in_index, "i/crlf" | "i/mixed")
                && attributes.is_none_or(str::is_empty),
        })
    }
}

/// What a planned change is about for a path of the repository: the change itself, or the new directory the path is in.
fn planned_of<'a>(plan: &'a Plan, path: &str) -> Option<&'a Change> {
    let changes = plan.files.iter().map(|planned| &planned.change);
    changes.into_iter().find(|change| {
        change.path == path || change.path.ends_with('/') && path.starts_with(&change.path)
    })
}

/// The path of the project of a file of a change.
fn in_project(change: &Change, path: &str) -> String {
    match path.strip_prefix(change.path.as_str()) {
        Some(rest) => format!("{}{rest}", change.in_project),
        None => path.to_owned(),
    }
}

/// A question to the core that waits for its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Waiting {
    request: String,
    push: bool,
}

impl Commit {
    /// Turns a step on or off; the steps that are on now.
    fn toggle_step(&self, step: Step) -> BTreeSet<Step> {
        let mut state = self.lock();
        if !state.steps.remove(&step) {
            state.steps.insert(step);
        }
        let steps = state.steps.clone();
        self.changed(state);
        steps
    }

    pub fn set_steps(&self, steps: BTreeSet<Step>) {
        let mut state = self.lock();
        if state.steps != steps {
            state.steps = steps;
            self.changed(state);
        }
    }

    /// Shows the flags of the steps, or hides them.
    pub fn toggle_the_steps(&self) {
        let mut state = self.lock();
        state.shows_steps = !state.shows_steps;
        self.changed(state);
    }

    /// What the core is asked before the commit of a plan; `None` when there is nothing to ask.
    pub(super) fn to_prepare(&self, plan: &Plan) -> Option<Vec<Argument>> {
        // The files of a merge are the work of others too: nobody means to format all of it now.
        if plan.operation.is_some() {
            return None;
        }
        let mut state = self.lock();
        let elsewhere = plan.others.iter().flat_map(|other| &other.files);
        let there = plan.files.iter().chain(elsewhere).filter(|planned| {
            let change = &planned.change;
            !change.path.ends_with('/') && !matches!(change.kind, Kind::Deleted | Kind::Conflicted)
        });
        // The format would move the lines of a file that goes in part, and what was chosen of it with them.
        let is_whole = |planned: &&Planned| {
            let mut groups = planned.before.iter();
            groups.all(|(_, state)| *state == Resolved::In)
        };
        let (whole, partly): (Vec<_>, Vec<_>) = there.partition(is_whole);
        let steps = state.steps.iter().filter(|step| {
            let changes_the_files = step.changes_the_files();
            !whole.is_empty() || !changes_the_files && !partly.is_empty()
        });
        let steps: Vec<String> = steps.map(|step| step.id().to_owned()).collect();
        if steps.is_empty() {
            return None;
        }
        let paths = |of: &[&Planned]| -> Vec<String> {
            let paths = of.iter().map(|planned| planned.change.in_project.clone());
            paths.collect()
        };
        state.requests += 1;
        let waiting = Waiting {
            request: state.requests.to_string(),
            push: plan.push,
        };
        state.waiting = Some(waiting.clone());
        Some(vec![
            Argument::new(PATHS, Value::Texts(paths(&whole))),
            Argument::new(PARTLY, Value::Texts(paths(&partly))),
            Argument::new(STEPS, Value::Texts(steps)),
            Argument::new(REQUEST, waiting.request),
        ])
    }

    /// The answer to a question came: whether the commit is pushed; `None` when nobody waits for it any more.
    fn take_waiting(&self, request: &str) -> Option<bool> {
        let mut state = self.lock();
        let waiting = state.waiting.take_if(|waiting| waiting.request == request);
        waiting.map(|waiting| waiting.push)
    }

    /// Jump to Source of the file goes to a line, from one, the next time.
    pub fn go_to_a_line(&self, path: &str, line: usize) {
        self.lock().line_of_a_finding = Some((path.to_owned(), line.saturating_sub(1)));
    }

    /// The line that somebody asked for, from zero; the first one of a file nobody asked about.
    pub(super) fn take_the_line(&self, path: &str) -> usize {
        let asked = self.lock().line_of_a_finding.take();
        asked
            .filter(|(of, _)| of == path)
            .map_or(0, |(_, line)| line)
    }

    /// The commit was refused for what the checks found: whether it was to be pushed.
    fn refused_by_the_checks(&self) -> Option<bool> {
        let state = self.lock();
        match &state.said {
            Some(Said::Refused(failure)) => match failure.reason {
                Reason::Checks { push, .. } => Some(push),
                _ => None,
            },
            _ => None,
        }
    }
}

impl Git {
    /// Does a command of the checks; `None` for another command.
    pub(super) fn checks_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if let Some(step) = Step::ALL.into_iter().find(|step| step.command() == command) {
            let steps = self.commit.toggle_step(step);
            let kept: Vec<&str> = steps.iter().map(|step| step.id()).collect();
            let kept = (!kept.is_empty()).then(|| kept.join(","));
            // A store that cannot keep it leaves it to this run.
            let _ = self.host.storage.set(Store::Project, KEPT.into(), kept);
            return Some(Ok(()));
        }
        Some(match command {
            SHOW => {
                self.commit.toggle_the_steps();
                Ok(())
            }
            ANYWAY => match self.commit.refused_by_the_checks() {
                Some(push) => self.ask_to_commit(push, true),
                None => Ok(()),
            },
            PREPARED => self.go_on_with_the_commit(args),
            _ => return None,
        })
    }

    /// The steps that were on in the last run.
    pub fn read_steps(&self) {
        let kept = self.host.storage.get(Store::Project, KEPT.into());
        let kept = kept.ok().flatten().unwrap_or_default();
        self.commit
            .set_steps(kept.split(',').filter_map(Step::of).collect());
    }

    /// Asks the core for the steps.
    pub(super) fn prepare(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        self.host.commands.execute(PREPARE.into(), args)
    }

    /// The core did the steps: the commit is planned again, because the files may be others now.
    fn go_on_with_the_commit(&self, args: &[Argument]) -> Result<(), ApiError> {
        let value = |name: &str| {
            let argument = args.iter().find(|argument| argument.name == name);
            argument.map(|argument| &argument.value)
        };
        let push = match value(REQUEST) {
            Some(Value::Text(request)) => self.commit.take_waiting(request),
            _ => None,
        };
        let Some(push) = push else {
            return Ok(());
        };
        let found = match value(FOUND) {
            Some(Value::Texts(lines)) => {
                let lines = lines.iter().map(String::as_str);
                lines.filter_map(Finding::parse).collect()
            }
            _ => Vec::new(),
        };
        let planned = self.commit.plan(push);
        self.begin_the_commit(planned.map(|plan| Plan { found, ..plan }))
    }

    fn warns(&self, setting: &str) -> bool {
        !matches!(
            self.host.settings.get(setting.into()),
            Ok(Value::Boolean(false))
        )
    }

    /// What is known before git is asked for anything: what the core found, and that the commit is on no branch.
    /// `snapshot` is of the repository of the plan.
    pub(super) async fn found_before(
        &self,
        plan: &Plan,
        snapshot: Option<&Snapshot>,
    ) -> Vec<Finding> {
        if plan.anyway {
            return Vec::new();
        }
        let mut found = Vec::new();
        if self.warns(WARN_NO_BRANCH) && !plan.files.is_empty() {
            let head = snapshot.map(|snapshot| &snapshot.head);
            let what = match (plan.operation, head) {
                (Some(Operation::Rebase), _) => Some(What::InRebase),
                (None, Some(Head::Detached { .. })) => Some(What::NoBranch),
                _ => None,
            };
            found.extend(what.map(Finding::of_the_commit));
        }
        let is_note = |finding: &Finding| matches!(finding.what, What::Note(_));
        for planned in &plan.files {
            let path = &planned.change.in_project;
            let of_it = plan.found.iter();
            let of_it = of_it.filter(|it| it.path == *path && !it.is_of_the_commit());
            let (notes, others): (Vec<_>, Vec<_>) = of_it.partition(|finding| is_note(finding));
            found.extend(others.into_iter().cloned());
            if notes.is_empty() {
                continue;
            }
            let new = self.new_lines(planned).await;
            let is_new = |line: usize| new.as_ref().is_none_or(|new| new.contains(&line));
            let notes = notes
                .into_iter()
                .filter(|note| note.line.is_some_and(is_new));
            found.extend(notes.cloned());
        }
        let others = plan.found.iter();
        found.extend(others.filter(|finding| finding.is_of_the_commit()).cloned());
        found
    }

    /// The lines of a file that the commit brings, from one; `None`: all of them.
    async fn new_lines(&self, planned: &Planned) -> Option<BTreeSet<usize>> {
        if !planned.change.has_groups() {
            return None;
        }
        let key = DiffKey::for_commit(planned.change.in_project.clone());
        let sides = self.sides(&key).await.ok()?;
        let difference = Difference::new(sides.old, sides.new);
        let states = resolve(&planned.before, &group_keys(&difference));
        let mut lines = BTreeSet::new();
        for (group, state) in difference.groups().iter().zip(states) {
            let left_out = match state {
                Resolved::In => BTreeSet::new(),
                Resolved::Part(left_out) => left_out.new,
                Resolved::Out | Resolved::Undecided => continue,
            };
            let taken = (0..group.new.len()).filter(|place| !left_out.contains(place));
            lines.extend(taken.map(|place| group.new.start + place + 1));
        }
        Some(lines)
    }

    /// What git would keep that is seldom meant: the entries of the index of the commit for these paths, before it is made.
    pub(super) async fn found_in_the_index(
        &self,
        turn: &WriteTurn,
        target: &Target,
        temporary: &(dyn Fn(GitRun) -> GitRun + Sync),
        plan: &Plan,
        paths: &[String],
        parent: &Option<String>,
    ) -> Result<Vec<Finding>, Failure> {
        let (crlf, names) = (self.warns(WARN_CRLF), self.warns(WARN_NAMES));
        let large = match self.host.settings.get(WARN_LARGE.into()) {
            Ok(Value::Integer(size)) => u64::try_from(size).unwrap_or(0),
            _ => LARGE.unsigned_abs(),
        };
        if plan.anyway || paths.is_empty() || !crlf && !names && large == 0 {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for paths in paths.chunks(PATHS_AT_ONCE) {
            let listing = ["ls-files", "-s", "--eol", "-z", "--"].map(str::to_owned);
            let listing = listing.into_iter().chain(paths.iter().cloned());
            let run = temporary(GitRun::new(Access::Read, listing));
            let listed = self.queue.run_in_turn(turn, target, run).await?;
            let records = listed.stdout.split(|byte| *byte == 0);
            entries.extend(
                records.filter_map(|record| Entry::parse(&String::from_utf8_lossy(record))),
            );
        }
        let sizes = match large {
            0 => vec![0; entries.len()],
            _ => self.sizes(turn, target, &entries).await?,
        };
        let mut found = Vec::new();
        for (entry, size) in entries.iter().zip(sizes) {
            let Some(change) = planned_of(plan, &entry.path) else {
                continue;
            };
            let is_new = !matches!(change.kind, Kind::Modified | Kind::Conflicted);
            let mut say = |what| {
                found.push(Finding {
                    path: in_project(change, &entry.path),
                    line: None,
                    what,
                });
            };
            if names && is_new && entry.path.split('/').any(is_bad_name) {
                say(What::Name);
            }
            if large > 0 && size > large * MEGABYTE {
                say(What::Large(size / MEGABYTE));
            }
            if crlf && entry.has_crlf {
                let before = match &change.kind {
                    Kind::Renamed { from } => from,
                    _ => &entry.path,
                };
                let had = match parent {
                    Some(parent) => {
                        let before = self.blob(target, &format!("{parent}:{before}")).await;
                        // The file is new, or it was not there before the rename.
                        before.is_ok_and(|text| text.windows(2).any(|pair| pair == b"\r\n"))
                    }
                    None => false,
                };
                if !had {
                    say(What::WindowsLineBreaks);
                }
            }
        }
        Ok(found)
    }

    /// The sizes of the files in git, in bytes.
    async fn sizes(
        &self,
        turn: &WriteTurn,
        target: &Target,
        entries: &[Entry],
    ) -> Result<Vec<u64>, Failure> {
        let ids: String = entries
            .iter()
            .map(|entry| format!("{}\n", entry.id))
            .collect();
        let ask = ["cat-file", "--batch-check=%(objectsize)"];
        let run = GitRun::new(Access::Read, ask).with_input(ids);
        let said = self.queue.run_in_turn(turn, target, run).await?;
        let said = String::from_utf8_lossy(&said.stdout).into_owned();
        let sizes = said.lines().map(|line| line.trim().parse().unwrap_or(0));
        // One that git does not have says so in its line.
        Ok(sizes.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commit::{Check, tests::change},
        diff::Side,
    };

    /// GT-54: the names that Windows does not have, by its rules for files and directories.
    #[test]
    fn g40_gt54_the_names_other_systems_do_not_have() {
        for bad in [
            "a:b.ts", "what?.ts", "a*", "a|b", "<a>", "a\\b", "a\"b", "end.", "end ", "CON",
            "nul.txt", "Com1.log", "lpt9", "aux.d.ts", "a\u{7}b",
        ] {
            assert!(is_bad_name(bad), "{bad:?}");
        }
        for good in [
            "a.ts",
            ".env",
            "console.ts",
            "com",
            "com0",
            "com10",
            "auxiliary",
            "naïve файл.md",
            "a b.ts",
            "nullable",
        ] {
            assert!(!is_bad_name(good), "{good:?}");
        }
    }

    /// GT-54: what `git ls-files -s --eol` says of a file; an attribute says that the line breaks are meant, and a
    /// submodule is no file.
    #[test]
    fn g40_gt54_a_record_of_the_index() {
        let entry = |record: &str| Entry::parse(record);
        let crlf = |record: &str| entry(record).map(|entry| entry.has_crlf);
        let of = |index: &str, attributes: &str| {
            format!("100644 12ab 0\ti/{index}  w/crlf  attr/{attributes}   \ta\tb.txt")
        };
        assert_eq!(
            entry(&of("lf", "")),
            Some(Entry {
                path: "a\tb.txt".into(),
                id: "12ab".into(),
                has_crlf: false,
            })
        );
        assert_eq!(crlf(&of("crlf", "")), Some(true));
        assert_eq!(crlf(&of("mixed", "")), Some(true));
        assert_eq!(crlf(&of("-text", "")), Some(false));
        assert_eq!(crlf(&of("crlf", "-text")), Some(false));
        assert_eq!(crlf(&of("crlf", "text eol=crlf")), Some(false));
        assert_eq!(entry("160000 12ab 0\ti/      w/      attr/   \tlib"), None);
        assert_eq!(entry(""), None);
    }

    /// GT-53: a line of the answer of the core, and how the place is written.
    #[test]
    fn g40_gt53_a_line_of_the_answer() {
        let note = Finding::parse("note\tsrc/a.ts\t12\tTODO\tlater").unwrap();
        assert_eq!(note.what, What::Note("TODO\tlater".into()));
        assert_eq!(note.place(), "src/a.ts:12");
        let failed = Finding::parse("failed\tsrc/a.ts\t0\tno such rule").unwrap();
        assert_eq!((failed.line, failed.place()), (None, "src/a.ts".into()));
        assert_eq!(Finding::parse("other\ta\t1\tx"), None);
        assert_eq!(Finding::parse("note\ta"), None);
    }

    fn texts(args: &[Argument], name: &str) -> Vec<String> {
        let argument = args.iter().find(|argument| argument.name == name);
        match &argument.expect(name).value {
            Value::Texts(texts) => texts.clone(),
            other => panic!("texts, not {other:?}"),
        }
    }

    /// GT-52, GT-53: what the core is asked — nothing without a step, of a merge and of files that are gone; a file that
    /// goes in part is only read. Only the answer to the last question goes on.
    #[test]
    fn g40_what_the_core_is_asked_before_a_commit() {
        let commit = Commit::new();
        commit.set_changes(vec![
            change("a.ts", Kind::Modified),
            change("gone.ts", Kind::Deleted),
            change("new/", Kind::Untracked),
            change("part.ts", Kind::Modified),
        ]);
        commit.set_message("Fix".into());
        let side = |text: &str| Side::bytes("part.ts", Message::new("side"), text.as_bytes());
        let part = group_keys(&Difference::new(side("1\n2\n3\n"), side("a\n2\nb\n")));
        assert_eq!(part.len(), 2);
        commit.set_group("part.ts", &part, part[0], false);
        assert_eq!(
            commit
                .lock()
                .choice
                .check(&change("part.ts", Kind::Modified), false),
            Check::Partial
        );
        let plan = commit.plan(true).unwrap();
        assert_eq!(commit.to_prepare(&plan), None, "nothing is on");
        assert_eq!(
            commit.toggle_step(Step::Notes),
            BTreeSet::from([Step::Notes])
        );
        commit.toggle_step(Step::Format);
        let asked = commit.to_prepare(&plan).unwrap();
        assert_eq!(texts(&asked, PATHS), ["a.ts"]);
        assert_eq!(texts(&asked, PARTLY), ["part.ts"]);
        assert_eq!(texts(&asked, STEPS), ["format", "notes"]);
        let again = commit.to_prepare(&plan).unwrap();
        let request = |args: &[Argument]| match &args.last().unwrap().value {
            Value::Text(request) => request.clone(),
            other => panic!("a text, not {other:?}"),
        };
        assert_eq!(commit.take_waiting(&request(&asked)), None, "an old one");
        assert_eq!(commit.take_waiting(&request(&again)), Some(true));
        assert_eq!(commit.take_waiting(&request(&again)), None, "once");

        // Only a file in part is left: nothing may change it.
        commit.toggle("file:a.ts");
        let plan = commit.plan(false).unwrap();
        let asked = commit.to_prepare(&plan).unwrap();
        assert_eq!(texts(&asked, STEPS), ["notes"]);
        commit.toggle_step(Step::Notes);
        assert_eq!(commit.to_prepare(&plan), None);

        commit.toggle("file:a.ts");
        commit.set_operation(Some(Operation::Merge));
        let plan = commit.plan(false).unwrap();
        assert_eq!(commit.to_prepare(&plan), None, "a merge");
    }
}
