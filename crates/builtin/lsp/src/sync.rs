//! What the server knows about the documents: `didOpen`, `didChange` with the edits of the event,
//! `didSave`, `didClose`, everything again after `lost`; the files that change on the disk.
//!
//! The server has a version of each document (`State::sent`). The versions follow the rules of
//! `crates/plugin_api/GUIDE.md`: an event not newer than the server's copy is skipped, one that does
//! not go on from it sends the text anew. Everything happens under the lock that requests are sent under.

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    documents::{Document, DocumentChange, DocumentText},
    project::{ChangeKind, FileChange},
    text::{Position, Range, TextEdit},
};

use crate::{Lsp, Outgoing, State, locate::Origin};

impl Lsp {
    pub(crate) fn opened(&self, document: &Document) {
        let mut state = self.state();
        if state.ready.is_none() {
            return; // it gets everything when it has said hello
        }
        // The plugin gave it for a question: the copy of the editor takes its place.
        if state.held.remove(&document.path)
            && let Some(uri) = state.uri(&document.path)
        {
            state.notify(
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri}}),
            );
        }
        if let Some(text) = self.host.documents.text(document.path.clone()) {
            send_text(&mut state, &document.path, &document.language, text);
        }
    }

    pub(crate) fn changed(&self, change: DocumentChange) {
        let DocumentChange {
            path,
            previous_version,
            version,
            edits,
        } = change;
        let mut state = self.state();
        if state.ready.is_none() {
            return;
        }
        let known = state.sent.get(&path).copied();
        if known.is_some_and(|known| version <= known) {
            return; // the text had it already
        }
        match edits {
            Some(edits) if known == Some(previous_version) => {
                let Some(uri) = state.uri(&path) else {
                    return;
                };
                state.sent.insert(path, version);
                // The edits of an event are `contentChanges` as they are: each one in the text the ones
                // before it left.
                state.push(Outgoing::Later(Box::new(move || {
                    let changes: Vec<Value> = edits.iter().map(content_change).collect();
                    let params = json!({
                        "textDocument": {"uri": uri, "version": version},
                        "contentChanges": changes,
                    });
                    notification("textDocument/didChange", &params)
                })));
            }
            _ => {
                let open = self.host.documents.open_documents().into_iter();
                let document = open.into_iter().find(|document| document.path == path);
                let text = self.host.documents.text(path.clone());
                if let (Some(document), Some(text)) = (document, text) {
                    send_text(&mut state, &path, &document.language, text);
                }
            }
        }
    }

    pub(crate) fn saved(&self, path: &str) {
        let mut state = self.state();
        let wants = state.ready.as_ref().is_some_and(|ready| ready.save);
        if wants && state.sent.contains_key(path) {
            let uri = state.uri(path);
            state.notify(
                "textDocument/didSave",
                json!({"textDocument": {"uri": uri}}),
            );
        }
    }

    pub(crate) fn closed(&self, path: &str) {
        let mut state = self.state();
        if state.sent.remove(path).is_some() {
            let uri = state.uri(path);
            state.notify(
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri}}),
            );
        }
    }

    /// The server gets what is open now, whatever it had: after `hello` and after `lost`.
    pub(crate) fn send_everything(&self, state: &mut State) {
        if state.ready.is_none() {
            return;
        }
        let mut had = std::mem::take(&mut state.sent);
        let open = self.host.documents.open_documents().into_iter();
        for document in open.filter(|document| self.serves_document(document)) {
            let Some(text) = self.host.documents.text(document.path.clone()) else {
                continue;
            };
            match had.remove(&document.path) {
                Some(version) if version == text.version => {
                    state.sent.insert(document.path, version);
                }
                Some(version) => {
                    // The server has it open: a whole new text.
                    state.sent.insert(document.path.clone(), version);
                    send_text(state, &document.path, &document.language, text);
                }
                None => send_text(state, &document.path, &document.language, text),
            }
        }
        // What it had and what is not open any more.
        for path in had.into_keys() {
            let uri = state.uri(&path);
            state.notify(
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri}}),
            );
        }
    }

    /// Changes on the disk that a watcher of the server is about.
    pub(crate) fn files_changed(&self, changes: Vec<FileChange>) {
        let mut state = self.state();
        let Some(root) = state.root.clone() else {
            return;
        };
        if state.ready.is_none() || state.watchers.is_empty() {
            return;
        }
        let watched: Vec<Value> = changes
            .into_iter()
            .filter_map(|FileChange { path, kind }| {
                let (bit, kind) = match kind {
                    ChangeKind::Created => (1, 1),
                    ChangeKind::Changed => (2, 2),
                    ChangeKind::Deleted => (4, 3),
                };
                let absolute = match path.starts_with('/') {
                    true => path,
                    false => format!("{}/{path}", root.path),
                };
                let watchers = state.watchers.iter().flat_map(|(_, watchers)| watchers);
                let mut watchers = watchers.filter(|watcher| watcher.kinds & bit != 0);
                watchers
                    .any(|watcher| watcher.glob.matches(&absolute))
                    .then(|| json!({"uri": crate::uri::from_path(&absolute), "type": kind}))
            })
            .collect();
        if !watched.is_empty() {
            state.notify(
                "workspace/didChangeWatchedFiles",
                json!({"changes": watched}),
            );
        }
    }

    /// The trust of the project decides which server runs.
    pub(crate) fn trust_changed(
        &self,
        is_trusted: bool,
    ) -> Result<(), webcyclone_plugin_api::errors::ApiError> {
        let origin = {
            let state = self.state();
            // It was started with this trust: a word of it that comes late is no news.
            if state.process.is_some() && state.was_trusted == Some(is_trusted) {
                return Ok(());
            }
            let ready = state.ready.as_ref();
            ready.map(|ready| ready.origin.clone())
        };
        match origin {
            // A described server of the system or of a download is not of the project.
            Some(Origin::Downloaded(_) | Origin::System(_)) if self.described().is_some() => Ok(()),
            // The one of the project may run now.
            Some(Origin::Downloaded(_)) if is_trusted => self.restart(),
            // It may not run any more.
            Some(Origin::Project(_)) if !is_trusted => self.restart(),
            Some(_) => Ok(()),
            // Asked for a server that was not there.
            None if self.wants_server() => self.restart(),
            None => Ok(()),
        }
    }

    /// Whether a document of the server is open.
    pub(crate) fn wants_server(&self) -> bool {
        let open = self.host.documents.open_documents();
        open.iter().any(|document| self.serves_document(document))
    }
}

/// `didOpen`, or a whole new text if the server has the document.
fn send_text(state: &mut State, path: &str, language: &str, text: DocumentText) {
    let Some(uri) = state.uri(path) else {
        return;
    };
    let DocumentText { version, text } = text;
    let had = state.sent.insert(path.to_owned(), version);
    if had == Some(version) {
        return; // the event comes after the server got the text
    }
    let had = had.is_some();
    let language = language.to_owned();
    // The text may be megabytes: it is put into JSON by the conversation, not here (AR-4).
    state.push(Outgoing::Later(Box::new(move || match had {
        true => {
            let params = json!({
                "textDocument": {"uri": uri, "version": version},
                "contentChanges": [{"text": text}],
            });
            notification("textDocument/didChange", &params)
        }
        false => {
            let params = json!({
                "textDocument": {"uri": uri, "languageId": language, "version": version, "text": text},
            });
            notification("textDocument/didOpen", &params)
        }
    })));
}

fn content_change(edit: &TextEdit) -> Value {
    json!({"range": range(edit.range), "text": edit.new_text})
}

pub(crate) fn position(position: Position) -> Value {
    json!({"line": position.line, "character": position.character})
}

pub(crate) fn range(range: Range) -> Value {
    json!({"start": position(range.start), "end": position(range.end)})
}

pub(crate) fn notification(method: &str, params: &Value) -> Vec<u8> {
    let body = json!({"jsonrpc": "2.0", "method": method, "params": params});
    body.to_string().into_bytes()
}
