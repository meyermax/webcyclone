//! The WebCyclone application: the command line, the window of a project on Rune and the set of built-in plugins
//! (stage R, docs/decisions/0155).

mod builtin;
pub mod cli;
pub mod ctl;

use std::path::PathBuf;

pub use builtin::{
    PluginWithViews, RegisteredViews, register_builtin_plugins, register_builtin_views,
    register_views,
};
use webcyclone_ui::{Startup, State};

/// How the program opens a project: the files of the person who runs it, the built-in plugins of this build.
pub fn startup(project: PathBuf) -> Startup {
    let mut startup = Startup::new(project);
    startup.register_plugins = register_builtin_plugins;
    startup.register_plugins_with_views = register_builtin_views;
    startup
}

/// The state of the window the command line asks for: the project of the directory, or the window without a project
/// (RU-2, UI-8).
pub fn window_state(project: Option<PathBuf>) -> State {
    match project {
        Some(project) => State::opening(startup(project), Some(startup)),
        None => State::without_project(Some(startup)),
    }
}

/// Runs the application until it quits.
pub fn run(options: cli::Options) {
    // Third-party plugins are not started by the window of stage R yet: `--safe-mode` changes nothing.
    let cli::Options { project, rune, .. } = options;
    rune::prewarm_gpu();
    webcyclone_ui::app(window_state(project)).args(rune).run();
}

// The dependencies are part of the architecture before there is code that uses them: the host of third-party plugins
// and the repository of the configuration come back to the window in the next stage (docs/decisions/0155).
use webcyclone_config_repository as _;
use webcyclone_plugin_api as _;
use webcyclone_plugin_host as _;
use webcyclone_plugin_typescript as _;
use webcyclone_view_api as _;

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
