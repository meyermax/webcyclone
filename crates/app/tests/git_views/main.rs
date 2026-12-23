//! RS-2 (stage S, station S2, docs/decisions/0163): the views of the plugin `git` in the window on Rune, on a real
//! repository of git in the project — the tab of a difference (GIT-3, UI-28) —, without a window and without the
//! screen. The plugin reads git on threads of its own, so the tests wait in real time.
//!
//! The tests of `crates/app/tests/application/diff.rs` of `main` are the reference; which of them are here and which
//! are not is in `docs/plans/stage-s/report-git-diff-commit.md`.

#![cfg(all(feature = "builtin-project-tree", feature = "builtin-git"))]

#[path = "../support/mod.rs"]
mod support;

mod commit;
mod diff;
mod kit;
mod marks;
mod two;
