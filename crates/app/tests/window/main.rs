//! The tests that have the whole program inside: one program of all of them. Each directory beside this one that is named
//! here was a program of its own, 240-340 MB, and every build linked and wrote twelve of them. A test still has a process
//! of its own, nextest gives it one, so the tests do not see each other.
//!
//! What a directory calls its own is `crate::<directory>::…`. A new directory of tests of the window gets a line here; the
//! tests that do without the window (`policy`, `scenarios`, `builtin`, `terminal_model`) stay programs of their own.

#[path = "../agents/main.rs"]
mod agents;
#[path = "../boundaries/main.rs"]
mod boundaries;
#[path = "../control/main.rs"]
mod control;
#[path = "../find/main.rs"]
mod find;
#[path = "../git_views/main.rs"]
mod git_views;
#[path = "../palettes/main.rs"]
mod palettes;
#[path = "../plugins/main.rs"]
mod plugins;
#[path = "../projects/main.rs"]
mod projects;
#[path = "../shell/main.rs"]
mod shell;
#[path = "../shell_refusal/main.rs"]
mod shell_refusal;
#[path = "../startup/main.rs"]
mod startup;
// What the tests share: once, with `use crate::support;` in the directories.
#[path = "../support/mod.rs"]
mod support;
// The view of the terminal is of its plugin: a build without it does not build its tests (AR-1).
#[cfg(feature = "builtin-terminal")]
#[path = "../terminal/main.rs"]
mod terminal;
#[path = "../tool_windows/main.rs"]
mod tool_windows;
#[path = "../windows/main.rs"]
mod windows;
