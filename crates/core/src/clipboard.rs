//! The clipboard of the system for plugins (`clipboard`, question 54 of docs/decisions/0050, 0073). GPUI reads
//! and writes the clipboard in the main thread only; a plugin calls from any thread. The service sends a
//! request to a task of the main thread ([`ClipboardRequests`], served by `webcyclone_ui::serve_clipboard`) and
//! the plugin waits for the answer at an `await`: the main thread does one short call of the system for a
//! request and never waits for a plugin (AR-4). Here is what needs no GPUI: the requests and the limits.

use crate::{
    api::{BoxFuture, clipboard::Clipboard, errors::ApiError},
    error::ErrorCode,
};

/// The largest text a plugin may read or write: what a user copies, not a file.
pub const TEXT_LIMIT: usize = 4 * 1024 * 1024;

/// What a plugin asks of the clipboard; the answer goes back through the sender.
pub enum ClipboardRequest {
    /// The text on the clipboard; `None` when there is none, such as a picture.
    Read(async_channel::Sender<Option<String>>),
    /// Puts the text in place of what is there.
    Write(String, async_channel::Sender<()>),
}

/// The service of the host. A clone is the same; it never touches GPUI.
#[derive(Clone)]
pub struct ClipboardService {
    requests: async_channel::Sender<ClipboardRequest>,
}

/// The other end, for the main thread.
pub struct ClipboardRequests(async_channel::Receiver<ClipboardRequest>);

/// The service, and the requests the main thread answers.
pub fn clipboard() -> (ClipboardService, ClipboardRequests) {
    // A few at a time: a plugin that asks more waits for its turn, the main thread is not flooded.
    let (requests, received) = async_channel::bounded(16);
    (ClipboardService { requests }, ClipboardRequests(received))
}

impl ClipboardRequests {
    /// The next request; `None` when every service is gone.
    pub async fn next(&self) -> Option<ClipboardRequest> {
        self.0.recv().await.ok()
    }
}

fn unavailable() -> ApiError {
    ErrorCode::ClipboardUnavailable.error(
        "service clipboard",
        "the window that reaches the clipboard is closed",
        "an open project",
        "try again in an open project",
    )
}

fn too_big(size: usize) -> ApiError {
    ErrorCode::ClipboardTooBig.error(
        "service clipboard",
        format!("the text has {size} bytes"),
        format!("at most {TEXT_LIMIT} bytes"),
        "copy less text",
    )
}

impl Clipboard for ClipboardService {
    fn read_text(&self) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        Box::pin(async move {
            let (answer, answered) = async_channel::bounded(1);
            let request = ClipboardRequest::Read(answer);
            self.requests
                .send(request)
                .await
                .map_err(|_| unavailable())?;
            let text = answered.recv().await.map_err(|_| unavailable())?;
            match text {
                Some(text) if text.len() > TEXT_LIMIT => Err(too_big(text.len())),
                text => Ok(text),
            }
        })
    }

    fn write_text(&self, text: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if text.len() > TEXT_LIMIT {
                return Err(too_big(text.len()));
            }
            let (answer, answered) = async_channel::bounded(1);
            let request = ClipboardRequest::Write(text, answer);
            self.requests
                .send(request)
                .await
                .map_err(|_| unavailable())?;
            answered.recv().await.map_err(|_| unavailable())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::testing::wait;

    /// A main thread with a clipboard in memory.
    fn serve(requests: ClipboardRequests) -> Arc<Mutex<Option<String>>> {
        let clipboard = Arc::new(Mutex::new(None));
        let held = clipboard.clone();
        std::thread::spawn(move || {
            while let Some(request) = wait(requests.next()) {
                match request {
                    ClipboardRequest::Read(answer) => {
                        let _ = answer.try_send(held.lock().unwrap().clone());
                    }
                    ClipboardRequest::Write(text, answer) => {
                        *held.lock().unwrap() = Some(text);
                        let _ = answer.try_send(());
                    }
                }
            }
        });
        clipboard
    }

    /// PL-14, AR-4: the plugin waits at an `await`, the main thread answers; a text has a limit both ways.
    #[test]
    fn pl14_the_clipboard_is_a_request_to_the_main_thread() {
        let (service, requests) = clipboard();
        let held = serve(requests);
        assert_eq!(wait(service.read_text()), Ok(None));
        wait(service.write_text("copied".into())).unwrap();
        assert_eq!(held.lock().unwrap().as_deref(), Some("copied"));
        assert_eq!(
            wait(service.read_text()).unwrap().as_deref(),
            Some("copied")
        );
        let big = "x".repeat(TEXT_LIMIT + 1);
        assert_eq!(
            wait(service.write_text(big.clone()))
                .expect_err("a text over the limit is not written")
                .code,
            "clipboard.too-big"
        );
        assert_eq!(
            held.lock().unwrap().as_deref(),
            Some("copied"),
            "not written"
        );
        *held.lock().unwrap() = Some(big);
        assert_eq!(
            wait(service.read_text())
                .expect_err("a text over the limit is not read")
                .code,
            "clipboard.too-big"
        );
        wait(service.write_text("x".repeat(TEXT_LIMIT))).unwrap();
    }

    /// Without the main thread a call ends with an error, not a wait for ever.
    #[test]
    fn rel1_without_the_main_thread_a_call_says_so() {
        let (service, requests) = clipboard();
        drop(requests);
        assert_eq!(
            wait(service.read_text()).unwrap_err().code,
            "clipboard.unavailable"
        );
        assert_eq!(
            wait(service.write_text("t".into())).unwrap_err().code,
            "clipboard.unavailable"
        );
    }
}
