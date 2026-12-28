//! What the server knows about the code besides the features of `languages` (docs/decisions/0194): the uses of a name in
//! its document, the places that a completion leaves to fill in, the hints between the words, the code behind a name. The
//! trees are in `hierarchy.rs`, the members of the types in `members.rs`.

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    BoxFuture,
    code_insight::{
        CallDirection, Hierarchy, HierarchyCall, HierarchyItem, Highlight, HighlightKind,
        InlayHint, InlayHintKind, Member, TabStop, TypeDirection, TypeMethod,
    },
    code_insight_handler::CodeInsightHandler,
    documents::{Document, DocumentEdits},
    errors::ApiError,
    languages::{Location, Place},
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
        // Another server has rules of its own about what a hint is worth.
        if self.described().is_none() {
            for hint in &mut hints {
                let after = &text[known.offset(&text, hint.position)..];
                hint.kind = kind_in_typescript(hint, after);
            }
        }
        Ok(hints)
    }

    /// The code behind the name at a place; empty when the server does not know such a question.
    async fn sources_at(&self, place: Place) -> Result<Vec<Location>, ApiError> {
        self.server(true).await?;
        let is_known = {
            let state = self.state();
            let ready = state.ready.as_ref();
            ready.is_some_and(|ready| {
                let extra = &ready.capabilities["experimental"];
                extra["customSourceDefinitionProvider"].as_bool() == Some(true)
            })
        };
        if !is_known {
            return Ok(Vec::new());
        }
        let answer = self
            .ask_at(&place, "custom/textDocument/sourceDefinition")
            .await?;
        Ok(self.locations(&answer))
    }
}

/// The kind of a hint of TypeScript: the server says of a name before an argument only that it is one, and of the value of
/// a member of an enumeration nothing. `after`: the text from the hint on.
fn kind_in_typescript(hint: &InlayHint, after: &str) -> InlayHintKind {
    match hint.kind {
        InlayHintKind::Parameter if !is_a_literal(after) => InlayHintKind::ParameterOfExpression,
        InlayHintKind::Other if hint.label.starts_with('=') => InlayHintKind::EnumValue,
        kind => kind,
    }
}

/// Whether an argument that begins a text is a literal and nothing more, as the server means it: a number, a string with or
/// without places, a regular expression, `true`, `false`, `null`, `undefined`, `NaN`, `Infinity`, each with one sign.
fn is_a_literal(argument: &str) -> bool {
    let text = argument.trim_start();
    let text = text.strip_prefix(['-', '+', '!', '~']).unwrap_or(text);
    let Some(rest) = after_a_literal(text.trim_start()) else {
        return false;
    };
    let mut rest = rest.trim_start();
    while let Some((_, after)) = rest
        .strip_prefix("/*")
        .and_then(|comment| comment.split_once("*/"))
        .or_else(|| rest.strip_prefix("//").and_then(|it| it.split_once('\n')))
    {
        rest = after.trim_start();
    }
    rest.starts_with([',', ')'])
}

/// What is after the literal that begins a text; `None`: no literal does.
fn after_a_literal(text: &str) -> Option<&str> {
    let first = text.chars().next()?;
    let is_of_a_word = |character: char| character.is_alphanumeric() || "_$".contains(character);
    match first {
        '"' | '\'' | '/' => {
            let (mut is_escaped, mut is_in_a_class) = (false, false);
            let end = text[1..].find(|character: char| {
                let ends = character == first && !is_escaped && !is_in_a_class;
                match character {
                    '[' if first == '/' && !is_escaped => is_in_a_class = true,
                    ']' if !is_escaped => is_in_a_class = false,
                    _ => {}
                }
                is_escaped = character == '\\' && !is_escaped;
                ends
            })?;
            // The flags of a regular expression.
            Some(text[end + 2..].trim_start_matches(is_of_a_word))
        }
        '`' => after_a_template(&text[1..]),
        '0'..='9' | '.' => {
            let mut before = ' ';
            let end = text.find(|character: char| {
                let is_a_sign = "+-".contains(character) && "eE".contains(before);
                before = character;
                !(is_of_a_word(character) || character == '.' || is_a_sign)
            });
            let has_a_digit =
                text[..end.unwrap_or(text.len())].contains(|it: char| it.is_ascii_digit());
            has_a_digit.then(|| &text[end.unwrap_or(text.len())..])
        }
        _ => {
            let end = text.find(|character| !is_of_a_word(character));
            let (word, rest) = text.split_at(end.unwrap_or(text.len()));
            let words = ["true", "false", "null", "undefined", "NaN", "Infinity"];
            words.contains(&word).then_some(rest)
        }
    }
}

/// What is after the end of a template whose text begins here: the places in it have templates and braces of their own.
fn after_a_template(text: &str) -> Option<&str> {
    // For each open template how many braces are open in its place; `None`: in its text.
    let mut open: Vec<Option<usize>> = vec![None];
    let mut characters = text.char_indices().peekable();
    while let Some((at, character)) = characters.next() {
        let last = open.last_mut()?;
        match (character, &mut *last) {
            ('\\', None) => drop(characters.next()),
            ('`', None) => {
                open.pop();
                if open.is_empty() {
                    return Some(&text[at + 1..]);
                }
            }
            ('$', None) if characters.next_if(|(_, next)| *next == '{').is_some() => {
                *last = Some(0)
            }
            ('`', Some(_)) => open.push(None),
            ('{', Some(braces)) => *braces += 1,
            ('}', Some(0)) => *last = None,
            ('}', Some(braces)) => *braces -= 1,
            _ => {}
        }
    }
    None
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
            let server = self.server_of(&place.document.path).await;
            server.highlights_at(place).await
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
            let server = self.server_of(&document.path).await;
            server.hints_of(document, lines).await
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
            if self.is_given_away() {
                return Ok(Vec::new());
            }
            let server = self.server_of(&place.document.path).await;
            server.hierarchy_at(place, hierarchy).await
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
            let server = self.server_of_data(&data).await;
            server.calls_of(&data, direction).await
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
            let server = self.server_of_data(&data).await;
            server.types_of(&data, direction).await
        })
    }

    fn preview_code_action(
        &self,
        provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Option<Vec<DocumentEdits>>, ApiError>> {
        Box::pin(async move {
            if self.is_eslint(&provider) {
                return match self.do_about(&document, &data, false).await {
                    // Nothing is changed by a description that opens.
                    Some(shown) => shown.map(|edits| Some(edits).filter(|edits| !edits.is_empty())),
                    None => self.fix_of(&document, &data).map(Some),
                };
            }
            self.the_server(&provider)?;
            if let Some(own) = self.own()
                && let Some(shown) = self.package_action(own, &document, &data).await
            {
                return shown.map(|edits| Some(edits).filter(|edits| !edits.is_empty()));
            }
            let server = self.server_of(&document.path).await;
            server.preview_of_action(document, data).await
        })
    }

    fn method(
        &self,
        provider: String,
        data: String,
        name: String,
    ) -> BoxFuture<'_, Result<TypeMethod, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            let server = self.server_of_data(&data).await;
            server.method_of(&data, &name).await
        })
    }

    fn members(
        &self,
        provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if self.is_given_away() {
                return Ok(Vec::new());
            }
            let server = self.server_of(&document.path).await;
            server.members_of(&document).await
        })
    }

    fn inherited_members(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if self.is_given_away() {
                return Ok(Vec::new());
            }
            let server = self.server_of(&place.document.path).await;
            server.inherited_at(&place).await
        })
    }

    fn sources(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if self.is_given_away() {
                return Ok(Vec::new());
            }
            let server = self.server_of(&place.document.path).await;
            server.sources_at(place).await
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

    /// N30: the name of a parameter before a literal is one kind, before anything else another; the value of a member of an
    /// enumeration is a kind of its own.
    #[test]
    fn api2_n30_the_kinds_of_the_hints_of_typescript() {
        let hint = |label: &str, kind| InlayHint {
            position: Position::new(0, 0),
            label: label.into(),
            kind,
            padding_left: false,
            padding_right: true,
        };
        let name = hint("name:", InlayHintKind::Parameter);
        for literal in [
            "1)",
            "-1.5e-3, b)",
            ".5)",
            "0xffn)",
            "\"a, \\\"b\" )",
            "'(' /* a */, 1)",
            "true)",
            "undefined,",
            "`a ${b({ c: {}, d: `}` })} e`)",
            "/[/]x\\/y/gi, 1)",
            "null // no\n)",
            " \n  !0)",
        ] {
            assert_eq!(
                kind_in_typescript(&name, literal),
                InlayHintKind::Parameter,
                "{literal}"
            );
        }
        for other in [
            "a)",
            "1 + a)",
            "\"a\" + b)",
            "`a`.length)",
            "truethy)",
            "nullable, 1)",
            "...all)",
            "{ a: 1 })",
            "[1])",
            "'a' as const)",
            "() => 1)",
            "'open",
            "",
        ] {
            assert_eq!(
                kind_in_typescript(&name, other),
                InlayHintKind::ParameterOfExpression,
                "{other}"
            );
        }
        let value = hint("= 1", InlayHintKind::Other);
        assert_eq!(kind_in_typescript(&value, "\n}"), InlayHintKind::EnumValue);
        let unknown = hint("?", InlayHintKind::Other);
        assert_eq!(kind_in_typescript(&unknown, "1)"), InlayHintKind::Other);
        let of_a_type = hint(": A", InlayHintKind::Type);
        assert_eq!(kind_in_typescript(&of_a_type, "a)"), InlayHintKind::Type);
    }
}
