//! The language provider (NAV-2): completion with the details of an item and the imports it adds, hover,
//! signatures; the questions of step 7 go to [`crate::navigation`] and [`crate::prettier`].

use std::future::poll_fn;
use std::task::Poll;

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    BoxFuture,
    code_insight::TabStop,
    documents::{Document, DocumentEdits},
    errors::ApiError,
    language_handler::LanguageHandler,
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionEdit, CompletionItem,
        CompletionList, DocumentSymbol, HoverText, LineMark, Location, Place, RenameAnswer,
        RenameCheck, Signature, SignatureHelp, SignatureParameter, SignatureReason, SymbolKind,
        Target,
    },
    positions::{self, Lines},
    text::{Position, Range, Span, TextEdit},
};

use crate::{
    LastCompletion, Lsp, Outgoing, Waiting,
    conversation::{Told, range, request, text_edit},
    imports::Imports,
    snippet::Snippet,
    style::Style,
    sync,
};

/// The version of a document that is not open: the core counts the ones of the open documents from one.
const CLOSED: u32 = 0;

impl Lsp {
    /// Asks the server. The version is compared and the question is sent under the lock the changes are
    /// sent under, before the first `await`: the server has the text the positions belong to. Dropping
    /// the future cancels the request (`$/cancelRequest`).
    pub(crate) async fn ask(
        &self,
        document: Option<&Document>,
        method: &str,
        params: impl FnOnce(&crate::State) -> Value,
    ) -> Result<Value, ApiError> {
        // Read before the lock: the settings have one of their own.
        let (imports, style) = (Imports::of(&self.host), Style::of(&self.host));
        // The server gave its memory back: the question starts it.
        let is_asleep = self.state().is_asleep;
        if is_asleep {
            self.server(true).await?;
        }
        // A file that no editor has: nothing else is told of it, so the question may wait for its text (L12).
        let _held = match document {
            Some(document) if document.version == CLOSED => self.hold(document).await?,
            _ => None,
        };
        let id = {
            let mut state = self.state();
            if state.ready.is_none() {
                return Err(self.not_running());
            }
            if let Some(document) = document {
                let is_known = match document.version {
                    CLOSED => state.held.contains(&document.path),
                    version => state.sent.get(&document.path) == Some(&version),
                };
                if !is_known {
                    return Err(self.stale(&document.path));
                }
                // Imports and edits are indented like the file they are made for. The sections are the ones of
                // TypeScript: a described server has the settings of its description.
                let told = Told {
                    indentation: document.indentation,
                    imports,
                    style,
                    with_libraries: state.looks_in_libraries(),
                };
                if self.described().is_none() {
                    state.tell(told);
                }
            }
            let params = params(&state);
            state.last_id += 1;
            let id = state.last_id;
            state.waiting.insert(id, Waiting::default());
            state.push(Outgoing::Body(request(id, method, &params)));
            id
        };
        let request = Asked { lsp: self, id };
        let answer = poll_fn(|cx| {
            let mut state = self.state();
            let Some(waiting) = state.waiting.get_mut(&request.id) else {
                return Poll::Ready(Err(self.not_running()));
            };
            match waiting.answer.take() {
                Some(answer) => Poll::Ready(answer),
                None => {
                    waiting.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await;
        self.state().waiting.remove(&request.id);
        answer
    }

    async fn complete(
        &self,
        place: Place,
        trigger: Option<String>,
    ) -> Result<CompletionList, ApiError> {
        let Place { document, position } = &place;
        let text = self.host.documents.text(document.path.clone());
        // What is replaced is in the text that the question is about.
        let text = text.filter(|text| text.version == document.version);
        let text = text.ok_or_else(|| self.stale(&document.path))?;
        let word = word_at(&text.text, *position);
        let path = document.path.clone();
        let answer = self
            .ask(Some(document), "textDocument/completion", |state| {
                let goes_on = state.completion.as_ref().is_some_and(|last| {
                    last.incomplete
                        && last.path == path
                        && last.line == word.start.line
                        && last.start == word.start.character
                });
                let context = match &trigger {
                    Some(character) => json!({"triggerKind": 2, "triggerCharacter": character}),
                    None if goes_on => json!({"triggerKind": 3}),
                    None => json!({"triggerKind": 1}),
                };
                json!({
                    "textDocument": {"uri": state.uri(&path)},
                    "position": sync::position(*position),
                    "context": context,
                })
            })
            .await?;
        let (items, incomplete) = match &answer {
            Value::Array(items) => (items.as_slice(), false),
            Value::Object(list) => (
                list.get("items")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                list.get("isIncomplete")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ),
            _ => (&[][..], false),
        };
        let items = items
            .iter()
            .filter_map(|item| completion_item(item, &word, *position));
        let list = CompletionList {
            items: items.collect(),
            incomplete,
        };
        self.state().completion = Some(LastCompletion {
            path: document.path.clone(),
            line: word.start.line,
            start: word.start.character,
            incomplete,
        });
        Ok(list)
    }

    async fn resolve(
        &self,
        document: Document,
        data: String,
    ) -> Result<CompletionDetails, ApiError> {
        let item: Value =
            serde_json::from_str(&data).map_err(|_| self.unexpected("completion data"))?;
        let resolved = self
            .ask(Some(&document), "completionItem/resolve", |_| item)
            .await?;
        let edits = resolved["additionalTextEdits"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        Ok(CompletionDetails {
            detail: resolved["detail"].as_str().map(str::to_owned),
            documentation: markdown(&resolved["documentation"]),
            additional_edits: edits.iter().filter_map(text_edit).collect(),
        })
    }

    async fn hover_at(&self, place: Place) -> Result<Option<HoverText>, ApiError> {
        let Place { document, position } = &place;
        let path = document.path.clone();
        let answer = self
            .ask(Some(document), "textDocument/hover", |state| {
                json!({"textDocument": {"uri": state.uri(&path)}, "position": sync::position(*position)})
            })
            .await?;
        let contents = markdown(&answer["contents"]).filter(|contents| !contents.trim().is_empty());
        Ok(contents.map(|contents| HoverText {
            contents,
            range: range(&answer["range"]),
        }))
    }

    async fn signature_at(
        &self,
        place: Place,
        reason: SignatureReason,
    ) -> Result<Option<SignatureHelp>, ApiError> {
        let Place { document, position } = &place;
        let path = document.path.clone();
        let answer = self
            .ask(Some(document), "textDocument/signatureHelp", |state| {
                let shown = state
                    .signature
                    .as_ref()
                    .filter(|(of, _)| *of == path)
                    .map(|(_, help)| help);
                let mut context = match &reason {
                    SignatureReason::Asked => json!({"triggerKind": 1}),
                    SignatureReason::Typed(character) => {
                        json!({"triggerKind": 2, "triggerCharacter": character})
                    }
                    SignatureReason::Moved => json!({"triggerKind": 3}),
                };
                // The server keeps the overload that is shown when the caret moves (`isRetrigger`).
                context["isRetrigger"] = json!(shown.is_some());
                if let Some(shown) = shown {
                    context["activeSignatureHelp"] = shown.clone();
                }
                json!({
                    "textDocument": {"uri": state.uri(&path)},
                    "position": sync::position(*position),
                    "context": context,
                })
            })
            .await?;
        let help = signature_help(&answer);
        self.state().signature = help.is_some().then(|| (document.path.clone(), answer));
        Ok(help)
    }
}

/// A request the server may be working on.
struct Asked<'a> {
    lsp: &'a Lsp,
    id: i64,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        let mut state = self.lsp.state();
        // One with an answer does not wait any more.
        if state.waiting.remove(&self.id).is_some() && state.ready.is_some() {
            state.notify("$/cancelRequest", json!({"id": self.id}));
        }
    }
}

/// The word at a position: what a completion replaces. The server names it only for some items.
pub(crate) fn word_at(text: &str, position: Position) -> Range {
    let lines = Lines::new(text);
    let at = lines.offset(text, position);
    let start = text[..at].trim_end_matches(is_part_of_a_name).len();
    let end = text.len() - text[at..].trim_start_matches(is_part_of_a_name).len();
    lines.range(text, start..end)
}

fn is_part_of_a_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

fn is_snippet(item: &Value) -> bool {
    item["insertTextFormat"].as_u64() == Some(2)
}

/// The places to fill in of an item of the server: of the text that [`completion_item`] inserts.
pub(crate) fn tab_stops(item: &Value) -> Vec<TabStop> {
    let edited = item["textEdit"]["newText"].as_str();
    let text = edited.or_else(|| item["insertText"].as_str());
    let snippet = text.filter(|_| is_snippet(item)).map(Snippet::read);
    snippet.unwrap_or_default().stops
}

fn completion_item(item: &Value, word: &Range, caret: Position) -> Option<CompletionItem> {
    let label = item["label"].as_str()?.to_owned();
    // The places of a snippet are asked for apart (`tab_stops`).
    let is_snippet = is_snippet(item);
    let plain = |text: &str| match is_snippet {
        true => Snippet::read(text).text,
        false => text.to_owned(),
    };
    let text = |key: &str| item[key].as_str().map(str::to_owned);
    let edit = match &item["textEdit"] {
        Value::Object(edit) if edit.contains_key("insert") => Some(CompletionEdit {
            new_text: plain(edit.get("newText")?.as_str()?),
            insert: range(&edit["insert"])?,
            replace: range(&edit["replace"])?,
        }),
        Value::Object(edit) => {
            let replaced = range(&edit["range"])?;
            Some(CompletionEdit {
                new_text: plain(edit.get("newText")?.as_str()?),
                insert: replaced,
                replace: replaced,
            })
        }
        // The word before the caret is replaced, or the whole word.
        _ => Some(CompletionEdit {
            new_text: item["insertText"]
                .as_str()
                .map_or_else(|| label.clone(), plain),
            insert: Range::new(word.start, caret),
            replace: *word,
        }),
    };
    let tags = item["tags"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let deprecated = item["deprecated"].as_bool() == Some(true) || tags.iter().any(|tag| tag == 1);
    let details = &item["labelDetails"];
    Some(CompletionItem {
        kind: completion_kind(item["kind"].as_u64().unwrap_or(1)),
        detail: text("detail").or_else(|| details["detail"].as_str().map(str::to_owned)),
        origin: details["description"].as_str().map(str::to_owned),
        filter_text: text("filterText"),
        sort_text: text("sortText"),
        edit,
        preselected: item["preselect"].as_bool() == Some(true),
        deprecated,
        // The server gets it back as it is.
        data: item.to_string(),
        label,
    })
}

/// `CompletionItemKind` of the protocol.
fn completion_kind(kind: u64) -> SymbolKind {
    match kind {
        2 => SymbolKind::Method,
        3 => SymbolKind::Function,
        4 => SymbolKind::Constructor,
        5 | 10 | 23 => SymbolKind::Property,
        6 => SymbolKind::Variable,
        7 | 22 => SymbolKind::Class,
        8 => SymbolKind::Interface,
        9 => SymbolKind::Module,
        12 | 21 => SymbolKind::Constant,
        13 => SymbolKind::Enum,
        14 => SymbolKind::Keyword,
        17 => SymbolKind::File,
        19 => SymbolKind::Directory,
        20 => SymbolKind::EnumMember,
        25 => SymbolKind::TypeParameter,
        _ => SymbolKind::Text,
    }
}

/// `MarkupContent`, `MarkedString` or a list of them, as Markdown.
pub(crate) fn markdown(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Object(object) => {
            let text = object.get("value")?.as_str()?;
            Some(match object.get("language").and_then(Value::as_str) {
                Some(language) => format!("```{language}\n{text}\n```"),
                None => text.to_owned(),
            })
        }
        Value::Array(parts) => {
            let parts: Vec<String> = parts.iter().filter_map(markdown).collect();
            (!parts.is_empty()).then(|| parts.join("\n\n"))
        }
        _ => None,
    }
}

fn signature_help(answer: &Value) -> Option<SignatureHelp> {
    let signatures = answer["signatures"].as_array()?;
    if signatures.is_empty() {
        return None;
    }
    let active_signature = answer["activeSignature"].as_u64().unwrap_or(0);
    let active_signature = usize::try_from(active_signature)
        .unwrap_or(0)
        .min(signatures.len() - 1);
    let chosen = &signatures[active_signature];
    let parameters = chosen["parameters"].as_array().map_or(0, Vec::len);
    let active_parameter = chosen["activeParameter"]
        .as_u64()
        .or(answer["activeParameter"].as_u64())
        .filter(|active| usize::try_from(*active).is_ok_and(|active| active < parameters))
        .and_then(|active| u32::try_from(active).ok());
    Some(SignatureHelp {
        signatures: signatures.iter().map(signature).collect(),
        active_signature: u32::try_from(active_signature).unwrap_or(0),
        active_parameter,
    })
}

fn signature(value: &Value) -> Signature {
    let label = value["label"].as_str().unwrap_or_default().to_owned();
    let mut searched_from = 0;
    let parameters = value["parameters"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let parameters = parameters.iter().map(|parameter| {
        let span = match &parameter["label"] {
            // Offsets in UTF-16, as the client asked (`labelOffsetSupport`).
            Value::Array(offsets) => {
                let offset = |index: usize| {
                    let offset = offsets.get(index).and_then(Value::as_u64).unwrap_or(0);
                    u32::try_from(offset).unwrap_or(0)
                };
                Span {
                    start: offset(0),
                    end: offset(1),
                }
            }
            // The text of the parameter: its place in the label, after the parameters before it.
            Value::String(text) => match label[searched_from..].find(text.as_str()) {
                Some(found) => {
                    let start = searched_from + found;
                    searched_from = start + text.len();
                    Span {
                        start: positions::utf16_len(&label[..start]),
                        end: positions::utf16_len(&label[..start + text.len()]),
                    }
                }
                None => Span { start: 0, end: 0 },
            },
            _ => Span { start: 0, end: 0 },
        };
        SignatureParameter {
            label: span,
            documentation: markdown(&parameter["documentation"]),
        }
    });
    Signature {
        documentation: markdown(&value["documentation"]),
        parameters: parameters.collect(),
        label,
    }
}

impl LanguageHandler for Lsp {
    fn complete(
        &self,
        _provider: String,
        place: Place,
        trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        if !self.can("completionProvider") {
            let nothing = CompletionList {
                items: Vec::new(),
                incomplete: false,
            };
            return Box::pin(std::future::ready(Ok(nothing)));
        }
        Box::pin(async move {
            let server = self.server_of(&place.document.path).await;
            Lsp::complete(server, place, trigger).await
        })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        if !self.can_resolve("completionProvider") {
            let nothing = CompletionDetails {
                detail: None,
                documentation: None,
                additional_edits: Vec::new(),
            };
            return Box::pin(std::future::ready(Ok(nothing)));
        }
        Box::pin(async move {
            let server = self.server_of(&document.path).await;
            server.resolve(document, data).await
        })
    }

    fn hover(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        if !self.can("hoverProvider") {
            return Box::pin(std::future::ready(Ok(None)));
        }
        Box::pin(async move {
            let server = self.server_of(&place.document.path).await;
            server.hover_at(place).await
        })
    }

    fn signatures(
        &self,
        _provider: String,
        place: Place,
        reason: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        if !self.can("signatureHelpProvider") {
            return Box::pin(std::future::ready(Ok(None)));
        }
        Box::pin(async move {
            let server = self.server_of(&place.document.path).await;
            server.signature_at(place, reason).await
        })
    }

    fn locate(
        &self,
        provider: String,
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            let capability = match target {
                Target::Declaration => "definitionProvider",
                Target::Implementation => "implementationProvider",
                Target::TypeDefinition => "typeDefinitionProvider",
                Target::Usages => "referencesProvider",
            };
            if !self.can(capability) {
                return Ok(Vec::new());
            }
            let server = self.server_of(&place.document.path).await;
            server.locate_at(place, target).await
        })
    }

    fn prepare_rename(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if !self.can("renameProvider") {
                return Ok(None);
            }
            let server = self.server_of(&place.document.path).await;
            server.prepare_rename_at(place).await
        })
    }

    fn rename(
        &self,
        provider: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            let server = self.server_of(&place.document.path).await;
            server.rename_at(place, new_name).await
        })
    }

    fn code_actions(
        &self,
        provider: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            if self.is_eslint(&provider) {
                if kind == Some(CodeActionKind::Source) {
                    return Ok(self.fixes_of_the_file(&document).into_iter().collect());
                }
                let mut fixes = self.fixes_at(&document.path, range);
                fixes.retain(|fix| kind.is_none_or(|kind| kind == fix.kind));
                return Ok(fixes);
            }
            self.the_server(&provider)?;
            if let Some(own) = self.own() {
                return self.package_actions(own, document, range, kind).await;
            }
            if !self.can("codeActionProvider") {
                return Ok(Vec::new());
            }
            let server = self.server_of(&document.path).await;
            server.actions_at(document, range, kind).await
        })
    }

    fn resolve_code_action(
        &self,
        provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            if self.is_eslint(&provider) {
                return match self.do_about(&document, &data, true).await {
                    Some(done) => done,
                    None => self.fix_of(&document, &data),
                };
            }
            self.the_server(&provider)?;
            if let Some(own) = self.own()
                && let Some(done) = self.package_action(own, &document, &data).await
            {
                return done;
            }
            let server = self.server_of(&document.path).await;
            server.resolve_action(document, data).await
        })
    }

    fn format(
        &self,
        provider: String,
        document: Document,
        range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async move {
            match provider.as_str() {
                crate::PRETTIER | crate::PRETTIER_ASKED if self.described().is_none() => {
                    self.prettier(&provider, document, range).await
                }
                provider if provider == self.ids.provider && self.own().is_some() => {
                    self.package_format(document, range).await
                }
                provider if provider == self.ids.provider => {
                    // An error would be the answer, and nobody else would be asked.
                    let is_off = self.described().is_none() && self.is_off();
                    if is_off || !self.can("documentFormattingProvider") {
                        return Ok(None);
                    }
                    let server = self.server_of(&document.path).await;
                    server.format_of(document, range).await
                }
                _ => Err(self.unexpected(&provider)),
            }
        })
    }

    fn document_symbols(
        &self,
        provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if !self.can("documentSymbolProvider") {
                return Ok(Vec::new());
            }
            let server = self.server_of(&document.path).await;
            server.symbols_of(document).await
        })
    }

    fn line_marks(
        &self,
        provider: String,
        document: Document,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        Box::pin(async move {
            self.the_server(&provider)?;
            if self.is_given_away() {
                return Ok(Vec::new());
            }
            // The document is on the screen.
            let server = self.server_of(&document.path).await;
            server.look_at(&document.path);
            server.line_marks_of(document, lines).await
        })
    }
}

impl Lsp {
    pub(crate) fn is_eslint(&self, provider: &str) -> bool {
        provider == crate::eslint::PROVIDER && self.described().is_none()
    }

    /// The provider of the server: the one of Prettier only formats.
    pub(crate) fn the_server(&self, provider: &str) -> Result<(), ApiError> {
        match provider == self.ids.provider {
            true => Ok(()),
            false => Err(self.unexpected(provider)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav2_the_word_at_the_caret_is_counted_in_utf16() {
        let text = "const 😀x = приве;\n";
        let caret = Position::new(0, 16);
        assert_eq!(
            word_at(text, caret),
            Range::new(Position::new(0, 12), Position::new(0, 17))
        );
        let item = json!({"label": "приветствовать"});
        let item = completion_item(&item, &word_at(text, caret), caret).unwrap();
        let edit = item.edit.unwrap();
        assert_eq!(edit.insert, Range::new(Position::new(0, 12), caret));
        assert_eq!(edit.replace.end, Position::new(0, 17));
        assert_eq!(edit.new_text, "приветствовать");
    }

    /// PL-11: a snippet is inserted as its text, and its places are of that text; the rest of an item that is not a snippet
    /// stays as it is.
    #[test]
    fn pl11_a_snippet_goes_in_as_its_text() {
        let caret = Position::new(0, 1);
        let word = Range::new(Position::new(0, 0), caret);
        let snippet = json!({"label": "a", "insertText": "a($1)", "insertTextFormat": 2});
        let item = completion_item(&snippet, &word, caret).unwrap();
        assert_eq!(item.edit.unwrap().new_text, "a()");
        let place = TabStop {
            number: 1,
            place: Span { start: 2, end: 2 },
        };
        assert_eq!(tab_stops(&snippet), [place]);
        let edited = json!({"label": "a", "insertText": "$1", "textEdit": {"newText": "a($1)"}, "insertTextFormat": 2});
        assert_eq!(tab_stops(&edited), [place], "the text that goes in");
        let plain = json!({"label": "a", "insertText": "a($1)"});
        let item = completion_item(&plain, &word, caret).unwrap();
        assert_eq!(item.edit.unwrap().new_text, "a($1)", "not a snippet");
        assert_eq!(tab_stops(&plain), []);
    }

    #[test]
    fn nav2_a_parameter_is_found_in_its_label_in_utf16() {
        let help = json!({
            "signatures": [{
                "label": "привет(😀: string, раз: number): string",
                "parameters": [{"label": "😀: string"}, {"label": [19, 30]}],
                "activeParameter": 1,
            }],
            "activeSignature": 0,
        });
        let help = signature_help(&help).unwrap();
        let parameters = &help.signatures[0].parameters;
        assert_eq!(parameters[0].label, Span { start: 7, end: 17 });
        assert_eq!(parameters[1].label, Span { start: 19, end: 30 });
        assert_eq!(help.active_parameter, Some(1));
        assert_eq!(signature_help(&json!({"signatures": []})), None);

        // The same text twice: each parameter after the one before it.
        let twice = json!({"signatures": [{"label": "f(x, x)", "parameters": [{"label": "x"}, {"label": "x"}]}]});
        let help = signature_help(&twice).unwrap();
        let spans: Vec<Span> = help.signatures[0]
            .parameters
            .iter()
            .map(|parameter| parameter.label)
            .collect();
        assert_eq!(
            spans,
            [Span { start: 2, end: 3 }, Span { start: 5, end: 6 }]
        );
    }
}
