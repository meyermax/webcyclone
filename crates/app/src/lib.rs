//! The WebCyclone application: the command line, the window of a project on Rune and the set of built-in plugins
//! (stage R, docs/decisions/0155).

pub mod agent_changes;
mod agent_session;
mod builtin;
pub mod cli;
pub mod control;
pub mod ctl;
mod language_servers;
pub mod permissions;
mod plugin;
mod plugin_tests;
mod plugins_service;
pub mod port;
pub mod program;
pub mod projects;
mod recordings;
pub mod rust_compiler;
mod terminate;

use std::path::PathBuf;

pub use agent_session::AgentStartup;
pub use builtin::{
    PluginWithViews, RegisteredViews, register_builtin_plugins, register_builtin_views,
    register_views,
};
use webcyclone_core::Paths;
use webcyclone_ui::{Startup, State};

use crate::program::{PluginStartup, Program, ProgramStartup};

/// How the program opens a project: the files of the person who runs it, the built-in plugins of this build.
pub fn startup(project: PathBuf) -> Startup {
    let mut startup = Startup::new(project);
    startup.register_plugins = register_builtin_plugins;
    startup.register_plugins_with_views = register_builtin_views;
    startup
}

/// The state of the window the command line asks for: the project of the directory, or the window without a project
/// (RU-2, UI-8). The program behind the window — the third-party plugins, the control API — starts with it; with
/// `safe_mode` no third-party plugin is looked for or run (PL-19) and an agent only reads.
pub fn window_state(project: Option<PathBuf>, safe_mode: bool) -> State {
    let user = Paths::of_user().ok();
    let control = user.as_ref().map(|user| {
        let settings = Some(user.settings());
        let mut control =
            control::ControlStartup::new(user.data_dir().to_owned(), settings, safe_mode);
        control.configuration = Some(user.clone());
        control
    });
    let mut state = State::without_project(Some(startup));
    Program::start(
        &mut state,
        ProgramStartup {
            user,
            plugins: PluginStartup {
                safe_mode,
                ..PluginStartup::default()
            },
            control,
            runtime: None,
        },
    );
    if let Some(project) = project {
        state.open(startup(project));
    }
    state
}

/// Runs the application until it quits.
pub fn run(options: cli::Options) {
    let cli::Options {
        project,
        rune,
        safe_mode,
    } = options;
    // The socket of the control API adds connections to the 256 files an application from Finder may open.
    control::raise_descriptor_limit();
    terminate::listen();
    rune::prewarm_gpu();
    webcyclone_ui::app(window_state(project, safe_mode))
        .args(rune)
        .run();
}

// The code of a plugin in TypeScript is built by the host (docs/decisions/0079); this crate names the versions they
// speak.
use webcyclone_plugin_api as _;
use webcyclone_plugin_typescript as _;

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
