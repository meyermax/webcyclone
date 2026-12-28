//! The WebCyclone application: the command line, the windows of the projects on Rune and the set of built-in plugins
//! (docs/decisions/0155, 0164).

pub mod agent_changes;
mod agent_edits;
mod agent_session;
mod builtin;
pub mod cli;
#[cfg(feature = "builtin-git")]
mod clone;
pub mod control;
pub mod ctl;
mod grammars;
pub mod language_servers;
mod launcher;
mod merge;
pub mod permissions;
mod plugin;
pub mod plugin_folders;
mod plugin_tests;
mod plugins_service;
pub mod port;
pub mod program;
pub mod projects;
mod recordings;
pub mod rust_compiler;
#[cfg(feature = "builtin-terminal")]
mod shell_scripts;
pub mod terminal_command;
mod terminate;

use std::{path::PathBuf, sync::Arc};

pub use agent_session::AgentStartup;
pub use builtin::{
    PluginWithViews, RegisteredViews, register_builtin_plugins, register_builtin_views,
    register_views,
};
use webcyclone_core::{Paths, Registry, SecretService, api::errors::ApiError, program_log};
use webcyclone_ui::{
    Startup,
    projects::{Setup, native},
    runtime::ThreadPool,
};

use crate::program::{PluginStartup, Program, ProgramStartup};

/// How the program opens a project: the files of the person who runs it, the built-in plugins of this build.
pub fn startup(project: PathBuf) -> Startup {
    let mut startup = Startup::new(project);
    startup.register_plugins = register_builtin_plugins;
    startup.register_plugins_with_views = register_builtin_views;
    startup
}

/// What the windows of the program are made with (UI-8), and the program behind them: the third-party plugins, the
/// control API. With `safe_mode` no third-party plugin is looked for or run (PL-19) and an agent only reads.
pub fn setup(safe_mode: bool) -> Setup {
    // Without a directory for the files of the person a project says so itself.
    let user = Paths::of_user().ok();
    let control = user.as_ref().map(|user| {
        let settings = Some(user.settings());
        let mut control =
            control::ControlStartup::new(user.data_dir().to_owned(), settings, safe_mode);
        control.configuration = Some(user.clone());
        control
    });
    let behind = ProgramStartup {
        user: user.clone(),
        plugins: PluginStartup {
            safe_mode,
            ..PluginStartup::default()
        },
        control,
        runtime: None,
        secrets: Some(SecretService::of_the_system()),
    };
    Setup {
        opening: startup,
        paths: user,
        register_themes,
        runtime: Arc::new(ThreadPool::shared()),
        behind: Some(Box::new(move |main| Program::start(main, behind))),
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
    let cli::Options {
        project,
        rune,
        safe_mode,
    } = options;
    // The socket of the control API adds connections to the 256 files an application from Finder may open.
    control::raise_descriptor_limit();
    terminate::listen();
    // A run of the tools of Rune is not the program of the person.
    if rune.is_empty()
        && let Ok(user) = Paths::of_user()
    {
        program_log::begin(user.data_dir());
        program_log::say(
            program_log::Level::Info,
            &webcyclone_ui::projects::logs::build(),
        );
    }
    rune::prewarm_gpu();
    native::run(setup(safe_mode), project, rune, cli::refuse);
}

// The code of a plugin in TypeScript is built by the host (docs/decisions/0079); this crate names the versions they
// speak.
use webcyclone_plugin_api as _;
use webcyclone_plugin_typescript as _;

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
