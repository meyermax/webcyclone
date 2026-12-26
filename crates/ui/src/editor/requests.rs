//! What the core asks of the editors (docs/decisions/0024, 0158): the commands of the plugin `editor` and the layer of
//! documents run on the threads of the core, the tabs live on the main thread of the window. A request goes through a
//! channel that the window drains in its `poll` (`crate::bell`), and its answer comes back through a channel of its own:
//! nothing of the core waits on the main thread, and the main thread never waits for the core (AR-4).

use std::{ops::Range as Offsets, path::PathBuf, sync::Arc};

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    ErrorCode,
    api::{BoxFuture, commands::Argument, errors::ApiError, text::Range},
    command_order,
    documents::{DiskChange, EditorEdits, Editors, ReadFile},
    is_for_agent,
};

use super::{
    files::Found,
    kinds::{indents, viewer},
    refactor,
};

/// A file read for a tab, on a thread of the core.
#[derive(Clone, Debug)]
pub struct Opened {
    /// How the documents name it: relative to the root of the project, or absolute outside of it.
    pub name: String,
    pub file: PathBuf,
    pub read: ReadFile,
    /// What it says about its indentation.
    pub indents: indents::Said,
    /// The line break `.editorconfig` asks for, when the file has none or several kinds of them.
    pub end_of_line: Option<webcyclone_core::documents::text_file::LineBreak>,
}

/// Where a document opens (E26).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Where {
    /// In the group of tabs the person works in, though another one may have it.
    #[default]
    Here,
    /// In the split at the right of it, which is made when there is none.
    RightSplit,
}

/// The answer the window sends back.
pub type Answer<T> = Sender<Result<T, ApiError>>;

/// What the core asks the window to do with the editors.
pub enum Request {
    /// `editor.move-file`: whether a document of the file or of the directory `name`, which is not on the disk, is open.
    IsOpen { name: String, answer: Answer<bool> },
    /// `editor.move-file`: the file or the directory `from` is `to` now.
    Moved {
        from: String,
        to: String,
        answer: Answer<()>,
    },
    /// `editor.delete-file`: the question before files and directories go to the Trash.
    AskToDelete {
        found: Vec<Found>,
        answer: Answer<()>,
    },
    /// A dialog of the refactorings (N17).
    Refactor {
        asked: refactor::asked::Asked,
        answer: Answer<()>,
    },
    /// Files begin to move: while what the answer gives is kept, no undo takes back a part of them (U34).
    Moving { answer: Answer<Arc<()>> },
    /// A file or a directory moved and the names of it were changed: one step of undo (N17).
    Refactored {
        change: refactor::paths::Move,
        done: refactor::plan::Done,
        /// In the step of the one before: several went together (U34).
        joins: bool,
        answer: Answer<()>,
    },
    /// A file or a directory was made: Undo in the window Project asks whether to delete it (U34).
    Made { name: String, answer: Answer<()> },
    /// `editor.open-file`, first step: the tab of the document comes to the front with the place selected, if there is
    /// one. The answer says whether there was.
    Select {
        name: String,
        place: Option<Range>,
        to: Where,
        answer: Answer<bool>,
    },
    /// `editor.open-file`, second step: a tab for a file read in the background.
    Open {
        opened: Box<Opened>,
        place: Option<Range>,
        to: Where,
        answer: Answer<()>,
    },
    /// `editor.open-file` of a text in an encoding that nobody named: the person chooses it (U57).
    InWhichEncoding { name: String, answer: Answer<()> },
    /// `editor.open-file` of a picture (E49).
    Picture {
        opened: Box<viewer::Opened>,
        to: Where,
        answer: Answer<()>,
    },
    /// The layer of documents edits open documents (`documents.apply`).
    Edit {
        edits: Vec<EditorEdits>,
        on_disk: Vec<DiskChange>,
        answer: Answer<()>,
    },
    /// The layer of documents saves open documents (`documents.save`).
    Save {
        names: Vec<String>,
        answer: Answer<()>,
    },
    /// A command of the plugin `editor` that the window does: Save, Close Tab, Undo…
    Command {
        command: String,
        args: Vec<Argument>,
        answer: Answer<()>,
    },
}

/// A request on its way to the window.
pub struct Asked {
    pub request: Request,
    /// A call of an agent of the control API asked: what the window does for it, the events of the documents too, is the
    /// agent's (docs/decisions/0102, 0165). The mark of the thread that asked does not come through the channel by itself.
    pub by_agent: bool,
    /// The place of the command that asked among all commands: a later one may come first (docs/decisions/0184).
    pub order: u64,
}

/// The window's end of the channel. A clone takes from the same channel.
#[derive(Clone)]
pub struct Requests(pub(crate) Receiver<Asked>);

impl Requests {
    /// The next request; `None` when the project is gone.
    pub async fn next(&mut self) -> Option<Asked> {
        self.0.recv().await.ok()
    }
}

/// The end of the core: whoever asks the window.
#[derive(Clone)]
pub struct Asker(Sender<Asked>);

/// A channel between the core and the window of one project.
pub fn channel() -> (Asker, Requests) {
    let (sender, receiver) = async_channel::unbounded();
    (Asker(sender), Requests(receiver))
}

impl Asker {
    /// Leaves a request for the window at once; whether there is a window.
    fn leave(&self, request: Request) -> bool {
        let asked = Asked {
            request,
            by_agent: is_for_agent(),
            order: command_order(),
        };
        self.0.try_send(asked).is_ok()
    }

    /// Asks the window and waits for its answer, on a thread of the core. `place` says what asked, for the error when
    /// the window is gone.
    pub async fn ask<T>(
        &self,
        place: &str,
        request: impl FnOnce(Answer<T>) -> Request,
    ) -> Result<T, ApiError> {
        let (answer, answered) = async_channel::bounded(1);
        if !self.leave(request(answer)) {
            return Err(no_window(place));
        }
        answered
            .recv()
            .await
            .unwrap_or_else(|_| Err(no_window(place)))
    }
}

/// The window closed before it answered.
fn no_window(place: &str) -> ApiError {
    ErrorCode::DocumentsNotOpen.error(
        place.to_owned(),
        "the window of the project is closed",
        "an open window of the project",
        "open the project again",
    )
}

/// The side of the layer of documents that is in the editors of the window.
pub struct WindowEditors(pub Asker);

impl Editors for WindowEditors {
    fn edit(
        &self,
        edits: Vec<EditorEdits>,
        on_disk: Vec<DiskChange>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        let asker = self.0.clone();
        // Sent at once: the edits are made whether or not the future is polled.
        let (answer, answered) = async_channel::bounded(1);
        let sent = asker.leave(Request::Edit {
            edits,
            on_disk,
            answer,
        });
        Box::pin(async move {
            if !sent {
                return Err(no_window("service documents"));
            }
            answered
                .recv()
                .await
                .unwrap_or_else(|_| Err(no_window("service documents")))
        })
    }

    fn save(&self, names: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>> {
        let (answer, answered) = async_channel::bounded(1);
        let sent = self.0.leave(Request::Save { names, answer });
        Box::pin(async move {
            if !sent {
                return Err(no_window("service documents"));
            }
            answered
                .recv()
                .await
                .unwrap_or_else(|_| Err(no_window("service documents")))
        })
    }
}

/// Edits of a text in bytes, as the layer of documents gives them: ranges of the text before, which do not overlap.
pub type ByteEdits = Vec<(Offsets<usize>, String)>;
