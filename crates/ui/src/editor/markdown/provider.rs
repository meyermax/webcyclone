//! The plugin `markdown` (L27, docs/decisions/0208): what the editor asks a language about, for Markdown, and the links that
//! lead nowhere. The files are looked at on the threads of the core.

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    ProjectPaths, Runtime,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        diagnostics::{Diagnostic, Severity},
        document_handler::DocumentHandler,
        documents::{Document, DocumentEdits, DocumentEvent},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionEdit, CompletionItem,
            CompletionList, DocumentSymbol, Feature, HoverText, LanguageProvider, LineMark,
            Location, Place, RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, SymbolKind,
            Target,
        },
        listeners::{DocumentListener, ProjectListener},
        manifest::{Contribution, Manifest, StringResource},
        project::ProjectEvent,
        project_handler::ProjectHandler,
        text::{Position, Range, TextEdit},
    },
};

use super::edit::{
    links::{self, Kind, Wrong},
    tidy,
};
use crate::editor::text;

pub const PLUGIN: &str = "markdown";
const PROVIDER: &str = "markdown.provider";
const LANGUAGE: &str = "markdown";
/// A longer text was made by a program.
const LONGEST: usize = 4 * 1024 * 1024;
/// So long nobody types before the links are looked at.
const PAUSE: Duration = Duration::from_millis(300);

#[derive(Default)]
struct Seen {
    /// Grows with every change.
    changes: u64,
    is_looking: bool,
    /// The files whose problems are published.
    published: BTreeSet<String>,
}

#[derive(Clone)]
pub struct Markdown {
    host: Host,
    paths: Arc<ProjectPaths>,
    runtime: Arc<dyn Runtime>,
    seen: Arc<Mutex<Seen>>,
}

pub fn plugin(host: Host, paths: Arc<ProjectPaths>, runtime: Arc<dyn Runtime>) -> Plugin {
    let handler = Arc::new(Markdown {
        host,
        paths,
        runtime,
        seen: Arc::default(),
    });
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
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            document_handler: Some(handler.clone()),
            language_handler: Some(handler.clone()),
            project_handler: Some(handler),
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
            features: vec![
                Feature::Completion,
                Feature::Declaration,
                Feature::Formatting,
            ],
            completion_triggers: ["(", "/", "#"].map(str::to_owned).into(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DocumentListener {
            languages: vec![LANGUAGE.into()],
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
    ]
}

fn range_of(text: &str, range: &std::ops::Range<usize>) -> Range {
    Range {
        start: text::position(text, range.start),
        end: text::position(text, range.end),
    }
}

impl Markdown {
    /// The text of this version of a document; `None` for one that is another by now.
    fn read(&self, document: &Document) -> Option<String> {
        let text = self.host.documents.text(document.path.clone())?;
        let is_it = text.version == document.version && text.text.len() <= LONGEST;
        is_it.then_some(text.text)
    }

    fn file_of(&self, document: &Document) -> Option<PathBuf> {
        self.paths.absolute(&document.path).ok()
    }

    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at the links of the open texts when nothing has changed for a while.
    fn look_soon(&self) {
        let mut seen = self.lock();
        seen.changes += 1;
        if std::mem::replace(&mut seen.is_looking, true) {
            return;
        }
        drop(seen);
        let own = self.clone();
        self.runtime.spawn(Box::pin(async move {
            loop {
                let before = own.lock().changes;
                own.runtime.timer(PAUSE).await;
                if own.lock().changes != before {
                    continue;
                }
                own.look();
                let mut seen = own.lock();
                if seen.changes == before {
                    seen.is_looking = false;
                    return;
                }
            }
        }));
    }

    fn look(&self) {
        let mut open = BTreeSet::new();
        for document in self.host.documents.open_documents() {
            if document.language != LANGUAGE {
                continue;
            }
            let (Some(text), Some(file)) = (self.read(&document), self.file_of(&document)) else {
                continue;
            };
            let wrong = links::wrong(&text, &file, self.paths.root()).into_iter();
            let found = wrong.map(|(range, wrong)| {
                let address = &text[range.clone()];
                let message = match wrong {
                    Wrong::File => t!("editor.markdown_help.no_file", address = address),
                    Wrong::Heading => t!("editor.markdown_help.no_heading", address = address),
                };
                Diagnostic {
                    range: range_of(&text, &range),
                    severity: Severity::Warning,
                    message: message.into_owned(),
                    code: None,
                    source: None,
                    tags: Vec::new(),
                    related: Vec::new(),
                }
            });
            self.publish(&document.path, Some(document.version), found.collect());
            open.insert(document.path);
        }
        let before = std::mem::replace(&mut self.lock().published, open.clone());
        for closed in before.difference(&open) {
            self.publish(closed, None, Vec::new());
        }
    }

    /// An error is of a document that changed or of a project that closes: the next look says it again.
    fn publish(&self, path: &str, version: Option<u32>, found: Vec<Diagnostic>) {
        let diagnostics = &self.host.diagnostics;
        let _ = diagnostics.publish(PROVIDER.into(), path.into(), version, found);
    }

    fn completions(&self, place: &Place) -> Option<Vec<CompletionItem>> {
        let text = self.read(&place.document)?;
        let file = self.file_of(&place.document)?;
        let caret = text::offset(&text, place.position);
        let found = links::offers(&text, caret, &file, self.paths.root())?;
        let replaced = found.replaced;
        let items = found.offers.into_iter().enumerate();
        let items = items.map(|(order, offer)| CompletionItem {
            label: offer.label,
            kind: match offer.kind {
                Kind::Heading => SymbolKind::Text,
                Kind::Directory => SymbolKind::Directory,
                Kind::File => SymbolKind::File,
            },
            detail: offer.detail,
            origin: None,
            // What is typed is the address, not the words of the heading.
            filter_text: Some(offer.new.clone()),
            sort_text: Some(format!("{order:04}")),
            edit: Some(CompletionEdit {
                new_text: offer.new,
                insert: range_of(&text, &(replaced.start..caret)),
                replace: range_of(&text, &replaced),
            }),
            preselected: false,
            deprecated: false,
            data: String::new(),
        });
        Some(items.collect())
    }

    /// Where the link at a place leads.
    fn leads(&self, place: &Place) -> Option<Location> {
        let text = self.read(&place.document)?;
        let file = self.file_of(&place.document)?;
        let at = text::offset(&text, place.position);
        let (file, line) = links::leads(&text, at, &file, self.paths.root())?;
        let start = Position::new(line, 0);
        Some(Location {
            path: self.paths.name(&file.to_string_lossy()).ok()?,
            range: Range::new(start, start),
        })
    }
}

impl DocumentHandler for Markdown {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match &event {
            DocumentEvent::SelectionChanged(_) | DocumentEvent::IndentationChanged(_) => {}
            _ => self.look_soon(),
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

/// A file came or went: a link may lead somewhere now.
impl ProjectHandler for Markdown {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let has_open = !self.lock().published.is_empty();
        if has_open && !matches!(event, ProjectEvent::TrustChanged(_)) {
            self.look_soon();
        }
        Box::pin(std::future::ready(Ok(())))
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
                range: range_of(&text, &range),
                new_text,
            });
            Ok(Some(edits.collect()))
        })
    }

    fn complete(
        &self,
        _: String,
        place: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async move {
            Ok(CompletionList {
                items: self.completions(&place).unwrap_or_default(),
                incomplete: false,
            })
        })
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        let nothing_more = CompletionDetails {
            detail: None,
            documentation: None,
            additional_edits: Vec::new(),
        };
        Box::pin(std::future::ready(Ok(nothing_more)))
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        no("hover")
    }

    fn locate(
        &self,
        _: String,
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        match target {
            Target::Declaration => {
                Box::pin(async move { Ok(self.leads(&place).into_iter().collect()) })
            }
            _ => no("locate"),
        }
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
