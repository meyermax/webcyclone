//! What a person can do at once about an error of a third-party plugin (docs/decisions/0214): answer what it asks to be
//! allowed, or trust the project, where a plugin runs no program before. The window of the plugin and its list show it
//! beside the error; without it the person reads what is wrong and looks for the command themselves.

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Registry,
    api::{
        commands::{Argument, Command},
        errors::ApiError,
    },
};

use crate::projects::plugin::TRUST_PROJECT;

/// The command of the window Plugins that shows the question about the plugin it gets as `plugin`.
pub const REVIEW_PERMISSIONS: &str = "plugins.review-permissions";

/// A command and what its button says.
pub struct Remedy {
    pub command: &'static str,
    pub title: String,
    pub arguments: Vec<Argument>,
}

/// Whether the plugin could do it in a project that the person trusts.
pub fn waits_for_trust(error: &ApiError) -> bool {
    let codes = [
        ErrorCode::ProcessesUntrusted,
        ErrorCode::TerminalsUntrusted,
        ErrorCode::ProjectUntrusted,
    ];
    codes.iter().any(|code| error.code == code.as_str())
}

/// What helps with the error of `plugin`; `None`: nothing, or this build does not have the command.
pub fn of(error: &ApiError, plugin: &str, registry: &Registry) -> Option<Remedy> {
    let remedy = if waits_for_trust(error) {
        Remedy {
            command: TRUST_PROJECT,
            title: t!("remedy.trust").into_owned(),
            arguments: Vec::new(),
        }
    } else if error.code == ErrorCode::PermissionsNotGranted.as_str() {
        Remedy {
            command: REVIEW_PERMISSIONS,
            title: t!("remedy.permissions").into_owned(),
            arguments: vec![Argument::new("plugin", plugin)],
        }
    } else {
        return None;
    };
    registry.find::<Command>(remedy.command).map(|_| remedy)
}
