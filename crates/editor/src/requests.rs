//! What other threads ask the documents of the window for: the commands of the editor and the service
//! `documents`. The answer is sent when it is done.

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    api::{BoxFuture, errors::ApiError, text::Range},
    documents::{DiskChange, EditorEdits, Editors},
};

use crate::document::Opened;

pub(crate) enum EditorRequest {
    /// Bring the document to the front, with a place selected; the answer says whether it is open.
    Select {
        name: String,
        place: Option<Range>,
        answer: Sender<bool>,
    },
    /// Open a document of a file that was read, unless the file is open already under another name.
    Open {
        opened: Box<Opened>,
        place: Option<Range>,
        answer: Sender<()>,
    },
    /// The edits of `documents.apply`.
    Edit {
        edits: Vec<EditorEdits>,
        on_disk: Vec<DiskChange>,
        answer: Sender<Result<(), ApiError>>,
    },
    /// The documents of `documents.save`: the answer comes when they are written.
    Save {
        names: Vec<String>,
        answer: Sender<Result<(), ApiError>>,
    },
    /// A file or a directory of the project moved (`editor.move-file`): the documents of what moved follow it.
    Moved {
        from: String,
        to: String,
        answer: Sender<()>,
    },
}

/// The requests, for [`EditorTabs::serve`](crate::EditorTabs::serve).
pub struct EditorRequests(pub(crate) Receiver<EditorRequest>);

/// Whoever asks.
#[derive(Clone)]
pub(crate) struct Asker(Sender<EditorRequest>);

pub(crate) fn requests() -> (Asker, EditorRequests) {
    let (sender, receiver) = async_channel::unbounded();
    (Asker(sender), EditorRequests(receiver))
}

impl Asker {
    /// Waits for the main thread.
    pub(crate) async fn ask<T>(
        &self,
        place: &str,
        request: impl FnOnce(Sender<T>) -> EditorRequest,
    ) -> Result<T, ApiError> {
        let (answer, answers) = async_channel::bounded(1);
        // A request that cannot be sent is dropped together with the sender of the answer.
        let _ = self.0.try_send(request(answer));
        answers.recv().await.map_err(|_| no_window(place))
    }
}

/// The editors of the window, for the service `documents`.
pub struct WindowEditors(pub(crate) Asker);

impl Editors for WindowEditors {
    fn edit(
        &self,
        edits: Vec<EditorEdits>,
        on_disk: Vec<DiskChange>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        let (answer, answers) = async_channel::bounded(1);
        // Sent now: the edits are made whether the result is awaited or not.
        let request = EditorRequest::Edit {
            edits,
            on_disk,
            answer,
        };
        let _ = self.0.0.try_send(request);
        Box::pin(async move {
            let answer = answers.recv().await;
            answer.unwrap_or_else(|_| Err(no_window("service documents")))
        })
    }

    fn save(&self, names: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>> {
        let (answer, answers) = async_channel::bounded(1);
        // Sent now: the documents are saved whether the result is awaited or not.
        let _ = self.0.0.try_send(EditorRequest::Save { names, answer });
        Box::pin(async move {
            let answer = answers.recv().await;
            answer.unwrap_or_else(|_| Err(no_window("service documents")))
        })
    }
}

fn no_window(place: &str) -> ApiError {
    ApiError {
        code: "editor.no-window".into(),
        place: place.into(),
        message: "there is no window with editors".into(),
        expected: "an open window of the project".into(),
        fix: "open the project first".into(),
        source: None,
    }
}
