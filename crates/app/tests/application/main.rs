//! The application put together: startup, the seams between its parts, Find Action, the acceptance
//! scenario of stage 1.

// The criteria of acceptance of stage 5 through `webcyclone ctl` (step 10).
mod acceptance;
#[cfg(all(feature = "builtin-git", feature = "builtin-search"))]
mod acceptance_3;
// The third criterion of acceptance of stage 6 word for word (step 10).
mod acceptance_6;
mod after_quit;
// Claude Code in a tab of the terminal (AG-18): a build without the plugin agent or the terminal has none.
#[cfg(all(feature = "builtin-agent", feature = "builtin-terminal"))]
mod agent;
mod agent_changes;
mod benchmark;
mod contract_points;
mod control;
mod control_actions;
mod control_calls;
mod control_person;
// Needs the crate of the built-in plugin git: not in a build without it (AR-1).
#[cfg(feature = "builtin-git")]
mod branches;
#[cfg(feature = "builtin-git")]
mod commit;
#[cfg(feature = "builtin-git")]
mod commit_window;
#[cfg(feature = "builtin-git")]
mod diff;
mod documents;
mod double_tap;
mod editor_actions;
mod editor_font;
mod editor_splits;
mod examples;
mod faces;
mod find_action;
// Find in Files as the reference has it (UI-21).
mod find_in_files;
// The waiting is shown with a write of the plugin git (review A).
#[cfg(feature = "builtin-git")]
mod finishing;
#[cfg(feature = "builtin-git")]
mod git_branches;
#[cfg(feature = "builtin-git")]
mod git_log;
// The bar of the filters of the log and the panel of its commit (UI-26, step 6b, docs/decisions/0151).
#[cfg(feature = "builtin-git")]
mod git_log_filters;
// The tabs of the window Git and its console (UI-25, docs/decisions/0150).
#[cfg(feature = "builtin-git")]
mod git_console;
mod interface;
mod keyboard;
mod keymap;
mod menu;
mod native_views;
mod navigation;
mod not_true;
#[cfg(all(feature = "builtin-npm", feature = "builtin-terminal"))]
mod npm;
#[cfg(all(feature = "builtin-npm", feature = "builtin-terminal"))]
mod npm_real;
mod permissions;
mod pick_lists;
mod played_shells;
mod plugin_grammar;
mod plugin_sandbox;
mod plugin_sandbox_c;
mod plugin_services;
#[cfg(feature = "builtin-plugins")]
mod plugins_clock;
#[cfg(feature = "builtin-plugins")]
mod plugins_window;
mod port_check;
mod port_fallback;
mod port_gate;
mod port_project;
#[cfg(feature = "builtin-plugins")]
mod port_threshold;
#[cfg(feature = "builtin-project-tree")]
mod project_menu;
mod project_switcher;
mod project_window;
mod project_windows;
mod projects;
#[cfg(feature = "builtin-plugins")]
mod quit_recording;
mod reading;
mod recipes;
#[cfg(feature = "builtin-plugins")]
mod recording;
mod refused;
#[cfg(feature = "builtin-plugins")]
mod replay;
mod rust_compiler;
// The terminal and the window Plugins are in its tries (AR-1).
#[cfg(all(feature = "builtin-plugins", feature = "builtin-terminal"))]
mod review_a;
#[cfg(all(feature = "builtin-plugins", feature = "builtin-terminal"))]
mod review_a_fixes;
mod review_b;
mod sample_vcs;
mod scenario;
mod seams;
mod search;
mod settings_window;
mod splits;
mod startup;
mod startup_report;
mod structure;
mod support;
mod table_form;
#[cfg(feature = "builtin-terminal")]
mod terminal;
#[cfg(all(feature = "builtin-git", feature = "builtin-terminal"))]
mod terminal_keys;
#[cfg(feature = "builtin-terminal")]
mod terminal_safety;
#[cfg(feature = "builtin-themes")]
mod themes;
mod third_party;
mod trust;
mod vcs;
mod visible;
mod window_events;
mod window_gate;

// The sample of a built-in plugin with native views: next to the other samples of the plugin API.
#[path = "../plugin_api/pad/mod.rs"]
mod pad;

// The samples of the contract 0.3.0: the list of branches and the prompt of `minigit` (GIT-4).
#[path = "../plugin_api/stage3.rs"]
#[allow(dead_code)]
mod stage3;
