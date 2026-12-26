//! The menu of the right button on a tab (ED-02, ED-03, ED-04): what closes with it, the paths of its file, the last closed
//! tab, and what can be done with the file. It is about the tab under the pointer, which does not come to the front for it.
//!
//! An item that would do nothing is not here: Close Tabs to the Left of the first tab, the commands of a plugin the program
//! is built without. The menu is one of the window ([`crate::menus`]) with its submenus. The list of the tabs that did not
//! fit ([`super::room`]) opens, closes and is chosen from the same way.

use std::path::Path;

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::commands::{Argument, Command};

use super::{
    overlay, pins,
    popup::{Item, Popup},
    preview,
    room::Bar,
    strip::Group,
    titles,
};
use crate::{
    editor::{
        ask_to_close,
        body::text_key,
        bring_to_front,
        closing::{close_together, together},
        files::REVEAL_FILE,
        history,
        menu::{
            git,
            open_in::{self, NEW_TERMINAL},
        },
        parts::tabs as part,
        plugin,
        splits::commands as splits,
        take_focus,
    },
    menus::{
        self, Line, Place,
        model::{Added, Theme, arranged},
        view::{Names, Whose},
    },
    navigation,
    plugin::{SPLIT_AND_MOVE_DOWN, SPLIT_AND_MOVE_RIGHT},
    tool_windows::shown_keys,
    window::State,
};

/// A command of a plugin of the build; one that is not there has no item.
const RENAME: &str = "project-tree.rename";

/// What an item of a list does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Close,
    CloseTogether(Group),
    CopyPath,
    CopyPathFromProjectRoot,
    /// The splits of the editors with this tab (E26).
    Split(Split),
    Pin,
    Unpin,
    /// The preview stays.
    KeepOpen,
    ReopenClosedTab,
    RenameFile,
    RevealInFinder,
    OpenInTerminal,
    /// A command of [`open_in`], about the file of the tab (U35).
    OpenIn(&'static str),
    /// A command of Git ▸ about the file of the tab (G4, docs/decisions/0196): the plugin says which there are.
    Git(&'static str),
    /// Of the list of the tabs out of sight: the tab comes to the front.
    Show(u64),
}

/// What the menu does with the splits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Right,
    MoveRight,
    Down,
    MoveDown,
    Unsplit,
}

/// The items of the menu in the order of WebStorm, a line between two groups.
const GROUPS: [&[Act]; 7] = [
    &[
        Act::Close,
        Act::CloseTogether(Group::Others),
        Act::CloseTogether(Group::All),
        Act::CloseTogether(Group::Unmodified),
        Act::CloseTogether(Group::AllButPinned),
        Act::CloseTogether(Group::ReadOnly),
        Act::CloseTogether(Group::ToTheLeft),
        Act::CloseTogether(Group::ToTheRight),
    ],
    &[Act::CopyPath, Act::CopyPathFromProjectRoot],
    &[
        Act::Split(Split::Right),
        Act::Split(Split::MoveRight),
        Act::Split(Split::Down),
        Act::Split(Split::MoveDown),
        Act::Split(Split::Unsplit),
    ],
    &[Act::Pin, Act::Unpin, Act::KeepOpen],
    &[Act::ReopenClosedTab],
    &[Act::RenameFile],
    &[
        Act::RevealInFinder,
        Act::OpenIn(open_in::ASSOCIATED),
        Act::OpenIn(open_in::BROWSER),
        Act::OpenInTerminal,
        Act::OpenIn(open_in::FILE_PATH),
        Act::OpenIn(open_in::HOSTING),
    ],
];

/// The submenus, by the names of the items.
static THEMES: [Theme; 3] = [
    Theme {
        name: "copy-path",
        commands: &["copy-path", "copy-relative-path"],
    },
    Theme {
        name: "open-in",
        commands: &[
            "reveal",
            "terminal",
            open_in::ASSOCIATED,
            open_in::BROWSER,
            open_in::FILE_PATH,
            open_in::HOSTING,
        ],
    },
    Theme {
        name: git::NAME,
        commands: &git::COMMANDS,
    },
];

/// What the line of a submenu says.
fn title_of(theme: &Theme) -> String {
    let title = match theme.name {
        "copy-path" => t!("menus.themes.copy_path"),
        "open-in" => t!("menus.themes.open_in"),
        git::NAME => t!("menus.themes.git"),
        name => name.into(),
    };
    title.into_owned()
}

/// The menu of a tab for the ones that draw it and give it the keys.
pub(super) const WHOSE: Whose = Whose {
    open: |s| match &mut s.editor.parts.tabs.open.as_mut()?.shown {
        Shown::Menu(menu) => Some(menu),
        Shown::List(_) => None,
    },
    choose: |s, name, tx| {
        if let Some(act) = Act::named(name) {
            choose(s, act, tx);
        }
    },
    close,
    names: |_| Names {
        menu: overlay::MENU.into(),
        submenu: overlay::SUBMENU.into(),
        item: overlay::item_key(""),
        theme: overlay::submenu_key(""),
    },
    is_modal: true,
};

/// What the open list is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About {
    /// The menu of a tab, at the pointer, in the points of the window.
    Tab { id: u64, at: (f32, f32) },
    /// The tabs of a bar that are out of sight, under its button.
    Bar(Bar),
}

/// What is open over the bar.
pub enum Shown {
    /// The menu of a tab.
    Menu(menus::view::Open),
    /// The tabs out of sight.
    List(Popup<Act>),
}

/// A list while it is open.
pub struct Open {
    pub shown: Shown,
    pub about: About,
    /// What had the focus; `None`: the tab in front, or nothing.
    return_to: Option<String>,
}

impl Act {
    /// The item of the menu with this name. Pin Tab and Unpin Tab share one and do the same.
    fn named(name: &str) -> Option<Self> {
        let mut acts = GROUPS.iter().copied().flatten().copied();
        let act = acts.find(|act| act.names().0 == name);
        act.or_else(|| git::command(name).map(Self::Git))
    }

    /// The key of its element after `tab-menu-`, and the command whose keys it shows.
    fn names(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Close => ("close", Some(plugin::CLOSE_TAB)),
            Self::CloseTogether(group) => match group {
                Group::All => ("close-all", Some(part::CLOSE_ALL_TABS)),
                Group::AllButPinned => ("close-all-but-pinned", Some(pins::CLOSE_ALL_BUT_PINNED)),
                Group::Others => ("close-others", Some(plugin::CLOSE_OTHER_TABS)),
                Group::ToTheLeft => ("close-left", Some(part::CLOSE_TABS_TO_THE_LEFT)),
                Group::ToTheRight => ("close-right", Some(part::CLOSE_TABS_TO_THE_RIGHT)),
                Group::Unmodified => ("close-unmodified", Some(part::CLOSE_UNMODIFIED_TABS)),
                Group::ReadOnly => ("close-read-only", Some(part::CLOSE_READ_ONLY_TABS)),
            },
            Self::Split(split) => (split.name(), Some(split.command())),
            Self::Pin | Self::Unpin => ("pin", Some(pins::PIN)),
            Self::KeepOpen => ("keep-open", Some(preview::KEEP)),
            Self::CopyPath => ("copy-path", None),
            Self::CopyPathFromProjectRoot => ("copy-relative-path", None),
            Self::ReopenClosedTab => ("reopen", Some(navigation::REOPEN_CLOSED_TAB)),
            Self::RenameFile => ("rename", None),
            Self::RevealInFinder => ("reveal", None),
            Self::OpenInTerminal => ("terminal", None),
            Self::OpenIn(command) | Self::Git(command) => (command, Some(command)),
            Self::Show(_) => ("show", None),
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
            Self::Split(split) => match split {
                Split::Right => t!("editor.splits.commands.split_right"),
                Split::MoveRight => t!("commands.split_and_move_right"),
                Split::Down => t!("editor.splits.commands.split_down"),
                Split::MoveDown => t!("commands.split_and_move_down"),
                Split::Unsplit => t!("editor.splits.commands.unsplit"),
            },
            Self::Pin => t!("editor.tab.menu.pin"),
            Self::Unpin => t!("editor.tab.menu.unpin"),
            Self::KeepOpen => t!("editor.tab.commands.keep_open"),
            Self::CopyPath => t!("editor.tab.menu.copy_path"),
            Self::CopyPathFromProjectRoot => t!("editor.tab.menu.copy_path_from_project_root"),
            Self::ReopenClosedTab => t!("commands.reopen_closed_tab"),
            Self::RenameFile => t!("editor.tab.menu.rename_file"),
            Self::RevealInFinder => t!("editor.tab.menu.reveal_in_finder"),
            Self::OpenInTerminal => t!("editor.tab.menu.open_in_terminal"),
            Self::OpenIn(open_in::ASSOCIATED) => t!("editor.menu.commands.open_in_associated"),
            Self::OpenIn(open_in::BROWSER) => t!("editor.menu.commands.open_in_browser"),
            Self::OpenIn(open_in::FILE_PATH) => t!("editor.menu.commands.open_file_path"),
            Self::OpenIn(_) => t!("editor.menu.commands.open_on_hosting"),
            // Its title is the name of the tab, the ones of Git ▸ are the plugin's.
            Self::Show(_) | Self::Git(_) => t!("editor.tab.commands.show_hidden"),
        };
        title.into_owned()
    }

    /// Whether the menu of the tab has it.
    fn is_for(self, s: &State, of: u64) -> bool {
        // A native view, such as a difference, has no file.
        let file = s.editor.tab(of);
        let in_the_project = file.is_some_and(|tab| !Path::new(&tab.name).is_absolute());
        let layout = s.editor.parts.splits.layout();
        let group = layout.group_of(of).and_then(|id| layout.group(id));
        match self {
            Self::Close | Self::CloseTogether(Group::All) | Self::ReopenClosedTab => true,
            // Without a pinned tab it is Close All Tabs.
            Self::CloseTogether(Group::AllButPinned) => group.is_some_and(|group| {
                let mut tabs = group.tabs().iter();
                tabs.any(|tab| group.strip().is_pinned(*tab))
                    && !together(&s.editor, Group::AllButPinned, Some(of)).is_empty()
            }),
            Self::CloseTogether(group) => !together(&s.editor, group, Some(of)).is_empty(),
            Self::Split(Split::Right | Split::Down) => true,
            // The only tab of a split stays where it is.
            Self::Split(Split::MoveRight | Split::MoveDown) => {
                group.is_some_and(|group| group.tabs().len() > 1)
            }
            Self::Split(Split::Unsplit) => layout.is_split(),
            Self::Pin => !s.editor.parts.splits.is_pinned(of),
            Self::Unpin => s.editor.parts.splits.is_pinned(of),
            Self::KeepOpen => group.is_some_and(|group| group.strip().preview() == Some(of)),
            Self::CopyPath => file.is_some(),
            Self::CopyPathFromProjectRoot | Self::RevealInFinder => in_the_project,
            Self::RenameFile => in_the_project && has_command(s, RENAME),
            Self::OpenInTerminal => in_the_project && has_command(s, NEW_TERMINAL),
            Self::OpenIn(command) => {
                file.is_some_and(|tab| open_in::is_shown(s, command, &tab.name))
            }
            Self::Show(_) | Self::Git(_) => false,
        }
    }

    /// Nothing can be done with a file that is gone from the disk.
    fn needs_the_file(self) -> bool {
        matches!(
            self,
            Self::RenameFile | Self::RevealInFinder | Self::OpenIn(_)
        )
    }

    fn item(self, s: &State, of: u64) -> menus::Item {
        let (name, command) = self.names();
        let keymap = s.project.as_ref().map(|project| project.keymap.keymap());
        let is_gone = s.editor.tab(of).is_some_and(|tab| tab.is_deleted());
        menus::Item {
            keys: keymap
                .zip(command)
                .and_then(|(keymap, command)| keymap.shortcuts(command).first().map(shown_keys)),
            is_available: !(is_gone && self.needs_the_file()),
            ..menus::Item::new(name, self.title())
        }
    }
}

impl Split {
    fn name(self) -> &'static str {
        match self {
            Self::Right => "split-right",
            Self::MoveRight => "split-move-right",
            Self::Down => "split-down",
            Self::MoveDown => "split-move-down",
            Self::Unsplit => "unsplit",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::Right => splits::SPLIT_RIGHT,
            Self::MoveRight => SPLIT_AND_MOVE_RIGHT,
            Self::Down => splits::SPLIT_DOWN,
            Self::MoveDown => SPLIT_AND_MOVE_DOWN,
            Self::Unsplit => splits::UNSPLIT,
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
pub fn open(s: &mut State, id: u64, at: (f32, f32), tx: &mut Tx) {
    let menu = menus::view::Open::new(lines(s, id), Place::default());
    show(s, menu.map(Shown::Menu), About::Tab { id, at }, tx);
}

fn lines(s: &State, id: u64) -> Vec<Line> {
    let mut added = Vec::new();
    for (group, acts) in (0..).zip(GROUPS) {
        let acts = acts.iter().filter(|act| act.is_for(s, id));
        added.extend(acts.map(|act| Added {
            group,
            item: act.item(s, id),
        }));
    }
    if let Some(tab) = s.editor.tab(id) {
        added.extend(git::of_a_tab(s, tab, GROUPS.len() as i32));
    }
    arranged(added, &THEMES, title_of)
}

/// The items that bring tabs to the front, called as in their bar.
pub(super) fn items_of(s: &State, tabs: Vec<u64>) -> Vec<Item<Act>> {
    let editor = &s.editor;
    let folders = titles::folders(editor.tabs.iter().map(|tab| &*tab.name));
    let title = |id: u64| match editor.tab(id) {
        Some(tab) => {
            let folder = folders.get(&*tab.name).map(String::as_str);
            Some(format!("{}{}", folder.unwrap_or_default(), tab.title()))
        }
        None => {
            let mut views = editor.views.iter();
            views.find(|tab| tab.id == id).map(|tab| tab.title())
        }
    };
    let items = tabs.into_iter().filter_map(|id| {
        Some(Item {
            what: Act::Show(id),
            name: format!("show-{id}"),
            title: title(id)?,
            keys: None,
            is_available: true,
        })
    });
    items.collect()
}

/// Opens a list, or nothing without items; the focus that is in the text of the tab in front goes to the tab that is in
/// front when the list closes.
pub(super) fn show(s: &mut State, shown: Option<Shown>, about: About, tx: &mut Tx) {
    let front = s.editor.front.map(text_key);
    let focused = tx.focused().map(str::to_owned);
    let return_to = focused.filter(|key| front.as_ref() != Some(key));
    s.editor.parts.tabs.open = shown.map(|shown| Open {
        shown,
        about,
        return_to,
    });
}

/// Whether the list of the tabs of the bar is open.
pub(super) fn is_open_for(s: &State, bar: Bar) -> bool {
    let open = s.editor.parts.tabs.open.as_ref();
    open.is_some_and(|open| open.about == About::Bar(bar))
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
    let front = s.editor.front;
    let of = match (act, open.about) {
        (Act::Show(tab), _) | (_, About::Tab { id: tab, .. }) => tab,
        // Nothing else is in the list of a bar.
        (_, About::Bar(_)) => return,
    };
    let file = s.editor.tab(of);
    let (name, path) = file
        .map(|tab| (tab.name.clone(), tab.file.display().to_string()))
        .unwrap_or_default();
    match act {
        Act::Close => ask_to_close(&mut s.editor, of),
        Act::CloseTogether(group) => close_together(&mut s.editor, group, Some(of)),
        Act::Split(split) => {
            // The commands are about the tab in front.
            bring_to_front(&mut s.editor, of);
            if let Some(Err(error)) = splits::run(&mut s.editor, split.command())
                && let Some(project) = &s.project
            {
                project.messages.command_refused(error);
            }
        }
        Act::Pin | Act::Unpin => pins::turn(&mut s.editor, of),
        Act::KeepOpen => {
            s.editor.parts.splits.keep(of);
        }
        Act::CopyPath => tx.copy(path),
        Act::CopyPathFromProjectRoot => tx.copy(name.clone()),
        Act::ReopenClosedTab => {
            if let Err(error) = history::reopen_closed_tab(&mut s.editor)
                && let Some(project) = &s.project
            {
                project.messages.command_refused(error);
            }
        }
        Act::Show(tab) => bring_to_front(&mut s.editor, tab),
        Act::RenameFile
        | Act::RevealInFinder
        | Act::OpenInTerminal
        | Act::OpenIn(_)
        | Act::Git(_) => {}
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
        Act::Git(command) => return git::run(s, command, name),
        Act::OpenIn(command) => {
            let args = [Argument::new(plugin::PATH, name.clone())];
            if let Some(Err(error)) = open_in::run(s, command, &args, tx)
                && let Some(project) = &s.project
            {
                project.messages.command_refused(error);
            }
            // The list of the directories stands where the menu was.
            if let (Some(list), About::Tab { at, .. }) = (&mut s.editor.parts.menu.open, open.about)
            {
                list.stands_at(at);
            }
            return;
        }
        _ => return,
    };
    if let Some(project) = &s.project {
        project.runner.run_with(command, vec![argument]);
    }
}
