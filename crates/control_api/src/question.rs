//! What a method says that asks the person first (L13, docs/decisions/0212, section 10): nothing is done without an answer,
//! and an answer is for one call.

use std::{path::Path, time::Duration};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::errors::invalid_params;

/// So long a question waits for the person. The rest of the time of a method is for the work.
pub const ANSWERED_WITHIN: Duration = Duration::from_secs(240);

/// The person pressed Deny.
pub fn refused(method: &str) -> ApiError {
    ErrorCode::ControlPersonRefused.error(
        format!("method {method}"),
        "the person read the question in WebCyclone and refused: nothing was changed or run",
        "a change or a run that the person agrees to",
        "do not call again with the same input; ask the person in words what should be done instead",
    )
}

/// Nobody answered.
pub fn silent(method: &str) -> ApiError {
    ErrorCode::ControlPersonSilent.error(
        format!("method {method}"),
        format!(
            "nobody answered the question in WebCyclone in {} s: nothing was changed or run",
            ANSWERED_WITHIN.as_secs()
        ),
        "a person at the window of the project",
        "tell the person that WebCyclone will ask, then call again when they are there",
    )
}

/// What the person agreed to is another thing by now.
pub fn changed(method: &str, what: &str) -> ApiError {
    ErrorCode::ControlChangedMeanwhile.error(
        format!("method {method}"),
        format!("{what} is not what the person agreed to any more: nothing was done"),
        "files and commands that nobody changes while the person reads the question",
        "call again: the person is asked about how it is now",
    )
}

/// The project may not be changed or run for an agent.
pub fn untrusted(method: &str, root: &Path) -> ApiError {
    ErrorCode::ProjectUntrusted.error(
        format!("method {method}, project {}", root.display()),
        "the person has not said that they trust the project, so nothing of it is run or changed for an agent",
        "a project that the person trusts",
        "ask the person to trust the project in WebCyclone",
    )
}

/// The question cannot be shown whole, so it is not asked.
pub fn too_long(method: &str) -> ApiError {
    invalid_params(
        method,
        "what the person would agree to is too long to be read whole".into(),
    )
}
