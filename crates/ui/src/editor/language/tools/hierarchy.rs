//! What the window Hierarchy starts with (N28, NV-38, NV-39, docs/decisions/0186): the function or the type whose name is
//! at the caret, as the provider of the language knows it.

use rust_i18n::t;
use webcyclone_core::api::{
    code_insight::Hierarchy, documents::Document as Record, text::Position,
};

use super::{Asked, Found, ask, asked, failed, services, waited};
use crate::editor::{Editor, language::hierarchy::Opened};

/// Asks for the tree of the name at the caret, or again about the name of a tree that is shown.
pub(in crate::editor) fn ask_tree(
    editor: &mut Editor,
    hierarchy: Hierarchy,
    again: Option<(Record, Position, String)>,
) {
    let is_again = again.is_some();
    let asked = match again {
        None => asked(editor),
        Some((record, position, name)) => services(editor).map(|services| {
            let asked = Asked {
                record,
                position,
                name,
            };
            (services, asked)
        }),
    };
    let Some((services, asked)) = asked else {
        return;
    };
    let title = match hierarchy {
        Hierarchy::Calls => t!("editor.code_view.commands.call_hierarchy"),
        Hierarchy::Types => t!("editor.code_view.commands.type_hierarchy"),
    };
    let title = title.into_owned();
    let is_known = services
        .calls
        .has_feature(&asked.record.language, hierarchy.feature());
    // Asked now, in the order of the events of documents, not when the task runs.
    let request = is_known.then(|| {
        let calls = &services.calls;
        calls.prepare_hierarchy(&asked.record, asked.position, hierarchy)
    });
    ask(editor, move |say| async move {
        // A tree of the text as it was is a tree; without a name the note is about the place of the caret.
        let note = |text| Found::Note {
            version: Some(asked.record.version),
            text,
        };
        let answer = match request {
            Some(Ok(request)) => waited(&services, request, &title, &say).await,
            Some(Err(error)) => Err(error),
            None => {
                let nobody = t!("editor.code_view.hierarchy.no_provider", what = title);
                return note(nobody.into_owned());
            }
        };
        let found = match answer {
            Ok(found) => found.map(|answer| (answer.provider, answer.value)),
            Err(error) => return note(failed(&title, &error.message)),
        };
        let base = found.and_then(|(provider, items)| Some((provider, items.into_iter().next()?)));
        let nothing = match (base, hierarchy) {
            (Some((provider, base)), _) => {
                return Found::Hierarchy(Opened {
                    provider,
                    base,
                    hierarchy,
                    again: is_again,
                });
            }
            (None, Hierarchy::Calls) => t!("editor.code_view.hierarchy.no_function"),
            (None, Hierarchy::Types) => t!("editor.code_view.hierarchy.no_type"),
        };
        note(nothing.into_owned())
    });
}
