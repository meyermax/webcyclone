//! Which project a call of a method of a project is about (`table::Scope::Project`).

use std::path::{Path, PathBuf};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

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
