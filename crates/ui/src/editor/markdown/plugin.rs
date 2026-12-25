//! The plugin `markdown` (L27, docs/decisions/0208): what the editor asks a language about, for Markdown.

use std::sync::Arc;

use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    documents::{Document, DocumentEdits},
    errors::ApiError,
    language_handler::LanguageHandler,
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
        HoverText, LanguageProvider, LineMark, Location, Place, RenameAnswer, RenameCheck,
        SignatureHelp, SignatureReason, Target,
    },
    manifest::{Contribution, Manifest, StringResource},
    text::{Range, TextEdit},
};

use super::edit::tidy;
use crate::editor::text;

pub const PLUGIN: &str = "markdown";
const PROVIDER: &str = "markdown.provider";
const LANGUAGE: &str = "markdown";
/// A longer text was made by a program.
const LONGEST: usize = 4 * 1024 * 1024;

#[derive(Clone)]
pub struct Markdown {
    host: Host,
}

pub fn plugin(host: Host) -> Plugin {
    let handler = Arc::new(Markdown { host });
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.markdown_help.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/markdown.en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            language_handler: Some(handler),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    vec![
        // Asked after Prettier, which formats where the project has it.
        LanguageProvider {
            id: PROVIDER.into(),
            languages: vec![LANGUAGE.into()],
            features: vec![Feature::Formatting],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
    ]
}

impl Markdown {
    /// The text of this version of a document; `None` for one that is another by now.
    fn read(&self, document: &Document) -> Option<String> {
        let text = self.host.documents.text(document.path.clone())?;
        let is_it = text.version == document.version && text.text.len() <= LONGEST;
        is_it.then_some(text.text)
    }
}

/// The core asks only for the features of the manifest.
fn no<'a, T: Send + 'a>(function: &str) -> BoxFuture<'a, Result<T, ApiError>> {
    let error = ApiError {
        code: "markdown.unexpected-call".into(),
        place: function.into(),
        message: "the plugin has no such feature".into(),
        expected: "a feature of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    };
    Box::pin(std::future::ready(Err(error)))
}

impl LanguageHandler for Markdown {
    fn format(
        &self,
        _provider: String,
        document: Document,
        range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async move {
            let Some(text) = self.read(&document) else {
                return Ok(None);
            };
            let within =
                range.map(|range| text::offset(&text, range.start)..text::offset(&text, range.end));
            let edits = tidy::edits(&text, within).into_iter();
            let edits = edits.map(|(range, new_text)| TextEdit {
                range: Range {
                    start: text::position(&text, range.start),
                    end: text::position(&text, range.end),
                },
                new_text,
            });
            Ok(Some(edits.collect()))
        })
    }

    fn complete(
        &self,
        _: String,
        _: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        no("complete")
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        no("resolve-completion")
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        no("hover")
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        no("locate")
    }

    fn code_actions(
        &self,
        _: String,
        _: Document,
        _: Range,
        _: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        no("code-actions")
    }

    fn resolve_code_action(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        no("resolve-code-action")
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        no("signatures")
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        no("prepare-rename")
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        no("rename")
    }

    fn document_symbols(
        &self,
        _: String,
        _: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        no("document-symbols")
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        no("line-marks")
    }
}
