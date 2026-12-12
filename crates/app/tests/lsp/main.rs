//! The built-in plugin `lsp` with the core: against a server that the test plays and against the real
//! `tsc --lsp` of TypeScript 7 (NAV-1, NAV-2, REL-1, SEC-2, SEC-3, AR-4).

#![cfg(feature = "builtin-lsp")]

mod acceptance;
mod acceptance_2a;
mod benchmark;
/// The plugin of the pictures of step 8 of stage 4, as a third-party one (docs/decisions/0075).
#[path = "../../examples/plugin_decorations/console.rs"]
mod console;
mod described;
mod editor;
mod failures;
mod fields;
#[path = "../plugin_api/gpui_runtime.rs"]
mod gpui_runtime;
mod json_server;
mod launched;
mod locate;
mod marks;
mod navigation;
mod on_disk;
mod places;
mod plugin_language;
mod plugins;
mod protocol;
mod python;
mod real;
mod scenario;
mod support;
mod switch;
mod tools;
mod turns;
mod window;
