//! What the person has to know about although nobody asked: a command that did not work, a file of the person that
//! cannot be used. The window shows it as a card over its corner (the station R1 draws the cards,
//! docs/decisions/0155); this is the queue, the same as in `main`.

use std::sync::{Arc, Mutex, PoisonError};

use async_channel::{Receiver, Sender};
use rust_i18n::t;
use webcyclone_core::api::errors::ApiError;

/// A plugin whose commands fail in a loop does not grow the queue (REL-1).
const QUEUE_LIMIT: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageKind {
    /// A command was not started.
    CommandRefused,
    /// A command ended with an error.
    CommandFailed,
    /// A part of the application or of the configuration is not used. Stays until it is closed, or until what it
    /// says is not true any more ([`MessageKind::NotTrue`]).
    NotUsed,
    /// Errors of [`MessageKind::NotUsed`] that are not true any more: a later version of a plugin loaded without
    /// them. They leave the card; the card goes when nothing is left in it.
    NotTrue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub kind: MessageKind,
    /// At least one.
    pub errors: Vec<ApiError>,
}

impl Message {
    /// The title of the card, as the person reads it.
    pub fn title(&self) -> String {
        match self.kind {
            MessageKind::CommandRefused => t!("messages.command_refused").into_owned(),
            MessageKind::CommandFailed => t!("messages.command_failed").into_owned(),
            MessageKind::NotUsed | MessageKind::NotTrue => t!("messages.not_used").into_owned(),
        }
    }
}

/// Sends messages to the window, from any thread. A clone sends to the same window.
#[derive(Clone)]
pub struct Messages(Sender<Message>, OnScreen);

/// The messages to show, for the window of the project. A clone takes from the same queue: each message is shown
/// in one window.
#[derive(Clone)]
pub struct MessageRequests(Receiver<Message>, OnScreen);

/// The errors the card of what is not used shows now: the card writes it (docs/decisions/0107).
type OnScreen = Arc<Mutex<Vec<ApiError>>>;

pub fn messages() -> (Messages, MessageRequests) {
    let (sender, receiver) = async_channel::bounded(QUEUE_LIMIT);
    let on_screen = OnScreen::default();
    (
        Messages(sender, on_screen.clone()),
        MessageRequests(receiver, on_screen),
    )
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

    /// Takes back errors `not_used` showed: they are not true any more.
    pub fn withdraw(&self, errors: Vec<ApiError>) {
        self.send(MessageKind::NotTrue, errors);
    }

    /// The window says which errors of what is not used it shows now: the window on Rune holds this side of the queue
    /// (the shell of R1, docs/decisions/0156).
    pub fn set_on_screen(&self, errors: Vec<ApiError>) {
        *self.1.lock().unwrap_or_else(PoisonError::into_inner) = errors;
    }

    /// The errors of [`MessageKind::NotUsed`] the window shows now: not closed by the person, not taken back.
    pub fn on_screen(&self) -> Vec<ApiError> {
        self.1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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

    /// The next message if there is one already: the window takes them when it polls.
    pub fn try_next(&mut self) -> Option<Message> {
        self.0.try_recv().ok()
    }

    /// The window says which errors of what is not used it shows now.
    pub fn set_on_screen(&self, errors: Vec<ApiError>) {
        *self.1.lock().unwrap_or_else(PoisonError::into_inner) = errors;
    }
}

/// The title of the card of what is not used, as the person reads it.
pub fn not_used_title() -> String {
    t!("messages.not_used").into_owned()
}

/// The line of an error in a card, as the person reads it.
pub fn error_line(error: &ApiError) -> String {
    // What an exception of a plugin says may be megabytes (docs/decisions/0216).
    let part = |text: &str| {
        let mut text = text.to_owned();
        webcyclone_core::cut(&mut text, webcyclone_core::SHOWN_TEXT);
        text
    };
    let (place, message, fix) = (part(&error.place), part(&error.message), part(&error.fix));
    t!(
        "messages.error",
        place = place,
        message = message,
        fix = fix
    )
    .into_owned()
}
