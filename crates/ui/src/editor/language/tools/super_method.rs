//! Go to Super Method (E15, NV-02, NAV-8, docs/decisions/0039): from the member the caret is in to the ones it implements
//! or overrides. The contract has no question for it: the symbols of the document say which member it is, the marks of
//! its line where it leads.

use rust_i18n::t;
use webcyclone_core::{
    Answer, Request,
    api::{
        errors::ApiError,
        languages::{DocumentSymbol, LineMarkKind, Location, SymbolKind},
        text::{Position, Range},
    },
};

use super::{Asked, Found, Said, Services, WAITING_NOTE_AFTER, ask, asked, failed, rows_of};
use crate::editor::Editor;

type Symbols = Request<Option<Answer<Vec<DocumentSymbol>>>>;

/// One place opens, more are a list, none is said with the name of the member.
pub(in crate::editor) fn go(editor: &mut Editor) {
    let Some((services, asked)) = asked(editor) else {
        return;
    };
    // Asked now, in the order of the events of documents, not when the task runs.
    let symbols = services.calls.document_symbols(&asked.record);
    ask(editor, move |say| async move {
        let version = asked.record.version;
        let title = t!("editor.code_view.super_method.title").into_owned();
        let mut found = std::pin::pin!(above(&services, &asked, symbols));
        let early = futures_lite::future::or(async { Some(found.as_mut().await) }, async {
            services.runtime.timer(WAITING_NOTE_AFTER).await;
            None
        })
        .await;
        let found = match early {
            Some(found) => found,
            None => {
                let note = t!("editor.tools.waiting", what = title).into_owned();
                say.say(Said::Tool(Found::Waiting(note)));
                found.await
            }
        };
        let text = match found {
            Ok((_, places)) if !places.is_empty() => {
                let rows = match places.len() {
                    1 => Vec::new(),
                    _ => rows_of(&places, &services).await,
                };
                return Found::Places {
                    version,
                    title,
                    places,
                    rows,
                };
            }
            Ok((Some(name), _)) => {
                t!("editor.code_view.super_method.none", name = name).into_owned()
            }
            Ok((None, _)) => t!("editor.tools.nothing", what = title).into_owned(),
            Err(error) => failed(&title, &error.message),
        };
        Found::Note {
            version: Some(version),
            text,
        }
    });
}

/// The member the caret is in and the ones above it.
async fn above(
    services: &Services,
    asked: &Asked,
    symbols: Result<Symbols, ApiError>,
) -> Result<(Option<String>, Vec<Location>), ApiError> {
    let symbols = symbols?.await?.map(|answer| answer.value);
    let Some(member) = member_at(symbols.unwrap_or_default(), asked.position) else {
        return Ok((None, Vec::new()));
    };
    let name = member.selection.start;
    let line = Range::new(Position::new(name.line, 0), Position::new(name.line + 1, 0));
    let marks = services.calls.line_marks(&asked.record, line)?.await?;
    let marks = marks.map(|answer| answer.value).unwrap_or_default();
    let above = marks.into_iter().filter(|mark| {
        let is_above = matches!(
            mark.kind,
            LineMarkKind::Implements | LineMarkKind::Overrides
        );
        is_above && mark.name.start == name
    });
    let places = above.flat_map(|mark| mark.targets).collect();
    Ok((Some(member.name), places))
}

/// The innermost member around a place.
fn member_at(symbols: Vec<DocumentSymbol>, at: Position) -> Option<DocumentSymbol> {
    let members = symbols.into_iter().filter(|symbol| {
        matches!(symbol.kind, SymbolKind::Method | SymbolKind::Property)
            && symbol.range.start <= at
            && at <= symbol.range.end
    });
    members.max_by_key(|symbol| symbol.depth)
}
