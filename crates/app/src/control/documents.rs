//! `documents.*` (step 4 of stage 5, AG-2; docs/decisions/0096): the documents open in the editor of a project, as
//! the core keeps them for plugins (`core::documents::DocumentStore`, which the editor writes on the main thread).
//!
//! - `documents.list` runs on the main thread and copies names, versions and the selection, never a text: tens of
//!   microseconds for a thousand documents (AR-4). It names the documents of the project only: a file outside of
//!   its root that is open in its window — the settings, a file of another project — is not named; the agent reads
//!   the project.
//! - `documents.text` takes the snapshot of the document on the main thread — its version, whether it is modified,
//!   and its text, which costs nothing to take — and makes the answer on a thread of the executor: the real path of
//!   the document is looked at there (a link of the project that leads out of it is outside, the rule of the core for
//!   plugins), and the text is copied there. The text, its version and `modified` are of one version.
//! - Nothing here changes the application: not the focus, not the selection, not the active editor.

use gpui_kit::{App, AppContext as _};
use webcyclone_control_api::{
    Call, Handlers, Pending,
    documents::{
        ActiveEditor, DocumentsList, DocumentsListAnswer, DocumentsText, DocumentsTextAnswer,
        DocumentsTextInput, OpenDocument, refusals,
    },
    table::Spec,
    types::Nothing,
};
use webcyclone_core::{ProjectPaths, api::errors::ApiError, documents::OpenDocument as Snapshot};

use super::{inside, project};

pub(super) fn register(handlers: &mut Handlers<App>) {
    handlers.main::<DocumentsList>(list);
    handlers.long::<DocumentsText>(text);
}

fn list(cx: &mut App, call: &Call, _: Nothing) -> Result<DocumentsListAnswer, ApiError> {
    let app = project::with_documents(cx, call)?;
    let store = app.documents.store();
    let documents = store
        .documents()
        .into_iter()
        .filter(|document| inside::by_name(&document.path))
        .map(|document| {
            // The editor writes the store on this thread: the documents and their states are of one moment.
            let modified = store
                .get(&document.path)
                .is_some_and(|open| open.is_modified);
            OpenDocument {
                path: document.path,
                language: document.language,
                version: document.version,
                modified,
            }
        })
        .collect();
    let active = store
        .active()
        .filter(|active| inside::by_name(&active.path))
        .map(|active| ActiveEditor {
            path: active.path,
            version: active.version,
            selection: active.selection.into(),
            caret: active.caret.into(),
        });
    Ok(DocumentsListAnswer { documents, active })
}

fn text(cx: &mut App, call: Call, input: DocumentsTextInput) -> Pending<DocumentsTextAnswer> {
    match snapshot(cx, &call, &input.path) {
        Ok((paths, open, alike)) => {
            let (reply, pending) = Pending::reply();
            cx.background_spawn(async move {
                // A call that ended meanwhile is not worked for: nobody waits for its answer.
                if call.may_start() {
                    reply.send(answer(&paths, &input.path, open, alike));
                }
            })
            .detach();
            pending
        }
        Err(error) => Pending::ready(Err(error)),
    }
}

/// The open document of the project named `path`, as it is now, and whether it was found by a name that only looks
/// like the one of the document — in another case: then it is the document only if both names are one file on the
/// disk (a file system that ignores the case), which [`answer`] looks at off the main thread. `./`, `.` and doubled
/// `/` between the names of a relative path are left out (review A of stage 5, docs/decisions/0102).
fn snapshot(
    cx: &mut App,
    call: &Call,
    path: &str,
) -> Result<(std::sync::Arc<ProjectPaths>, Snapshot, Option<String>), ApiError> {
    let app = project::with_documents(cx, call)?;
    let given = tidy(path);
    let mut name = app.paths.name(&given)?;
    let mut alike = None;
    if !inside::by_name(&name) {
        // The root in another case: the name of the project after it.
        let roots = [Some(app.paths.root()), app.paths.real_root()];
        let rest = roots.into_iter().flatten().find_map(|root| {
            let root = root.to_string_lossy();
            name.get(..root.len())
                .filter(|start| start.eq_ignore_ascii_case(&root))
                .and_then(|_| name[root.len()..].strip_prefix('/'))
                .filter(|rest| !rest.is_empty())
                .map(str::to_owned)
        });
        let Some(rest) = rest else {
            return Err(refusals::outside_root(
                path,
                "it is outside of the root of the project",
            ));
        };
        alike = Some(name.clone());
        name = rest;
    }
    let store = app.documents.store();
    let open = match store.get(&name) {
        Some(open) => open,
        None => {
            // The name in another case: one open document whose name it is.
            let lower = name.to_lowercase();
            let mut same = store
                .documents()
                .into_iter()
                .filter(|document| document.path.to_lowercase() == lower);
            let found = same.next().filter(|_| same.next().is_none());
            let open = found.and_then(|document| store.get(&document.path));
            let open = open.ok_or_else(|| refusals::not_open(path))?;
            alike.get_or_insert(name);
            open
        }
    };
    Ok((app.paths.clone(), open, alike))
}

/// A relative path without `./`, `.` and empty names between its `/`: `./src//main.ts` is `src/main.ts`. An absolute
/// one, and one that would be empty, as it is.
fn tidy(path: &str) -> String {
    if std::path::Path::new(path).is_absolute() {
        return path.to_owned();
    }
    let names: Vec<&str> = path
        .split('/')
        .filter(|name| !name.is_empty() && *name != ".")
        .collect();
    match names.is_empty() {
        true => path.to_owned(),
        false => names.join("/"),
    }
}

/// On a thread of the executor: the real path, the copy of the text, its size. `alike`: the name the agent gave, when
/// it is not the name of the document — it must be the same file.
fn answer(
    paths: &ProjectPaths,
    given: &str,
    open: Snapshot,
    alike: Option<String>,
) -> Result<DocumentsTextAnswer, ApiError> {
    let name = open.document.path.clone();
    if !inside::by_real_path(paths, &name) {
        return Err(refusals::outside_root(
            given,
            "its real path leads out of the root of the project",
        ));
    }
    if let Some(alike) = alike {
        let file = |name: &str| {
            let path = std::path::Path::new(name);
            let path = match path.is_absolute() {
                true => path.to_owned(),
                false => paths.root().join(path),
            };
            path.canonicalize().ok()
        };
        let same = file(&alike).is_some_and(|alike| Some(alike) == file(&name));
        if !same {
            return Err(refusals::not_open(given));
        }
    }
    let text = open.text.text();
    let most = DocumentsText::METHOD.limits.output;
    // The text as JSON, and the rest of the answer around it.
    let bytes = inside::json_length(&text) + name.len() + 96;
    if bytes > most {
        return Err(refusals::too_large(given, bytes, most, open.is_modified));
    }
    Ok(DocumentsTextAnswer {
        path: name,
        version: open.document.version,
        modified: open.is_modified,
        text,
    })
}
