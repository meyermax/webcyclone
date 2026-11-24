//! What the user has to know about although nobody asked: a command that did not work, a file of the
//! user that cannot be used. The main window shows it over its corner.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use async_channel::{Receiver, Sender};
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
use webcyclone_core::api::errors::ApiError;

/// Element id of a message.
pub const MESSAGE_ID: &str = "user-message";

/// A plugin whose commands fail in a loop does not grow the queue (REL-1).
const QUEUE_LIMIT: usize = 32;
/// How many errors one message names.
const ERRORS_SHOWN: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageKind {
    /// A command was not started.
    CommandRefused,
    /// A command ended with an error.
    CommandFailed,
    /// A part of the application or of the configuration is not used. Stays until it is closed.
    NotUsed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub kind: MessageKind,
    /// At least one.
    pub errors: Vec<ApiError>,
}

/// Sends messages to the main window, from any thread. A clone sends to the same window.
#[derive(Clone)]
pub struct Messages(Sender<Message>);

/// The messages to show, for [`open_main_window`](crate::open_main_window).
pub struct MessageRequests(Receiver<Message>);

pub fn messages() -> (Messages, MessageRequests) {
    let (sender, receiver) = async_channel::bounded(QUEUE_LIMIT);
    (Messages(sender), MessageRequests(receiver))
}

impl Messages {
    pub fn command_refused(&self, error: ApiError) {
        self.send(MessageKind::CommandRefused, vec![error]);
    }

    pub fn command_failed(&self, error: ApiError) {
        self.send(MessageKind::CommandFailed, vec![error]);
    }

    /// Says nothing when there are no errors.
    pub fn not_used(&self, errors: Vec<ApiError>) {
        self.send(MessageKind::NotUsed, errors);
    }

    fn send(&self, kind: MessageKind, errors: Vec<ApiError>) {
        if !errors.is_empty() {
            // Nobody to tell without a window; what does not fit into a full queue is not told.
            let _ = self.0.try_send(Message { kind, errors });
        }
    }
}

impl MessageRequests {
    /// The next message. `None` when nobody can send one any more.
    pub async fn next(&mut self) -> Option<Message> {
        self.0.recv().await.ok()
    }

    /// The next message if there is one already.
    pub fn try_next(&mut self) -> Option<Message> {
        self.0.try_recv().ok()
    }
}

impl Message {
    fn title(&self) -> SharedString {
        match self.kind {
            MessageKind::CommandRefused => t!("messages.command_refused").into(),
            MessageKind::CommandFailed => t!("messages.command_failed").into(),
            MessageKind::NotUsed => t!("messages.not_used").into(),
        }
    }

    /// A line for an error.
    fn text(&self) -> SharedString {
        let mut lines: Vec<String> = self.errors.iter().take(ERRORS_SHOWN).map(line).collect();
        let more = self.errors.len().saturating_sub(ERRORS_SHOWN);
        if more > 0 {
            lines.push(t!("messages.more", count = more).into_owned());
        }
        lines.join("\n").into()
    }

    /// The same message again replaces the one that is shown.
    fn key(&self) -> SharedString {
        let mut hasher = DefaultHasher::new();
        self.kind.hash(&mut hasher);
        self.text().hash(&mut hasher);
        format!("{:x}", hasher.finish()).into()
    }

    pub(crate) fn show(&self, window: &mut Window, cx: &mut App) {
        struct Shown;

        let text = self.text();
        let notification = Notification::new()
            .id1::<Shown>(self.key())
            .with_type(match self.kind {
                MessageKind::CommandRefused => NotificationType::Warning,
                MessageKind::CommandFailed | MessageKind::NotUsed => NotificationType::Error,
            })
            .title(self.title())
            .autohide(self.kind != MessageKind::NotUsed)
            .content(move |_, _, _| {
                div()
                    .id(MESSAGE_ID)
                    .test_support()
                    .role(Role::Alert)
                    .aria_label(text.clone())
                    .text_sm()
                    .child(text.clone())
                    .into_any_element()
            });
        window.push_notification(notification, cx);
    }
}

fn line(error: &ApiError) -> String {
    let ApiError {
        place,
        message,
        fix,
        ..
    } = error;
    t!(
        "messages.error",
        place = place,
        message = message,
        fix = fix
    )
    .into_owned()
}
