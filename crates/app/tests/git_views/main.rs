//! RS-2 and RS-5 (stage S, the stations S2 and S5, docs/decisions/0163, 0167): the views of the plugin `git` in the window
//! on Rune, on a real repository of git in the project — the tab of a difference (GIT-3, UI-28), the window Commit
//! (UI-27), the window Git (GIT-6, UI-24, UI-25, UI-26) —, without a window and without the screen. The plugin reads git on threads of its own, so the tests wait in real time.
//!
//! The tests of `crates/app/tests/application/diff.rs` of `main` are the reference; which of them are here and which
//! are not is in `docs/plans/stage-s/report-git-diff-commit.md`.

#![cfg(all(feature = "builtin-project-tree", feature = "builtin-git"))]

use crate::support;

mod branch_tabs;
mod checkout;
mod clone;
mod commit;
mod commits;
mod compact;
mod compare;
mod diff;
#[cfg(all(unix, feature = "builtin-agent"))]
mod edit_here;
mod files;
mod history;
mod hosting;
mod kit;
mod log;
mod marks;
// The program that counts the memory is of macOS.
#[cfg(target_os = "macos")]
mod memory;
mod push;
mod review_page;
mod reviews;
mod server;
mod settings;
mod sonar;
mod tags;
mod tasks;
mod texts;
mod title;
mod two;
