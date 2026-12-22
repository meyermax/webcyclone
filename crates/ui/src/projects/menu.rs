//! The menu of the program on macOS (docs/decisions/0043): what the menus have besides the standard items the system and
//! Rune give (Services, Hide, Quit, Edit, Minimize) — Settings…, the projects in File, Zoom and the round of the
//! projects in Window —, as plain data that the tests read; [`super::native`] makes the items of the system from it.
//!
//! The menu is the one of the window in front. An item runs its command there; without a window in front the program
//! finds one ([`super::Program::run_without_window`]). The keys are the ones of the keymap in force, so an item shows
//! what the keys do, and the window hears a key before its menu does.

use rust_i18n::t;
use webcyclone_core::{Keymap, Keys};

use super::plugin;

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
    /// Zoom, which the window does itself.
    Zoom {
        title: String,
        is_enabled: bool,
    },
}

/// The id of Zoom.
pub const ZOOM: &str = "window.zoom";

/// The items of the menu while a window of this kind is in front.
pub fn items(of: Of, keymap: &Keymap) -> Vec<Item> {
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
    vec![
        // The settings window is over the window of a project put together.
        command(
            Place::Application,
            crate::plugin::OPEN_SETTINGS,
            t!("menu.settings").into_owned(),
            of == Of::Project,
        ),
        command(
            Place::File,
            plugin::OPEN_PROJECT,
            t!("commands.open_project").into_owned(),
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
        Item {
            place: Place::Window,
            what: What::Zoom {
                title: t!("menu.zoom").into_owned(),
                is_enabled: of != Of::Nothing,
            },
        },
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
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(of: Of) -> Vec<&'static str> {
        let items = items(of, &Keymap::default());
        let commands = items.into_iter().filter_map(|item| match item.what {
            What::Command { id, is_enabled, .. } if is_enabled => Some(id),
            What::Zoom { is_enabled, .. } if is_enabled => Some(ZOOM),
            _ => None,
        });
        commands.collect()
    }

    /// UI-8 (docs/decisions/0043, 0044): Open Project… and Recent Projects work in every window and without one; the
    /// commands of a project need one, and a project that waits is one; the settings need a project put together.
    #[test]
    fn rs3_ui8_the_menu_has_what_can_be_done_in_the_window_in_front() {
        let of_projects = [
            plugin::OPEN_PROJECT,
            plugin::RECENT_PROJECTS,
            plugin::CLOSE_PROJECT,
            ZOOM,
            plugin::NEXT_PROJECT,
            plugin::PREVIOUS_PROJECT,
        ];
        let mut all = vec![crate::plugin::OPEN_SETTINGS];
        all.extend(of_projects);
        assert_eq!(enabled(Of::Project), all);
        assert_eq!(enabled(Of::Waiting), of_projects);
        let always = [plugin::OPEN_PROJECT, plugin::RECENT_PROJECTS];
        assert_eq!(enabled(Of::Welcome), [always[0], always[1], ZOOM]);
        assert_eq!(enabled(Of::Nothing), always);
    }
}
