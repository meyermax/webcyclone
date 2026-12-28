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
            Location, Place, RenameAnswer, RenameCheck, RenameTarget, SignatureHelp,
            SignatureReason, Target,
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
    /// The places in the same file that a name leads to.
    fn places(&self, _path: &str, _text: &str, _at: usize, _target: Target) -> Vec<Bytes> {
        Vec::new()
    }
    /// The same in any file.
    fn locations<'a>(
        &'a self,
        path: &'a str,
        text: &'a str,
        at: usize,
        target: Target,
    ) -> BoxFuture<'a, Vec<Location>> {
        let places = self.places(path, text, at, target);
        Box::pin(std::future::ready(in_the_file(path, text, places)))
    }
    /// The name at a byte that may have another one, with every place it stands at; the first is the one at the byte.
    fn name_at(&self, _path: &str, _text: &str, _at: usize) -> Option<Vec<Bytes>> {
        None
    }
    /// What may be done about a part of the text.
    fn fixes(&self, _path: &str, _text: &str, _part: Bytes) -> Vec<Fix> {
        Vec::new()
    }
    /// What Structure and File Structure show, in the order of the text.
    fn symbols(&self, path: &str, text: &str) -> Vec<DocumentSymbol>;
    /// The same of a version of a document, for a language that is read elsewhere.
    fn symbols_of_a_version<'a>(
        &'a self,
        document: &'a Document,
        text: &'a str,
    ) -> BoxFuture<'a, Vec<DocumentSymbol>> {
        Box::pin(std::future::ready(self.symbols(&document.path, text)))
    }
}

type Bytes = std::ops::Range<usize>;

/// A quick fix: what the person reads, and the edits of the file.
pub struct Fix {
    pub title: String,
    pub edits: Vec<(Bytes, String)>,
}

pub struct Simple<R>(pub R);

impl<R: Rules> Simple<R> {
    /// What of the text a question is about, and the text.
    fn text_and_part(&self, document: &Document, range: Range) -> Option<(String, Bytes)> {
        let text = self.0.text_of(&document.path)?;
        let start = positions::offset(&text, range.start);
        let end = positions::offset(&text, range.end);
        Some((text, start..end))
    }
}

/// Places of a text as the answers have them.
pub fn in_the_file(path: &str, text: &str, places: Vec<Bytes>) -> Vec<Location> {
    let places = places.into_iter().map(|found| Location {
        path: path.to_owned(),
        range: range_of(text, &found),
    });
    places.collect()
}

/// A fix as the answers name it: the place it was asked for and its number.
fn data_of(part: &Bytes, number: usize) -> String {
    format!("{}:{}:{number}", part.start, part.end)
}

fn read_data(data: &str) -> Option<(Bytes, usize)> {
    let mut numbers = data.split(':').map(|number| number.parse().ok());
    let mut next = || numbers.next().flatten();
    Some((next()?..next()?, next()?))
}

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
            let Some(text) = self.0.text_of(&document.path) else {
                return Ok(Vec::new());
            };
            Ok(self.0.symbols_of_a_version(&document, &text).await)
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
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async move {
            let path = &place.document.path;
            let text = self.0.text_of(path).unwrap_or_default();
            let at = positions::offset(&text, place.position);
            Ok(self.0.locations(path, &text, at, target).await)
        })
    }

    fn prepare_rename(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(async move {
            let Some(text) = self.0.text_of(&place.document.path) else {
                return Ok(None);
            };
            let at = positions::offset(&text, place.position);
            let own = self
                .0
                .name_at(&place.document.path, &text, at)
                .unwrap_or_default()
                .into_iter()
                .next();
            Ok(own.map(|own| {
                RenameCheck::Possible(RenameTarget {
                    range: range_of(&text, &own),
                    placeholder: text[own].to_owned(),
                })
            }))
        })
    }

    fn rename(
        &self,
        _provider: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async move {
            let text = self.0.text_of(&place.document.path).unwrap_or_default();
            let at = positions::offset(&text, place.position);
            let places = self.0.name_at(&place.document.path, &text, at);
            let places = places.unwrap_or_default().into_iter();
            let edits: Vec<TextEdit> = places
                .map(|own| TextEdit {
                    range: range_of(&text, &own),
                    new_text: new_name.trim().to_owned(),
                })
                .collect();
            Ok(RenameAnswer::Edits(match edits.is_empty() {
                true => Vec::new(),
                false => vec![DocumentEdits {
                    path: place.document.path.clone(),
                    version: Some(place.document.version),
                    edits,
                }],
            }))
        })
    }

    fn code_actions(
        &self,
        _provider: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            let is_asked = kind.is_none_or(|kind| kind == CodeActionKind::QuickFix);
            let found = self.text_and_part(&document, range).filter(|_| is_asked);
            let Some((text, part)) = found else {
                return Ok(Vec::new());
            };
            let fixes = self.0.fixes(&document.path, &text, part.clone());
            let actions = fixes.into_iter().enumerate();
            let actions = actions.map(|(number, fix)| CodeAction {
                title: fix.title,
                kind: CodeActionKind::QuickFix,
                preferred: true,
                data: data_of(&part, number),
            });
            Ok(actions.collect())
        })
    }

    fn resolve_code_action(
        &self,
        _provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            let text = self.0.text_of(&document.path);
            let Some((text, (part, number))) = text.zip(read_data(&data)) else {
                return Ok(Vec::new());
            };
            // The text is the one the actions were asked for: the version of the document says it.
            let is_there = part.end <= text.len() && text.is_char_boundary(part.start);
            let fixes = match is_there {
                true => self.0.fixes(&document.path, &text, part),
                false => Vec::new(),
            };
            let Some(fix) = fixes.into_iter().nth(number) else {
                return Ok(Vec::new());
            };
            let edits = fix.edits.into_iter().map(|(range, new_text)| TextEdit {
                range: range_of(&text, &range),
                new_text,
            });
            Ok(vec![DocumentEdits {
                path: document.path.clone(),
                version: Some(document.version),
                edits: edits.collect(),
            }])
        })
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
