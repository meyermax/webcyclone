//! The open project a call of a method of a project is about: its root as `app.info` lists it (`Call::project`).
//! Step 4 of stage 5 (docs/decisions/0096); every handler of a method of a project finds its stores here.
//!
//! The window on Rune has one project and restores none yet (docs/decisions/0165): no project waits for the person to
//! look at it, so the errors `project.opening` and `project.not-put-together` of `main` never come here. They come back
//! with the windows of several projects (RS-3).

use std::path::Path;

use webcyclone_control_api::{Call, project};
use webcyclone_core::api::errors::ApiError;
use webcyclone_ui::State;

use crate::projects::{self, Application};

/// The project of `call`.
pub(crate) fn of_call(cx: &State, call: &Call) -> Result<Application, ApiError> {
    let root = call.project().unwrap_or(Path::new(""));
    // The roots as the snapshot of the server has them: as opened, absolute; no disk is read.
    projects::projects_in_open_order(cx)
        .into_iter()
        .find(|app| std::path::absolute(app.paths.root()).is_ok_and(|open| open == root))
        .ok_or_else(|| project::closed(root))
}
