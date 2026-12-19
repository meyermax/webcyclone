//! What a built-in plugin sees of the views it draws itself (docs/decisions/0050, 0051, 0052).
//!
//! The contract has the data half of a native view: the contribution that names it (a tool window whose
//! content is `native`, an `editor-view`), its title and place, its commands and their keys with their
//! conditions. This crate is the code half, in Rust and not in the contract: the plugin gives the core one
//! factory for each such contribution ([`NativeViews`]), and the core calls it in the main thread when the
//! window or the tab is shown for the first time. What the factory makes ([`NativeView`]) is a GPUI view
//! with its focus, its title, the commands it does, for a window that takes the keys what it does with a
//! keystroke and, for a tool window, the tabs of its content that the core draws in the title (UI-25). What the
//! view needs of the core in the main thread it asks [`ViewHost`]; the data of its plugin and the services of
//! the core it has from the plugin, which the factory captured.
//!
//! A plugin with native views depends on `webcyclone-plugin-api`, this crate and gpui-kit, never on
//! `webcyclone-ui` (AR-3); GPUI is only in its module `views` (`crates/app/tests/policy/disk.rs`), and Clippy
//! forbids the methods of GPUI that change the whole process (`crates/builtin/clippy.toml`). Nothing here
//! waits: a factory, a command and a key handler run in the main thread while the user waits for the frame
//! (AR-4), so what takes time runs in the background and the view shows it when it is there.

#![forbid(unsafe_code)]

pub mod elements;
mod host;
mod listeners;
mod main_thread;
pub mod theme;
mod views;

#[cfg(feature = "testing")]
pub mod testing;

pub use host::ViewHost;
pub use listeners::{ViewFailures, guarded, guarded_listener, guarded_subscribe};
pub use main_thread::{
    Answer, MainThreadCommands, MainThreadRequest, MainThreadRequests, main_thread_commands,
};
pub use theme::{TerminalColors, ThemeRoles, VcsColors};
pub use views::{
    ContentTab, ContentTabs, FAILED, Factory, KeyHandler, NOT_OPEN, NativeView, NativeViews,
    ViewCommand,
};
