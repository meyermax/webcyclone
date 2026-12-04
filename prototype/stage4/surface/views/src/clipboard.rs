//! The clipboard as a service of the core (question 54 of 0050): a plugin's call comes on any thread, GPUI
//! reads and writes the clipboard only in the main thread (`App::read_from_clipboard`). The service sends a
//! request to a task of the main thread and waits for the answer at an `await`; the main thread does one short
//! call of the system per request and never waits for a plugin (AR-4).
//!
//! In the product the service lives in `webcyclone-core` without GPUI (the channel and the request), the task in
//! `webcyclone-ui`, as `MainThreadCommands` does for commands.

use gpui_kit::{App, AsyncApp, ClipboardItem};

/// The largest text a plugin may write: what a user copies, not a file.
pub const MAX_TEXT: usize = 4 * 1024 * 1024;

enum Request {
    Read(async_channel::Sender<Option<String>>),
    Write(String, async_channel::Sender<()>),
}

/// What the host of plugins calls; a clone is the same service. Never touches GPUI.
#[derive(Clone)]
pub struct Clipboard {
    requests: async_channel::Sender<Request>,
}

/// The other end, for the main thread.
pub struct ClipboardRequests(async_channel::Receiver<Request>);

#[derive(Debug, PartialEq, Eq)]
pub enum ClipboardError {
    /// The application is quitting.
    Gone,
    TooBig(usize),
}

pub fn clipboard() -> (Clipboard, ClipboardRequests) {
    let (sender, receiver) = async_channel::bounded(64);
    (Clipboard { requests: sender }, ClipboardRequests(receiver))
}

impl Clipboard {
    /// The text on the clipboard; absent when it has none (an image, nothing).
    pub async fn read_text(&self) -> Result<Option<String>, ClipboardError> {
        let (answer, answered) = async_channel::bounded(1);
        self.requests.send(Request::Read(answer)).await.map_err(|_| ClipboardError::Gone)?;
        answered.recv().await.map_err(|_| ClipboardError::Gone)
    }

    pub async fn write_text(&self, text: String) -> Result<(), ClipboardError> {
        if text.len() > MAX_TEXT {
            return Err(ClipboardError::TooBig(text.len()));
        }
        let (answer, answered) = async_channel::bounded(1);
        self.requests.send(Request::Write(text, answer)).await.map_err(|_| ClipboardError::Gone)?;
        answered.recv().await.map_err(|_| ClipboardError::Gone)
    }
}

/// Serves the requests in the main thread for as long as the application runs.
pub fn serve(requests: ClipboardRequests, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(request) = requests.0.recv().await {
            match request {
                Request::Read(answer) => {
                    let text = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
                    let _ = answer.try_send(text);
                }
                Request::Write(text, answer) => {
                    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
                    let _ = answer.try_send(());
                }
            }
        }
    })
    .detach();
}
