//! What is done with files from their menus (G4, UI-71, GT-22, GT-32, docs/decisions/0196): Git ▸ of a row of the window
//! Project, of a tab of the editors and of the text.
//!
//! - `git.commit-file` shows the window Commit with the changes of these files chosen and no others;
//! - `git.add-file` puts the new ones into the index ([`Step::Add`]), and asks about the ones the repository ignores;
//! - `git.ignore-file` and `git.exclude-file` write lines for them to `.gitignore` or `.git/info/exclude` ([`ignore`]);
//! - `git.rollback-file` asks the person, as Rollback of the window Commit does.
//!
//! Each gets the selected rows of the tree (`element`, `elements`) or the file of a tab (`path`), else it is about the file
//! of the editor. The rows of the window Commit have commands of their own, `git.add-selected`, `git.ignore-selected` and
//! `git.exclude-selected`: the menu of a view gives a command nothing (G6). The submenu is the core's
//! (`crates/ui/src/editor/menu/git.rs`), and so are the titles that say what is selected there.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    notifications::Notification,
    texts::Message,
    values::{Value, ValueKind},
};

use crate::{
    Git, actions,
    commit::{WINDOW, WindowTab, commands::IN_THE_COMMIT_TAB},
    diff::commands as diff,
    operations::{Operation, Told},
    run::{Access, GitRun},
};

mod add;
mod ignore;

pub(crate) use add::is_about;
pub use ignore::Place;

pub const COMMIT: &str = "git.commit-file";
pub const ADD: &str = "git.add-file";
pub const ROLLBACK: &str = "git.rollback-file";
pub const IGNORE: &str = "git.ignore-file";
pub const EXCLUDE: &str = "git.exclude-file";
/// The changes of the files as a patch (G42).
pub const CREATE_PATCH: &str = "git.create-patch-of-file";
pub const COPY_PATCH: &str = "git.copy-patch-of-file";
/// The same for the selected row of the window Commit.
pub const ADD_SELECTED: &str = "git.add-selected";
pub const IGNORE_SELECTED: &str = "git.ignore-selected";
pub const EXCLUDE_SELECTED: &str = "git.exclude-selected";
/// The question before files that the repository ignores are added, and its answer.
pub const CONFIRM_ADD_IGNORED: &str = "git.confirm-add-ignored";
pub const ADD_IGNORED: &str = "git.add-ignored";
/// The paths the question was about, one a line.
const PATHS: &str = "paths";

/// The selected rows of the window Project, and the file of a tab.
pub(crate) const ELEMENT: &str = "element";
const ELEMENTS: &str = "elements";
pub(crate) const PATH: &str = "path";

pub(crate) const PROJECT: &str = "project-tree.project";
pub(crate) const ON_FILES: &str = "editor || tool-window == project-tree.project";

/// The groups of Git ▸, the same in the menu of the text and in the one of the tree.
const CHANGES: i32 = 70;
pub(crate) const HISTORY: i32 = 71;
const REMOTE: i32 = 72;

/// The items with their groups and orders. The neighbours have room between them: Annotate, Compare with…, Show History.
const ITEMS: [(&str, i32, i32); 10] = [
    (COMMIT, CHANGES, 10),
    (ADD, CHANGES, 20),
    (IGNORE, CHANGES, 30),
    (EXCLUDE, CHANGES, 40),
    (ROLLBACK, HISTORY, 80),
    (CREATE_PATCH, HISTORY, 90),
    (COPY_PATCH, HISTORY, 95),
    (actions::PUSH, REMOTE, 10),
    (actions::PULL, REMOTE, 20),
    (actions::FETCH, REMOTE, 30),
];

const NOTHING_TO_COMMIT: &str = "git.nothing-to-commit";
const NOTHING_TO_ADD: &str = "git.nothing-to-add";
const NOTHING_TO_IGNORE: &str = "git.nothing-to-ignore";
const NOT_IGNORED: &str = "git.not-ignored";

pub(crate) fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: false,
    };
    let commands = [
        (COMMIT, "commands.commit-file"),
        (ADD, "commands.add-file"),
        (ROLLBACK, "commands.rollback-file"),
        (IGNORE, "commands.ignore-file"),
        (EXCLUDE, "commands.exclude-file"),
        (CREATE_PATCH, "commands.create-patch-of-file"),
        (COPY_PATCH, "commands.copy-patch-of-file"),
    ];
    let commands = commands.map(|(id, title_key)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(ON_FILES.into()),
            parameters: vec![
                parameter(ELEMENT, ValueKind::Text),
                parameter(ELEMENTS, ValueKind::Texts),
                parameter(PATH, ValueKind::Text),
            ],
        })
    });
    let of_the_window = [
        (ADD_SELECTED, "commands.add-selected"),
        (IGNORE_SELECTED, "commands.ignore-selected"),
        (EXCLUDE_SELECTED, "commands.exclude-selected"),
    ];
    let of_the_window = of_the_window.map(|(id, title_key)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(IN_THE_COMMIT_TAB.into()),
            parameters: Vec::new(),
        })
    });
    let question = [
        Contribution::from(Command {
            id: ADD_IGNORED.into(),
            title_key: "commands.add-ignored".into(),
            condition: None,
            parameters: vec![Parameter {
                required: true,
                ..parameter(PATHS, ValueKind::Text)
            }],
        }),
        Contribution::from(Confirmation {
            id: CONFIRM_ADD_IGNORED.into(),
            title_key: "files.add-ignored.title".into(),
            text_key: "files.add-ignored.question".into(),
            confirm_key: "files.add-ignored.button".into(),
            command: ADD_IGNORED.into(),
        }),
    ];
    // The tree has a command of its own for the difference (docs/decisions/0147).
    let of_the_text = ITEMS.into_iter().chain([(diff::SHOW_DIFF, HISTORY, 20)]);
    let of_the_tree = ITEMS
        .into_iter()
        .chain([(diff::SHOW_FILE_DIFF, HISTORY, 20)]);
    let of_the_text = of_the_text.map(|item| (Menu::Editor, item));
    let of_the_tree = of_the_tree.map(|item| (Menu::ToolWindow(PROJECT.into()), item));
    let items = of_the_text
        .chain(of_the_tree)
        .map(|(menu, (command, group, order))| {
            Contribution::from(MenuItem {
                command: command.into(),
                menu,
                group,
                order,
            })
        });
    let notifications = [
        (NOTHING_TO_COMMIT, "files.outcomes.nothing-to-commit"),
        (NOTHING_TO_ADD, "files.outcomes.nothing-to-add"),
        (NOTHING_TO_IGNORE, "files.outcomes.nothing-to-ignore"),
        (NOT_IGNORED, "files.outcomes.not-ignored"),
    ];
    let notifications = notifications.map(|(id, text_key)| {
        Contribution::from(Notification {
            id: id.into(),
            severity: match id {
                NOT_IGNORED => Severity::Error,
                _ => Severity::Information,
            },
            text_key: text_key.into(),
            actions: Vec::new(),
        })
    });
    commands
        .into_iter()
        .chain(of_the_window)
        .chain(question)
        .chain(items)
        .chain(notifications)
        .collect()
}

/// What git does with files, as an operation of the queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The new files of these paths of the project go into the index.
    Add { paths: Vec<String> },
    /// These paths go into the index though the repository ignores them (G6).
    AddIgnored { paths: Vec<String> },
    /// The repository ignores the new files of these paths from now on.
    Ignore { paths: Vec<String>, place: Place },
}

impl Step {
    /// What the status item says while it runs.
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::Add { .. } | Self::AddIgnored { .. } => Message::new("progress.add"),
            Self::Ignore { .. } => Message::new("progress.ignore"),
        }
    }
}

/// A run about paths of the repository, each as it is written: a sign of a pattern in a name is a sign.
pub(crate) fn run_about<'a>(
    arguments: impl IntoIterator<Item = &'static str>,
    paths: impl IntoIterator<Item = &'a String>,
) -> GitRun {
    let list = ["--pathspec-from-file=-", "--pathspec-file-nul"];
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_bytes());
        input.push(0);
    }
    GitRun {
        environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
        ..GitRun::new(Access::Write, arguments.into_iter().chain(list)).with_input(input)
    }
}

/// The files a person reads about: the first few, and how many more.
fn named(paths: &[String]) -> String {
    if paths.is_empty() {
        return ".".to_owned();
    }
    let names: Vec<String> = paths
        .iter()
        .map(|path| match path.is_empty() {
            true => ".".to_owned(),
            false => path.clone(),
        })
        .collect();
    crate::commit::commands::shown_files(&names)
}

impl Git {
    /// Does a command of the files; `None` for another command. The plugin has one handler of commands (`actions.rs`),
    /// which asks this.
    pub(crate) async fn files_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let of_the_window = [ADD_SELECTED, IGNORE_SELECTED, EXCLUDE_SELECTED];
        let of_a_file = [
            COMMIT,
            ADD,
            ROLLBACK,
            IGNORE,
            EXCLUDE,
            ADD_IGNORED,
            CREATE_PATCH,
            COPY_PATCH,
        ];
        if !of_the_window.contains(&command) && !of_a_file.contains(&command) {
            return None;
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-commit-window"));
        }
        let paths = match of_the_window.contains(&command) {
            true => self.commit.lock().paths_at_cursor(),
            false => self.asked_about(args).await,
        };
        let ignore = |paths, place| self.enqueue(Operation::Files(Step::Ignore { paths, place }));
        Some(match command {
            COMMIT => self.commit_files(paths).await,
            ADD | ADD_SELECTED => self.ask_to_add(paths),
            ADD_IGNORED => {
                let paths = crate::commit::commands::lines(args, PATHS);
                self.enqueue(Operation::Files(Step::AddIgnored { paths }))
            }
            IGNORE | IGNORE_SELECTED => ignore(paths, Place::Gitignore),
            EXCLUDE | EXCLUDE_SELECTED => ignore(paths, Place::Exclude),
            CREATE_PATCH | COPY_PATCH => {
                let changes = self.commit.changes_of(&paths);
                self.patch_of_changes(changes, command == COPY_PATCH).await
            }
            _ => {
                let changes = self.commit.changes_of(&paths);
                self.ask_to_roll_back(changes)
            }
        })
    }

    /// The paths of the project a command is about.
    pub(crate) async fn asked_about(&self, args: &[Argument]) -> Vec<String> {
        let value = |name: &str| {
            let argument = args.iter().find(|argument| argument.name == name);
            argument.map(|argument| &argument.value)
        };
        if let Some(Value::Texts(elements)) = value(ELEMENTS)
            && !elements.is_empty()
        {
            return elements.clone();
        }
        let given = [ELEMENT, PATH]
            .into_iter()
            .find_map(|name| match value(name) {
                Some(Value::Text(path)) => Some(path.as_str()),
                _ => None,
            });
        match given {
            Some(path) => vec![self.in_project(path).await],
            None => {
                let active = self.host.documents.active();
                active.map(|active| active.path).into_iter().collect()
            }
        }
    }

    /// Commit File…, Commit Directory…: the window Commit with these changes chosen and no others (GT-32). What is typed
    /// and not saved yet is a change too: the documents are written first, and the window chooses them when it has read
    /// the statuses again.
    async fn commit_files(&self, paths: Vec<String>) -> Result<(), ApiError> {
        let open = self.host.documents.open_documents().into_iter();
        let open = open.map(|document| document.path);
        let open: Vec<String> = open
            .filter(|document| paths.iter().any(|path| is_about(document, path)))
            .collect();
        if !open.is_empty()
            && let Err(error) = self.host.documents.save(open.clone()).await
        {
            self.tell(
                Told::new("git.failed.not-saved")
                    .with("document", error.place)
                    .with("reason", error.message),
            );
            return Ok(());
        }
        if !self.commit.choose_only(&paths) {
            if open.is_empty() {
                self.nothing_to_commit(&paths);
                return Ok(());
            }
            self.commit.choose_only_when_read(paths);
            self.want(crate::Wanted::STATUSES)?;
        }
        self.commit.ask_to_show(WindowTab::Commit);
        self.host.tool_windows.show(WINDOW.into(), true)
    }

    pub(crate) fn nothing_to_commit(&self, paths: &[String]) {
        self.tell(Told::new(NOTHING_TO_COMMIT).with("files", named(paths)));
    }

    pub(crate) async fn files_operate(&self, operation: &Operation, step: &Step) -> Option<Told> {
        match step {
            Step::Add { paths } => self.add_files(operation, paths).await,
            Step::AddIgnored { paths } => self.add_ignored(operation, paths).await,
            Step::Ignore { paths, place } => self.ignore_files(operation, paths, *place).await,
        }
    }
}
