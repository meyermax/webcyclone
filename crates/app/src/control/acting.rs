//! What the handlers of the methods that act share (step 5 of stage 5, docs/decisions/0097): the open project of a
//! call, the context of its window, what is closed to an agent there, and the wait of the thread of the repository of
//! the configuration for the core.

use std::{future::Future, path::Path};

use gpui_kit::App;
use webcyclone_control_api::{
    Call,
    commands::acting,
    policy::{self, Facts},
};
use webcyclone_core::{AgentRule, ContextKeys, api::errors::ApiError, documents::DocumentStore};

use crate::{application::Application, projects};

/// The open project of a call of a method of a project, as `app.info` lists it.
pub(super) fn project_of(cx: &App, call: &Call) -> Result<Application, ApiError> {
    let root = call.project().unwrap_or(Path::new(""));
    let open = projects::projects_in_open_order(cx).into_iter();
    open.into_iter()
        .find(|app| {
            let given = app.paths.root();
            given == root || projects::real_path(given) == root
        })
        .ok_or_else(|| acting::project_closed(root))
}

/// The context keys of the window of the project where the focus is now: what a command needs to be available, read
/// without moving the focus. Empty when the window is gone.
pub(super) fn context_of(app: &Application, cx: &mut App) -> ContextKeys {
    app.window
        .update(cx, |_, window, _| {
            webcyclone_ui::commands::context_keys(window)
        })
        .unwrap_or_default()
}

/// Whether a document of the project has changes that are not on the disk.
pub(super) fn unsaved(documents: &DocumentStore) -> bool {
    let open = documents.documents().into_iter();
    open.into_iter().any(|document| {
        documents
            .get(&document.path)
            .is_some_and(|open| open.is_modified)
    })
}

/// What the agent may not run, for what a plugin starts in a call of the agent (AG-5): the rule of the control API
/// with the unsaved documents of the project; the answers of confirmations are refused to every plugin by the core.
pub(super) fn agent_rule(app: &Application) -> AgentRule {
    let documents = app.documents.store().clone();
    std::sync::Arc::new(move |command: &str| {
        let facts = Facts {
            confirmation_answer: false,
            unsaved: unsaved(&documents),
        };
        policy::may_execute(command, facts)
    })
}

/// Waits for the core on the thread of the repository of the configuration, in the turn of a change: never on the
/// main thread (AR-4).
pub(super) fn wait<T>(future: impl Future<Output = T>) -> T {
    futures_lite::future::block_on(future)
}
