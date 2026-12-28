//! What is wrong with the open documents (NAV-5). TypeScript 7 says it only when asked
//! (`textDocument/diagnostic`, probes of step 7): the plugin asks after a pause in typing, the active document
//! first, and a change cancels what is asked about the text before it. What it says goes to
//! `diagnostics.publish` with the version it belongs to.

use std::{
    future::{Future, poll_fn},
    pin::pin,
    task::{Poll, Waker},
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    diagnostics::{Diagnostic, DiagnosticTag, RelatedPlace, Severity},
    documents::Document,
    errors::ApiError,
    languages::Location,
    values::Value as SettingValue,
};

use crate::{Lsp, conversation::range};

/// How long typing stops before the diagnostics are asked for.
pub(crate) const PAUSE: u32 = 300;

#[derive(Default)]
pub(crate) struct Pull {
    /// The changes, counted: a pull is for the count it started with.
    changes: u64,
    waker: Option<Waker>,
    running: bool,
}

impl Lsp {
    /// Something changed: the diagnostics are asked again after a pause.
    pub(crate) fn pull_diagnostics(&self) {
        let start = {
            let mut state = self.state();
            // A server that says them itself is not asked, nor is one that the project may not use.
            let is_asked = state.ready.as_ref().map(|ready| ready.pull);
            if !is_asked.unwrap_or_else(|| self.own().is_none()) {
                return;
            }
            state.pull.changes += 1;
            if let Some(waker) = state.pull.waker.take() {
                waker.wake();
            }
            !std::mem::replace(&mut state.pull.running, true)
        };
        let task = self.ids.diagnostics.clone();
        if start && self.host.background.start(task).is_err() {
            self.state().pull.running = false;
        }
    }

    /// The task: waits for a change and a pause, then asks about every open document.
    pub(crate) async fn pull(&self) -> Result<(), ApiError> {
        let mut seen = 0;
        loop {
            seen = self.change_after(seen).await;
            // Typing goes on: the pause starts again.
            loop {
                self.host.background.sleep(PAUSE).await;
                let now = self.state().pull.changes;
                if now == seen {
                    break;
                }
                seen = now;
            }
            for document in self.to_pull() {
                let changed = async {
                    self.change_after(seen).await;
                };
                if first(self.pull_one(&document), changed).await.is_none() {
                    break; // the next round asks about the new text
                }
            }
        }
    }

    /// Waits for a change after the `seen` one; the count of changes.
    async fn change_after(&self, seen: u64) -> u64 {
        poll_fn(|cx| {
            let mut state = self.state();
            if state.pull.changes != seen {
                return Poll::Ready(state.pull.changes);
            }
            state.pull.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// The open documents of the languages of the plugin, the active one first.
    fn to_pull(&self) -> Vec<Document> {
        if self.state().ready.as_ref().is_some_and(|ready| !ready.pull) {
            return Vec::new();
        }
        let active = self.host.documents.active().map(|active| active.path);
        let mut documents: Vec<Document> = self
            .host
            .documents
            .open_documents()
            .into_iter()
            .filter(|document| self.serves_document(document))
            .collect();
        documents.sort_by_key(|document| Some(&document.path) != active.as_ref());
        documents
    }

    async fn pull_one(&self, document: &Document) {
        let path = document.path.clone();
        let answer = self
            .ask(
                Some(document),
                "textDocument/diagnostic",
                |state| json!({"textDocument": {"uri": state.uri(&path)}}),
            )
            .await;
        // The first answer about a document: the server has loaded its project, the start is over (docs/decisions/0119).
        match &answer {
            Ok(_) => {
                self.end_turn();
                self.said_diagnostics();
            }
            Err(error) if error.code == "lsp.server-error" => self.end_turn(),
            Err(_) => {}
        }
        // A question about a text that is gone is asked again with the next change.
        let Ok(answer) = answer else {
            return;
        };
        let items = answer["items"].as_array().cloned().unwrap_or_default();
        let mut diagnostics: Vec<Diagnostic> = {
            let mut state = self.state();
            let converted = self.converted(&state, &items);
            state
                .diagnostics
                .insert(path.clone(), (document.version, items));
            converted
        };
        diagnostics.extend(self.own_of(&path, document.version));
        let _ = self.host.diagnostics.publish(
            self.ids.provider.clone(),
            path,
            Some(document.version),
            diagnostics,
        );
    }

    /// What the server said, as the editor hears it: without the suggestions when the person does not want them. What
    /// nothing uses and what is deprecated is no suggestion.
    pub(crate) fn converted(&self, state: &crate::State, items: &[Value]) -> Vec<Diagnostic> {
        let found = items.iter().filter_map(|item| diagnostic(state, item));
        let is_heard = |found: &Diagnostic| {
            let is_a_suggestion = found.severity == Severity::Hint && found.tags.is_empty();
            !(is_a_suggestion && state.without_suggestions)
        };
        found.filter(is_heard).collect()
    }

    /// The person turned the suggestions on or off: the open documents have what the server said of them last, anew.
    pub(crate) fn follow_suggestions(&self) {
        if !matches!(self.kind, crate::Kind::TypeScript) {
            return;
        }
        let is_wanted = self.host.settings.get(crate::SUGGESTIONS.into());
        let without = matches!(is_wanted, Ok(SettingValue::Boolean(false)));
        let known: Vec<(String, u32, Vec<Diagnostic>)> = {
            let mut state = self.state();
            if state.without_suggestions == without {
                return;
            }
            state.without_suggestions = without;
            let said = state.diagnostics.iter();
            let said = said.map(|(path, (version, items))| {
                (path.clone(), *version, self.converted(&state, items))
            });
            said.collect()
        };
        for (path, version, mut diagnostics) in known {
            diagnostics.extend(self.own_of(&path, version));
            let provider = self.ids.provider.clone();
            let _ = self
                .host
                .diagnostics
                .publish(provider, path, Some(version), diagnostics);
        }
    }

    /// What a server that says them itself says about a document (`textDocument/publishDiagnostics`, a
    /// described server): for the version it names, else the one it has. Nothing for a document that is not
    /// open any more.
    pub(crate) fn pushed_diagnostics(&self, params: &Value) {
        let Some(uri) = params["uri"].as_str() else {
            return;
        };
        let items = params["diagnostics"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let (path, version, diagnostics) = {
            let mut state = self.state();
            let Some(path) = state.api_path(uri) else {
                return;
            };
            let named = params["version"].as_u64();
            let named = named.and_then(|version| u32::try_from(version).ok());
            let Some(version) = named.or_else(|| state.sent.get(&path).copied()) else {
                return;
            };
            let converted = items.iter().filter_map(|item| diagnostic(&state, item));
            let converted = converted.collect();
            state.diagnostics.insert(path.clone(), (version, items));
            (path, version, converted)
        };
        // The first ones it says: the start is over (docs/decisions/0119).
        self.end_turn();
        self.said_diagnostics();
        let provider = self.ids.provider.clone();
        let _ = self
            .host
            .diagnostics
            .publish(provider, path, Some(version), diagnostics);
    }

    /// A closed document has no diagnostics of the plugin but the errors of the project, once it was checked.
    /// `first` keeps the errors of the project.
    pub(crate) fn forget_diagnostics(&self, path: &str, first: &Self) {
        self.forget_own(path);
        let had = {
            let mut state = self.state();
            let said = state.diagnostics.remove(path);
            said.map(|(_, items)| {
                let found = items.iter().filter_map(|item| diagnostic(&state, item));
                found.collect::<Vec<_>>()
            })
        };
        let Some(said) = had else {
            first.text_saved(path);
            return;
        };
        if !first.keep_errors(path, said) {
            let _ = self.host.diagnostics.publish(
                self.ids.provider.clone(),
                path.to_owned(),
                None,
                Vec::new(),
            );
        }
    }
}

fn diagnostic(state: &crate::State, item: &Value) -> Option<Diagnostic> {
    let severity = match item["severity"].as_u64() {
        Some(2) => Severity::Warning,
        Some(3) => Severity::Information,
        Some(4) => Severity::Hint,
        _ => Severity::Error,
    };
    let code = match &item["code"] {
        Value::Number(number) => Some(number.to_string()),
        Value::String(code) => Some(code.clone()),
        _ => None,
    };
    let tags = item["tags"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let tags = tags.iter().filter_map(|tag| match tag.as_u64() {
        Some(1) => Some(DiagnosticTag::Unnecessary),
        Some(2) => Some(DiagnosticTag::Deprecated),
        _ => None,
    });
    let related = item["relatedInformation"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let related = related.iter().filter_map(|place| {
        let location = &place["location"];
        Some(RelatedPlace {
            location: Location {
                path: state.api_path(location["uri"].as_str()?)?,
                range: range(&location["range"])?,
            },
            message: place["message"].as_str()?.to_owned(),
        })
    });
    Some(Diagnostic {
        range: range(&item["range"])?,
        severity,
        message: item["message"].as_str()?.to_owned(),
        code,
        source: item["source"].as_str().map(str::to_owned),
        tags: tags.collect(),
        related: related.collect(),
    })
}

/// Waits for the first of two futures; `None` when the second one ended first.
pub(crate) async fn first<T>(
    wanted: impl Future<Output = T>,
    other: impl Future<Output = ()>,
) -> Option<T> {
    let mut wanted = pin!(wanted);
    let mut other = pin!(other);
    poll_fn(|cx| {
        if let Poll::Ready(value) = wanted.as_mut().poll(cx) {
            return Poll::Ready(Some(value));
        }
        if other.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await
}
