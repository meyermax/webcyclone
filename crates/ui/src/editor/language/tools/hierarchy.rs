//! What the window Hierarchy starts with (N28, NV-38, NV-39, docs/decisions/0186): the function or the type whose name is
//! at the caret, as the provider of the language knows it.

use rust_i18n::t;
use webcyclone_core::{
    Answer, Request,
    api::{
        code_insight::{Hierarchy, HierarchyItem},
        documents::Document as Record,
        errors::ApiError,
        languages::{DocumentSymbol, SymbolKind},
        text::Position,
    },
};

use super::{Asked, Found, Said, Say, Services, ask, asked, failed, services, waited};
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
                    method: None,
                    again: is_again,
                });
            }
            (None, Hierarchy::Calls) => t!("editor.code_view.hierarchy.no_function"),
            (None, Hierarchy::Types) => t!("editor.code_view.hierarchy.no_type"),
        };
        note(nothing.into_owned())
    });
}

/// Asks for the tree of the type whose method the caret is in (NV-40): the symbols of the document say which one it is.
pub(in crate::editor) fn ask_method(editor: &mut Editor) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    let title = t!("editor.code_view.commands.method_hierarchy").into_owned();
    let hierarchy = Hierarchy::Types;
    let is_known = services
        .calls
        .has_feature(&asked.record.language, hierarchy.feature());
    // Asked now, in the order of the events of documents, not when the task runs.
    let symbols = is_known.then(|| services.calls.document_symbols(&asked.record));
    ask(editor, move |say| async move {
        let note = |text: String| Found::Note {
            version: Some(asked.record.version),
            text,
        };
        let Some(symbols) = symbols else {
            let nobody = t!("editor.code_view.hierarchy.no_provider", what = title);
            return note(nobody.into_owned());
        };
        match base_of(&services, &asked, symbols, &title, &say).await {
            Ok(Some((provider, base, method))) => Found::Hierarchy(Opened {
                provider,
                base,
                hierarchy,
                method: Some(method),
                again: false,
            }),
            Ok(None) => note(t!("editor.code_view.hierarchy.no_method").into_owned()),
            Err(error) => note(failed(&title, &error.message)),
        }
    });
}

/// The type whose method the caret is in, with its provider, and the name of the method.
async fn base_of(
    services: &Services,
    asked: &Asked,
    symbols: Result<Request<Option<Answer<Vec<DocumentSymbol>>>>, ApiError>,
    title: &str,
    say: &Say<Said>,
) -> Result<Option<(String, HierarchyItem, String)>, ApiError> {
    let symbols = waited(services, symbols?, title, say).await?;
    let symbols = symbols.map(|answer| answer.value).unwrap_or_default();
    let Some((of_type, method)) = method_at(&symbols, asked.position) else {
        return Ok(None);
    };
    let name = of_type.selection.start;
    let base = (services.calls).prepare_hierarchy(&asked.record, name, Hierarchy::Types)?;
    let base = waited(services, base, title, say).await?;
    Ok(base.and_then(|answer| {
        let base = answer.value.into_iter().next()?;
        Some((answer.provider, base, method.name.clone()))
    }))
}

/// The method around a place, and the class or the interface it is of. A function in a method is no method.
fn method_at(
    symbols: &[DocumentSymbol],
    at: Position,
) -> Option<(&DocumentSymbol, &DocumentSymbol)> {
    let mut of_type: Vec<&DocumentSymbol> = Vec::new();
    let mut found = None;
    for symbol in symbols {
        of_type.truncate(symbol.depth as usize);
        let around = of_type.last().copied();
        of_type.push(symbol);
        let is_a_type = |kind| matches!(kind, SymbolKind::Class | SymbolKind::Interface);
        let is_a_member = matches!(symbol.kind, SymbolKind::Method | SymbolKind::Property);
        let is_here = symbol.range.start <= at && at <= symbol.range.end;
        if let Some(around) = around.filter(|around| is_a_type(around.kind))
            && is_a_member
            && is_here
        {
            found = Some((around, symbol));
        }
    }
    found
}
