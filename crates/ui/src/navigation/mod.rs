//! Navigation (NAV-7, UI-2): Recent Files, Back and Forward, File Structure and the tool window Structure.
//! Why it is made this way: `docs/decisions/0032`.
//!
//! The plugin `navigation` of the core contributes the commands and the window ([`plugin`]). Where the user
//! was is known to the editor: it does Back and Forward, gives Recent Files its list and File Structure its
//! document, and tells [`user_is_at`] where the caret is. The window Structure follows that and asks the
//! language provider for the symbols (`Calls::document_symbols`); a built-in plugin has no service to ask
//! it, so the window is not one of a built-in plugin.

use gpui_kit::{App, Global};
use webcyclone_core::api::{documents::Document, text::Position};

mod file_structure;
mod plugin;
mod recent_files;
mod structure;
mod symbols;

pub use file_structure::{
    FILE_STRUCTURE_ID, FILE_STRUCTURE_NOTE_ID, SYMBOL_NAME_ID, open_file_structure,
};
pub use plugin::{NavigationParts, plugin};
pub use recent_files::{
    RECENT_FILES_ID, RECENT_FILES_NOTE_ID, RecentFile, RecentFiles, open_recent_files,
    open_switcher,
};

/// Command that opens Recent Files.
pub const RECENT_FILES: &str = "navigation.recent-files";
/// Commands that go to the place before and after the one where the user is.
pub const BACK: &str = "navigation.back";
pub const FORWARD: &str = "navigation.forward";
/// Command that opens File Structure for the document of the editor.
pub const FILE_STRUCTURE: &str = "navigation.file-structure";
/// Command that opens the Switcher: the open files, the one before the current one highlighted; again,
/// the next one; letting Ctrl go opens it (UI-3).
pub const SWITCHER: &str = "navigation.switcher";
/// Command that opens the tab that was closed last, where its caret was (UI-3).
pub const REOPEN_CLOSED_TAB: &str = "navigation.reopen-closed-tab";
/// Command that shows and hides the window Structure.
pub const TOGGLE_STRUCTURE: &str = "navigation.toggle-structure";
/// The tool window Structure.
pub const STRUCTURE: &str = "navigation.structure";

/// Where the caret of the user is: the document of the editor that has the focus or had it last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPlace {
    pub document: Document,
    pub caret: Position,
}

/// The window Structure of the application, if the plugin is there.
struct Following(gpui_kit::Entity<structure::Follower>);

impl Global for Following {}

/// The editor says where the user is now, or that no document is open. The window Structure follows it.
/// Cheap when nothing changed: call it whenever the caret or the document may have.
pub fn user_is_at(place: Option<UserPlace>, cx: &mut App) {
    let Some(Following(follower)) = cx.try_global::<Following>() else {
        return; // a build or a test without the plugin
    };
    let follower = follower.clone();
    follower.update(cx, |follower, cx| follower.moved(place, cx));
}

/// What a test sees of the navigation.
pub mod inspect {
    use gpui_kit::{App, Entity};

    pub use super::structure::StructureState;
    use super::{Following, file_structure::FileStructure, recent_files::RecentFiles};
    use crate::main_window::MainWindow;

    /// A row of a palette: its label, how deep the symbol is, whether the file is marked as deleted.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Row {
        pub label: String,
        pub depth: usize,
        pub is_deleted: bool,
    }

    /// The palette of navigation that is open: its name, rows and note.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct OpenPalette {
        pub name: &'static str,
        pub rows: Vec<Row>,
        pub note: Option<String>,
    }

    pub fn palette(main_window: &Entity<MainWindow>, cx: &App) -> Option<OpenPalette> {
        let main_window = main_window.read(cx);
        if let Some(palette) = main_window.palette::<RecentFiles>() {
            return Some(palette.read(cx).inspect());
        }
        let palette = main_window.palette::<FileStructure>()?;
        Some(palette.read(cx).inspect())
    }

    /// What the window Structure has to show.
    pub fn structure(cx: &App) -> Option<StructureState> {
        let Following(follower) = cx.try_global::<Following>()?;
        Some(follower.read(cx).state())
    }
}
