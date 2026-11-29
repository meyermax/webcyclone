//! The WebCyclone application: the command line, the windows and the set of built-in plugins.

mod application;
mod benchmark;
mod builtin;
pub mod cli;
mod downloads;
mod plugin;
mod projects;
mod runtime;
mod session;
mod startup_report;
mod trust;

pub use application::{Application, Reports, Startup, gpui_application, launch, run, start};
pub use benchmark::{KeystrokeTimes, Measurement, Scenario, benchmark};
pub use builtin::register_builtin_plugins;
pub use plugin::QUIT;
pub use projects::{
    Opened, ProjectWindow, build, close_project, open_project, project_of, project_windows,
    projects, running,
};
pub use session::{REOPEN_PROJECTS, WAITING_ID};
pub use startup_report::{Milestone, WindowState, report_startup};
pub use trust::{KEEP_UNTRUSTED_ID, TRUST_ID, TRUST_PROJECT, TRUST_QUESTION_ID};

// The dependencies are part of the architecture before there is code that uses them.
use webcyclone_control_api as _;
use webcyclone_plugin_api as _;
use webcyclone_plugin_host as _;

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
