//! The open project a call of a method of a project is about: its root as `app.info` lists it (`Call::project`).
//! Step 4 of stage 5 (docs/decisions/0096); every handler of a method of a project finds its stores here.
//!
//! The call runs in the window of its project (`super::channel`). A project of the last run that waits for the person to
//! look at it (REL-3) is put together as its window does when it comes to the front
//! (`webcyclone_ui::projects::put_together_behind`), without bringing it there: nothing is activated, no window is shown,
//! no question is asked — its third-party plugins are registered and their code waits for the first frame of its window,
//! as it would. A project whose directory is open in another window by another name answers from that one and is not put
//! together: putting it together brings the other one to the front (docs/decisions/0044). While the tabs of such a
//! project are opening again, what its editor has is not all it will have: the methods of its documents answer
//! `project.opening`, and the agent calls again.

use std::path::Path;

use webcyclone_control_api::{Call, project};
use webcyclone_core::api::errors::ApiError;
use webcyclone_ui::{State, projects::put_together_behind};

use crate::{
    program,
    projects::{self, Application},
};

/// The project of `call`, put together if it waits.
pub(crate) fn of_call(cx: &mut State, call: &Call) -> Result<Application, ApiError> {
    let root = call.project().unwrap_or(Path::new(""));
    let open = program::of_window(cx).open_at(root);
    let open = open.ok_or_else(|| project::closed(root))?;
    projects::application(&open)
        .or_else(|| projects::of_window(put_together_behind(cx)?))
        .ok_or_else(|| project::not_put_together(root))
}

/// The project of `call` for a method of its documents: refused while its tabs are opening again (REL-3).
pub(crate) fn with_documents(cx: &mut State, call: &Call) -> Result<Application, ApiError> {
    let app = of_call(cx, call)?;
    if cx.projects.is_restoring() {
        let root = call.project().unwrap_or(Path::new(""));
        return Err(project::opening(root));
    }
    Ok(app)
}

/// Whether the project of `call` is open, for a method that reads its window as it is: one that waits stays as the person
/// left it.
pub(super) fn is_open(cx: &State, call: &Call) -> Result<(), ApiError> {
    let root = call.project().unwrap_or(Path::new(""));
    let open = program::of_window(cx).open_at(root);
    open.map(drop).ok_or_else(|| project::closed(root))
}
