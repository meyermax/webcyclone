//! The built-in plugin `git` on real repositories in temporary directories, with the real services of the core
//! and the system `git` (step 3 of stage 3, docs/decisions/0053). Needs `git` 2.41 or newer in `PATH`.
//!
//! The files are the ones of `main`. Its tests of the views (`commit_view`, `commit_window`, `log_view`, `view`) are on
//! Rune now: `crates/builtin/git/src/views` and `tests/git_views`.

mod against;
mod agent_message;
mod base;
mod blame;
mod branch_list;
mod branch_tree;
mod branches_together;
mod branching;
mod checks;
mod commit;
mod commit_files;
mod compare;
mod delete;
mod details;
mod diff;
mod file_history;
mod files;
mod history;
mod history_changes;
mod hosting;
mod incoming;
mod lists;
mod log;
mod log_filters;
mod look_c;
mod merge;
mod message;
mod network;
mod new_files;
mod part;
mod partly;
mod patch;
mod push;
mod remotes;
mod repository;
mod review;
mod review_c;
mod rewrite;
mod rollback;
mod roots;
mod roots_commit;
mod run;
mod scale;
mod settings;
mod shelve;
mod smart;
mod stash;
mod status;
mod support;
mod tags;
mod trust;
mod ways;
mod worktrees;
