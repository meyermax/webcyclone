//! The open project a call of a method of a project is about: its root as `app.info` lists it (`Call::project`).
//! Step 4 of stage 5 (docs/decisions/0096); every handler of a method of a project finds its stores here.
//!
//! A project of the last run that waits for the person to look at it (REL-3) is put together as its window does when
//! it comes to the front (`projects::build`), without bringing it there: nothing is activated, no window is shown, no
//! question is asked — its third-party plugins are registered and their code waits for the first frame of its window,
//! as it would. A project whose directory is open in another window by another name answers from that one and is not
//! put together: putting it together brings the other one to the front (docs/decisions/0044). While the tabs of such a
//! project are opening again, what its editor has is not all it will have: the methods of its documents answer
//! `project.opening`, and the agent calls again.

use std::path::Path;

use gpui_kit::App;
use webcyclone_control_api::{Call, project};
use webcyclone_core::api::errors::ApiError;

use crate::{application::Application, projects, session};

/// The project of `call`, put together if it waits.
pub(crate) fn of_call(cx: &mut App, call: &Call) -> Result<Application, ApiError> {
    let root = call.project().unwrap_or(Path::new(""));
    // The roots as the snapshot of the server has them: as opened, absolute; no disk is read.
    let window = projects::roots_in_open_order(cx)
        .into_iter()
        .find(|(_, open)| std::path::absolute(open).is_ok_and(|open| open == root))
        .map(|(window, _)| window.window_id());
    let Some(window) = window else {
        return Err(project::closed(root));
    };
    if let Some(app) = projects::project_of(window, cx) {
        return Ok(app);
    }
    if let Some((_, other)) = projects::same_directory_elsewhere(window, cx) {
        return other.ok_or_else(|| project::not_put_together(root));
    }
    projects::build(window, cx).ok_or_else(|| project::not_put_together(root))
}

/// The project of `call` for a method of its documents: refused while its tabs are opening again (REL-3).
pub(crate) fn with_documents(cx: &mut App, call: &Call) -> Result<Application, ApiError> {
    let app = of_call(cx, call)?;
    if session::is_restoring(app.window.window_id(), cx) {
        let root = call.project().unwrap_or(Path::new(""));
        return Err(project::opening(root));
    }
    Ok(app)
}
