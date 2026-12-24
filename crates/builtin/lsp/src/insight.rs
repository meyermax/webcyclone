//! What the server knows about the code besides the features of `languages` (docs/decisions/0194): the uses of a name in
//! its document, the places that a completion leaves to fill in.

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    BoxFuture,
    code_insight::{Highlight, HighlightKind, TabStop},
    code_insight_handler::CodeInsightHandler,
    documents::Document,
    errors::ApiError,
    languages::Place,
};

use crate::{Lsp, conversation::range, features::tab_stops, sync};

impl Lsp {
    async fn highlights_at(&self, place: Place) -> Result<Vec<Highlight>, ApiError> {
        let Place { document, position } = &place;
        let path = document.path.clone();
        let answer = self
            .ask(Some(document), "textDocument/documentHighlight", |state| {
                json!({"textDocument": {"uri": state.uri(&path)}, "position": sync::position(*position)})
            })
            .await?;
        Ok(highlights(&answer))
    }
}

fn highlights(answer: &Value) -> Vec<Highlight> {
    let found = answer.as_array().map(Vec::as_slice).unwrap_or_default();
    let found = found.iter().filter_map(|highlight| {
        Some(Highlight {
            range: range(&highlight["range"])?,
            kind: match highlight["kind"].as_u64() {
                Some(3) => HighlightKind::Write,
                _ => HighlightKind::Read,
            },
        })
    });
    found.collect()
}

impl CodeInsightHandler for Lsp {
    fn highlights(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Highlight>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if !self.can("documentHighlightProvider") {
                return Ok(Vec::new());
            }
            self.highlights_at(place).await
        })
    }

    /// The server is not asked: they are in the item.
    fn tab_stops(
        &self,
        provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<TabStop>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            let item = serde_json::from_str(&data);
            let item: Value = item.map_err(|_| self.unexpected("completion data"))?;
            Ok(tab_stops(&item))
        })
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::text::{Position, Range};

    use super::*;

    /// A place without a kind is one that is read; an answer that is not a list has none.
    #[test]
    fn api_the_highlights_of_a_server() {
        let place = |line: u32| json!({"start": {"line": line, "character": 1}, "end": {"line": line, "character": 4}});
        let answer = json!([
            {"range": place(0), "kind": 3},
            {"range": place(1), "kind": 2},
            {"range": place(2), "kind": 1},
            {"range": place(3)},
            {"kind": 3},
        ]);
        let found = highlights(&answer);
        let kinds: Vec<_> = found.iter().map(|highlight| highlight.kind).collect();
        let (read, write) = (HighlightKind::Read, HighlightKind::Write);
        assert_eq!(kinds, [write, read, read, read]);
        let expected = Range::new(Position::new(2, 1), Position::new(2, 4));
        assert_eq!(found[2].range, expected);
        assert!(highlights(&Value::Null).is_empty());
    }
}
