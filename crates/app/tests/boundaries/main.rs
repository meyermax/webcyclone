//! Third-party plugins that want to do harm (S7, docs/decisions/0216): each test is a plugin in TypeScript in the running
//! program that tries one thing — to read what it may not, to speak for the program or the person, to give itself a
//! right, to run a command with the hands of the person, to fill the window or keep the processor, to outlive its
//! removal — and what the person sees and has afterwards.
//!
//! The tests of the reviews of stage 4 (docs/decisions/0084, 0087: `plugin_sandbox.rs` and `plugin_sandbox_c.rs` of
//! `main`) are here on the window of now, with their words. The checks themselves have their tests beside them:
//! `crates/plugin_host/tests/host/permissions.rs`, `crates/core/src/registry/tests/sandbox.rs`.

mod files;
mod flood;
mod focus;
mod kit;
mod names;
mod programs;
mod removal;
