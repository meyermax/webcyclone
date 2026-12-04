//! The main thread side of the service `clipboard` (docs/decisions/0073): what the plugins ask
//! (`webcyclone_core::ClipboardService`) is read from and written to the clipboard of the system here, one short
//! call for a request. Nothing here waits for a plugin (AR-4).

use gpui_kit::{App, ClipboardItem};
use webcyclone_core::{ClipboardRequest, ClipboardRequests};

/// Answers the requests in the main thread for as long as somebody can ask: until the services are gone.
pub fn serve_clipboard(requests: ClipboardRequests, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Some(request) = requests.next().await {
            match request {
                ClipboardRequest::Read(answer) => {
                    let text =
                        cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
                    let _ = answer.try_send(text);
                }
                ClipboardRequest::Write(text, answer) => {
                    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
                    let _ = answer.try_send(());
                }
            }
        }
    })
    .detach();
}
