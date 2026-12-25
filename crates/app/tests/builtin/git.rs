//! The built-in plugin `git` on real repositories in temporary directories, with the real services of the core
//! and the system `git` (step 3 of stage 3, docs/decisions/0053). Needs `git` 2.41 or newer in `PATH`.
//!
//! The files are the ones of `main`. Its tests of the views (`commit_view`, `commit_window`, `log_view`, `view`) are on
//! Rune now: `crates/builtin/git/src/views` and `tests/git_views`.

mod base;
mod blame;
mod branch_tree;
mod branching;
mod checks;
mod commit;
mod diff;
mod files;
mod hosting;
mod lists;
mod log;
mod look_c;
mod message;
mod network;
mod new_files;
mod partly;
mod patch;
mod push;
mod repository;
mod review;
mod review_c;
mod rollback;
mod run;
mod scale;
mod shelve;
mod stash;
mod status;
mod support;
mod trust;
