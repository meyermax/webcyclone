//! The editor's LSP extension points, served by the language service.
//!
//! gpui-component calls these on the main thread and expects a `Task` back.
//! Each call only computes the request position and returns; the request is
//! sent one turn of the event loop later and awaited on a background
//! executor, where the answer is also decoded and converted (AR-4).

use std::{path::PathBuf, rc::Rc};

use anyhow::Result;
use gpui_kit::component::input::{
    CompletionProvider, DefinitionProvider, Rope, ShowDocumentHandler,
};
use gpui_kit::{App, AppContext as _, Task, WeakEntity, Window};
use lsp_types::{
    CompletionContext, CompletionParams, CompletionResponse, GotoDefinitionParams, LocationLink,
    TextDocumentIdentifier, TextDocumentPositionParams,
    request::{Completion, GotoDefinition},
};

use super::{
    convert::{completion_items, definition_links, is_completion_trigger, request_context},
    position::offset_to_lsp,
    service::{LanguageService, OpenDocument},
    uri::uri_to_path,
};

/// Completion and definition for one open document.
pub struct DocumentProvider {
    service: WeakEntity<LanguageService>,
    path: PathBuf,
}

impl DocumentProvider {
    pub fn new(service: WeakEntity<LanguageService>, path: PathBuf) -> Self {
        Self { service, path }
    }
}

impl CompletionProvider for DocumentProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        trigger: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let text = text.clone();
        let service = self.service.clone();
        let path = self.path.clone();
        cx.spawn(async move |cx| {
            // The editor calls us from inside the edit that triggered the
            // request, before its `InputEditsEvent` is delivered. This task
            // runs after that, so `didChange` is queued ahead of the request.
            let Some((client, uri)) =
                service.update(cx, |service, cx| service.client_for(&path, &text, cx))?
            else {
                return Ok(CompletionResponse::Array(Vec::new()));
            };

            let triggers = client
                .capabilities()
                .and_then(|capabilities| capabilities.completion_provider.clone())
                .and_then(|options| options.trigger_characters)
                .unwrap_or_default();
            let request = client.request::<Completion>(CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position: offset_to_lsp(&text, offset),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: Some(request_context(trigger, &triggers)),
            });
            // Dropping this task (the user typed on) drops the request future,
            // which sends `$/cancelRequest`.
            cx.background_spawn(async move {
                let response = request.await?;
                Ok(CompletionResponse::Array(completion_items(
                    response, &text, offset,
                )))
            })
            .await
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _: &mut App) -> bool {
        is_completion_trigger(new_text)
    }
}

impl DefinitionProvider for DocumentProvider {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<LocationLink>>> {
        let text = text.clone();
        let service = self.service.clone();
        let path = self.path.clone();
        cx.spawn(async move |cx| {
            let Some((client, uri)) =
                service.update(cx, |service, cx| service.client_for(&path, &text, cx))?
            else {
                return Ok(Vec::new());
            };
            let request = client.request::<GotoDefinition>(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position: offset_to_lsp(&text, offset),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            });
            cx.background_spawn(async move { Ok(definition_links(request.await?, &text)) })
                .await
        })
    }
}

/// The editor's hook for following a definition (`Lsp::show_document`).
///
/// Every local file goes through the workspace, the current one included:
/// the target range is in the server's UTF-16 columns and the editor's own
/// jump would read it as character columns. Returns `false` for anything
/// that is not a local file, which leaves it to the editor.
pub fn show_document_hook(open_document: OpenDocument) -> ShowDocumentHandler {
    Rc::new(move |params, window, cx| {
        let Some(path) = uri_to_path(&params.uri) else {
            return false;
        };
        let position = params.selection.map(|range| range.start);
        let open_document = open_document.clone();
        // The editor that asked is in the middle of an update, and the target
        // may be that same editor: act when the update is over.
        window.defer(cx, move |window, cx| {
            open_document(path, position, window, cx)
        });
        true
    })
}
