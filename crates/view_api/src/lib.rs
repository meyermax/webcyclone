//! What a built-in plugin sees of the views it draws itself (docs/decisions/0050, 0051, 0052), on Rune since stage R
//! (docs/decisions/0155).
//!
//! The contract has the data half of a native view: the contribution that names it (a tool window whose content is
//! `native`, an `editor-view`), its title and place, its commands and their keys with their conditions. This crate
//! is the code half, in Rust and not in the contract: the plugin gives the core one factory for each such
//! contribution ([`NativeViews`]), and the window calls it on the main thread when the window or the tab is shown for
//! the first time. What the factory makes ([`NativeView`]) is an element tree of Rune with its title and commands.
//!
//! A plugin with native views depends on `webcyclone-plugin-api`, this crate and Rune, never on `webcyclone-ui`
//! (AR-3); Rune is only in its module `views`. Nothing here waits: a factory, a command and a build of the view run on
//! the main thread while the person waits for the frame (AR-4).

#![forbid(unsafe_code)]

mod buttons;
pub mod controls;
pub mod dates;
mod host;
mod says;

/// The mark (`El::test_id`) of an element whose content no agent of the control API reads (AG-5, docs/decisions/0165):
/// `window.elements` says that it is there, `window.picture` paints it over. The terminal has it: it shows the output of
/// the person's programs, keys and passwords among it. The texts a person types into fields need no mark: no agent reads
/// them.
pub const PRIVATE: &str = "webcyclone-private";

/// A variable of a program that a person runs (`crates/ui/src/editor/runs`, docs/decisions/0201): the terminal takes it out and
/// gives the program a tab of the window Run, not of the window Terminal. The contract has no word for the place of a run.
pub const OF_A_RUN: &str = "WEBCYCLONE_RUN";
/// The value of [`OF_A_RUN`] that leaves the window Run where it is: the person looks at the runs in another window, Services.
pub const BEHIND: &str = "behind";

/// The layer over the whole window (`El::portal`): what a view hangs over its own edges, such as a list at the cursor.
pub const OVERLAYS: rune::OverlayTarget = rune::OverlayTarget::new("tool-window-menus");

pub use buttons::{ButtonChanges, WindowButtons};
pub use says::{CHECKED, SELECTED, Says, UNCHECKED};

mod main_thread;
mod measures;
pub mod theme;
mod views;

pub use host::{CodeColors, CodeKinds, FileRead, Glyph, MenuLine, ViewHost};
pub use main_thread::{
    Answer, MainThreadCommands, MainThreadRequest, MainThreadRequests, main_thread_commands,
};
pub use measures::Measures;
pub use theme::{CODE_FAMILY, CODE_SIZE, Look, UI_TEXT_SIZE};
pub use views::{
    ContentTab, ContentTabs, Dropped, FAILED, Factory, NOT_OPEN, NativeView, NativeViews, Texts,
    not_open,
};
