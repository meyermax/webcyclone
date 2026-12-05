//! The built-in plugins and the service `project`, with the real registry, calls and disk. The
//! services and the commands that other steps of the stage make are replaced (`host.rs`).

// Without both plugins most of what is prepared for them has no use.
#![cfg_attr(
    not(any(feature = "builtin-project-tree", feature = "builtin-themes")),
    allow(dead_code)
)]

#[path = "../plugin_api/gpui_runtime.rs"]
mod gpui_runtime;
#[path = "../plugin_api/host.rs"]
mod host;

#[cfg(feature = "builtin-git")]
mod git;
#[cfg(feature = "builtin-npm")]
mod npm;
#[cfg(feature = "builtin-plugins")]
mod plugins;
mod project;
#[cfg(feature = "builtin-project-tree")]
mod project_tree;
mod registration;
#[cfg(feature = "builtin-project-tree")]
mod scale;
#[cfg(feature = "builtin-search")]
mod search;
#[cfg(feature = "builtin-search")]
mod search_scale;
mod support;
#[cfg(feature = "builtin-themes")]
mod themes;
