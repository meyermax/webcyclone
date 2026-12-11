//! Which project a call of a method of a project is about (`table::Scope::Project`).

use std::path::{Path, PathBuf};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

/// The project of a call is not open any more: it closed after the server took the call.
pub fn closed(root: &Path) -> ApiError {
    ErrorCode::ProjectClosed.error(
        format!("project {}", root.display()),
        "the project closed before the method started",
        "an open project",
        "call app.info for the open projects",
    )
}

/// The project of the last run that waits for the person to look at it (REL-3) could not be put together.
pub fn not_put_together(root: &Path) -> ApiError {
    ErrorCode::ProjectNotOpen.error(
        format!("project {}", root.display()),
        "the project of the last run waits for the person to look at it and could not be put together now",
        "an open project",
        "ask the person to bring the project to the front; its window says what is wrong",
    )
}

/// The project of the last run is being put together (REL-3): its documents are opening again, and what the editor has
/// now is not all it will have.
pub fn opening(root: &Path) -> ApiError {
    ErrorCode::ProjectOpening.error(
        format!("project {}", root.display()),
        "the project of the last run is being put together: its documents are opening again",
        "a project whose documents are open",
        "call again in a moment",
    )
}

/// The language servers of the project wait for their turn or start: they start one at a time in the process, and the
/// call that waits for them has run out of time (docs/decisions/0119).
pub fn starting(root: &Path) -> ApiError {
    ErrorCode::ProjectOpening.error(
        format!("project {}", root.display()),
        "the language servers of the project are starting: they start one at a time in WebCyclone, and the call \
         started them",
        "a project whose language servers run",
        "call again in a moment",
    )
}

/// The open project `requested` names — its root as `app.info` lists it, also with a `/` at the end — or, when
/// nothing is named, the only open one.
pub fn resolve(requested: Option<&str>, open: &[PathBuf]) -> Result<PathBuf, ApiError> {
    let listed = || {
        let roots: Vec<String> = open.iter().map(|root| root.display().to_string()).collect();
        if roots.is_empty() {
            "no project is open".to_owned()
        } else {
            format!("open: {}", roots.join(", "))
        }
    };
    match requested {
        Some(root) => {
            let wanted = Path::new(root);
            open.iter()
                .find(|known| known.components().eq(wanted.components()))
                .cloned()
                .ok_or_else(|| {
                    ErrorCode::ProjectNotOpen.error(
                        "params.project",
                        format!("{root} is not open in this process; {}", listed()),
                        "the root of an open project, as app.info lists it",
                        "pass a root of app.info, or ask the person to open the project",
                    )
                })
        }
        None => match open {
            [only] => Ok(only.clone()),
            [] => Err(ErrorCode::ProjectNotOpen.error(
                "params.project",
                "no project is open in this process",
                "an open project",
                "ask the person to open the project",
            )),
            _ => Err(ErrorCode::ProjectAmbiguous.error(
                "params.project",
                format!("several projects are open and none is named; {}", listed()),
                "the root of one of them in params.project",
                "pass `project` with a root app.info lists",
            )),
        },
    }
}
