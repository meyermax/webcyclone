//! The WebCyclone application: the command line, the windows and the set of built-in plugins.

pub mod agent_changes;
mod agent_session;
mod application;
mod benchmark;
mod builtin;
pub mod cli;
pub mod control;
pub mod ctl;
mod downloads;
mod finishing;
pub mod grammars;
pub mod language_servers;
mod menu;
mod on_screen;
mod open;
mod permissions;
mod plugin;
pub mod plugin_tests;
mod plugins_service;
pub mod port;
mod projects;
mod recent;
pub mod recordings;
mod runtime;
mod rust_compiler;
mod session;
mod startup_report;
mod switcher;
mod tabs;
mod terminate;
mod trust;
mod unseen;
mod unwritten;
mod welcome;

pub use agent_session::AgentStartup;
pub use application::{
    Application, Launching, PluginStartup, Reports, Startup, gpui_application, launch, launch_any,
    run, start, start_without_project,
};
pub use benchmark::{
    KeystrokeTimes, Measurement, PluginCost, Scenario, VERSION_FILE, benchmark,
    benchmark_without_focus, state_name,
};
pub use builtin::{
    PluginWithViews, RegisteredViews, register_builtin_plugins, register_builtin_views,
    register_views,
};
pub use finishing::{NOW_ID as FINISHING_NOW_ID, WAITING_ID as FINISHING_ID};
pub use menu::{Hide, HideOthers, Minimize, ShowAll, Unavailable, Zoom};
pub use open::{open_directory, open_from_system};
pub use permissions::{
    PERMISSIONS_ALLOW_ID, PERMISSIONS_DONT_ALLOW_ID, PERMISSIONS_LINE_ID, PERMISSIONS_QUESTION_ID,
    PERMISSIONS_WHO_ID, PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, PLUGINS_ASK, PermissionLine,
    REVOKE_PLUGIN_PERMISSIONS, lines as permission_lines,
    lines_with_programs as permission_lines_with_programs,
};
pub use plugin::{
    CLOSE_PROJECT, NEXT_PROJECT, OPEN_PROJECT, PREVIOUS_PROJECT, QUIT, RECENT_PROJECTS,
};
pub use projects::{
    Opened, ProjectWindow, active_project, build, close_project, open_project, project_of,
    project_windows, projects, reopen, running, window_options,
};
pub use rust_compiler::{
    DOWNLOAD_RUST_COMPILER, RUST_COMPILER_DETAIL_ID, RUST_COMPILER_DONT_DOWNLOAD_ID,
    RUST_COMPILER_DOWNLOAD_ID, RUST_COMPILER_NEEDED, RUST_COMPILER_QUESTION_ID,
};
pub use session::{REOPEN_PROJECTS, WAITING_ID, WAITING_RETRY_ID};
pub use startup_report::{Milestone, WindowState, report_startup};
pub use switcher::{
    BADGE_COLORS, BADGE_LETTERS, Look, LookAt, PROJECT_BUTTON_ID, PROJECT_LIST_ID,
    PROJECT_LIST_NOTE_ID, ProjectButton, ProjectList, click_project_button, look_at_the_disk_with,
    project_button, project_list, read_the_disk,
};
pub use trust::{KEEP_UNTRUSTED_ID, TRUST_ID, TRUST_PROJECT, TRUST_QUESTION_ID};
pub use welcome::{
    WELCOME_ID, WELCOME_OPEN_ID, WELCOME_RECENT_ID, open_without_project, welcome_window,
};

// The dependencies are part of the architecture before there is code that uses them.
use webcyclone_plugin_api as _;
use webcyclone_plugin_typescript as _;

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
