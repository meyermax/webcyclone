//! The built-in plugin `git` on real repositories in temporary directories, with the real services of the core
//! and the system `git` (step 3 of stage 3, docs/decisions/0053). Needs `git` 2.41 or newer in `PATH`.

mod base;
mod blame;
mod branch_tree;
mod branching;
mod commit;
mod commit_view;
mod commit_window;
mod diff;
mod log;
mod log_view;
mod look_c;
mod network;
mod repository;
mod review;
mod review_c;
mod run;
mod scale;
mod shelve;
mod stash;
mod status;
mod support;
mod trust;
mod view;
