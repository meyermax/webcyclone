//! The menu of the program on macOS (docs/decisions/0043, 0191), as plain data that the tests read; [`super::native`]
//! makes the items of the system from it. [`table`] says what is where, [`follow`] when a window makes it again.
//!
//! The menu is the one of the window in front. An item runs its command there; without a window in front the program
//! finds one ([`super::Program::run_without_window`]). The titles are the ones the commands are registered with, the keys
//! the ones of the keymap in force, so an item shows what the keys do, and the window hears a key before its menu does.
//! What nobody registered has no item; what cannot be done where the focus is has a gray one.
//!
//! The system puts Enter Full Screen and its items of the tabs into a menu that is there when the program has started.
//! Rune makes the menu later, so here are the ones a window of Rune can do (docs/decisions/0173).

use std::{collections::HashMap, path::PathBuf};

use rust_i18n::t;
use webcyclone_core::{
    ContextKeys, Keymap, Keys, QUICK_LIST, Registry,
    api::{commands::Command, tool_windows::ToolWindow},
};

use self::table::Entry;
use super::{plugin, titles};
use crate::own_menus::Own;

pub mod follow;
pub mod table;
#[cfg(test)]
mod tests;

/// How many of the last projects the menu has; the list with all of them is under it.
const RECENT: usize = 15;
/// And how many the menu of the icon in the Dock has (U21).
const IN_THE_DOCK: usize = 10;

/// What the window of a menu is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Project,
    /// A project that waits: it is a project of the menu too (docs/decisions/0044).
    Waiting,
    Welcome,
    /// The program without a window.
    Nothing,
}

/// The menus of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// The menu of the application, first.
    Application,
    File,
    Edit,
    View,
    Navigate,
    Code,
    Refactor,
    Run,
    Tools,
    Git,
    Window,
    Help,
    /// Of the icon in the Dock.
    Dock,
}

/// An item of one of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub place: Place,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Line,
    Command {
        id: String,
        title: String,
        /// The strongest keys of the command that the menu can show: one keystroke.
        keys: Option<Keys>,
        is_enabled: bool,
        /// Whether what the command turns is on; `None`: it turns nothing.
        is_on: Option<bool>,
    },
    /// What the window does itself.
    OfWindow {
        act: Act,
        title: String,
        is_enabled: bool,
    },
    /// Opens a project, or brings its window to the front.
    Project {
        root: PathBuf,
        title: String,
    },
    Under {
        title: String,
        items: Vec<What>,
    },
}

/// What a window does itself, without a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Into the full screen, or out of it.
    FullScreen,
    /// The row of the tabs of the system comes or goes, also with one project.
    TabBar,
    /// Every window of a project becomes a tab of this one.
    MergeAll,
}

impl Act {
    /// The id of its item.
    pub fn id(self) -> &'static str {
        match self {
            Self::FullScreen => "window.full-screen",
            Self::TabBar => "window.tab-bar",
            Self::MergeAll => "window.merge-all",
        }
    }
}

/// What a menu is made of.
pub struct Facts<'a> {
    pub of: Of,
    pub is_full_screen: bool,
    /// Another project is open too.
    pub has_others: bool,
    pub keymap: &'a Keymap,
    /// The commands of the window: the ones of its project, or of the program without one.
    pub registry: &'a Registry,
    /// Where the focus is.
    pub context: &'a ContextKeys,
    /// The commands that turn something, and whether it is on.
    pub marks: &'a HashMap<&'static str, bool>,
    /// The projects of the person, the last one first, without the one of the window.
    pub recent: &'a [PathBuf],
    /// The names that the person gave to projects.
    pub names: &'a titles::Names,
    /// What the person added to the menus and took out of them (U57).
    pub own: &'a Own,
}

/// The items of the menu, menu by menu.
pub fn items(facts: &Facts) -> Vec<Item> {
    let mut all = Vec::new();
    for (place, entries) in table::MENUS {
        // The menu Window begins with the items of the system: the line under them stays.
        let is_after_others = matches!(place, Place::Edit | Place::Window);
        let mut items = facts.of_entries(entries);
        items.push(What::Line);
        let name = super::native::id_of(*place).to_lowercase();
        let added = facts.own.added_to(&name);
        items.extend(added.filter_map(|command| facts.command(command, None)));
        let items = lines_between(items, is_after_others);
        all.extend(items.into_iter().map(|what| Item {
            place: *place,
            what,
        }));
    }
    let recent = facts.recent_projects().into_iter();
    all.extend(recent.take(IN_THE_DOCK).map(|what| Item {
        place: Place::Dock,
        what,
    }));
    all
}

/// An item of a command, wherever it is, for the tests.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub title: String,
    pub keys: Option<Keys>,
    pub is_enabled: bool,
    pub is_on: Option<bool>,
}

/// The first item of a command.
pub fn find(items: &[Item], command: &str) -> Option<Found> {
    fn inside(what: &What, command: &str) -> Option<Found> {
        match what {
            What::Command {
                id,
                title,
                keys,
                is_enabled,
                is_on,
            } if id == command => Some(Found {
                title: title.clone(),
                keys: keys.clone(),
                is_enabled: *is_enabled,
                is_on: *is_on,
            }),
            What::Under { items, .. } => items.iter().find_map(|what| inside(what, command)),
            _ => None,
        }
    }
    items.iter().find_map(|item| inside(&item.what, command))
}

/// Every item by the titles above it: `File > Close Project`. A line is `File > -`.
pub fn paths(items: &[Item]) -> Vec<String> {
    fn add(what: &What, above: &str, all: &mut Vec<String>) {
        match what {
            What::Line => all.push(format!("{above} > -")),
            What::Command { title, .. }
            | What::OfWindow { title, .. }
            | What::Project { title, .. } => all.push(format!("{above} > {title}")),
            What::Under { title, items } => {
                let above = format!("{above} > {title}");
                for what in items {
                    add(what, &above, all);
                }
            }
        }
    }
    let mut all = Vec::new();
    for item in items {
        add(&item.what, &format!("{:?}", item.place), &mut all);
    }
    all
}

/// The items without the lines that have nothing on one of their sides. `is_after_others`: something stands before the
/// first one.
fn lines_between(items: Vec<What>, is_after_others: bool) -> Vec<What> {
    let mut kept: Vec<What> = Vec::with_capacity(items.len());
    for item in items {
        let is_line = item == What::Line;
        let has_before = kept
            .last()
            .map_or(is_after_others, |last| *last != What::Line);
        if !is_line || has_before {
            kept.push(item);
        }
    }
    if kept.last() == Some(&What::Line) {
        kept.pop();
    }
    kept
}

impl Facts<'_> {
    fn of_entries(&self, entries: &[Entry]) -> Vec<What> {
        let mut items = Vec::new();
        for entry in entries {
            match entry {
                Entry::Line => items.push(What::Line),
                Entry::Do(id) => items.extend(self.command(id, None)),
                Entry::Named(id, title) => items.extend(self.command(id, Some(title().into()))),
                Entry::OfWindow(act) => items.push(self.of_window(*act)),
                Entry::Under(title, entries) => {
                    let inside = lines_between(self.of_entries(entries), false);
                    if !inside.is_empty() {
                        items.push(What::Under {
                            title: title().into(),
                            items: inside,
                        });
                    }
                }
                Entry::ToolWindows => items.extend(self.tool_windows()),
                Entry::RecentProjects => items.extend(self.recent_projects()),
                Entry::QuickLists => items.extend(self.quick_lists()),
            }
        }
        items
    }

    /// The item of a command; `None`: it is not there, or needs more than a click.
    fn command(&self, id: &str, title: Option<String>) -> Option<What> {
        let entry = self.registry.find::<Command>(id)?;
        if !webcyclone_core::is_action(&entry.value) || self.own.is_hidden(id) {
            return None;
        }
        let title = title.unwrap_or_else(|| {
            self.registry
                .text(entry.plugin.as_str(), &entry.value.title_key, "en")
        });
        let shortcuts = self.keymap.shortcuts(id);
        let mut of_one = shortcuts.iter().filter(|keys| keys.keystrokes().len() == 1);
        Some(What::Command {
            id: id.to_owned(),
            title,
            keys: of_one.next().cloned(),
            is_enabled: self.can(id) && webcyclone_core::is_available(&entry, self.context),
            is_on: self.marks.get(id).copied(),
        })
    }

    /// Whether the window has what a command of the program is about.
    fn can(&self, command: &str) -> bool {
        let has_project = matches!(self.of, Of::Project | Of::Waiting);
        match command {
            plugin::NEW_PROJECT
            | plugin::OPEN
            | plugin::OPEN_PROJECT
            | plugin::CLONE
            | plugin::RECENT_PROJECTS
            | plugin::SHOW_LOG
            | plugin::COLLECT_LOGS => true,
            // They are about another project.
            plugin::CLOSE_OTHERS | plugin::NEXT_PROJECT | plugin::PREVIOUS_PROJECT => {
                has_project && self.has_others
            }
            plugin::CLOSE_PROJECT | plugin::CLOSE_ALL => has_project,
            _ => self.of == Of::Project,
        }
    }

    fn of_window(&self, act: Act) -> What {
        let has_project = matches!(self.of, Of::Project | Of::Waiting);
        let (title, is_enabled) = match act {
            Act::FullScreen if self.is_full_screen => {
                (t!("menu.exit_full_screen"), self.of != Of::Nothing)
            }
            Act::FullScreen => (t!("menu.enter_full_screen"), self.of != Of::Nothing),
            Act::TabBar => (t!("menu.toggle_tab_bar"), has_project),
            // With one project there is nothing to merge.
            Act::MergeAll => (t!("menu.merge_all_windows"), has_project && self.has_others),
        };
        What::OfWindow {
            act,
            title: title.into_owned(),
            is_enabled,
        }
    }

    /// An item for each tool window, in the order of their names: it shows and hides the window as its button does.
    fn tool_windows(&self) -> Vec<What> {
        let mut windows = self.registry.all::<ToolWindow>();
        let name = |plugin: &str, key: &str| self.registry.text(plugin, key, "en");
        windows.sort_by_cached_key(|entry| {
            name(entry.plugin.as_str(), &entry.value.title_key).to_lowercase()
        });
        let items = windows.iter().filter_map(|entry| {
            let title = name(entry.plugin.as_str(), &entry.value.title_key);
            self.command(&entry.value.toggle_command, Some(title))
        });
        items.collect()
    }

    /// The quick lists in the order of the setting.
    fn quick_lists(&self) -> Vec<What> {
        let commands = self.registry.all::<Command>().into_iter();
        let lists = commands.filter(|entry| entry.value.id.starts_with(QUICK_LIST));
        lists
            .filter_map(|entry| self.command(&entry.value.id, None))
            .collect()
    }

    fn recent_projects(&self) -> Vec<What> {
        let shown = &self.recent[..self.recent.len().min(RECENT)];
        let titles = titles::titles(shown, self.names);
        let items = shown.iter().zip(titles).map(|(root, title)| What::Project {
            root: root.clone(),
            title,
        });
        items.collect()
    }
}
