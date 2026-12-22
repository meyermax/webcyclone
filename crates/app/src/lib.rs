//! The WebCyclone application: the command line, the windows of the projects on Rune and the set of built-in plugins
//! (docs/decisions/0155, 0164).

mod builtin;
pub mod cli;
pub mod ctl;

use std::{path::PathBuf, sync::Arc};

pub use builtin::{
    PluginWithViews, RegisteredViews, register_builtin_plugins, register_builtin_views,
    register_views,
};
use webcyclone_core::{Paths, Registry, api::errors::ApiError};
use webcyclone_ui::{
    Startup,
    projects::{Setup, native},
    runtime::ThreadPool,
};

/// How the program opens a project: the files of the person who runs it, the built-in plugins of this build.
pub fn startup(project: PathBuf) -> Startup {
    let mut startup = Startup::new(project);
    startup.register_plugins = register_builtin_plugins;
    startup.register_plugins_with_views = register_builtin_views;
    startup
}

/// What the windows of the program are made with (UI-8).
pub fn setup() -> Setup {
    Setup {
        opening: startup,
        // Without a directory for the files of the person a project says so itself.
        paths: Paths::of_user().ok(),
        register_themes,
        runtime: Arc::new(ThreadPool::shared()),
    }
}

/// The themes of the build, for the windows without a project put together.
fn register_themes(registry: &Registry) -> Vec<ApiError> {
    #[cfg(feature = "builtin-themes")]
    {
        let themes = webcyclone_builtin_themes::themes();
        let registered = registry.register(themes, webcyclone_core::TrustLevel::BuiltIn);
        registered.err().into_iter().collect()
    }
    #[cfg(not(feature = "builtin-themes"))]
    {
        let _ = registry;
        Vec::new()
    }
}

/// Runs the application until it quits: the project of the command line and the ones of the last run (UI-8, REL-3).
pub fn run(options: cli::Options) {
    // Third-party plugins are not started by the window of stage R yet: `--safe-mode` changes nothing.
    let cli::Options { project, rune, .. } = options;
    rune::prewarm_gpu();
    native::run(setup(), project, rune);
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
