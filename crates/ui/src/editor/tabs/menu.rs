//! The menu of the right button on a tab (ED-02, ED-03, ED-04): what closes with it, the paths of its file, the last closed
//! tab, and what can be done with the file. It is about the tab under the pointer, which does not come to the front for it.
//!
//! An item that would do nothing is not here: Close Tabs to the Left of the first tab, the commands of a plugin the program
//! is built without. The menu is drawn by the window ([`super::overlay`]), as the one of a tool window.

use std::path::Path;

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::commands::{Argument, Command};

use super::{
    popup::{Item, Popup},
    strip::Group,
};
use crate::{
    editor::{
        ask_to_close,
        body::text_key,
        closing::{close_together, together},
        files::REVEAL_FILE,
        history,
        parts::tabs as part,
        plugin, take_focus,
    },
    navigation,
    tool_windows::shown_keys,
    window::State,
};

/// Commands of the plugins of the build; one that is not there has no item.
const RENAME: &str = "project-tree.rename";
const NEW_TERMINAL: &str = "terminal.new-tab-in-directory";

/// What an item of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Close,
    CloseTogether(Group),
    CopyPath,
    CopyPathFromProjectRoot,
    ReopenClosedTab,
    RenameFile,
    RevealInFinder,
    OpenInTerminal,
}

/// The items in the order of WebStorm, a line between two groups.
const GROUPS: [&[Act]; 5] = [
    &[
        Act::Close,
        Act::CloseTogether(Group::Others),
        Act::CloseTogether(Group::All),
        Act::CloseTogether(Group::Unmodified),
        Act::CloseTogether(Group::ToTheLeft),
        Act::CloseTogether(Group::ToTheRight),
    ],
    &[Act::CopyPath, Act::CopyPathFromProjectRoot],
    &[Act::ReopenClosedTab],
    &[Act::RenameFile],
    &[Act::RevealInFinder, Act::OpenInTerminal],
];

/// The menu while it is open.
pub struct Open {
    pub popup: Popup<Act>,
    /// The tab it is about.
    pub of: u64,
    /// Where the pointer was, in the points of the window.
    pub at: (f32, f32),
    /// What had the focus; `None`: the tab in front, or nothing.
    return_to: Option<String>,
}

impl Act {
    /// The key of its element after `tab-menu-`, and the command whose keys it shows.
    fn names(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Close => ("close", Some(plugin::CLOSE_TAB)),
            Self::CloseTogether(group) => match group {
                Group::All => ("close-all", Some(part::CLOSE_ALL_TABS)),
                Group::AllButPinned => ("close-all-but-pinned", None),
                Group::Others => ("close-others", Some(plugin::CLOSE_OTHER_TABS)),
                Group::ToTheLeft => ("close-left", Some(part::CLOSE_TABS_TO_THE_LEFT)),
                Group::ToTheRight => ("close-right", Some(part::CLOSE_TABS_TO_THE_RIGHT)),
                Group::Unmodified => ("close-unmodified", Some(part::CLOSE_UNMODIFIED_TABS)),
                Group::ReadOnly => ("close-read-only", None),
            },
            Self::CopyPath => ("copy-path", None),
            Self::CopyPathFromProjectRoot => ("copy-relative-path", None),
            Self::ReopenClosedTab => ("reopen", Some(navigation::REOPEN_CLOSED_TAB)),
            Self::RenameFile => ("rename", None),
            Self::RevealInFinder => ("reveal", None),
            Self::OpenInTerminal => ("terminal", None),
        }
    }

    fn title(self) -> String {
        let title = match self {
            Self::Close => t!("editor.tab.menu.close"),
            Self::CloseTogether(group) => match group {
                Group::All => t!("editor.tab.commands.close_all"),
                Group::AllButPinned => t!("editor.tab.commands.close_all_but_pinned"),
                Group::Others => t!("editor.commands.close_other_tabs"),
                Group::ToTheLeft => t!("editor.tab.commands.close_to_the_left"),
                Group::ToTheRight => t!("editor.tab.commands.close_to_the_right"),
                Group::Unmodified => t!("editor.tab.commands.close_unmodified"),
                Group::ReadOnly => t!("editor.tab.commands.close_read_only"),
            },
            Self::CopyPath => t!("editor.tab.menu.copy_path"),
            Self::CopyPathFromProjectRoot => t!("editor.tab.menu.copy_path_from_project_root"),
            Self::ReopenClosedTab => t!("commands.reopen_closed_tab"),
            Self::RenameFile => t!("editor.tab.menu.rename_file"),
            Self::RevealInFinder => t!("editor.tab.menu.reveal_in_finder"),
            Self::OpenInTerminal => t!("editor.tab.menu.open_in_terminal"),
        };
        title.into_owned()
    }

    /// Whether the menu of the tab has it.
    fn is_for(self, s: &State, of: u64) -> bool {
        // A native view, such as a difference, has no file.
        let file = s.editor.tab(of);
        let in_the_project = file.is_some_and(|tab| !Path::new(&tab.name).is_absolute());
        match self {
            Self::Close | Self::CloseTogether(Group::All) | Self::ReopenClosedTab => true,
            Self::CloseTogether(group) => !together(&s.editor, group, Some(of)).is_empty(),
            Self::CopyPath => file.is_some(),
            Self::CopyPathFromProjectRoot | Self::RevealInFinder => in_the_project,
            Self::RenameFile => in_the_project && has_command(s, RENAME),
            Self::OpenInTerminal => in_the_project && has_command(s, NEW_TERMINAL),
        }
    }

    /// Nothing can be done with a file that is gone from the disk.
    fn needs_the_file(self) -> bool {
        matches!(self, Self::RenameFile | Self::RevealInFinder)
    }

    fn item(self, s: &State, of: u64) -> Item<Self> {
        let (name, command) = self.names();
        let keymap = s.project.as_ref().map(|project| project.keymap.keymap());
        let is_gone = s.editor.tab(of).is_some_and(|tab| tab.is_deleted());
        Item {
            what: self,
            name,
            title: self.title(),
            keys: keymap
                .zip(command)
                .and_then(|(keymap, command)| keymap.shortcuts(command).first().map(shown_keys)),
            is_available: !(is_gone && self.needs_the_file()),
        }
    }
}

fn has_command(s: &State, command: &str) -> bool {
    s.project.as_ref().is_some_and(|project| {
        let registry = project.runner.catalog().registry();
        registry.find::<Command>(command).is_some()
    })
}

/// The right button on a tab: its menu opens at the pointer.
pub fn open(s: &mut State, of: u64, at: (f32, f32), tx: &mut Tx) {
    let groups = GROUPS.iter().map(|group| {
        let acts = group.iter().filter(|act| act.is_for(s, of));
        acts.map(|act| act.item(s, of)).collect()
    });
    let popup = Popup::menu(groups.collect());
    let front = s.editor.front.map(text_key);
    let focused = tx.focused().map(str::to_owned);
    let return_to = focused.filter(|key| front.as_ref() != Some(key));
    s.editor.parts.tabs.open = popup.map(|popup| Open {
        popup,
        of,
        at,
        return_to,
    });
}

/// Nothing was chosen: the focus goes back where it was.
pub fn close(s: &mut State, tx: &mut Tx) {
    if let Some(open) = s.editor.parts.tabs.open.take() {
        give_the_focus_back(s, open.return_to, tx);
    }
}

fn give_the_focus_back(s: &mut State, to: Option<String>, tx: &mut Tx) {
    match to {
        Some(key) => tx.return_focus(key, false),
        None if take_focus(&mut s.editor) => {}
        None => s.editor.focus_the_view = s.editor.front_view().is_some(),
    }
}

/// An item was chosen.
pub fn choose(s: &mut State, act: Act, tx: &mut Tx) {
    let Some(open) = s.editor.parts.tabs.open.take() else {
        return;
    };
    let of = open.of;
    let front = s.editor.front;
    let file = s.editor.tab(of);
    let (name, path) = file
        .map(|tab| (tab.name.clone(), tab.file.display().to_string()))
        .unwrap_or_default();
    match act {
        Act::Close => ask_to_close(&mut s.editor, of),
        Act::CloseTogether(group) => close_together(&mut s.editor, group, Some(of)),
        Act::CopyPath => tx.copy(path),
        Act::CopyPathFromProjectRoot => tx.copy(name.clone()),
        Act::ReopenClosedTab => {
            if let Err(error) = history::reopen_closed_tab(&mut s.editor)
                && let Some(project) = &s.project
            {
                project.messages.command_refused(error);
            }
        }
        Act::RenameFile | Act::RevealInFinder | Act::OpenInTerminal => {}
    }
    // A tab that came to the front or that is asked about has the focus already.
    if s.editor.front == front && s.editor.closing.is_none() {
        give_the_focus_back(s, open.return_to, tx);
    }
    // What these ask or show takes the focus after that.
    let directory = name.rsplit_once('/').map_or("", |(directory, _)| directory);
    let (command, argument) = match act {
        Act::RenameFile => (RENAME, Argument::new("element", name.clone())),
        Act::RevealInFinder => (REVEAL_FILE, Argument::new(plugin::PATH, name.clone())),
        Act::OpenInTerminal => (NEW_TERMINAL, Argument::new("directory", directory)),
        _ => return,
    };
    if let Some(project) = &s.project {
        project.runner.run_with(command, vec![argument]);
    }
}
