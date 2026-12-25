//! The bell of a program for a person who is in another window (U40, UI-88, docs/decisions/0188): an agent rings when it
//! is done or waits for an answer, and so does any program that prints `BEL`.
//!
//! The tab keeps a mark of its own, which its view draws. A window the screen does not draw gets no frame, so here the
//! thread that parses the output says it at once with a notification; WebCyclone shows it only while none of its windows
//! is in front (`ui::shell::signals`). It names the tab as WebCyclone called it, never by the title the program gave
//! itself, which may have anything in it.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use webcyclone_plugin_api::{
    diagnostics::Severity,
    manifest::Contribution,
    notifications::{Notification, Notifications},
    texts::MessageArgument,
};

use crate::Shared;

/// The notification, with the name of the tab.
pub const RANG: &str = "terminal.rang";
/// A program that rings without an end is heard once in this time.
const PAUSE: Duration = Duration::from_secs(1);

/// What a session does when its program rings.
pub type Rang = Box<dyn Fn() + Send + Sync>;

pub(crate) fn contribution() -> Contribution {
    Notification {
        id: RANG.into(),
        severity: Severity::Information,
        text_key: "window.asks_for_you".into(),
        actions: Vec::new(),
    }
    .into()
}

/// Says that the program of a tab rang, unless the person wants no bell.
pub(crate) fn teller(
    notifications: Arc<dyn Notifications>,
    shared: Arc<Shared>,
    tab: String,
) -> Rang {
    let last: Mutex<Option<Instant>> = Mutex::default();
    Box::new(move || {
        let now = Instant::now();
        {
            let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
            if last.is_some_and(|last| now.duration_since(last) < PAUSE) {
                return;
            }
            *last = Some(now);
        }
        if !shared.settings().bell {
            return;
        }
        let tab = MessageArgument {
            name: "tab".into(),
            value: tab.clone(),
        };
        let _ = notifications.show(RANG.into(), vec![tab]);
    })
}
