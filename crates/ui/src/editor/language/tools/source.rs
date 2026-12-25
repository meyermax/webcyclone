//! Go to Source Definition (N26, NV-05, docs/decisions/0186): from a name of a package to the code the package was built
//! from, where Go to Declaration leads to its `.d.ts`. A name without such code has its declaration.

use rust_i18n::t;
use webcyclone_core::api::{
    errors::ApiError,
    languages::{Location, Target},
};

use super::{Asked, Found, Places, Said, Say, Services, answered, ask, asked, failed, rows_of};
use crate::editor::Editor;

pub const GO_TO_SOURCE: &str = "editor.go-to-source-definition";

/// One place opens, more are a list, none is said with the name.
pub(in crate::editor) fn go(editor: &mut Editor) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    // Asked now, in the order of the events of documents, not when the task runs.
    let sources = services.calls.sources(&asked.record, asked.position);
    let declared = (services.calls).locate(&asked.record, asked.position, Target::Declaration);
    ask(editor, move |say| async move {
        let version = asked.record.version;
        let title = t!("editor.code_view.source.title").into_owned();
        match found(&services, &asked, [sources, declared], &title, &say).await {
            Ok(places) if places.is_empty() => {
                let text = match asked.name.is_empty() {
                    true => t!("editor.tools.nothing", what = title),
                    false => t!("editor.code_view.source.none", name = asked.name),
                };
                Found::Note {
                    version: Some(version),
                    text: text.into_owned(),
                }
            }
            Ok(places) => {
                let rows = match places.len() {
                    1 => Vec::new(),
                    _ => rows_of(&places, &services).await,
                };
                Found::Places {
                    version,
                    title,
                    places,
                    rows,
                }
            }
            Err(error) => Found::Note {
                version: Some(version),
                text: failed(&title, &error.message),
            },
        }
    });
}

/// The code, or the declaration when there is none. The place of the caret leads nowhere.
async fn found(
    services: &Services,
    asked: &Asked,
    [sources, declared]: [Result<Places, ApiError>; 2],
    title: &str,
    say: &Say<Said>,
) -> Result<Vec<Location>, ApiError> {
    // A provider that has no answer, or fails, may still know the declaration.
    let sources = answered(services, sources?, title, say).await;
    let mut places = sources.unwrap_or_default();
    places.retain(|place| !asked.is_here(place));
    if places.is_empty() {
        places = answered(services, declared?, title, say).await?;
        places.retain(|place| !asked.is_here(place));
    }
    Ok(places)
}
