//! What Quick Definition asks (N4, NV-21, NV-22, docs/decisions/0186): where the name at the caret is declared, and what
//! implements it. The declaration is shown as soon as it is known, the implementations come after it.

pub(in crate::editor) mod of_row;

use std::ops::Range as Offsets;

use webcyclone_core::api::languages::{Location, Target};

use super::{Found, Said, answered, ask, asked, failed, nothing_found, title_of};
use crate::editor::{Editor, language, text};

/// The places of a name.
#[derive(Clone, Debug)]
pub(in crate::editor) struct Definitions {
    pub version: u32,
    /// The name, in bytes of the text.
    pub range: Offsets<usize>,
    pub name: String,
    pub places: Vec<Location>,
    /// The row of the list of completion they are of; `None`: of the name at the caret.
    pub row: Option<usize>,
    /// The first answer opens the popup, a later one adds to the one that is open.
    pub is_first: bool,
    pub is_last: bool,
}

/// Asks for the declaration of the name at the caret with what implements it, or for the declaration of its type.
pub(in crate::editor) fn ask_definition(editor: &mut Editor, target: Target) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    let Some(here) = language::here(editor) else {
        return;
    };
    let at = text::offset(&here.text, asked.position);
    let range = language::word_start(&here.text, at)..language::word_end(&here.text, at);
    // Asked now, in the order of the events of documents, not when the task runs.
    let locate = |target| services.calls.locate(&asked.record, asked.position, target);
    let declared = locate(target);
    let implemented = match target {
        Target::Declaration => locate(Target::Implementation).ok(),
        _ => None,
    };
    ask(editor, move |say| async move {
        let version = asked.record.version;
        let title = title_of(target);
        let places = match declared {
            Ok(declared) => answered(&services, declared, &title, &say).await,
            Err(error) => Err(error),
        };
        let note = |text| Found::Note {
            version: Some(version),
            text,
        };
        let mut found = match places {
            Ok(places) if places.is_empty() => {
                return note(nothing_found(target, &title, &asked.name));
            }
            Ok(places) => Definitions {
                version,
                range,
                name: asked.name,
                places: once(places),
                row: None,
                is_first: true,
                is_last: implemented.is_none(),
            },
            Err(error) => return note(failed(&title, &error.message)),
        };
        if let Some(implemented) = implemented {
            say.say(Said::Tool(Found::Definitions(found.clone())));
            let more = implemented.await.ok().flatten();
            found
                .places
                .extend(more.map(|more| more.value).unwrap_or_default());
            found.places = once(found.places);
            found.is_first = false;
            found.is_last = true;
        }
        Found::Definitions(found)
    });
}

/// The places without the ones on a line that is there already: a class is among its own implementations.
fn once(places: Vec<Location>) -> Vec<Location> {
    let mut kept: Vec<Location> = Vec::with_capacity(places.len());
    for place in places {
        let is_there = |other: &Location| {
            other.path == place.path && other.range.start.line == place.range.start.line
        };
        if !kept.iter().any(is_there) {
            kept.push(place);
        }
    }
    kept
}
