//! Navigation (NAV-7, UI-2, UI-3, docs/decisions/0032, 0162): the commands Recent Files, the Switcher, Back and Forward,
//! Reopen Closed Tab and File Structure, and the tool window Structure — the plugin `navigation` of `main`
//! (`crates/ui/src/navigation` there) on Rune.
//!
//! Where the person was is known to the editor (`crate::editor::history`): it does Back, Forward and the closed tab and
//! gives the lists their files. The lists are palettes (`crate::palettes`): the Switcher ([`switcher`]) and File
//! Structure ([`file_structure`]) add what they need to one. The window Structure ([`structure`]) follows the document
//! and the caret and asks the provider of its language for the symbols.

pub mod file_structure;
pub mod options;
pub mod plugin;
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
        language::{FIND_USAGES, GO_TO_IMPLEMENTATION, RENAME},
    },
    palettes::{self, Kind},
    project::Project,
    window::{Done, State},
};
use structure::Structure;

/// Command that opens Recent Files.
pub const RECENT_FILES: &str = "navigation.recent-files";
/// Commands that go to the place before and after the one where the person is.
pub const BACK: &str = "navigation.back";
pub const FORWARD: &str = "navigation.forward";
/// Command that opens File Structure for the document in front.
pub const FILE_STRUCTURE: &str = "navigation.file-structure";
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
/// The tool window Structure.
pub const STRUCTURE: &str = "navigation.structure";

/// The commands that the window does on its main thread, with the keys of their titles.
pub(crate) const IN_THE_WINDOW: [(&str, &str); 11] = [
    (RECENT_FILES, "commands.recent_files"),
    (BACK, "commands.back"),
    (FORWARD, "commands.forward"),
    (FILE_STRUCTURE, "commands.file_structure"),
    (SWITCHER, "commands.switcher"),
    (REOPEN_CLOSED_TAB, "commands.reopen_closed_tab"),
    (STRUCTURE_OPTIONS, "commands.structure_view_options"),
    (STRUCTURE_EXPAND_ALL, "commands.structure_expand_all"),
    (STRUCTURE_FIND_USAGES, "commands.structure_find_usages"),
    (
        STRUCTURE_IMPLEMENTATIONS,
        "commands.structure_go_to_implementation",
    ),
    (STRUCTURE_RENAME, "commands.structure_rename"),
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
        }
    }
}

/// The start of a frame, after the editors: where the person is, the symbols that came.
pub fn poll(s: &mut State) -> bool {
    let place = user_place(s);
    let mut to_show = None;
    if let Some(structure) = &mut s.navigation.structure {
        structure.follow(place);
        to_show = structure.take_the_place_to_show();
    }
    let is_shown = to_show.is_some_and(|(path, at)| place::show(&mut s.editor, &path, at));
    file_structure::poll(s) || is_shown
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
        RECENT_FILES => {
            // The same palette stays as it is.
            if !palettes::is_open(s, Kind::RecentFiles) {
                let files = crate::editor::history::recent_files(&mut s.editor);
                palettes::open_files(s, Kind::RecentFiles, files, tx);
            }
        }
        SWITCHER => switcher::open(s, tx),
        FILE_STRUCTURE => file_structure::open(s, tx),
        STRUCTURE_OPTIONS => options::open_menu(s),
        STRUCTURE_EXPAND_ALL => crate::tool_windows::expand_all(s, STRUCTURE),
        STRUCTURE_FIND_USAGES => at_symbol(s, &args, FIND_USAGES, tx),
        STRUCTURE_IMPLEMENTATIONS => at_symbol(s, &args, GO_TO_IMPLEMENTATION, tx),
        STRUCTURE_RENAME => at_symbol(s, &args, RENAME, tx),
        _ => return Done::NotMine(args),
    }
    Done::Did(Ok(()))
}

/// Runs a command of the editor at the symbol of a row of the window Structure: the caret goes to its name first.
fn at_symbol(s: &mut State, args: &[Argument], command: &str, tx: &mut Tx) {
    let structure = s.navigation.structure.as_ref();
    let place = element_of(args).and_then(|id| structure?.place_of(id));
    if let Some((path, at)) = place {
        place::run_at(s, &path, at, command, tx);
    }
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
