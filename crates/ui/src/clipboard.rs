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

/// Shows a file or a directory in the file manager of the system (Reveal in Finder, UI-23), or gives it to what the
/// application set instead ([`reveal_instead`]): the tests see what would be shown.
pub fn reveal_path(path: &std::path::Path, cx: &mut App) {
    match cx.try_global::<RevealInstead>() {
        Some(instead) => (instead.0)(path),
        None => cx.reveal_path(path),
    }
}

/// What [`reveal_path`] does instead of the file manager of the system, for the process.
pub fn reveal_instead(
    instead: std::sync::Arc<dyn Fn(&std::path::Path) + Send + Sync>,
    cx: &mut App,
) {
    cx.set_global(RevealInstead(instead));
}

struct RevealInstead(std::sync::Arc<dyn Fn(&std::path::Path) + Send + Sync>);

impl gpui_kit::Global for RevealInstead {}
