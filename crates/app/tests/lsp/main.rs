//! The built-in plugin `lsp` with the core: against a server that the test plays and against the real
//! `tsc --lsp` of TypeScript 7 (NAV-1, NAV-2, REL-1, SEC-2, SEC-3, AR-4).

#![cfg(feature = "builtin-lsp")]

mod failures;
#[path = "../plugin_api/gpui_runtime.rs"]
mod gpui_runtime;
mod locate;
mod protocol;
mod real;
mod support;
