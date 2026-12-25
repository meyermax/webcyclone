//! Navigation (NAV-7, UI-2, UI-3, docs/decisions/0032, 0162): the commands Recent Files, the Switcher, Back and Forward,
//! Reopen Closed Tab and File Structure, and the tool window Structure — the plugin `navigation` of `main`
//! (`crates/ui/src/navigation` there) on Rune.
//!
//! Where the person was is known to the editor (`crate::editor::history`): it does Back, Forward and the closed tab and
//! gives the lists their files. The lists are palettes (`crate::palettes`): the Switcher ([`switcher`]) and File
//! Structure ([`file_structure`]) add what they need to one. The window Structure ([`structure`]) follows the document
//! and the caret and asks the provider of its language for the symbols.

pub mod file_structure;
mod methods;
pub mod options;
pub mod plugin;
pub mod select_in;
pub(crate) mod signs;
pub mod structure;
pub mod switcher;
pub mod symbols;
#[cfg(test)]
mod tests;

use rune::Tx;
use webcyclone_core::{
    ELEMENT,
    api::{
        commands::Argument, documents::Document, icons::Icon, languages::SymbolKind,
        text::Position, values::Value,
    },
};

use crate::{
    bell::{Bell, forward},
    editor::{
        code_view::place,
        history::{self, Direction},
        language::{FIND_USAGES, GO_TO_IMPLEMENTATION, RENAME},
        refactor::{delete::SAFE_DELETE, this::REFACTOR_THIS},
    },
    palettes::{self, Kind},
    project::Project,
    window::{Done, State},
};
use structure::Structure;

/// Command that opens Recent Files.
pub const RECENT_FILES: &str = "navigation.recent-files";
/// Command that opens Recent Files with the files the person changed (NV-88).
pub const RECENTLY_CHANGED_FILES: &str = "navigation.recently-changed-files";
/// Command that opens Recent Locations: the places with their code (NV-90).
pub const RECENT_LOCATIONS: &str = "navigation.recent-locations";
/// Commands that go to the place before and after the one where the person is.
pub const BACK: &str = "navigation.back";
pub const FORWARD: &str = "navigation.forward";
/// Command that opens File Structure for the document in front.
pub const FILE_STRUCTURE: &str = "navigation.file-structure";
/// Command that opens the list of the places where the document in front can be shown (NV-08).
pub const SELECT_IN: &str = "navigation.select-in";
/// Commands that go to the next and the previous method of the document (NV-10).
pub const NEXT_METHOD: &str = "navigation.next-method";
pub const PREVIOUS_METHOD: &str = "navigation.previous-method";
/// Commands that go to the places the person changed something at, into the past and back (NV-11).
pub const LAST_EDIT_LOCATION: &str = "navigation.last-edit-location";
pub const NEXT_EDIT_LOCATION: &str = "navigation.next-edit-location";
/// Command that opens the Switcher: the open files, the one before the current one highlighted; again, the next one;
/// letting Ctrl go opens it (UI-3).
pub const SWITCHER: &str = "navigation.switcher";
/// Command that opens the tab that was closed last, where its caret was (UI-3).
pub const REOPEN_CLOSED_TAB: &str = "navigation.reopen-closed-tab";
/// Command that shows and hides the window Structure.
pub const TOGGLE_STRUCTURE: &str = "navigation.toggle-structure";
/// Commands of the window Structure (NV-84, NV-87, N37): the menu of what it shows, and every symbol expanded again.
pub const STRUCTURE_OPTIONS: &str = "navigation.structure-view-options";
pub const STRUCTURE_EXPAND_ALL: &str = "navigation.structure-expand-all";
/// Commands of the menu of a row: they are about its symbol, not about the caret.
pub const STRUCTURE_JUMP: &str = "navigation.structure-jump-to-source";
pub const STRUCTURE_FIND_USAGES: &str = "navigation.structure-find-usages";
pub const STRUCTURE_IMPLEMENTATIONS: &str = "navigation.structure-go-to-implementation";
pub const STRUCTURE_RENAME: &str = "navigation.structure-rename";
pub const STRUCTURE_SAFE_DELETE: &str = "navigation.structure-safe-delete";
/// The list of the refactorings: the reference has them in the submenu Refactor.
pub const STRUCTURE_REFACTOR_THIS: &str = "navigation.structure-refactor-this";
/// Marks the line of the symbol; the caret and the focus stay where they are.
pub const STRUCTURE_BOOKMARK: &str = "navigation.structure-toggle-bookmark";
/// Runs the test that the symbol is, or the tests in it.
pub const STRUCTURE_RUN: &str = "navigation.structure-run";
/// The tool window Structure.
pub const STRUCTURE: &str = "navigation.structure";

/// The commands that the window does on its main thread, with the keys of their titles.
pub(crate) const IN_THE_WINDOW: [(&str, &str); 22] = [
    (RECENT_FILES, "commands.recent_files"),
    (RECENTLY_CHANGED_FILES, "commands.recently_changed_files"),
    (RECENT_LOCATIONS, "commands.recent_locations"),
    (BACK, "commands.back"),
    (FORWARD, "commands.forward"),
    (FILE_STRUCTURE, "commands.file_structure"),
    (SWITCHER, "commands.switcher"),
    (REOPEN_CLOSED_TAB, "commands.reopen_closed_tab"),
    (SELECT_IN, "commands.select_in"),
    (NEXT_METHOD, "commands.next_method"),
    (PREVIOUS_METHOD, "commands.previous_method"),
    (LAST_EDIT_LOCATION, "commands.last_edit_location"),
    (NEXT_EDIT_LOCATION, "commands.next_edit_location"),
    (STRUCTURE_OPTIONS, "commands.structure_view_options"),
    (STRUCTURE_EXPAND_ALL, "commands.structure_expand_all"),
    (STRUCTURE_FIND_USAGES, "commands.structure_find_usages"),
    (
        STRUCTURE_IMPLEMENTATIONS,
        "commands.structure_go_to_implementation",
    ),
    (STRUCTURE_RENAME, "commands.structure_rename"),
    (STRUCTURE_SAFE_DELETE, "commands.structure_safe_delete"),
    (STRUCTURE_REFACTOR_THIS, "commands.structure_refactor_this"),
    (STRUCTURE_BOOKMARK, "commands.structure_toggle_bookmark"),
    (STRUCTURE_RUN, "commands.structure_run"),
];

/// Whether the window does the command itself, in the keystroke that runs it.
pub fn is_window_command(command: &str) -> bool {
    IN_THE_WINDOW.iter().any(|(id, _)| *id == command)
}

/// Where the caret of the person is: the document of the tab in front.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPlace {
    pub document: Document,
    pub caret: Position,
}

/// The navigation of the window.
#[derive(Default)]
pub struct Navigation {
    /// What the window Structure follows; `None` without a project.
    structure: Option<Structure>,
    /// Next or Previous Method waits for the symbols.
    method: Option<methods::Asking>,
}

impl Navigation {
    /// The navigation of a project that opens in the window.
    pub fn of(project: &Project, bell: &Bell) -> Self {
        let runtime = &*project.runtime;
        let parts = project.navigation.clone();
        let demands = forward(runtime, bell, parts.demanded, |demands| {
            Box::pin(async move { demands.recv().await.ok() })
        });
        Self {
            structure: Some(Structure::new(project, parts.shown, demands, bell)),
            method: None,
        }
    }
}

/// The start of a frame, after the editors: where the person is, the symbols that came.
pub fn poll(s: &mut State) -> bool {
    let place = user_place(s);
    let Some(structure) = &mut s.navigation.structure else {
        return false;
    };
    structure.follow(place);
    let to_show = structure.take_the_place_to_show();
    let answers = structure.answers();
    let is_shown = to_show.is_some_and(|(path, at)| place::show(&mut s.editor, &path, at));
    let is_moved = methods::take(s, &answers);
    file_structure::take(s, answers) || is_moved || is_shown
}

/// Where the person is, as the core knows it.
fn user_place(s: &State) -> Option<UserPlace> {
    let store = s.project.as_ref()?.documents.store();
    let active = store.active()?;
    Some(UserPlace {
        document: store.get(&active.path)?.document,
        caret: active.caret,
    })
}

/// The commands of the plugin that open a palette; Back, Forward and the closed tab are the editor's.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    match command {
        // The keys of a list that is open show what the person changed, or everything again.
        RECENT_FILES if palettes::is_open(s, Kind::RecentFiles) => {
            palettes::show_edited_only(s, !palettes::shows_edited_only(s));
        }
        RECENT_FILES | RECENTLY_CHANGED_FILES => {
            if !palettes::is_open(s, Kind::RecentFiles) {
                let files = history::recent_files(&mut s.editor);
                palettes::open_files(s, Kind::RecentFiles, files, tx);
            }
            palettes::show_edited_only(s, command == RECENTLY_CHANGED_FILES);
        }
        RECENT_LOCATIONS if palettes::is_open(s, Kind::RecentLocations) => {
            palettes::show_edited_only(s, !palettes::shows_edited_only(s));
        }
        RECENT_LOCATIONS => {
            let spots = history::spots(&mut s.editor);
            palettes::open_locations(s, spots, tx);
        }
        SWITCHER => switcher::open(s, tx),
        FILE_STRUCTURE => file_structure::open(s, tx),
        SELECT_IN => {
            let place = user_place(s);
            palettes::open_select_in(s, place.map(|place| place.document.path), tx);
        }
        NEXT_METHOD => methods::go(s, methods::Way::Next),
        PREVIOUS_METHOD => methods::go(s, methods::Way::Previous),
        LAST_EDIT_LOCATION => {
            return Done::Did(history::go_to_edit(&mut s.editor, Direction::Back));
        }
        NEXT_EDIT_LOCATION => {
            return Done::Did(history::go_to_edit(&mut s.editor, Direction::Forward));
        }
        STRUCTURE_OPTIONS => options::open_menu(s, tx),
        STRUCTURE_EXPAND_ALL => crate::tool_windows::expand_all(s, STRUCTURE),
        STRUCTURE_FIND_USAGES => at_symbol(s, &args, FIND_USAGES, tx),
        STRUCTURE_IMPLEMENTATIONS => at_symbol(s, &args, GO_TO_IMPLEMENTATION, tx),
        STRUCTURE_RENAME => at_symbol(s, &args, RENAME, tx),
        STRUCTURE_SAFE_DELETE => at_symbol(s, &args, SAFE_DELETE, tx),
        STRUCTURE_REFACTOR_THIS => at_symbol(s, &args, REFACTOR_THIS, tx),
        STRUCTURE_RUN => {
            if let Some((path, at)) = place_of(s, &args) {
                crate::editor::test_runs::run_at(s, &path, at.line as usize);
            }
        }
        STRUCTURE_BOOKMARK => {
            if let Some((path, at)) = place_of(s, &args)
                && let Some(project) = &s.project
            {
                let mut bookmarks = project.bookmarks.bookmarks.lock();
                bookmarks.toggle(&path, at.line);
            }
        }
        _ => return Done::NotMine(args),
    }
    Done::Did(Ok(()))
}

/// Runs a command of the editor at the symbol of a row of the window Structure: the caret goes to its name first.
fn at_symbol(s: &mut State, args: &[Argument], command: &str, tx: &mut Tx) {
    if let Some((path, at)) = place_of(s, args) {
        place::run_at(s, &path, at, command, tx);
    }
}

/// Where the symbol of a row of the window Structure is.
fn place_of(s: &State, args: &[Argument]) -> Option<(String, Position)> {
    s.navigation.structure.as_ref()?.place_of(element_of(args)?)
}

/// The row that the menu of the window was opened for, or the selected one.
fn element_of(args: &[Argument]) -> Option<&str> {
    args.iter().find_map(|arg| match &arg.value {
        Value::Text(id) if arg.name == ELEMENT => Some(id.as_str()),
        _ => None,
    })
}

/// The icon of a kind of symbol.
fn icon_of(kind: SymbolKind) -> Icon {
    Icon::Symbol(kind)
}
