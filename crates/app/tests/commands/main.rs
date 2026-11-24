//! Commands and the keymap end to end: a key in a window runs the handler of a plugin.

mod application;
mod bridge;
mod keys;

#[path = "../plugin_api/gpui_runtime.rs"]
mod gpui_runtime;
#[allow(dead_code)] // what the tests of the plugin API need
#[path = "../plugin_api/host.rs"]
mod host;
#[path = "../plugin_api/sample.rs"]
mod sample;
