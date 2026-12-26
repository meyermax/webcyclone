//! The methods of the control API by groups: a file per group, the part of the name before the dot. A group lists
//! its methods once, with [`crate::table::methods!`]; the order of [`GROUPS`] and of the methods in a group is the
//! order of the reference and of the tools of MCP.

pub mod app;
pub mod changes;
pub mod code;
pub mod commands;
pub mod contract;
pub mod diagnostics;
pub mod docs;
pub mod documents;
pub mod keymap;
pub mod notifications;
pub mod plugins;
pub mod recording;
pub mod runs;
pub mod search;
pub mod settings;
pub mod status_bar;
pub mod tool_windows;
pub mod window;

use crate::table::Method;

/// Every group, in the order of the reference: the process and the documentation first, then reading a project — what
/// the person sees of the plugins after the plugins —, then acting.
pub const GROUPS: [&[Method]; 18] = [
    app::METHODS,
    docs::METHODS,
    contract::METHODS,
    documents::METHODS,
    diagnostics::METHODS,
    code::METHODS,
    plugins::METHODS,
    tool_windows::METHODS,
    search::METHODS,
    notifications::METHODS,
    status_bar::METHODS,
    window::METHODS,
    commands::METHODS,
    settings::METHODS,
    keymap::METHODS,
    changes::METHODS,
    recording::METHODS,
    runs::METHODS,
];
