//! What a person chooses of the trees in the menu "⋮" of the window Project (U7, docs/decisions/0189): Appearance ▸ and
//! Behavior ▸. Each item turns a setting that is on or off, and has a check mark while it is on. What the files are and
//! their order is of the plugin of the tree, which declares those settings; a press on a row and the looks of the rows are
//! of the window, for which they are here.

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::{
    commands::Command,
    manifest::Contribution,
    settings::{Setting, Settings as _},
    tool_windows::TreeNode,
    values::{Value, ValueKind},
};
use webcyclone_view_api::Measures;

use super::elements::is_directory;
use crate::{
    editor::{code_view::settings, menu::marks::Marks},
    look::INDENT,
    project::Project,
    settings_window,
    window::State,
};

/// The window Project of the plugin of the tree.
pub(super) const PROJECT: &str = "project-tree.project";
const IN_PROJECT: &str = "tool-window == project-tree.project";

/// A press on a file opens it, and one on a directory expands it: no double click is needed.
pub const FILES_ON_CLICK: &str = "project-tree.open-files-on-click";
pub const DIRECTORIES_ON_CLICK: &str = "project-tree.open-directories-on-click";
/// The excluded directories and files are among the rows (UI-49).
const EXCLUDED: &str = "project-tree.excluded-files";
/// Lines from a directory down to what is in it, in every tree.
pub const GUIDES: &str = "editor.tree-guides";
/// The levels of every tree stand closer to each other.
pub const COMPACT: &str = "editor.tree-compact";

/// File Nesting… (U31): opens the settings at what stands under what, which the plugin of the tree reads.
const FILE_NESTING: &str = "editor.file-nesting";

/// How much further right a level is in a tree whose levels stand close.
const COMPACT_INDENT: f32 = 10.;

/// The commands, the keys of their titles and the settings they turn.
const TOGGLES: [(&str, &str, &str); 8] = [
    (
        "editor.toggle-tree-folders-first",
        "editor.menu.commands.tree_folders_first",
        "project-tree.folders-first",
    ),
    (
        "editor.toggle-tree-sort-by-type",
        "editor.menu.commands.tree_sort_by_type",
        "project-tree.sort-by-type",
    ),
    (
        "editor.toggle-tree-excluded",
        "editor.menu.commands.tree_excluded",
        EXCLUDED,
    ),
    (
        "editor.toggle-tree-guides",
        "editor.menu.commands.tree_guides",
        GUIDES,
    ),
    (
        "editor.toggle-tree-compact",
        "editor.menu.commands.tree_compact",
        COMPACT,
    ),
    (
        "editor.toggle-tree-files-on-click",
        "editor.menu.commands.tree_files_on_click",
        FILES_ON_CLICK,
    ),
    (
        "editor.toggle-tree-directories-on-click",
        "editor.menu.commands.tree_directories_on_click",
        DIRECTORIES_ON_CLICK,
    ),
    (
        "editor.toggle-tree-follows-editor",
        "editor.menu.commands.tree_follows_editor",
        "project-tree.follow-editor",
    ),
];

pub(crate) fn contributions() -> impl Iterator<Item = Contribution> {
    let commands = TOGGLES.iter().map(|(id, title_key, setting)| {
        let is_of_the_plugin = setting.starts_with("project-tree.");
        let condition = match is_of_the_plugin {
            true => IN_PROJECT,
            false => "tool-window-content == tree",
        };
        Command {
            id: (*id).into(),
            title_key: (*title_key).into(),
            condition: Some(condition.into()),
            parameters: Vec::new(),
        }
        .into()
    });
    let settings = [
        (GUIDES, "editor.menu.settings.tree_guides"),
        (COMPACT, "editor.menu.settings.tree_compact"),
    ];
    let settings = settings.into_iter().map(|(key, description_key)| {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(false),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    });
    let nesting = Command {
        id: FILE_NESTING.into(),
        title_key: "editor.menu.commands.file_nesting".into(),
        condition: Some(IN_PROJECT.into()),
        parameters: Vec::new(),
    };
    commands.chain(settings).chain([nesting.into()])
}

/// Turns the setting of a command of the menu, or opens the window of the settings; `false`: it is not one of them.
pub(super) fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    if command == FILE_NESTING {
        let name = t!("settings_names.project_tree_file_nesting");
        settings_window::open_with(s, &name, tx);
        return true;
    }
    let found = TOGGLES.iter().find(|(id, _, _)| *id == command);
    if let Some((_, _, setting)) = found {
        settings::toggle(s, setting);
    }
    found.is_some()
}

fn is_on(project: &Project, setting: &str) -> bool {
    let value = project.settings.get(setting.to_owned());
    matches!(value, Ok(Value::Boolean(true)))
}

/// Whether the window Project is without what is excluded (U7). A build without its plugin hides nothing.
pub(super) fn hides_excluded(project: &Project) -> bool {
    let value = project.settings.get(EXCLUDED.to_owned());
    matches!(value, Ok(Value::Boolean(false)))
}

/// The nodes without the excluded ones, whose marks are given when they are hidden. The root of the project stays.
pub(super) fn without_excluded(marks: Option<&Marks>, mut nodes: Vec<TreeNode>) -> Vec<TreeNode> {
    if let Some(marks) = marks {
        nodes.retain(|node| {
            let path = node.path.as_deref().filter(|path| !path.is_empty());
            let is_directory = is_directory(node.expandable, node.icon.as_ref());
            path.is_none_or(|path| !marks.is_excluded(path, is_directory))
        });
    }
    nodes
}

/// Whether one press opens a row of the window: a file, or a directory.
pub(super) fn opens_on_click(s: &State, window: &str, is_directory: bool) -> bool {
    let setting = match is_directory {
        true => DIRECTORIES_ON_CLICK,
        false => FILES_ON_CLICK,
    };
    let project = s.project.as_ref().filter(|_| window == PROJECT);
    project.is_some_and(|project| is_on(project, setting))
}

/// How the levels of the trees look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Levels {
    pub(super) has_guides: bool,
    pub(super) indent: f32,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            has_guides: false,
            indent: INDENT,
        }
    }
}

impl Levels {
    /// As the settings have it now.
    pub(super) fn of(project: &Project) -> Self {
        Self {
            has_guides: is_on(project, GUIDES),
            indent: match is_on(project, COMPACT) {
                true => COMPACT_INDENT,
                false => INDENT,
            },
        }
    }

    /// The nearer of what the settings of the trees and Compact Mode (U14) ask for.
    pub(super) fn within(self, measures: &Measures) -> Self {
        Self {
            indent: self.indent.min(measures.indent),
            ..self
        }
    }
}
