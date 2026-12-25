//! How a file is annotated (G47, GT-130, GT-132, docs/decisions/0198): whether other spaces are a change of a line, whether
//! a line that moved keeps its author, which date is shown, and the revisions that are hidden — a commit that only formatted
//! the code gives its lines back to the ones that wrote them (`git blame --ignore-rev`). A list in a file of the
//! repository, `blame.ignoreRevsFile`, git reads itself.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    settings::{Setting, SettingChoice, Settings},
    storage::Store,
    values::{Value, ValueKind},
};

// The test of what a plugin reads from the disk looks for the letters `fs` before a `::`.
use gix::bstr::ByteSlice as _;

use crate::{
    Git,
    diff::DiffKey,
    operations::Told,
    run::{Access, GitRun},
};

pub const WHITESPACE: &str = "git.blame-ignore-whitespace";
pub const MOVEMENTS: &str = "git.blame-movements";
pub const COMMIT_DATE: &str = "git.blame-commit-date";

/// The menu of a line of the column: its commit is hidden from it, the hidden ones come back, the file is annotated as it
/// was before the commit, and what the commit did to the file is shown.
pub const HIDE: &str = "git.hide-revision";
pub const RESTORE: &str = "git.restore-hidden-revisions";
pub const PREVIOUS: &str = "git.annotate-previous-revision";
pub const SHOW_DIFF: &str = "git.show-diff-of-revision";
/// So is what its message names (G13) and its own page on the server (G31).
pub const OPEN_ISSUE: &str = "git.open-issue-of-revision";
pub const OPEN_PAGE: &str = "git.open-revision-in-browser";
const NO_ISSUE: &str = "git.no-issue-of-revision";
const PATH: &str = "path";
const REVISION: &str = "revision";
const NOTHING_HIDDEN: &str = "git.no-hidden-revisions";

/// The hidden revisions in the store of the plugin for the project, one after another.
const HIDDEN: &str = "blame.hidden";
/// More hidden revisions than this make a run of git too long.
const MOST_HIDDEN: usize = 100;

/// Where a line that moved is looked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Movements {
    #[default]
    Nowhere,
    InTheFile,
    /// In the other files of its commit too.
    AcrossFiles,
}

const CHOICES: [(&str, Movements, &str); 3] = [
    ("nowhere", Movements::Nowhere, "blame.movements.nowhere"),
    ("in-file", Movements::InTheFile, "blame.movements.in-file"),
    (
        "across-files",
        Movements::AcrossFiles,
        "blame.movements.across-files",
    ),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub ignores_whitespace: bool,
    pub movements: Movements,
    /// The date the commit was made on, not the one its author wrote it on.
    pub has_commit_date: bool,
    pub hidden: Vec<String>,
}

impl Options {
    pub fn of(settings: &dyn Settings) -> Self {
        let is_on = |key: &str| matches!(settings.get(key.into()), Ok(Value::Boolean(true)));
        let movements = match settings.get(MOVEMENTS.into()) {
            Ok(Value::Text(text)) => CHOICES.iter().find(|(name, ..)| *name == text),
            _ => None,
        };
        Self {
            ignores_whitespace: is_on(WHITESPACE),
            movements: movements.map(|(_, it, _)| *it).unwrap_or_default(),
            has_commit_date: is_on(COMMIT_DATE),
            hidden: Vec::new(),
        }
    }

    /// The arguments of `git blame`.
    pub fn arguments(&self) -> Vec<String> {
        let mut arguments = Vec::new();
        if self.ignores_whitespace {
            arguments.push("-w".to_owned());
        }
        let movements: &[&str] = match self.movements {
            Movements::Nowhere => &[],
            Movements::InTheFile => &["-M"],
            Movements::AcrossFiles => &["-M", "-C"],
        };
        arguments.extend(movements.iter().map(|it| (*it).to_owned()));
        for revision in &self.hidden {
            arguments.extend(["--ignore-rev".to_owned(), revision.clone()]);
        }
        arguments
    }
}

/// Whether a setting is one of these.
pub fn is_one(key: &str) -> bool {
    key.starts_with("git.blame-")
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let setting = |key: &str, kind, default, description: &str, choices| Setting {
        key: key.into(),
        kind,
        default,
        description_key: description.into(),
        choices,
        program: false,
    };
    let switch = |key: &str, description: &str| {
        setting(
            key,
            ValueKind::Boolean,
            Value::Boolean(false),
            description,
            Vec::new(),
        )
    };
    let movements = CHOICES.iter().map(|(value, _, title)| SettingChoice {
        value: Value::Text((*value).into()),
        title_key: (*title).into(),
    });
    let command = |id: &str, title: &str, parameters: &[&str]| Command {
        id: id.into(),
        title_key: title.into(),
        condition: None,
        parameters: parameters
            .iter()
            .map(|name| Parameter {
                name: (*name).into(),
                kind: ValueKind::Text,
                required: true,
            })
            .collect(),
    };
    vec![
        switch(WHITESPACE, "settings.blame-ignore-whitespace").into(),
        setting(
            MOVEMENTS,
            ValueKind::Text,
            Value::Text("nowhere".into()),
            "settings.blame-movements",
            movements.collect(),
        )
        .into(),
        switch(COMMIT_DATE, "settings.blame-commit-date").into(),
        command(HIDE, "commands.hide-revision", &[PATH, REVISION]).into(),
        command(RESTORE, "commands.restore-hidden-revisions", &[]).into(),
        command(
            PREVIOUS,
            "commands.annotate-previous-revision",
            &[PATH, REVISION],
        )
        .into(),
        command(
            SHOW_DIFF,
            "commands.show-diff-of-revision",
            &[PATH, REVISION],
        )
        .into(),
        command(
            OPEN_ISSUE,
            "commands.open-issue-of-revision",
            &[PATH, REVISION],
        )
        .into(),
        command(OPEN_PAGE, "commands.log-view-in-browser", &[PATH, REVISION]).into(),
        Notification {
            id: NO_ISSUE.into(),
            severity: Severity::Information,
            text_key: "outcomes.no-issue-of-revision".into(),
            actions: Vec::new(),
        }
        .into(),
        Notification {
            id: NOTHING_HIDDEN.into(),
            severity: Severity::Information,
            text_key: "outcomes.no-hidden-revisions".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

/// The text of an argument.
fn argument<'a>(args: &'a [Argument], name: &str) -> &'a str {
    let argument = args.iter().find(|argument| argument.name == name);
    match argument.map(|argument| &argument.value) {
        Some(Value::Text(text)) => text,
        _ => "",
    }
}

/// Whether a text is the id of a commit: nothing else becomes an argument of git.
fn is_id(text: &str) -> bool {
    (4..=64).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl Git {
    /// What the annotations are asked with now.
    pub(crate) fn blame_options(&self) -> Options {
        Options {
            hidden: self.hidden_revisions(),
            ..Options::of(&*self.host.settings)
        }
    }

    fn hidden_revisions(&self) -> Vec<String> {
        match self.host.storage.get(Store::Project, HIDDEN.into()) {
            Ok(kept) => {
                let kept = kept.unwrap_or_default();
                let kept = kept.split_whitespace().filter(|id| is_id(id));
                kept.map(str::to_owned).collect()
            }
            // The store is still read, or cannot keep anything: what this run chose.
            Err(_) => self.hidden().clone(),
        }
    }

    fn hidden(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.hidden
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn hide(&self, hidden: &[String]) {
        *self.hidden() = hidden.to_vec();
        let kept = (!hidden.is_empty()).then(|| hidden.join(" "));
        // A store that cannot keep it leaves the choice of this run.
        let _ = self.host.storage.set(Store::Project, HIDDEN.into(), kept);
        self.annotations_changed();
    }

    /// The editors ask for the annotations again with the new bases, and so do the open differences.
    pub(crate) fn annotations_changed(&self) {
        self.bases_changed();
    }

    /// Runs a command of the annotations; `None` when it is not one.
    pub(crate) async fn blame_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            HIDE => {
                let revision = argument(args, REVISION).to_owned();
                let mut hidden = self.hidden_revisions();
                if is_id(&revision) && !hidden.contains(&revision) {
                    hidden.push(revision);
                    let extra = hidden.len().saturating_sub(MOST_HIDDEN);
                    hidden.drain(..extra);
                    self.hide(&hidden);
                }
                Ok(())
            }
            RESTORE => match self.hidden_revisions().is_empty() {
                true => self.say(NOTHING_HIDDEN),
                false => {
                    self.hide(&[]);
                    Ok(())
                }
            },
            PREVIOUS => {
                let (path, revision) = (argument(args, PATH), argument(args, REVISION));
                self.show_revision(revision, path, true).await
            }
            SHOW_DIFF => {
                let (path, revision) = (argument(args, PATH), argument(args, REVISION));
                self.show_revision(revision, path, false).await
            }
            OPEN_ISSUE => {
                let (path, revision) = (argument(args, PATH), argument(args, REVISION));
                self.open_the_issue(path, revision).await
            }
            OPEN_PAGE => match argument(args, REVISION) {
                revision if is_id(revision) => {
                    let commit = Some(revision.to_owned());
                    let path = argument(args, PATH).to_owned();
                    self.page(path, None, commit, false).await
                }
                _ => Ok(()),
            },
            _ => return None,
        })
    }

    /// Opens the task that the message of a commit names, the first one when there are several, as its links in the log do
    /// (G13, GT-201). The annotations have only the first line of a message: the whole of it is read.
    async fn open_the_issue(&self, path: &str, revision: &str) -> Result<(), ApiError> {
        let Some((opened, _)) = self.known_repository_of(path).await else {
            return self.say("git.no-repository-page");
        };
        if !is_id(revision) {
            return Ok(());
        }
        let id = revision.to_owned();
        let read = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            let id = gix::ObjectId::from_hex(id.as_bytes()).ok()?;
            let commit = repository.find_commit(id).ok()?;
            let message = commit.message_raw().ok()?;
            Some(message.to_str_lossy().into_owned())
        });
        let message = read.await.ok().flatten().unwrap_or_default();
        let links = self.issues().links(&message);
        match links.into_iter().next() {
            Some((_, address)) => self.host.system.open_url(address).await,
            None => {
                let short = revision.get(..8).unwrap_or(revision);
                self.tell(Told::new(NO_ISSUE).with("commit", short));
                Ok(())
            }
        }
    }

    /// The difference that a commit made to a file (GT-128). Annotated, it has the authors of both sides: at the left is the
    /// file as it was before the commit, on the way to who really wrote a line (GT-131).
    async fn show_revision(
        &self,
        revision: &str,
        path: &str,
        is_annotated: bool,
    ) -> Result<(), ApiError> {
        // The annotations of a file are of the repository it is in (G51).
        match self.work_with_the_one_of(path) {
            Ok(true) => {}
            other => return other.map(|_| ()),
        }
        let Some((opened, root)) = self.known_repository().await else {
            return self.say("git.no-repository-diff");
        };
        if !is_id(revision) {
            return Ok(());
        }
        let in_repository = opened.location.in_repository(path, &root);
        let in_repository = in_repository.unwrap_or_else(|| path.to_owned());
        let (path, before) = self.path_in(revision, &in_repository).await;
        if is_annotated {
            self.set_diffs_annotated(true);
        }
        self.open_diff(&DiffKey::in_commit(revision, path, before), true)
    }

    /// What a file was called in a commit, and before it when the commit renamed it.
    pub(crate) async fn path_in(&self, revision: &str, path: &str) -> (String, Option<String>) {
        let as_now = (path.to_owned(), None);
        let Some(target) = self.target() else {
            return as_now;
        };
        let arguments = [
            "log",
            "--follow",
            "--format=%x01%H",
            "--name-status",
            "-z",
            "HEAD",
            "--",
            path,
        ];
        let run = GitRun::new(Access::Read, arguments);
        let found = match self.queue.run(&target, run).await {
            Ok(output) => name_in(&output.stdout, revision),
            Err(_) => None,
        };
        found.unwrap_or(as_now)
    }
}

/// The name of the file in the commit `revision` of `git log --follow --format=%x01%H --name-status -z`, and the one before
/// it for a rename.
fn name_in(output: &[u8], revision: &str) -> Option<(String, Option<String>)> {
    let output = String::from_utf8_lossy(output);
    let mut commits = output.split('\u{1}').skip(1);
    let of = commits.find(|commit| commit.starts_with(revision))?;
    let fields = of.split(['\0', '\n']).filter(|field| !field.is_empty());
    let mut fields = fields.skip(1);
    let status = fields.next()?;
    let first = fields.next()?.to_owned();
    match status.starts_with(['R', 'C']) {
        true => Some((fields.next()?.to_owned(), Some(first))),
        false => Some((first, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-130, GT-132: the settings and the hidden revisions are arguments of git; without them there are none.
    #[test]
    fn g47_gt130_the_options_are_arguments_of_git() {
        assert!(Options::default().arguments().is_empty());
        let options = Options {
            ignores_whitespace: true,
            movements: Movements::AcrossFiles,
            has_commit_date: true,
            hidden: vec!["1234567".into()],
        };
        assert_eq!(
            options.arguments(),
            ["-w", "-M", "-C", "--ignore-rev", "1234567"]
        );
        assert!(is_id("1a2b3c4") && !is_id("HEAD") && !is_id("--help") && !is_id("1a"));
    }

    /// GT-131: the name a file had in a commit, through the renames after it.
    #[test]
    fn g47_gt131_the_name_of_a_file_in_a_commit() {
        let output =
            b"\x01aaaa\0\0M\0new.ts\0\x01bbbb\0\0R100\0old.ts\0new.ts\0\x01cccc\0\0A\0old.ts\0";
        assert_eq!(name_in(output, "aaaa"), Some(("new.ts".into(), None)));
        assert_eq!(
            name_in(output, "bbbb"),
            Some(("new.ts".into(), Some("old.ts".into())))
        );
        assert_eq!(name_in(output, "cccc"), Some(("old.ts".into(), None)));
        assert_eq!(name_in(output, "dddd"), None);
        assert_eq!(name_in(b"", "aaaa"), None);
    }
}
