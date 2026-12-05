//! What the core tells a third-party plugin about files only about the ones it may read (PL-14, PL-6,
//! docs/decisions/0075, 0078): the events of its document listener and its project listener, and the questions to
//! its language provider. The edits of its quick fixes are only of files it may write: the core applies them as if
//! the plugin had called `documents.apply`.

use std::sync::Arc;

use webcyclone_core::{
    ErrorCode,
    api::{
        BoxFuture, Handlers,
        document_handler::DocumentHandler,
        documents::{Document, DocumentEdits, DocumentEvent, Documents},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol,
            HoverText, LineMark, Location, Place, RenameAnswer, RenameCheck, SignatureHelp,
            SignatureReason, Target,
        },
        pick_list_handler::PickListHandler,
        pick_lists::PickItem,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        text::{Range, TextEdit},
    },
};

use super::Caller;

/// The handlers of a plugin with the events and the questions about files it may not read left out.
pub(crate) fn filtered(
    handlers: Handlers,
    caller: Caller,
    documents: Arc<dyn Documents>,
) -> Handlers {
    let filter = |caller: &Caller| Filter {
        caller: caller.clone(),
        documents: documents.clone(),
    };
    Handlers {
        document_handler: handlers.document_handler.map(|inner| {
            Arc::new(Filtered {
                inner,
                filter: filter(&caller),
            }) as Arc<dyn DocumentHandler>
        }),
        project_handler: handlers.project_handler.map(|inner| {
            Arc::new(Filtered {
                inner,
                filter: filter(&caller),
            }) as Arc<dyn ProjectHandler>
        }),
        language_handler: handlers.language_handler.map(|inner| {
            Arc::new(Filtered {
                inner,
                filter: filter(&caller),
            }) as Arc<dyn LanguageHandler>
        }),
        pick_list_handler: handlers.pick_list_handler.map(|inner| {
            Arc::new(Filtered {
                inner,
                filter: filter(&caller),
            }) as Arc<dyn PickListHandler>
        }),
        ..handlers
    }
}

struct Filter {
    caller: Caller,
    documents: Arc<dyn Documents>,
}

impl Filter {
    /// Whether the plugin may read the open document: its real path is found now if it is new or has another
    /// version (docs/decisions/0084).
    async fn may_read(&self, path: &str) -> bool {
        let open = self.documents.open_documents();
        let version = open
            .iter()
            .find(|document| document.path == path)
            .map(|document| document.version);
        self.caller.prepare(open).await;
        version.is_some_and(|version| self.caller.may_read_document(path, version))
    }

    async fn readable(&self, document: &Document) -> Result<(), ApiError> {
        match self.may_read(&document.path).await {
            true => Ok(()),
            false => Err(ErrorCode::PermissionsNotGranted.error(
                format!("plugin {}, file {}", self.caller.plugin(), document.path),
                "the plugin may not read the file, so it is not asked about it",
                "a file the plugin may read",
                "allow the plugin to read the file",
            )),
        }
    }
}

struct Filtered<T: ?Sized> {
    inner: Arc<T>,
    filter: Filter,
}

impl DocumentHandler for Filtered<dyn DocumentHandler> {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let readable = match &event {
                DocumentEvent::Opened(document)
                | DocumentEvent::IndentationChanged(document)
                | DocumentEvent::Saved(document) => self.filter.may_read(&document.path).await,
                DocumentEvent::Changed(change) => self.filter.may_read(&change.path).await,
                DocumentEvent::SelectionChanged(active) => self.filter.may_read(&active.path).await,
                // By what was known while it was open, or, forgotten already, by the disk.
                DocumentEvent::Closed(path) => {
                    let caller = &self.filter.caller;
                    caller.may_read_closed_document(path)
                        || caller.readable(vec![path.clone()]).await == [true]
                }
                DocumentEvent::Lost => true,
            };
            match readable {
                true => self.inner.event(event).await,
                false => Ok(()),
            }
        })
    }
}

impl ProjectHandler for Filtered<dyn ProjectHandler> {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let event = match event {
                ProjectEvent::TrustChanged(trusted) => ProjectEvent::TrustChanged(trusted),
                ProjectEvent::FilesChanged(changes) => {
                    let paths = changes.iter().map(|change| change.path.clone()).collect();
                    let readable = self.filter.caller.readable(paths).await;
                    let kept: Vec<_> = changes
                        .into_iter()
                        .zip(readable)
                        .filter_map(|(change, readable)| readable.then_some(change))
                        .collect();
                    if kept.is_empty() {
                        return Ok(());
                    }
                    ProjectEvent::FilesChanged(kept)
                }
                ProjectEvent::Rescan(paths) => {
                    // Empty is the whole project: its root.
                    let asked = match paths.is_empty() {
                        true => vec![String::new()],
                        false => paths.clone(),
                    };
                    let readable = self.filter.caller.readable(asked).await;
                    if paths.is_empty() {
                        match readable.first() {
                            Some(true) => ProjectEvent::Rescan(paths),
                            _ => return Ok(()),
                        }
                    } else {
                        let kept: Vec<String> = paths
                            .into_iter()
                            .zip(readable)
                            .filter_map(|(path, readable)| readable.then_some(path))
                            .collect();
                        if kept.is_empty() {
                            return Ok(());
                        }
                        ProjectEvent::Rescan(kept)
                    }
                }
            };
            self.inner.event(event).await
        })
    }
}

impl LanguageHandler for Filtered<dyn LanguageHandler> {
    fn complete(
        &self,
        provider: String,
        place: Place,
        trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&place.document).await?;
            self.inner.complete(provider, place, trigger).await
        })
    }

    fn resolve_completion(
        &self,
        provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&document).await?;
            self.inner
                .resolve_completion(provider, document, data)
                .await
        })
    }

    fn hover(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&place.document).await?;
            self.inner.hover(provider, place).await
        })
    }

    fn signatures(
        &self,
        provider: String,
        place: Place,
        reason: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&place.document).await?;
            self.inner.signatures(provider, place, reason).await
        })
    }

    fn locate(
        &self,
        provider: String,
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&place.document).await?;
            self.inner.locate(provider, place, target).await
        })
    }

    fn prepare_rename(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&place.document).await?;
            self.inner.prepare_rename(provider, place).await
        })
    }

    fn rename(
        &self,
        provider: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&place.document).await?;
            self.inner.rename(provider, place, new_name).await
        })
    }

    /// A document the plugin may not read: no actions.
    fn code_actions(
        &self,
        provider: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            if !self.filter.may_read(&document.path).await {
                return Ok(Vec::new());
            }
            self.inner
                .code_actions(provider, document, range, kind)
                .await
        })
    }

    /// The edits are of files the plugin may write.
    fn resolve_code_action(
        &self,
        provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&document).await?;
            let edits = self
                .inner
                .resolve_code_action(provider, document, data)
                .await?;
            let paths = edits.iter().map(|edits| edits.path.clone()).collect();
            self.filter.caller.writes("documents.apply", paths).await?;
            Ok(edits)
        })
    }

    fn format(
        &self,
        provider: String,
        document: Document,
        range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&document).await?;
            self.inner.format(provider, document, range).await
        })
    }

    fn document_symbols(
        &self,
        provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&document).await?;
            self.inner.document_symbols(provider, document).await
        })
    }

    fn line_marks(
        &self,
        provider: String,
        document: Document,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        Box::pin(async move {
            self.filter.readable(&document).await?;
            self.inner.line_marks(provider, document, lines).await
        })
    }
}

/// The items of a list of choices run the commands that the plugin may name (PL-14, AG-5, docs/decisions/0084): a
/// person who chooses "Dark" does not push a branch.
impl PickListHandler for Filtered<dyn PickListHandler> {
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            let items = self.inner.items(list, context).await?;
            for item in &items {
                self.filter
                    .caller
                    .names_command(&item.command.command, "pick-list-handler.items")?;
            }
            Ok(items)
        })
    }
}
