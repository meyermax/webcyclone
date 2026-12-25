//! What the server knows about the code besides the features of `languages` (docs/decisions/0194): the uses of a name in
//! its document, the places that a completion leaves to fill in, the hints between the words. The trees
//! are in `hierarchy.rs`.

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    BoxFuture,
    code_insight::{
        CallDirection, Hierarchy, HierarchyCall, HierarchyItem, Highlight, HighlightKind,
        InlayHint, InlayHintKind, TabStop, TypeDirection,
    },
    code_insight_handler::CodeInsightHandler,
    documents::{Document, DocumentEdits},
    errors::ApiError,
    languages::Place,
    positions::Lines,
    text::Range,
};

use crate::{
    Lsp,
    conversation::{position, range},
    features::tab_stops,
    sync,
};

impl Lsp {
    async fn highlights_at(&self, place: Place) -> Result<Vec<Highlight>, ApiError> {
        // A server that is starting answers when it is there.
        self.server(false).await?;
        let Place { document, position } = &place;
        let path = document.path.clone();
        let answer = self
            .ask(Some(document), "textDocument/documentHighlight", |state| {
                json!({"textDocument": {"uri": state.uri(&path)}, "position": sync::position(*position)})
            })
            .await?;
        Ok(highlights(&answer))
    }

    async fn hints_of(&self, document: Document, lines: Range) -> Result<Vec<InlayHint>, ApiError> {
        self.server(false).await?;
        let path = document.path.clone();
        let text = self.host.documents.text(path.clone());
        let text = text.filter(|text| text.version == document.version);
        let text = text.ok_or_else(|| self.stale(&path))?.text;
        // The core asks up to the line after the last one: the server knows no place after the end of the text.
        let known = Lines::new(&text);
        let part = known.range(&text, known.offsets(&text, lines));
        let answer = self
            .ask(
                Some(&document),
                "textDocument/inlayHint",
                |state| json!({"textDocument": {"uri": state.uri(&path)}, "range": sync::range(part)}),
            )
            .await?;
        let mut hints = inlay_hints(&answer);
        hints.retain(|hint| lines.start <= hint.position && hint.position < lines.end);
        Ok(hints)
    }
}

fn inlay_hints(answer: &Value) -> Vec<InlayHint> {
    let found = answer.as_array().map(Vec::as_slice).unwrap_or_default();
    let found = found.iter().filter_map(|hint| {
        let label = match &hint["label"] {
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["value"].as_str())
                .collect(),
            label => label.as_str()?.to_owned(),
        };
        Some(InlayHint {
            position: position(&hint["position"])?,
            label,
            kind: match hint["kind"].as_u64() {
                Some(1) => InlayHintKind::Type,
                Some(2) => InlayHintKind::Parameter,
                _ => InlayHintKind::Other,
            },
            padding_left: hint["paddingLeft"].as_bool() == Some(true),
            padding_right: hint["paddingRight"].as_bool() == Some(true),
        })
    });
    let mut hints: Vec<InlayHint> = found.filter(|hint| !hint.label.is_empty()).collect();
    hints.sort_by_key(|hint| hint.position);
    hints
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

    fn inlay_hints(
        &self,
        provider: String,
        document: Document,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<InlayHint>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if !self.can("inlayHintProvider") {
                return Ok(Vec::new());
            }
            self.hints_of(document, lines).await
        })
    }

    fn prepare_hierarchy(
        &self,
        provider: String,
        place: Place,
        hierarchy: Hierarchy,
    ) -> BoxFuture<'_, Result<Vec<HierarchyItem>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            self.hierarchy_at(place, hierarchy).await
        })
    }

    fn calls(
        &self,
        provider: String,
        data: String,
        direction: CallDirection,
    ) -> BoxFuture<'_, Result<Vec<HierarchyCall>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            self.calls_of(&data, direction).await
        })
    }

    fn types(
        &self,
        provider: String,
        data: String,
        direction: TypeDirection,
    ) -> BoxFuture<'_, Result<Vec<HierarchyItem>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            self.types_of(&data, direction).await
        })
    }

    fn preview_code_action(
        &self,
        provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Option<Vec<DocumentEdits>>, ApiError>> {
        Box::pin(async move {
            // A fix of ESLint is an edit and nothing more.
            if self.is_eslint(&provider) {
                return self.fix_of(&document, &data).map(Some);
            }
            self.the_server(&provider)?;
            self.preview_of_action(document, data).await
        })
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::text::Position;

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

    /// A label may come in parts; the hints are in the order of the text; one without a text is nothing to show.
    #[test]
    fn api_the_inlay_hints_of_a_server() {
        let answer = json!([
            {"position": {"line": 1, "character": 9}, "label": [{"value": ": "}, {"value": "string"}], "kind": 1, "paddingLeft": true},
            {"position": {"line": 0, "character": 4}, "label": "name:", "kind": 2, "paddingRight": true},
            {"position": {"line": 2, "character": 0}, "label": "= 1"},
            {"position": {"line": 3, "character": 0}, "label": ""},
            {"label": "nowhere"},
        ]);
        let hint = |line, character, label: &str, kind, padding_left, padding_right| InlayHint {
            position: Position::new(line, character),
            label: label.into(),
            kind,
            padding_left,
            padding_right,
        };
        let expected = [
            hint(0, 4, "name:", InlayHintKind::Parameter, false, true),
            hint(1, 9, ": string", InlayHintKind::Type, true, false),
            hint(2, 0, "= 1", InlayHintKind::Other, false, false),
        ];
        assert_eq!(inlay_hints(&answer), expected);
        assert!(inlay_hints(&Value::Null).is_empty());
    }
}
