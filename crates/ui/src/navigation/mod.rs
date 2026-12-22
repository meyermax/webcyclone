//! Navigation (NAV-7, UI-2, UI-3, docs/decisions/0032, 0162): the commands Recent Files, the Switcher, Back and Forward,
//! Reopen Closed Tab and File Structure, and the tool window Structure — the plugin `navigation` of `main`
//! (`crates/ui/src/navigation` there) on Rune.
//!
//! Where the person was is known to the editor (`crate::editor::history`): it does Back, Forward and the closed tab and
//! gives the lists their files. The lists are palettes (`crate::palettes`): the Switcher ([`switcher`]) and File
//! Structure ([`file_structure`]) add what they need to one. The window Structure ([`structure`]) follows the document
//! and the caret and asks the provider of its language for the symbols.

pub mod file_structure;
pub mod plugin;
pub mod structure;
pub mod switcher;
pub mod symbols;
#[cfg(test)]
mod tests;

use rune::Tx;
use webcyclone_core::api::{
    commands::Argument, documents::Document, icons::Icon, languages::SymbolKind, text::Position,
};

use crate::{
    bell::{Bell, forward},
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
/// The tool window Structure.
pub const STRUCTURE: &str = "navigation.structure";

/// The commands that the window does on its main thread, with the keys of their titles.
pub(crate) const IN_THE_WINDOW: [(&str, &str); 6] = [
    (RECENT_FILES, "commands.recent_files"),
    (BACK, "commands.back"),
    (FORWARD, "commands.forward"),
    (FILE_STRUCTURE, "commands.file_structure"),
    (SWITCHER, "commands.switcher"),
    (REOPEN_CLOSED_TAB, "commands.reopen_closed_tab"),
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
    if let Some(structure) = &mut s.navigation.structure {
        structure.follow(place);
    }
    file_structure::poll(s)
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
        _ => return Done::NotMine(args),
    }
    Done::Did(Ok(()))
}

/// The icon of a kind of symbol.
fn icon_of(kind: SymbolKind) -> Icon {
    Icon::Symbol(kind)
}
