//! The third-party plugins as the person meets them in the window (S7, `webcyclone-23y.3.1`, docs/decisions/0213): what each
//! contribution looks like and does, a plugin that fails, and the tests of `main` that were on GPUI — `third_party`,
//! `examples` — on the headless runtime of the window. The plugins are real folders with TypeScript; their code runs in
//! the engine, on the threads of its host.

// The window Plugins and its commands are of a built-in plugin: a build without it has no Restart (AR-1).
#![cfg(feature = "builtin-plugins")]

mod again;
mod board;
mod examples;
mod kit;
mod pictures;
mod questions;
// The programs of the plugin are scripts of the shell.
#[cfg(unix)]
mod remote;
mod third_party;
mod trouble;
