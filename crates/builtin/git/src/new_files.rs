//! What becomes of a file that was just made or deleted (G56, GT-204, docs/decisions/0199): a new one is added to Git, is
//! asked about or is left alone, as `git.new-files` says; one that Git has and that was deleted is taken out of the index,
//! as `git.deleted-files` says.
//!
//! The window tells which files a person made and deleted in it. What git makes of them is known from the next status: an
//! ignored file is not new, one that git never had is not deleted. With `git.new-files-from-outside` every unversioned file
//! that was not in the status before counts as made.

use std::collections::{BTreeMap, BTreeSet};

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use crate::{
    Git, Wanted,
    commit::{Change, Kind},
    operations::{Operation, Told},
    run::{Access, GitRun},
};

/// The window tells what a person made and what they deleted in the project.
pub const MADE: &str = "git.files-made";
pub const DELETED: &str = "git.files-deleted";
const PATHS: &str = "paths";
/// The buttons of the questions.
pub const ADD: &str = "git.add-new-files";
pub const REMOVE: &str = "git.remove-deleted-files";

/// `ask`, `add` or `nothing`.
pub const NEW_FILES: &str = "git.new-files";
/// `ask`, `remove` or `nothing`.
pub const DELETED_FILES: &str = "git.deleted-files";
pub const FROM_OUTSIDE: &str = "git.new-files-from-outside";

const ASK_NEW: &str = "git.new-file";
const ASK_SEVERAL_NEW: &str = "git.new-files-several";
const ASK_DELETED: &str = "git.deleted-file";
const ASK_SEVERAL_DELETED: &str = "git.deleted-files-several";
const OPEN_SETTINGS: &str = "ui.open-settings";

/// How many statuses a file waits for: git does not say that a file is ignored, it says nothing.
const PATIENCE: u8 = 3;

/// The answer that a setting gives once for all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Ask,
    Do,
    Nothing,
}

/// The files that wait for a status, and the ones that a person is asked about. The paths are the ones of the project.
#[derive(Default)]
pub(crate) struct Waiting {
    made: BTreeMap<String, u8>,
    deleted: BTreeMap<String, u8>,
    /// What was unversioned in the last status; `None` before the first one.
    known: Option<BTreeSet<String>>,
    /// The questions on the screen, with the paths of the repository.
    asked_new: BTreeMap<String, String>,
    asked_deleted: BTreeMap<String, String>,
    /// What each kind of question was last asked about.
    told: BTreeMap<&'static str, Vec<String>>,
}

/// What a status says of the files that waited, by the path of the project with the one of the repository.
#[derive(Debug, Default, PartialEq, Eq)]
struct Found {
    new: BTreeMap<String, String>,
    deleted: BTreeMap<String, String>,
}

/// Whether a path is this one or is in this directory.
fn is_in(path: &str, directory: &str) -> bool {
    let rest = path.strip_prefix(directory.trim_end_matches('/'));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The path of a file in the repository, from the change that has it: a directory without a file in git is one change.
fn in_repository(change: &Change, path: &str) -> String {
    let rest = path.strip_prefix(change.in_project.as_str());
    format!("{}{}", change.path, rest.unwrap_or_default())
}

impl Waiting {
    /// Another repository, or none.
    pub(crate) fn forget(&mut self) {
        let told = std::mem::take(&mut self.told);
        *self = Self {
            told,
            ..Self::default()
        };
    }

    /// Looks at the changes of a status; `from_outside`: every file that was not unversioned before is a new one.
    fn look(&mut self, changes: &[Change], from_outside: bool) -> Found {
        let mut found = Found::default();
        let unversioned = || changes.iter().filter(|it| it.kind == Kind::Untracked);
        for made in self.made.keys() {
            for change in unversioned() {
                if is_in(made, &change.in_project) {
                    let path = in_repository(change, made);
                    found.new.insert(made.clone(), path);
                } else if is_in(&change.in_project, made) {
                    let (name, path) = (change.in_project.clone(), change.path.clone());
                    found.new.insert(name, path);
                }
            }
        }
        for deleted in self.deleted.keys() {
            let gone = changes.iter().filter(|it| it.kind == Kind::Deleted);
            for change in gone.filter(|it| is_in(&it.in_project, deleted)) {
                let (name, path) = (change.in_project.clone(), change.path.clone());
                found.deleted.insert(name, path);
            }
        }
        let now: BTreeSet<String> = unversioned().map(|it| it.in_project.clone()).collect();
        if let Some(known) = self.known.as_ref().filter(|_| from_outside) {
            for change in unversioned().filter(|it| !known.contains(&it.in_project)) {
                let (name, path) = (change.in_project.clone(), change.path.clone());
                found.new.insert(name, path);
            }
        }
        self.known = Some(now);
        let is_found = |path: &str, found: &BTreeMap<String, String>| {
            found.keys().any(|it| is_in(it, path) || is_in(path, it))
        };
        self.made.retain(|path, rounds| {
            *rounds += 1;
            *rounds < PATIENCE && !is_found(path, &found.new)
        });
        self.deleted.retain(|path, rounds| {
            *rounds += 1;
            *rounds < PATIENCE && !is_found(path, &found.deleted)
        });
        // What was added or came back meanwhile is not asked about any more.
        let is_unversioned = |path: &String| unversioned().any(|it| is_in(path, &it.in_project));
        self.asked_new.retain(|path, _| is_unversioned(path));
        let gone = |path: &String| {
            let mut all = changes.iter();
            all.any(|it| it.kind == Kind::Deleted && it.in_project == *path)
        };
        self.asked_deleted.retain(|path, _| gone(path));
        found
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let hears = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: vec![Parameter {
                name: PATHS.into(),
                kind: ValueKind::Texts,
                required: true,
            }],
        }
        .into()
    };
    let button = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let question = |id: &str, text: &str, title: &str, command: &str| -> Contribution {
        let action = |title: &str, command: &str| NotificationAction {
            title_key: title.into(),
            command: command.into(),
        };
        Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text.into(),
            actions: vec![
                action(title, command),
                action("new-files.settings", OPEN_SETTINGS),
            ],
        }
        .into()
    };
    let choice = |value: &str, title: &str| SettingChoice {
        value: Value::Text(value.into()),
        title_key: title.into(),
    };
    let setting = |key: &str, default: &str, description: &str, choices| -> Contribution {
        Setting {
            key: key.into(),
            kind: ValueKind::Text,
            default: Value::Text(default.into()),
            description_key: description.into(),
            choices,
            program: false,
        }
        .into()
    };
    let (add, remove) = ("new-files.add", "new-files.remove");
    vec![
        hears(MADE, "commands.files-made"),
        hears(DELETED, "commands.files-deleted"),
        button(ADD, "commands.add-new-files"),
        button(REMOVE, "commands.remove-deleted-files"),
        question(ASK_NEW, "new-files.new-file", add, ADD),
        question(ASK_SEVERAL_NEW, "new-files.new-files", add, ADD),
        question(ASK_DELETED, "new-files.deleted-file", remove, REMOVE),
        question(
            ASK_SEVERAL_DELETED,
            "new-files.deleted-files",
            remove,
            REMOVE,
        ),
        setting(
            NEW_FILES,
            "ask",
            "settings.new-files",
            vec![
                choice("ask", "choices.new-files.ask"),
                choice("add", "choices.new-files.add"),
                choice("nothing", "choices.new-files.nothing"),
            ],
        ),
        setting(
            DELETED_FILES,
            "nothing",
            "settings.deleted-files",
            vec![
                choice("ask", "choices.deleted-files.ask"),
                choice("remove", "choices.deleted-files.remove"),
                choice("nothing", "choices.deleted-files.nothing"),
            ],
        ),
        Setting {
            key: FROM_OUTSIDE.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(false),
            description_key: "settings.new-files-from-outside".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    ]
}

impl Git {
    fn waiting(&self) -> std::sync::MutexGuard<'_, Waiting> {
        let waiting = self.waiting.lock();
        waiting.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn forget_the_files(&self) {
        self.waiting().forget();
        self.ask_about_the_files();
    }

    /// Nothing in a project that is not trusted: git writes nothing there.
    fn answer_of(&self, setting: &str) -> Answer {
        if !self.host.project.is_trusted() {
            return Answer::Nothing;
        }
        match self.host.settings.get(setting.into()) {
            Ok(Value::Text(answer)) if answer == "ask" => Answer::Ask,
            Ok(Value::Text(answer)) if answer == "add" || answer == "remove" => Answer::Do,
            _ => Answer::Nothing,
        }
    }

    /// `None` for another command.
    pub(crate) fn new_files_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let paths = || {
            let paths = arguments.iter().find_map(|argument| match &argument.value {
                Value::Texts(paths) if argument.name == PATHS => Some(paths.clone()),
                _ => None,
            });
            paths.unwrap_or_default()
        };
        match command {
            MADE => {
                let made = paths().into_iter().map(|path| (path, 0));
                self.waiting().made.extend(made);
            }
            DELETED => {
                let deleted = paths().into_iter().map(|path| (path, 0));
                self.waiting().deleted.extend(deleted);
            }
            ADD => {
                let asked = std::mem::take(&mut self.waiting().asked_new);
                return Some(self.keep_in_index(asked, BTreeMap::new()));
            }
            REMOVE => {
                let asked = std::mem::take(&mut self.waiting().asked_deleted);
                return Some(self.keep_in_index(BTreeMap::new(), asked));
            }
            _ => return None,
        }
        // The event of the files may have come first, and its status may be over.
        Some(match self.state().repository.is_some() {
            true => self.want(Wanted::STATUSES),
            false => {
                self.waiting().forget();
                Ok(())
            }
        })
    }

    fn keep_in_index(
        &self,
        new: BTreeMap<String, String>,
        deleted: BTreeMap<String, String>,
    ) -> Result<(), ApiError> {
        if new.is_empty() && deleted.is_empty() {
            return Ok(());
        }
        self.enqueue(Operation::Index {
            add: new.into_values().collect(),
            remove: deleted.into_values().collect(),
        })
    }

    /// A status came: what it says of the files that were made and deleted since the last one.
    pub(crate) fn look_at_the_files(&self, changes: &[Change]) {
        let new_files = self.answer_of(NEW_FILES);
        let from_outside = matches!(
            self.host.settings.get(FROM_OUTSIDE.into()),
            Ok(Value::Boolean(true))
        );
        let (found, deleted_files) = {
            let found = self.waiting().look(changes, from_outside);
            (found, self.answer_of(DELETED_FILES))
        };
        let (mut add, mut remove) = (BTreeMap::new(), BTreeMap::new());
        {
            let mut waiting = self.waiting();
            match new_files {
                Answer::Ask => waiting.asked_new.extend(found.new),
                Answer::Do => add = found.new,
                Answer::Nothing => waiting.asked_new.clear(),
            }
            match deleted_files {
                Answer::Ask => waiting.asked_deleted.extend(found.deleted),
                Answer::Do => remove = found.deleted,
                Answer::Nothing => waiting.asked_deleted.clear(),
            }
        }
        let _ = self.keep_in_index(add, remove);
        self.ask_about_the_files();
    }

    /// The questions as they are now: one about a file, or one about all of them.
    fn ask_about_the_files(&self) {
        let (new, deleted) = {
            let waiting = self.waiting();
            let names = |asked: &BTreeMap<String, String>| asked.keys().cloned().collect();
            (names(&waiting.asked_new), names(&waiting.asked_deleted))
        };
        let questions: [(Vec<String>, _, _); 2] = [
            (new, ASK_NEW, ASK_SEVERAL_NEW),
            (deleted, ASK_DELETED, ASK_SEVERAL_DELETED),
        ];
        for (names, one, several) in questions {
            let told = match names.as_slice() {
                [] => None,
                [name] => Some(Told::new(one).with("file", name.as_str())),
                names => Some(Told::new(several).with("count", names.len().to_string())),
            };
            let shown = told.as_ref().map(|told| told.notification);
            // The same question again would jump and count its time again.
            let before = self.waiting().told.insert(one, names.clone());
            if before.unwrap_or_default() == names {
                continue;
            }
            for id in [one, several] {
                if shown != Some(id) {
                    let _ = self.host.notifications.hide(id.into());
                }
            }
            if let Some(told) = told {
                self.tell(told);
            }
        }
    }

    /// The operation: puts new files into the index, takes deleted ones out of it. Nothing on the disk changes.
    pub(crate) async fn index_files(
        &self,
        operation: &Operation,
        add: &[String],
        remove: &[String],
    ) -> Option<Told> {
        let adding = ["add", "--pathspec-from-file=-", "--pathspec-file-nul"];
        let removing = [
            "rm",
            "--cached",
            "--quiet",
            "--ignore-unmatch",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        for (arguments, paths) in [(&adding[..], add), (&removing[..], remove)] {
            if paths.is_empty() {
                continue;
            }
            let input: Vec<u8> = paths.join("\0").into_bytes();
            let run = GitRun {
                environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
                ..GitRun::new(Access::Write, arguments.iter().copied()).with_input(input)
            };
            if let Err(failure) = self.run_git_as(operation, run).await {
                return Some(self.failed(&failure, operation));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: Kind) -> Change {
        Change {
            path: format!("app/{path}"),
            in_project: path.into(),
            kind,
        }
    }

    fn waiting(made: &[&str], deleted: &[&str]) -> Waiting {
        let all = |paths: &[&str]| paths.iter().map(|path| ((*path).to_owned(), 0)).collect();
        Waiting {
            made: all(made),
            deleted: all(deleted),
            ..Waiting::default()
        }
    }

    fn names(found: &BTreeMap<String, String>) -> Vec<(&str, &str)> {
        let pairs = found.iter();
        pairs
            .map(|(name, path)| (name.as_str(), path.as_str()))
            .collect()
    }

    /// GT-204: only what a person made is new, not what lay there; a file in a directory that git has nothing of is itself,
    /// not all of the directory; an ignored one is forgotten.
    #[test]
    fn g56_gt204_a_status_says_which_files_are_new() {
        let mut files = waiting(&["a.ts", "new/b.ts", "ignored.log", "pasted"], &[]);
        let changes = [
            change("a.ts", Kind::Untracked),
            change("aa.ts", Kind::Untracked),
            change("new/", Kind::Untracked),
            change("pasted/c.ts", Kind::Untracked),
            change("m.ts", Kind::Modified),
        ];
        let found = files.look(&changes, false);
        let expected = [
            ("a.ts", "app/a.ts"),
            ("new/b.ts", "app/new/b.ts"),
            ("pasted/c.ts", "app/pasted/c.ts"),
        ];
        assert_eq!(names(&found.new), expected);
        assert_eq!(files.made.keys().collect::<Vec<_>>(), ["ignored.log"]);
        assert_eq!(files.look(&changes, false), Found::default());
        files.look(&changes, false);
        assert!(files.made.is_empty());
    }

    /// GT-204: with the files from outside every one that was not there in the status before is new, none of the first one.
    #[test]
    fn g56_gt204_the_files_from_outside() {
        let mut files = waiting(&[], &[]);
        let old = change("old.ts", Kind::Untracked);
        assert_eq!(files.look(&[old.clone()], true), Found::default());
        let both = [old, change("new.ts", Kind::Untracked)];
        assert_eq!(
            names(&files.look(&both, true).new),
            [("new.ts", "app/new.ts")]
        );
        assert_eq!(files.look(&both, true), Found::default());
        let more = [both.to_vec(), vec![change("more.ts", Kind::Untracked)]].concat();
        assert_eq!(files.look(&more, false), Found::default());
    }

    /// GT-204: a file that git has is deleted, one of a deleted directory too; the question goes when the file is back.
    #[test]
    fn g56_gt204_a_status_says_which_files_are_deleted() {
        let mut files = waiting(&[], &["src", "never.ts"]);
        let changes = [
            change("src/a.ts", Kind::Deleted),
            change("srca.ts", Kind::Deleted),
        ];
        let found = files.look(&changes, false);
        assert_eq!(names(&found.deleted), [("src/a.ts", "app/src/a.ts")]);
        files.asked_deleted = found.deleted;
        files.look(&changes, false);
        assert_eq!(files.asked_deleted.len(), 1);
        files.look(&[], false);
        assert!(files.asked_deleted.is_empty());
        files.asked_new.insert("n.ts".into(), "app/n.ts".into());
        files.look(&[change("n.ts", Kind::Added)], false);
        assert!(files.asked_new.is_empty());
    }
}
