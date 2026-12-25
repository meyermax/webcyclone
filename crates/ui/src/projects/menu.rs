//! The menu of the program on macOS (docs/decisions/0043): what the menus have besides the standard items the system and
//! Rune give (Services, Hide, Quit, Edit, Minimize, Zoom) — Settings…, the projects in File, the round of the projects,
//! the full screen and the tabs in Window —, as plain data that the tests read; [`super::native`] makes the items of the system from it.
//!
//! The menu is the one of the window in front. An item runs its command there; without a window in front the program
//! finds one ([`super::Program::run_without_window`]). The keys are the ones of the keymap in force, so an item shows
//! what the keys do, and the window hears a key before its menu does.
//!
//! The system puts Enter Full Screen and its items of the tabs into a menu that is there when the program has started.
//! Rune makes the menu later, so here are the ones a window of Rune can do (docs/decisions/0173).

use rust_i18n::t;
use webcyclone_core::{Keymap, Keys};

use super::plugin;
use crate::editor::parts::tabs::SHOW_HIDDEN_TABS;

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

/// Where an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The menu of the application, first.
    Application,
    File,
    Window,
}

/// An item: a line, or a command with its title.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub place: Place,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Line,
    Command {
        id: &'static str,
        title: String,
        /// The strongest keys of the command that the menu can show: one keystroke.
        keys: Option<Keys>,
        is_enabled: bool,
    },
    /// What the window does itself.
    OfWindow {
        act: Act,
        title: String,
        is_enabled: bool,
    },
}

/// What a window does itself, without a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Into the full screen, or out of it.
    FullScreen,
    /// Every window of a project becomes a tab of this one.
    MergeAll,
}

impl Act {
    /// The id of its item.
    pub fn id(self) -> &'static str {
        match self {
            Self::FullScreen => "window.full-screen",
            Self::MergeAll => "window.merge-all",
        }
    }
}

/// The items of the menu while a window of this kind is in front, which fills the screen or not.
pub fn items(of: Of, is_full_screen: bool, keymap: &Keymap) -> Vec<Item> {
    let has_project = matches!(of, Of::Project | Of::Waiting);
    let command = |place, id: &'static str, title: String, is_enabled| Item {
        place,
        what: What::Command {
            id,
            title,
            keys: keymap
                .shortcuts(id)
                .iter()
                .find(|keys| keys.keystrokes().len() == 1)
                .cloned(),
            is_enabled,
        },
    };
    let line = |place| Item {
        place,
        what: What::Line,
    };
    let of_window = |act, title: String, is_enabled| Item {
        place: Place::Window,
        what: What::OfWindow {
            act,
            title,
            is_enabled,
        },
    };
    let full_screen = match is_full_screen {
        true => t!("menu.exit_full_screen"),
        false => t!("menu.enter_full_screen"),
    };
    vec![
        // The settings window is over the window of a project put together.
        command(
            Place::Application,
            crate::plugin::OPEN_SETTINGS,
            t!("menu.settings").into_owned(),
            of == Of::Project,
        ),
        // Its answer is a card of the window of a project.
        command(
            Place::Application,
            plugin::CREATE_LAUNCHER,
            t!("menu.create_launcher").into_owned(),
            of == Of::Project,
        ),
        command(
            Place::File,
            crate::scratches::NEW,
            t!("scratches.commands.new").into_owned(),
            of == Of::Project,
        ),
        command(
            Place::File,
            plugin::OPEN,
            t!("commands.open").into_owned(),
            true,
        ),
        command(
            Place::File,
            plugin::OPEN_PROJECT,
            t!("commands.open_project").into_owned(),
            true,
        ),
        command(
            Place::File,
            plugin::CLONE,
            t!("commands.clone_repository").into_owned(),
            true,
        ),
        command(
            Place::File,
            plugin::RECENT_PROJECTS,
            t!("commands.recent_projects").into_owned(),
            true,
        ),
        line(Place::File),
        command(
            Place::File,
            plugin::CLOSE_PROJECT,
            t!("commands.close_project").into_owned(),
            has_project,
        ),
        line(Place::Window),
        command(
            Place::Window,
            plugin::NEXT_PROJECT,
            t!("commands.next_project").into_owned(),
            has_project,
        ),
        command(
            Place::Window,
            plugin::PREVIOUS_PROJECT,
            t!("commands.previous_project").into_owned(),
            has_project,
        ),
        line(Place::Window),
        command(
            Place::Window,
            SHOW_HIDDEN_TABS,
            t!("editor.tab.commands.show_hidden").into_owned(),
            of == Of::Project,
        ),
        line(Place::Window),
        of_window(Act::FullScreen, full_screen.into_owned(), of != Of::Nothing),
        of_window(
            Act::MergeAll,
            t!("menu.merge_all_windows").into_owned(),
            has_project,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(of: Of) -> Vec<&'static str> {
        let items = items(of, false, &Keymap::default());
        let commands = items.into_iter().filter_map(|item| match item.what {
            What::Command { id, is_enabled, .. } if is_enabled => Some(id),
            What::OfWindow {
                act, is_enabled, ..
            } if is_enabled => Some(act.id()),
            _ => None,
        });
        commands.collect()
    }

    /// UI-8 (docs/decisions/0043, 0044): Open Project… and Recent Projects work in every window and without one; the
    /// commands of a project need one, and a project that waits is one; the settings need a project put together.
    #[test]
    fn rs3_ui8_the_menu_has_what_can_be_done_in_the_window_in_front() {
        let of_projects = [
            plugin::OPEN,
            plugin::OPEN_PROJECT,
            plugin::CLONE,
            plugin::RECENT_PROJECTS,
            plugin::CLOSE_PROJECT,
            plugin::NEXT_PROJECT,
            plugin::PREVIOUS_PROJECT,
            Act::FullScreen.id(),
            Act::MergeAll.id(),
        ];
        let mut all = vec![
            crate::plugin::OPEN_SETTINGS,
            plugin::CREATE_LAUNCHER,
            crate::scratches::NEW,
        ];
        all.extend(of_projects);
        all.insert(10, SHOW_HIDDEN_TABS);
        assert_eq!(enabled(Of::Project), all);
        assert_eq!(enabled(Of::Waiting), of_projects);
        let always = [
            plugin::OPEN,
            plugin::OPEN_PROJECT,
            plugin::CLONE,
            plugin::RECENT_PROJECTS,
        ];
        let of_welcome = [&always[..], &[Act::FullScreen.id()]].concat();
        assert_eq!(enabled(Of::Welcome), of_welcome);
        assert_eq!(enabled(Of::Nothing), always);
    }

    /// RS-12, UI-8: Rune puts Zoom into the menu Window itself, so the program has none; the item of the full screen says
    /// what it does now.
    #[test]
    fn rs12_ui8_the_menu_window_has_no_second_zoom_and_says_what_the_full_screen_does() {
        let titles = |is_full_screen| -> Vec<String> {
            let items = items(Of::Project, is_full_screen, &Keymap::default());
            let of_window = items.into_iter().filter(|it| it.place == Place::Window);
            let titles = of_window.filter_map(|item| match item.what {
                What::Command { title, .. } | What::OfWindow { title, .. } => Some(title),
                What::Line => None,
            });
            titles.collect()
        };
        let with = |full_screen| {
            let of_projects = ["Next Project", "Previous Project"];
            let others = ["Show Hidden Tabs", full_screen, "Merge All Windows"];
            [&of_projects[..], &others].concat()
        };
        assert_eq!(titles(false), with("Enter Full Screen"));
        assert_eq!(titles(true), with("Exit Full Screen"));
    }
}
