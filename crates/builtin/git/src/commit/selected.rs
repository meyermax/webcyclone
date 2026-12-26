//! What is done with the selected file of the window Commit beside the commit (G38, GT-34, GT-36, docs/decisions/0196): its
//! path on the clipboard, its deletion, and the preview of its difference, which follows the selection in one tab.

use webcyclone_plugin_api::{
    commands::{Argument, Command},
    errors::ApiError,
    manifest::Contribution,
    settings::{Setting, SettingChoice},
    storage::Store,
    values::{Value, ValueKind},
};

use super::{Change, Commit, Kind, State, commands::IN_THE_COMMIT_TAB};
use crate::{
    Git,
    diff::{DiffKey, commands::DIFF},
};

pub const COPY_PATH: &str = "git.copy-selected-path";
pub const COPY_RELATIVE_PATH: &str = "git.copy-selected-relative-path";
pub const DELETE: &str = "git.delete-selected";
/// The history of the file or of the directory (G15).
pub const SHOW_HISTORY: &str = "git.show-history-of-selected";
/// Preview Diff: the difference of the selected file is shown as the person goes through the files.
pub const PREVIEW: &str = "git.preview-diff";
/// Shows the file the person went to, while the preview is on; the view runs it.
pub const FOLLOW: &str = "git.follow-selected";
/// Enter and a double click: the difference, or the file itself.
pub const OPENS: &str = "git.changes-open";
const DIFFERENCE: &str = "diff";
const SOURCE: &str = "source";

const DELETE_FILE: &str = "editor.delete-file";
/// The key of the store of the plugin (the project).
const PREVIEW_KEPT: &str = "commit.preview";

pub(crate) fn contributions() -> Vec<Contribution> {
    let commands = [
        (COPY_PATH, "commands.copy-selected-path"),
        (COPY_RELATIVE_PATH, "commands.copy-selected-relative-path"),
        (DELETE, "commands.delete-selected"),
        (SHOW_HISTORY, "commands.show-history-of-selected"),
        (PREVIEW, "commands.preview-diff"),
        (FOLLOW, "commands.follow-selected"),
    ];
    let commands = commands.map(|(id, title_key)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(IN_THE_COMMIT_TAB.into()),
            parameters: Vec::new(),
        })
    });
    let choice = |value: &str, title_key: &str| SettingChoice {
        value: Value::Text(value.into()),
        title_key: title_key.into(),
    };
    let opens = Setting {
        key: OPENS.into(),
        kind: ValueKind::Text,
        default: Value::Text(DIFFERENCE.into()),
        description_key: "settings.changes-open".into(),
        choices: vec![
            choice(DIFFERENCE, "settings.changes-open-diff"),
            choice(SOURCE, "settings.changes-open-source"),
        ],
        program: false,
    };
    commands.into_iter().chain([opens.into()]).collect()
}

/// The difference of a change, if it has one.
fn difference_of(change: &Change) -> Option<DiffKey> {
    let has_one = !change.in_project.ends_with('/');
    has_one.then(|| DiffKey::for_commit(change.in_project.clone()))
}

impl State {
    /// The one file or directory of the selected row that the last commit has.
    pub fn path_with_a_history(&mut self) -> Option<String> {
        let is_known = |change: &Change| {
            matches!(
                change.kind,
                Kind::Modified | Kind::Deleted | Kind::Conflicted
            )
        };
        let mut paths = self.paths_at_cursor();
        let is_one = paths.len() == 1 && self.changes_at_cursor().iter().any(is_known);
        paths.pop().filter(|_| is_one)
    }
}

impl Commit {
    pub fn set_previews(&self, previews: bool) {
        let mut state = self.lock();
        if state.previews != previews {
            state.previews = previews;
            self.changed(state);
        }
    }
}

impl Git {
    /// Does a command of the selected file; `None` for another command.
    pub(super) async fn selected_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        Some(match command {
            COPY_PATH | COPY_RELATIVE_PATH => {
                let paths = self.commit.lock().paths_at_cursor();
                let root = self.host.project.root().await;
                let shown = paths.iter().map(|path| {
                    let path = path.trim_end_matches('/');
                    match command {
                        COPY_PATH => format!("{}/{path}", root.trim_end_matches('/')),
                        _ => path.to_owned(),
                    }
                });
                let text = shown.collect::<Vec<_>>().join("\n");
                match text.is_empty() {
                    true => Ok(()),
                    false => self.host.clipboard.write_text(text).await,
                }
            }
            DELETE => self.delete_selected(),
            SHOW_HISTORY => {
                let path = self.commit.lock().path_with_a_history();
                match path {
                    Some(path) => self.show_history(&path).await,
                    None => self.say("git.no-file-for-history"),
                }
            }
            PREVIEW => {
                let previews = !self.commit.lock().previews;
                self.commit.set_previews(previews);
                let value = previews.then(|| "true".to_owned());
                // A store that cannot keep it leaves it to this run.
                let storage = &self.host.storage;
                let _ = storage.set(Store::Project, PREVIEW_KEPT.into(), value);
                self.preview_selected()
            }
            FOLLOW => self.preview_selected(),
            _ => return None,
        })
    }

    pub(crate) fn read_previews(&self) {
        let kept = self.host.storage.get(Store::Project, PREVIEW_KEPT.into());
        let previews = matches!(kept, Ok(Some(value)) if value == "true");
        self.commit.set_previews(previews);
    }

    /// The difference of the selected file in the tab of the preview; the focus stays in the window.
    fn preview_selected(&self) -> Result<(), ApiError> {
        let key = {
            let mut state = self.commit.lock();
            let is_a_file = state
                .cursor
                .as_deref()
                .is_some_and(|cursor| cursor.starts_with("file:"));
            if !state.previews || !is_a_file {
                return Ok(());
            }
            state.change_at_cursor().as_ref().and_then(difference_of)
        };
        let Some(key) = key else {
            return Ok(());
        };
        let tab = self.diff_tabs.preview_for(&key);
        self.host.native_views.open(DIFF.into(), tab, false)
    }

    /// The selected files that are on the disk go to the Trash, after the question of the core.
    fn delete_selected(&self) -> Result<(), ApiError> {
        let mut state = self.commit.lock();
        let cursor = state.cursor.clone().unwrap_or_default();
        let paths: Vec<String> = match cursor.split_once(':') {
            Some(("ignored", path)) => vec![path.to_owned()],
            // A directory is the changed files in it; a whole section is never meant.
            Some(("file" | "directory", _)) => {
                let changes = state.changes_at_cursor().into_iter();
                let there = changes.filter(|change| change.kind != Kind::Deleted);
                there.map(|change| change.in_project).collect()
            }
            _ => Vec::new(),
        };
        drop(state);
        let mut paths = paths
            .into_iter()
            .map(|path| path.trim_end_matches('/').to_owned());
        let Some(first) = paths.next() else {
            return self.say("git.no-source");
        };
        let others: Vec<String> = paths.collect();
        let mut args = vec![Argument::new("path", first)];
        if !others.is_empty() {
            args.push(Argument::new("others", Value::Texts(others)));
        }
        self.host.commands.execute(DELETE_FILE.into(), args)
    }

    /// Whether Enter and a double click open the file and not its difference.
    pub(crate) fn changes_open_the_source(&self) -> bool {
        let opens = self.host.settings.get(OPENS.into());
        matches!(opens, Ok(Value::Text(opens)) if opens == SOURCE)
    }
}
