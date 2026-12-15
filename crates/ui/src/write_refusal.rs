//! The message of a window when the system refuses this running WebCyclone to write files (REL-1, ED-5,
//! docs/decisions/0046, 0047): one card for the whole window instead of one for every document and file,
//! with what is true and what to do. It comes when the writes find the refusal
//! (`webcyclone_core::writes::is_refused`) and goes when a write works again.
//!
//! Nothing here writes around the refusal: the way out is a new start of the application, and if the
//! refusals come back, a word with the administrators of the machine.

use gpui_kit::{
    App, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        WindowExt as _,
        notification::{Notification, NotificationType},
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::writes;

/// Element id of the text of the message; its label is the text.
pub const WRITE_REFUSAL_ID: &str = "write-refusal";

/// The card of the message: one in a window.
struct Refusal;

/// Shows the message in the window whenever the system refuses the process to write, and takes it away
/// when a write works again, as long as the window is there.
pub fn follow_write_refusal(window: &Window, cx: &App) {
    // Subscribed before the first look: a change between the two is not missed.
    let mut changes = writes::subscribe();
    window
        .spawn(cx, async move |cx| {
            let mut shown = false;
            loop {
                let refused = writes::is_refused();
                if refused != shown {
                    let updated = cx.update(|window, cx| {
                        match refused {
                            true => crate::messages::push_card(window, card(), cx),
                            // It is drawn anew when it is gone (`on_close`).
                            false => window.remove_notification::<Refusal>(cx),
                        }
                    });
                    if updated.is_err() {
                        return; // the window is closed
                    }
                    shown = refused;
                }
                if changes.next().await.is_none() {
                    return;
                }
            }
        })
        .detach();
}

fn card() -> Notification {
    let text = match cfg!(target_os = "macos") {
        true => t!("write_refusal.text_mac"),
        false => t!("write_refusal.text"),
    };
    let text = SharedString::from(text.into_owned());
    Notification::new()
        .id::<Refusal>()
        .title(t!("write_refusal.title").into_owned())
        .with_type(NotificationType::Error)
        // It is true until a write works again: it is taken away then, not by the time.
        .autohide(false)
        .on_close(|window, _| window.refresh())
        .content(move |_, _, _| {
            div()
                .id(WRITE_REFUSAL_ID)
                .test_support()
                .role(Role::Alert)
                .aria_label(text.clone())
                .text_size(crate::look::TEXT_SIZE)
                .whitespace_normal()
                .child(text.clone())
                .into_any_element()
        })
}
