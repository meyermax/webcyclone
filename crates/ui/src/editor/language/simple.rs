//! A provider for a language that has no server: a file of requests (R27), a Dockerfile (R31). The rules of the language
//! are plain functions over its text; here is how the editor asks them, and the questions that such a language has no
//! answer to.

use webcyclone_core::{
    api::{
        BoxFuture,
        documents::{Document, DocumentEdits},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionEdit, CompletionItem,
            CompletionList, DocumentSymbol, Feature, HoverText, LanguageProvider, LineMark,
            Location, Place, RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, Target,
        },
        manifest::Contribution,
        positions,
        text::{Range, TextEdit},
    },
    offers::Offers,
};

/// What a language says of a text.
pub trait Rules: Send + Sync + 'static {
    /// The text of an open document; `None`: it is gone, or longer than what is read.
    fn text_of(&self, path: &str) -> Option<String>;
    /// What may stand at a byte of the text of a file.
    fn offers<'a>(
        &'a self,
        _path: &'a str,
        _text: &'a str,
        _at: usize,
    ) -> BoxFuture<'a, Option<Offers>> {
        Box::pin(std::future::ready(None))
    }
    /// The same as items of the list, for a language whose offers are more than names. What an item has as `data` is said
    /// beside the list, in Markdown.
    fn items<'a>(
        &'a self,
        path: &'a str,
        text: &'a str,
        at: usize,
    ) -> BoxFuture<'a, Vec<CompletionItem>> {
        Box::pin(async move {
            let found = self.offers(path, text, at).await;
            found
                .map(|found| items(text, at, found))
                .unwrap_or_default()
        })
    }
    /// What is said of the place under the pointer.
    fn hover(&self, _path: &str, _text: &str, _at: usize) -> Option<HoverText> {
        None
    }
    /// What Structure and File Structure show, in the order of the text.
    fn symbols(&self, text: &str) -> Vec<DocumentSymbol>;
}

pub struct Simple<R>(pub R);

/// The contribution of such a provider. After any of `triggers` a name goes on that is more than a word of an editor.
pub fn provider(id: &str, language: &str, triggers: &[&str]) -> Contribution {
    LanguageProvider {
        id: id.into(),
        languages: vec![language.into()],
        features: vec![Feature::Completion, Feature::DocumentSymbols],
        completion_triggers: triggers.iter().map(|it| (*it).to_owned()).collect(),
        signature_triggers: Vec::new(),
    }
    .into()
}

/// The places of the contract of a range of bytes.
pub fn range_of(text: &str, range: &std::ops::Range<usize>) -> Range {
    Range::new(
        positions::position(text, range.start),
        positions::position(text, range.end),
    )
}

/// An item of the list for each offer; the range is the same for all of them.
pub fn items(text: &str, at: usize, found: Offers) -> Vec<CompletionItem> {
    let insert = range_of(text, &(found.start..at));
    let replace = range_of(text, &(found.start..found.end.max(at)));
    let items = found.offers.into_iter().enumerate();
    let items = items.map(|(number, offer)| CompletionItem {
        label: offer.label,
        kind: offer.kind,
        detail: offer.detail,
        origin: None,
        filter_text: Some(offer.name),
        // The order of the rules: the names of the file before the others.
        sort_text: Some(format!("{number:04}")),
        edit: Some(CompletionEdit {
            new_text: offer.text,
            insert,
            replace,
        }),
        preselected: false,
        deprecated: false,
        data: String::new(),
    });
    items.collect()
}

/// The answer to a question of a feature that the provider does not have: nobody asks it.
fn nothing<T: Default + Send + 'static>() -> BoxFuture<'static, Result<T, ApiError>> {
    Box::pin(async { Ok(T::default()) })
}

impl<R: Rules> LanguageHandler for Simple<R> {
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
            if let Some(text) = self.0.text_of(path) {
                let at = positions::offset(&text, place.position);
                list.items = self.0.items(path, &text, at).await;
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
            let text = self.0.text_of(&document.path);
            Ok(text.map(|text| self.0.symbols(&text)).unwrap_or_default())
        })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        Box::pin(async move {
            Ok(CompletionDetails {
                detail: None,
                documentation: (!data.is_empty()).then_some(data),
                additional_edits: Vec::new(),
            })
        })
    }

    fn hover(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(async move {
            let path = &place.document.path;
            let text = self.0.text_of(path);
            Ok(text.and_then(|text| {
                let at = positions::offset(&text, place.position);
                self.0.hover(path, &text, at)
            }))
        })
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
