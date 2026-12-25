//! How the tool window Find shows its places (N32, docs/decisions/0182): by what they are grouped, and which of them are
//! there. Every switch is a setting with a command that turns it: the same for all the tabs and in the next run.

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        manifest::Contribution,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use super::view::OPTIONS;
use crate::{
    editor::{
        code_view::menu::{self, Act, Item, Line, Menu, Place},
        language::windows::FIND_WINDOW,
    },
    window::State,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    UsageType,
    Tests,
    Module,
    FlattenModules,
    Directory,
    DirectoryStructure,
    FileStructure,
    MergeLines,
    Reads,
    Writes,
    Imports,
    Generated,
    /// What is in the strings and in the comments.
    Texts,
}

impl Switch {
    pub const ALL: [Self; 13] = [
        Self::UsageType,
        Self::Tests,
        Self::Module,
        Self::FlattenModules,
        Self::Directory,
        Self::DirectoryStructure,
        Self::FileStructure,
        Self::MergeLines,
        Self::Reads,
        Self::Writes,
        Self::Imports,
        Self::Generated,
        Self::Texts,
    ];
    /// The ones that leave places out while they are off.
    const SHOWS: [Self; 5] = [
        Self::Reads,
        Self::Writes,
        Self::Imports,
        Self::Generated,
        Self::Texts,
    ];

    /// The setting, the command that turns it, and the end of the keys of the texts of both.
    const fn names(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::UsageType => (
                "editor.usages-by-type",
                "editor.find-group-by-usage-type",
                "editor.find.window_group_by_usage_type",
            ),
            Self::Tests => (
                "editor.usages-by-tests",
                "editor.find-group-by-tests",
                "editor.find.window_group_by_tests",
            ),
            Self::Module => (
                "editor.usages-by-module",
                "editor.find-group-by-module",
                "editor.find.window_group_by_module",
            ),
            Self::FlattenModules => (
                "editor.usages-flatten-modules",
                "editor.find-flatten-modules",
                "editor.find.window_flatten_modules",
            ),
            Self::Directory => (
                "editor.usages-by-directory",
                "editor.find-group-by-directory",
                "editor.find.window_group_by_directory",
            ),
            Self::DirectoryStructure => (
                "editor.usages-by-directory-structure",
                "editor.find-group-by-directory-structure",
                "editor.find.window_group_by_directory_structure",
            ),
            Self::FileStructure => (
                "editor.usages-by-file-structure",
                "editor.find-group-by-file-structure",
                "editor.find.window_group_by_file_structure",
            ),
            Self::MergeLines => (
                "editor.usages-merge-lines",
                "editor.find-merge-lines",
                "editor.find.window_merge_lines",
            ),
            Self::Reads => (
                "editor.usages-show-reads",
                "editor.find-show-reads",
                "editor.find.window_show_reads",
            ),
            Self::Writes => (
                "editor.usages-show-writes",
                "editor.find-show-writes",
                "editor.find.window_show_writes",
            ),
            Self::Imports => (
                "editor.usages-show-imports",
                "editor.find-show-imports",
                "editor.find.window_show_imports",
            ),
            Self::Generated => (
                "editor.usages-show-generated",
                "editor.find-show-generated",
                "editor.find.window_show_generated",
            ),
            Self::Texts => (
                "editor.usages-show-texts",
                "editor.find-show-texts",
                "editor.find.window_show_texts",
            ),
        }
    }

    pub fn setting(self) -> &'static str {
        self.names().0
    }

    pub fn command(self) -> &'static str {
        self.names().1
    }

    /// The key of the title of the command; the setting is described by it too.
    pub fn title_key(self) -> &'static str {
        self.names().2
    }

    /// The command that turns the setting, for the menu.
    pub fn command_of(setting: &str) -> Option<&'static str> {
        let switch = Self::ALL.into_iter().find(|it| it.setting() == setting)?;
        Some(switch.command())
    }

    /// Whether it is on at first: everything is there, by files, a line once.
    fn is_on_at_first(self) -> bool {
        self == Self::MergeLines || Self::SHOWS.contains(&self)
    }

    /// Its line in the menu.
    fn title(self) -> String {
        match self {
            Self::UsageType => t!("find_window.by_usage_type"),
            Self::Tests => t!("find_window.by_tests"),
            Self::Module => t!("find_window.by_module"),
            Self::FlattenModules => t!("find_window.flatten_modules"),
            Self::Directory => t!("find_window.by_directory"),
            Self::DirectoryStructure => t!("find_window.by_directory_structure"),
            Self::FileStructure => t!("find_window.by_file_structure"),
            Self::MergeLines => t!("find_window.merge_lines"),
            Self::Reads => t!("find_window.show_reads"),
            Self::Writes => t!("find_window.show_writes"),
            Self::Imports => t!("find_window.show_imports"),
            Self::Generated => t!("find_window.show_generated"),
            Self::Texts => t!("find_window.show_texts"),
        }
        .into_owned()
    }

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// The settings of the switches.
pub fn settings() -> impl Iterator<Item = Contribution> {
    Switch::ALL.into_iter().map(|switch| {
        Setting {
            key: switch.setting().into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(switch.is_on_at_first()),
            description_key: switch.title_key().into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    })
}

/// The switches that are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shows(u16);

impl Default for Shows {
    fn default() -> Self {
        let first = Switch::ALL.into_iter().filter(|it| it.is_on_at_first());
        Self(first.fold(0, |bits, switch| bits | switch.bit()))
    }
}

impl Shows {
    pub fn read(settings: &SettingsStore) -> Self {
        let on = Switch::ALL.into_iter().filter(|switch| {
            let value = settings.get(switch.setting().into());
            matches!(value, Ok(Value::Boolean(true)))
        });
        Self(on.fold(0, |bits, switch| bits | switch.bit()))
    }

    pub fn has(self, switch: Switch) -> bool {
        self.0 & switch.bit() != 0
    }

    pub fn with(self, switch: Switch, is_on: bool) -> Self {
        match is_on {
            true => Self(self.0 | switch.bit()),
            false => Self(self.0 & !switch.bit()),
        }
    }

    /// Whether some places are left out by what the code says of them.
    pub fn leaves_some_out(self) -> bool {
        Switch::SHOWS.into_iter().any(|switch| !self.has(switch))
    }

    /// Whether the texts of the files have to be read for the rows.
    pub fn needs_the_code(self) -> bool {
        self.has(Switch::UsageType) || self.has(Switch::FileStructure) || self.leaves_some_out()
    }
}

/// Turns a switch by its command. Whether it is one. The rows follow the settings in the next frame.
pub(super) fn turn(s: &mut State, command: &str) -> bool {
    let found = Switch::ALL.into_iter().find(|it| it.command() == command);
    if let Some(switch) = found {
        crate::editor::code_view::settings::toggle(s, switch.setting());
    }
    found.is_some()
}

/// The menu under the button with the funnel.
pub(super) fn open_menu(s: &mut State, tx: &mut Tx) {
    let Some(shows) = s.project.as_ref().map(|it| Shows::read(&it.settings)) else {
        return;
    };
    let line = |switch: Switch| {
        let is_on = shows.has(switch);
        Line::Item(Item {
            title: switch.title(),
            is_checked: is_on,
            act: Act::Set(switch.setting(), Value::Boolean(!is_on)),
        })
    };
    let (shown, groups): (Vec<_>, Vec<_>) = Switch::ALL
        .into_iter()
        .partition(|switch| Switch::SHOWS.contains(switch));
    let mut lines = vec![Line::Title(t!("find_window.group_by").into_owned())];
    lines.extend(groups.into_iter().map(line));
    lines.push(Line::Separator);
    lines.push(Line::Title(t!("find_window.show").into_owned()));
    lines.extend(shown.into_iter().map(line));
    let under = Place::Under(OPTIONS.to_owned());
    menu::open_of_window(s, FIND_WINDOW, Menu::new(under, lines), tx);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N32: at first all the places are there by their files, and no text has to be read for that.
    #[test]
    fn n32_nothing_is_left_out_at_first() {
        let shows = Shows::default();
        assert!(!shows.leaves_some_out() && !shows.needs_the_code());
        assert!(shows.has(Switch::MergeLines) && !shows.has(Switch::Directory));
        let without = shows.with(Switch::Reads, false);
        assert!(without.leaves_some_out() && without.needs_the_code());
        assert_eq!(without.with(Switch::Reads, true), shows);
        assert!(shows.with(Switch::FileStructure, true).needs_the_code());
        assert!(!shows.with(Switch::Module, true).needs_the_code());
    }

    /// N32: every switch has a setting and a command of its own.
    #[test]
    fn n32_the_names_of_the_switches() {
        for switch in Switch::ALL {
            let (setting, command, title) = switch.names();
            let same = Switch::ALL.into_iter().filter(|other| {
                let names = other.names();
                names.0 == setting || names.1 == command || names.2 == title
            });
            assert_eq!(same.count(), 1, "{switch:?}");
            assert_eq!(Switch::command_of(setting), Some(command));
        }
    }
}
