//! Show History (G15, docs/decisions/0197): the history of a file in a tab of the window Git, with its difference beside;
//! of a folder the log with the filter of its path. History Up to Here of a file of a commit is the same from this commit
//! down.

use gix::object::Kind;
use webcyclone_plugin_api::{
    commands::Argument,
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
};

use super::{ON_ONE_COMMIT, command, pick::ELEMENTS, text};
use crate::{
    Git,
    log::{AskedFile, ObjectId, commands::WINDOW},
    operations::Told,
};

/// The file of the editor, the selected one of the window Project, or the one of `path`.
pub const SHOW_HISTORY: &str = "git.show-history";
/// The tab of the history of a file; the conditions see it as `tool-window-tab`.
pub const HISTORY_TAB: &str = "history";
/// Show Repository at Revision (G43): the files of the project at the selected commit, in a tab of their own.
pub const SHOW_REPOSITORY: &str = "git.log-show-repository";
pub const REPOSITORY_TAB: &str = "repository";
/// Its buttons: every branch or the current one, and the end of the tab, which the other one has too.
pub const ALL_BRANCHES: &str = "git.history-all-branches";
pub const CLOSE: &str = "git.history-close";
/// Show All Affected Files: the selected commit in the log, with all of its files.
pub const ALL_FILES: &str = "git.history-all-files";
/// The commands that the view does.
pub const OF_THE_TAB: [&str; 3] = [ALL_BRANCHES, CLOSE, ALL_FILES];

pub const IN_THE_HISTORY: &str = "tool-window == git.log && tool-window-tab == history";

const IN_A_TAB: &str = "tool-window == git.log && (tool-window-tab == history || tool-window-tab == repository || tool-window-tab == rewrite)";

const ELEMENT: &str = "element";
const PATH: &str = "path";
const PROJECT: &str = "project-tree.project";
const ON_FILES: &str = "editor || tool-window == project-tree.project";
/// The place in Git ▸ of a file (`crate::files`): between Show Diff and Rollback….
const GROUP: i32 = 71;
const ORDER: i32 = 40;

pub(super) fn contributions() -> Vec<Contribution> {
    let of_the_tab = |id: &str, title: &str| command(id, title, Some(IN_THE_HISTORY), &[]);
    let mut contributions = vec![
        command(
            SHOW_HISTORY,
            "commands.show-history",
            Some(ON_FILES),
            &[(ELEMENT, false), (ELEMENTS, false), (PATH, false)],
        ),
        of_the_tab(ALL_BRANCHES, "commands.history-all-branches"),
        command(CLOSE, "commands.history-close", Some(IN_A_TAB), &[]),
        command(
            SHOW_REPOSITORY,
            "commands.log-show-repository",
            Some(ON_ONE_COMMIT),
            &[(ELEMENT, false)],
        ),
        of_the_tab(ALL_FILES, "commands.history-all-files"),
    ];
    let menus = [Menu::Editor, Menu::ToolWindow(PROJECT.into())];
    contributions.extend(menus.map(|menu| -> Contribution {
        let item = MenuItem {
            command: SHOW_HISTORY.into(),
            menu,
            group: GROUP,
            order: ORDER,
        };
        item.into()
    }));
    contributions
}

pub(super) const NOTIFICATIONS: [(&str, &str, Severity); 2] = [
    (
        "git.no-file-for-history",
        "outcomes.no-file-for-history",
        Severity::Information,
    ),
    ("git.no-history", "outcomes.no-history", Severity::Warning),
];

/// What a path is in the last commit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    File,
    Folder,
    Nothing,
}

impl Git {
    /// Shows the history of what the command is about; `None` for another command.
    pub(super) async fn show_history_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if command == SHOW_REPOSITORY {
            // The files are of the repository of the commit (G51).
            let commits: Vec<String> = text(arguments, ELEMENT).into_iter().collect();
            match self.work_with_the_one_with(&commits).await {
                Ok(true) => {}
                other => return Some(other.map(|_| ())),
            }
            let named = match text(arguments, ELEMENT) {
                Some(name) => self.commit_named(name).await,
                None => None,
            };
            let commit = named.and_then(|id| ObjectId::from_hex(id.as_bytes()).ok());
            let Some(commit) = commit else {
                return Some(self.say("git.no-commit-selected"));
            };
            self.log.ask_repository(commit);
            return Some(self.host.tool_windows.show(WINDOW.into(), true));
        }
        if command != SHOW_HISTORY {
            return None;
        }
        let asked = [ELEMENT, PATH]
            .into_iter()
            .find_map(|name| text(arguments, name));
        let path = match asked {
            Some(path) => Some(path),
            None => self.host.documents.active().map(|active| active.path),
        };
        Some(match path {
            Some(path) => self.show_history(&path).await,
            None => self.say("git.no-file-for-history"),
        })
    }

    pub(crate) async fn show_history(&self, path: &str) -> Result<(), ApiError> {
        if !self.repository_now().await {
            return self.say("git.no-repository-branches");
        }
        let path = self.in_project(path).await;
        // The history of a file is in the repository it is in (G51).
        match self.work_with_the_one_of(&path) {
            Ok(true) => {}
            other => return other.map(|_| ()),
        }
        let Some((opened, root)) = self.known_repository().await else {
            return Ok(());
        };
        let Some(asked) = opened.location.in_repository(&path, &root) else {
            self.tell(Told::new("git.file-outside").with(PATH, path));
            return Ok(());
        };
        let read = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            let name = crate::names::in_index(&repository, asked.trim_matches('/'));
            let place = match name.is_empty() {
                true => Place::Folder,
                false => place_in_head(&repository, &name),
            };
            (name, place)
        });
        let Ok((name, place)) = read.await else {
            return Ok(());
        };
        match place {
            Place::Nothing => {
                self.tell(Told::new("git.no-history").with(PATH, path));
                return Ok(());
            }
            // The log has the filter of a folder already; the other filters would hide a part of its history.
            Place::Folder => {
                self.log.clear_filters();
                self.log.set_path(Some(name));
                self.log.show_the_log();
            }
            Place::File => self.log.ask_file(AskedFile {
                path: name,
                from: None,
            }),
        }
        self.host.tool_windows.show(WINDOW.into(), true)
    }
}

fn place_in_head(repository: &gix::Repository, path: &str) -> Place {
    let entry = || {
        let tree = repository.head_commit().ok()?.tree().ok()?;
        let entry = tree.lookup_entry_by_path(path).ok()??;
        Some(entry.object().ok()?.kind)
    };
    match entry() {
        Some(Kind::Tree) => Place::Folder,
        Some(Kind::Blob) => Place::File,
        // A submodule has a history of its own.
        _ => Place::Nothing,
    }
}
