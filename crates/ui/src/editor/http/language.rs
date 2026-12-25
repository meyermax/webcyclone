//! What the editor knows of a file of requests as of any other code (RN-96): the names that may stand at the caret and the
//! symbols of the file, for the list of completion, Structure and File Structure. The plugin `editor` is the provider of
//! the language; the rules are in `webcyclone_core::http`.

use std::{path::PathBuf, sync::Arc};

use webcyclone_core::{
    ProjectPaths,
    api::{
        BoxFuture,
        documents::{Document, DocumentEdits},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionEdit, CompletionItem,
            CompletionList, DocumentSymbol, Feature, HoverText, LanguageProvider, LineMark,
            Location, Place, RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, SymbolKind,
            Target,
        },
        manifest::Contribution,
        positions,
        text::{Range, TextEdit},
    },
    http::{self, HttpFile},
    offers::Offers,
};

use super::{LANGUAGE, LONGEST, client::environments};
use crate::{editor::language::windows::LanguageWindows, projects};

const PROVIDER: &str = "editor.http";
/// A name such as `Content-Type`, an address or a variable goes on after any of them.
const TRIGGERS: [&str; 7] = ["-", "/", "{", "@", ":", ".", " "];

pub fn provider() -> Contribution {
    LanguageProvider {
        id: PROVIDER.into(),
        languages: vec![LANGUAGE.into()],
        features: vec![Feature::Completion, Feature::DocumentSymbols],
        completion_triggers: TRIGGERS.map(str::to_owned).to_vec(),
        signature_triggers: Vec::new(),
    }
    .into()
}

/// The provider: it reads the documents that are open, and the files with the environments beside them.
pub struct HttpLanguage {
    pub windows: LanguageWindows,
    pub paths: Arc<ProjectPaths>,
}

impl HttpLanguage {
    /// The text of an open document; `None`: it is gone, or longer than what is read.
    fn text_of(&self, path: &str) -> Option<String> {
        let open = self.windows.shared()?.documents.store().get(path)?;
        Some(open.text.text()).filter(|text| text.len() <= LONGEST)
    }

    /// The names of the variables of the environments for a file. A disk that does not answer holds a thread of its own.
    async fn variables(&self, path: &str) -> std::collections::BTreeSet<String> {
        let root = self.paths.root().to_owned();
        let file: PathBuf = root.join(path);
        let (says, names) = async_channel::bounded(1);
        projects::aside(move || {
            let directory = file.parent().unwrap_or(&root);
            // What is wrong in them is said when a request is sent.
            let read = environments(&root, directory).unwrap_or_default();
            let _ = says.try_send(read.variables());
        });
        names.recv().await.unwrap_or_default()
    }
}

/// An item of the list for each offer; the range is the same for all of them.
fn items(text: &str, at: usize, found: Offers) -> Vec<CompletionItem> {
    let position = |offset| positions::position(text, offset);
    let (start, caret, end) = (position(found.start), position(at), position(found.end));
    let items = found.offers.into_iter().enumerate();
    let items = items.map(|(number, offer)| CompletionItem {
        label: offer.label,
        kind: offer.kind,
        detail: offer.detail,
        origin: None,
        filter_text: Some(offer.name),
        // The order of the rules: the methods as they are used, the names of the file before the others.
        sort_text: Some(format!("{number:04}")),
        edit: Some(CompletionEdit {
            new_text: offer.text,
            insert: Range::new(start, caret),
            replace: Range::new(start, end.max(caret)),
        }),
        preselected: false,
        deprecated: false,
        data: String::new(),
    });
    items.collect()
}

/// The variables and the requests of a file, in the order of the text.
fn symbols(text: &str, file: &HttpFile) -> Vec<DocumentSymbol> {
    let range = |range: &std::ops::Range<usize>| {
        Range::new(
            positions::position(text, range.start),
            positions::position(text, range.end),
        )
    };
    let variables = file.variables.iter().map(|variable| {
        let whole = variable.name.range.start..variable.value.range.end;
        let symbol = DocumentSymbol {
            name: variable.name.text.clone(),
            detail: Some(variable.value.text.clone()),
            kind: SymbolKind::Variable,
            depth: 0,
            range: range(&whole),
            selection: range(&variable.name.range),
        };
        (whole.start, symbol)
    });
    let requests = file.requests.iter().map(|request| {
        let asks = format!("{} {}", request.verb(), request.address.text);
        let selection = match (&request.name, request.method.text.is_empty()) {
            (Some(name), _) => &name.range,
            (None, true) => &request.address.range,
            (None, false) => &request.method.range,
        };
        let symbol = DocumentSymbol {
            name: request.title(),
            detail: request.name.is_some().then_some(asks),
            kind: SymbolKind::Function,
            depth: 0,
            range: range(&request.range),
            selection: range(selection),
        };
        (selection.start, symbol)
    });
    let mut all: Vec<(usize, DocumentSymbol)> = variables.chain(requests).collect();
    all.sort_by_key(|(start, _)| *start);
    all.into_iter().map(|(_, symbol)| symbol).collect()
}

/// The answer to a question of a feature that the provider does not have: nobody asks it.
fn nothing<T: Default + Send + 'static>() -> BoxFuture<'static, Result<T, ApiError>> {
    Box::pin(async { Ok(T::default()) })
}

impl LanguageHandler for HttpLanguage {
    fn complete(
        &self,
        _provider: String,
        place: Place,
        _trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async move {
            let mut list = CompletionList {
                items: Vec::new(),
                incomplete: false,
            };
            let path = &place.document.path;
            if let Some(text) = self.text_of(path) {
                let variables = self.variables(path).await;
                let at = positions::offset(&text, place.position);
                let file = http::parse(&text);
                if let Some(found) = http::offers(&text, &file, at, &variables) {
                    list.items = items(&text, at, found);
                }
            }
            Ok(list)
        })
    }

    fn document_symbols(
        &self,
        _provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(async move {
            let text = self.text_of(&document.path);
            let symbols = text.map(|text| symbols(&text, &http::parse(&text)));
            Ok(symbols.unwrap_or_default())
        })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        _document: Document,
        _data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        // The list says everything.
        Box::pin(async {
            Ok(CompletionDetails {
                detail: None,
                documentation: None,
                additional_edits: Vec::new(),
            })
        })
    }

    fn hover(
        &self,
        _provider: String,
        _place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        nothing()
    }

    fn signatures(
        &self,
        _provider: String,
        _place: Place,
        _reason: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        nothing()
    }

    fn locate(
        &self,
        _provider: String,
        _place: Place,
        _target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        nothing()
    }

    fn prepare_rename(
        &self,
        _provider: String,
        _place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        nothing()
    }

    fn rename(
        &self,
        _provider: String,
        _place: Place,
        _new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async { Ok(RenameAnswer::Edits(Vec::new())) })
    }

    fn code_actions(
        &self,
        _provider: String,
        _document: Document,
        _range: Range,
        _kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        nothing()
    }

    fn resolve_code_action(
        &self,
        _provider: String,
        _document: Document,
        _data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        nothing()
    }

    fn format(
        &self,
        _provider: String,
        _document: Document,
        _range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        nothing()
    }

    fn line_marks(
        &self,
        _provider: String,
        _document: Document,
        _lines: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        nothing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R27, RN-96: Structure has the variables and the requests in the order of the text; one with a name says what it
    /// asks beside it, and the caret goes to the name.
    #[test]
    fn r27_rn96_the_symbols_of_a_file() {
        let text = "@host = a\n### List\nGET {{host}}/items\n\n###\n{{host}}/users\n";
        let found = symbols(text, &http::parse(text));
        let said: Vec<(&str, Option<&str>, u32, u32)> = found
            .iter()
            .map(|symbol| {
                let at = symbol.selection.start;
                let detail = symbol.detail.as_deref();
                (symbol.name.as_str(), detail, at.line, at.character)
            })
            .collect();
        let expected = [
            ("host", Some("a"), 0, 1),
            ("List", Some("GET {{host}}/items"), 1, 4),
            ("GET {{host}}/users", None, 5, 0),
        ];
        assert_eq!(said, expected);
        assert_eq!(found[1].range.start.line, 1);
        assert_eq!(found[1].range.end.line, 4);
    }

    /// R27, RN-96: only the last word of a name is compared and put in, over the rest of the one that is there.
    #[test]
    fn r27_rn96_an_item_of_the_list() {
        let text = "GET a\nContent-Tx";
        let at = text.len() - 1;
        let found = http::offers(text, &http::parse(text), at, &Default::default()).unwrap();
        let items = items(text, at, found);
        let item = items.iter().find(|item| item.label == "Content-Type");
        let item = item.unwrap();
        let edit = item.edit.as_ref().unwrap();
        assert_eq!(item.filter_text.as_deref(), Some("Type"));
        assert_eq!(edit.new_text, "Type: ");
        let columns = |range: Range| (range.start.character, range.end.character);
        assert_eq!(
            (columns(edit.insert), columns(edit.replace)),
            ((8, 9), (8, 10))
        );
    }
}
