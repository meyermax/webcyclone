//! The plugin `lsp` with the core against a server that the test plays (NAV-1 to NAV-8, REL-1, SEC-2, SEC-3, AR-4, PL-11):
//! the tests of `main` with their text, on a runtime whose clock moves when the test says so. The questions that the contract
//! got at stage E are in `lsp.rs`.

mod described;
mod failures;
mod locate;
mod navigation;
mod protocol;
mod python;
mod support;
mod switch;
mod turns;
