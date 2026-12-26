//! What a person puts together themselves (U57, UI-17, UI-19–UI-21, docs/decisions/0192): the buttons of the title bar, the
//! items of the menus, and quick lists, small lists of actions under one key.
//!
//! All of it is settings that name commands by their ids, so it is read and written as any setting. A command that nobody
//! registered now is not shown and stays in its place: its plugin may come back. [`plugin`] has the commands that change
//! the settings by choosing from lists, and makes a command of every quick list.

pub mod plugin;

#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, sync::Arc};

use webcyclone_core::{
    ContextKeys, Keymap, MenuEntry, Registry, SettingsLayer, SettingsStore, ValueCheck,
    ValueRefusal,
    api::{
        commands::Command,
        manifest::Contribution,
        menus::Menu,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
    is_action, is_available, takes_element,
};

use crate::{project::Project, projects::menu::table};

/// Whether the title bar has its buttons (UI-19).
pub const TOOLBAR_SHOWN: &str = "ui.toolbar";
/// What it has after the project (UI-17).
pub const TOOLBAR: &str = "ui.toolbar-items";
/// `tools: git.push` (UI-20).
pub const ADDED: &str = "ui.added-menu-items";
/// The commands that no menu shows (UI-20).
pub const HIDDEN: &str = "ui.hidden-menu-items";
/// `Name: git.push, terminal.new-tab` (UI-21).
pub const LISTS: &str = "ui.quick-lists";

/// The parts of the title bar that are no commands, and the free room between two sides of it.
pub const BRANCH: &str = "branch";
pub const RUNS: &str = "run";
pub const SEARCH: &str = "search";
pub const GEAR: &str = "settings";
pub const ROOM: &str = "-";
const STANDARD: [&str; 5] = [BRANCH, ROOM, RUNS, SEARCH, GEAR];

/// The menus of the text and of the window Project in [`ADDED`].
pub const OF_THE_TEXT: &str = "editor";
pub const OF_THE_PROJECT: &str = "project";
const PROJECT_WINDOW: &str = "project-tree.project";

/// The settings, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let texts = |key: &str, default: &[&str], description: &str| Setting {
        key: key.into(),
        kind: ValueKind::Texts,
        default: Value::Texts(default.iter().map(|&it| it.to_owned()).collect()),
        description_key: description.into(),
        choices: Vec::new(),
        program: false,
    };
    let shown = Setting {
        kind: ValueKind::Boolean,
        default: Value::Boolean(true),
        ..texts(TOOLBAR_SHOWN, &[], "settings.toolbar")
    };
    [
        shown,
        texts(TOOLBAR, &STANDARD, "settings.toolbar_items"),
        texts(ADDED, &[], "settings.added_menu_items"),
        texts(HIDDEN, &[], "settings.hidden_menu_items"),
        texts(LISTS, &[], "settings.quick_lists"),
    ]
    .into_iter()
    .map(Contribution::from)
}

fn texts(settings: &SettingsStore, key: &str) -> Vec<String> {
    match settings.get(key.into()) {
        Ok(Value::Texts(texts)) => texts,
        _ => Vec::new(),
    }
}

/// Where the value of a setting is now: a change there is seen.
fn layer_of(settings: &SettingsStore, key: &str) -> SettingsLayer {
    let layer = settings.origin(key).ok().flatten();
    layer.unwrap_or(SettingsLayer::User)
}

/// What the title bar has after the project, each thing once.
pub fn toolbar(settings: &SettingsStore) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let items = texts(settings, TOOLBAR).into_iter();
    let items = items.map(|item| item.trim().to_owned());
    items
        .filter(|item| !item.is_empty() && (item == ROOM || seen.insert(item.clone())))
        .collect()
}

/// The bar with one command more: at the left end of its right side, where the others of the person are.
pub fn with_a_button(mut items: Vec<String>, command: &str) -> Vec<String> {
    if !items.iter().any(|item| item == command) {
        let room = items.iter().rposition(|item| item == ROOM);
        items.insert(
            room.map_or(items.len(), |room| room + 1),
            command.to_owned(),
        );
    }
    items
}

/// The bar with an item one place further to the left or to the right.
pub fn moved(mut items: Vec<String>, item: &str, to_the_right: bool) -> Vec<String> {
    let at = items.iter().position(|it| it == item);
    let to = at.and_then(|at| match to_the_right {
        true => Some(at + 1).filter(|to| *to < items.len()),
        false => at.checked_sub(1),
    });
    if let Some((at, to)) = at.zip(to) {
        items.swap(at, to);
    }
    items
}

/// What the person changed in the menus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    /// The name of a menu and a command.
    added: Vec<(String, String)>,
    hidden: BTreeSet<String>,
}

impl Own {
    pub fn of(settings: &SettingsStore) -> Self {
        let added = texts(settings, ADDED);
        Self {
            added: added.iter().filter_map(|line| added_of(line)).collect(),
            hidden: texts(settings, HIDDEN).into_iter().collect(),
        }
    }

    #[cfg(test)]
    pub(crate) fn new(added: Vec<(String, String)>, hidden: BTreeSet<String>) -> Self {
        Self { added, hidden }
    }

    pub fn is_hidden(&self, command: &str) -> bool {
        self.hidden.contains(command)
    }

    /// The commands the person added to a menu.
    pub fn added_to(&self, menu: &str) -> impl Iterator<Item = &str> {
        let added = self.added.iter().filter(move |(of, _)| of == menu);
        added.map(|(_, command)| command.as_str())
    }
}

/// `tools: git.push` as the name of the menu and the command.
pub(crate) fn added_of(line: &str) -> Option<(String, String)> {
    let (menu, command) = line.split_once(':')?;
    let (menu, command) = (menu.trim().to_lowercase(), command.trim());
    (is_a_menu(&menu) && !command.is_empty()).then(|| (menu, command.to_owned()))
}

/// The names of the menus that take commands.
pub fn menus() -> impl Iterator<Item = String> {
    let of_the_bar = table::names().map(str::to_lowercase);
    let others = [OF_THE_TEXT, OF_THE_PROJECT].map(str::to_owned);
    of_the_bar.chain(others)
}

fn is_a_menu(name: &str) -> bool {
    menus().any(|menu| menu == name)
}

/// The items of a menu of the right button as the person wants them: without the hidden ones, with the added ones at the
/// end.
pub(crate) fn of_the_person(
    project: &Project,
    menu: &Menu,
    context: &ContextKeys,
    mut entries: Vec<MenuEntry>,
) -> Vec<MenuEntry> {
    let own = Own::of(&project.settings);
    entries.retain(|entry| !own.is_hidden(&entry.command));
    let name = match menu {
        Menu::Editor => OF_THE_TEXT,
        Menu::ToolWindow(window) if window == PROJECT_WINDOW => OF_THE_PROJECT,
        Menu::ToolWindow(_) | Menu::ToolWindowTitle(_) => return entries,
    };
    let registry = &project.registry;
    entries.extend(own.added_to(name).filter_map(|command| {
        let entry = registry.find::<Command>(command)?;
        is_action(&entry.value).then(|| MenuEntry {
            command: command.to_owned(),
            title: title_of(registry, command).unwrap_or_default(),
            group: i32::MAX,
            is_available: is_available(&entry, context),
            takes_element: *menu != Menu::Editor && takes_element(&entry.value),
            mark: None,
        })
    }));
    entries
}

/// The title of a command; `None`: nobody has it.
pub fn title_of(registry: &Registry, command: &str) -> Option<String> {
    let entry = registry.find::<Command>(command)?;
    let (plugin, key) = (entry.plugin.as_str(), &entry.value.title_key);
    Some(registry.text(plugin, key, &rust_i18n::locale()))
}

/// The strongest keys of a command.
fn keys_of(keymap: &Keymap, command: &str) -> Option<String> {
    let shortcuts = keymap.shortcuts(command);
    shortcuts.first().map(crate::tool_windows::shown_keys)
}

/// A list of actions with a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickList {
    pub name: String,
    pub commands: Vec<String>,
}

impl QuickList {
    /// A line of the setting; `None`: it has no name.
    pub fn of(line: &str) -> Option<Self> {
        // The id of a command has no colon.
        let (name, commands) = line.rsplit_once(':')?;
        let name = name.trim();
        let commands = commands.split(',').map(str::trim);
        let commands = commands.filter(|command| !command.is_empty());
        (!name.is_empty()).then(|| Self {
            name: name.to_owned(),
            commands: commands.map(str::to_owned).collect(),
        })
    }

    pub fn line(&self) -> String {
        format!("{}: {}", self.name, self.commands.join(", "))
            .trim_end()
            .to_owned()
    }

    /// What its command and its list are called: the letters of the name that an id may have. A name with others has its
    /// number too, which stays the same as long as the name does, and so do the keys of the list.
    pub fn id(&self) -> String {
        let kept = self.name.chars().map(|letter| match letter {
            letter if letter.is_ascii_alphanumeric() => letter.to_ascii_lowercase(),
            _ => '-',
        });
        let kept: String = kept.collect();
        let words: Vec<&str> = kept.split('-').filter(|word| !word.is_empty()).collect();
        let plain = words.join("-");
        let is_whole = self
            .name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == ' ');
        match is_whole {
            true => plain,
            false => {
                let number = self.name.bytes().fold(0x811c_9dc5_u32, |number, byte| {
                    (number ^ u32::from(byte)).wrapping_mul(0x0100_0193)
                });
                let number = format!("{number:08x}");
                match plain.is_empty() {
                    true => number,
                    false => format!("{plain}-{number}"),
                }
            }
        }
    }
}

/// The quick lists, each name once.
pub fn lists(settings: &SettingsStore) -> Vec<QuickList> {
    let mut seen = BTreeSet::new();
    let lines = texts(settings, LISTS).into_iter();
    let lists = lines.filter_map(|line| QuickList::of(&line));
    lists.filter(|list| seen.insert(list.id())).collect()
}

/// The checks of the settings: a line that says nothing is refused with a word why.
pub fn check_values(settings: &SettingsStore) {
    let check = |wrong: fn(&[String]) -> Option<String>, expected: &'static str| -> ValueCheck {
        Arc::new(move |value| match value {
            Value::Texts(lines) => match wrong(lines) {
                Some(message) => Err(ValueRefusal {
                    message,
                    expected: expected.to_owned(),
                }),
                None => Ok(()),
            },
            _ => Ok(()),
        })
    };
    let added = check(
        |lines| {
            let line = lines.iter().find(|line| added_of(line).is_none())?;
            Some(format!("the line {line:?} names no menu with a command"))
        },
        "the name of a menu, a colon and the id of a command: `tools: git.push`; the menus are file, edit, view, \
         navigate, code, refactor, run, tools, git, window, help, editor and project",
    );
    let lists = check(
        |lines| {
            let mut seen = BTreeSet::new();
            lines.iter().find_map(|line| match QuickList::of(line) {
                None => Some(format!("the quick list {line:?} has no name")),
                Some(list) if !seen.insert(list.id()) => Some(format!(
                    "the name of the quick list {:?} is there twice",
                    list.name
                )),
                Some(_) => None,
            })
        },
        "a name, a colon and the ids of commands with commas: `Name: git.push, terminal.new-tab`; each name once",
    );
    settings.check_values(ADDED, added);
    settings.check_values(LISTS, lists);
}
