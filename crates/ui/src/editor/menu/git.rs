//! Git ▸ (G4, UI-71, GT-22, GT-32, docs/decisions/0196) in the menus of the text, of a tab and of the window Project. The
//! commands are the ones of the plugin of git, which adds them to the menu of the text and to the one of the tree; the menu
//! of a tab has the items of the text, about the file of the tab. Only the core knows the statuses of the selected files
//! and whether a tab is saved, so what an item would do nothing for is gray here.

use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command},
    menus::Menu,
    vcs::FileState,
};

use super::view::context;
use crate::{
    editor::{Tab, blame::ANNOTATE, plugin::PATH},
    menus::{Item, model::Added},
    tool_windows::shown_keys,
    window::State,
};

pub const NAME: &str = "git";

pub const COMMIT: &str = "git.commit-file";
pub const ADD: &str = "git.add-file";
pub const ROLLBACK: &str = "git.rollback-file";
/// Lines for new files in `.gitignore` and in `.git/info/exclude` (G6, GT-31).
pub const IGNORE: &str = "git.ignore-file";
pub const EXCLUDE: &str = "git.exclude-file";
/// The changes of the files as a patch (G42, GT-66).
pub const CREATE_PATCH: &str = "git.create-patch-of-file";
pub const COPY_PATCH: &str = "git.copy-patch-of-file";
pub const DIFF: &str = "git.show-diff";
/// Of the selected row of the window Project.
pub const FILE_DIFF: &str = "git.show-file-diff";
/// About the selected lines, not about a file.
const SELECTION_HISTORY: &str = "git.show-history-for-selection";

/// The commands of the submenu. One that nobody has yet, or whose item nobody adds, is not shown: Compare with… and Show
/// History come with the parts of the plugin that make them, under these ids.
pub const COMMANDS: [&str; 20] = [
    COMMIT,
    ADD,
    IGNORE,
    EXCLUDE,
    ANNOTATE,
    DIFF,
    FILE_DIFF,
    "git.compare-with-revision",
    "git.compare-with-branch",
    "git.get-from-branch",
    "git.show-history",
    SELECTION_HISTORY,
    "git.show-current-revision",
    ROLLBACK,
    CREATE_PATCH,
    COPY_PATCH,
    "git.push",
    "git.pull",
    "git.fetch",
    "git.update-project",
];

/// The item of the status bar that the plugin shows while the project has a repository.
const BRANCH: &str = "git.branch";

/// The command of the submenu with this id.
pub fn command(id: &str) -> Option<&'static str> {
    COMMANDS.into_iter().find(|command| *command == id)
}

/// Whether a menu about a file has the item: none of the submenu without a repository or for a file out of the project, and
/// the lines of `.gitignore` only for what is new.
pub fn is_shown(s: &State, id: &str, name: &str) -> bool {
    let is_for_new_files = matches!(id, IGNORE | EXCLUDE);
    command(id).is_none()
        || !name.starts_with('/') && has_a_repository(s) && (!is_for_new_files || does(s, id, name))
}

fn has_a_repository(s: &State) -> bool {
    s.project.as_ref().is_some_and(|project| {
        let items = project.services.status_items.items(&rust_i18n::locale());
        items.iter().any(|item| item.id == BRANCH)
    })
}

/// What the item of a command says where the name of the submenu is over it, and whether it does something for these
/// files: a path of the project each, and whether it is a directory. The difference is the one of `element`, the row under
/// the pointer, also when several are selected. `None`: it is another command, or one that is not about files.
pub fn item(
    s: &State,
    id: &str,
    files: &[(String, bool)],
    element: Option<&str>,
) -> Option<(String, bool)> {
    let title = match (id, files) {
        (COMMIT, [(_, true)]) => t!("editor.menu.git.commit_directory"),
        (COMMIT, [_, _, ..]) => t!("editor.menu.git.commit_files"),
        (COMMIT, _) => t!("editor.menu.git.commit_file"),
        (ADD, _) => t!("editor.menu.git.add"),
        (IGNORE, _) => t!("editor.menu.git.ignore"),
        (EXCLUDE, _) => t!("editor.menu.git.exclude"),
        (ROLLBACK, _) => t!("editor.menu.git.rollback"),
        (CREATE_PATCH, _) => t!("editor.menu.git.create_patch"),
        (COPY_PATCH, _) => t!("editor.menu.git.copy_patch"),
        (DIFF | FILE_DIFF, _) => t!("editor.menu.git.show_diff"),
        _ => return None,
    };
    let does = match (id, element) {
        (FILE_DIFF, Some(element)) => does(s, id, element),
        _ => files.iter().any(|(path, _)| does(s, id, path)),
    };
    Some((title.into_owned(), does))
}

fn does(s: &State, id: &str, path: &str) -> bool {
    // What is typed is written before a commit, and a difference has the text of the editor.
    let is_typed = matches!(id, COMMIT | CREATE_PATCH | COPY_PATCH | DIFF | FILE_DIFF)
        && s.editor.named(path).is_some_and(Tab::is_modified);
    let Some(project) = &s.project else {
        return false;
    };
    let statuses = project.services.vcs.statuses();
    let mut states = statuses
        .own()
        .filter(|(own, _)| is_in(own, path) || is_in(path, own));
    is_typed
        || states.any(|(own, state)| match id {
            COMMIT | CREATE_PATCH | COPY_PATCH => state != FileState::Ignored,
            // An ignored file is added after a question; what is ignored in a directory is not.
            ADD => state == FileState::Untracked || state == FileState::Ignored && is_in(path, own),
            IGNORE | EXCLUDE => state == FileState::Untracked && is_in(path, own),
            _ => !matches!(state, FileState::Untracked | FileState::Ignored),
        })
}

/// Whether a path is another one or in it; the empty one is the project.
fn is_in(path: &str, outer: &str) -> bool {
    let rest = path.strip_prefix(outer);
    outer.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The items for the menu of a tab, after its own groups.
pub(in crate::editor) fn of_a_tab(s: &State, tab: &Tab, groups: i32) -> Vec<Added> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let (catalog, keymap) = (project.runner.catalog(), project.keymap.keymap());
    let entries = catalog.menu(&Menu::Editor, &context(tab), &rust_i18n::locale());
    let file = [(tab.name.clone(), false)];
    let of_the_submenu = entries.into_iter().filter(|entry| {
        // These are about the text in front, not about the file of any tab.
        let is_of_the_text = [ANNOTATE, SELECTION_HISTORY].contains(&entry.command.as_str());
        let is_of_it = command(&entry.command).is_some() && !is_of_the_text;
        is_of_it && is_shown(s, &entry.command, &tab.name)
    });
    let added = of_the_submenu.map(|entry| {
        let (title, does) = item(s, &entry.command, &file, None).unwrap_or((entry.title, true));
        Added {
            group: groups + entry.group,
            item: Item {
                keys: keymap.shortcuts(&entry.command).first().map(shown_keys),
                is_available: entry.is_available && does,
                ..Item::new(entry.command, title)
            },
        }
    });
    added.collect()
}

/// Runs a command of the submenu about the file of a tab.
pub(in crate::editor) fn run(s: &State, command: &str, name: String) {
    let Some(project) = &s.project else {
        return;
    };
    let registry = project.runner.catalog().registry();
    let found = registry.find::<Command>(command);
    // Push and the others are about the project.
    let takes_a_file = found.is_some_and(|entry| {
        let mut parameters = entry.value.parameters.iter();
        parameters.any(|parameter| parameter.name == PATH)
    });
    let file = takes_a_file.then(|| Argument::new(PATH, name));
    project.runner.run_with(command, file.into_iter().collect());
}
