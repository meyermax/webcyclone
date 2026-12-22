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

mod host;
mod main_thread;
pub mod theme;
mod views;

pub use host::{CodeColors, CodeKinds, Glyph, MenuLine, ViewHost};
pub use main_thread::{
    Answer, MainThreadCommands, MainThreadRequest, MainThreadRequests, main_thread_commands,
};
pub use theme::{CODE_FAMILY, CODE_SIZE, Look, UI_TEXT_SIZE};
pub use views::{
    ContentTab, ContentTabs, FAILED, Factory, NOT_OPEN, NativeView, NativeViews, Texts, not_open,
};
