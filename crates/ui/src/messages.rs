//! What the user has to know about although nobody asked: a command that did not work, a file of the
//! user that cannot be used. The main window shows it over its corner.

use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    hash::{Hash as _, Hasher as _},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
};

use async_channel::{Receiver, Sender};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, WindowExt as _,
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
    /// A part of the application or of the configuration is not used. Stays until it is closed, or until what it
    /// says is not true any more ([`MessageKind::NotTrue`]).
    NotUsed,
    /// Errors of [`MessageKind::NotUsed`] that are not true any more: a later version of a plugin loaded without them
    /// (review B of stage 5, finding B3). They leave the card; the card goes when nothing is left in it.
    NotTrue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub kind: MessageKind,
    /// At least one.
    pub errors: Vec<ApiError>,
}

/// Sends messages to the main window, from any thread. A clone sends to the same window.
#[derive(Clone)]
pub struct Messages(Sender<Message>, OnScreen);

/// The messages to show, for [`open_main_window`](crate::open_main_window). A clone takes from the same
/// queue: each message is shown in one window.
#[derive(Clone)]
pub struct MessageRequests(Receiver<Message>, OnScreen);

/// The errors the card of what is not used shows now: the card writes it, the control API reads it
/// (docs/decisions/0107).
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

    /// The next message if there is one already.
    pub fn try_next(&mut self) -> Option<Message> {
        self.0.try_recv().ok()
    }

    /// The cards of a window that show these messages.
    pub(crate) fn cards(&self) -> MessageCards {
        MessageCards {
            not_used: Rc::default(),
            on_screen: self.1.clone(),
        }
    }
}

impl Message {
    fn title(&self) -> SharedString {
        match self.kind {
            MessageKind::CommandRefused => t!("messages.command_refused").into(),
            MessageKind::CommandFailed => t!("messages.command_failed").into(),
            MessageKind::NotUsed | MessageKind::NotTrue => t!("messages.not_used").into(),
        }
    }
}

/// Shows the messages in a window that is not a main window, such as the window without a project (UI-8),
/// as long as the window is there, and the message of a refusal of the system to write.
pub fn show_messages(mut requests: MessageRequests, window: &Window, cx: &App) {
    // The refusal of the system to write is told in such a window too (docs/decisions/0047).
    crate::follow_write_refusal(window, cx);
    window
        .spawn(cx, async move |cx| {
            let cards = requests.cards();
            while let Some(message) = requests.next().await {
                if cx
                    .update(|window, cx| cards.show(message, window, cx))
                    .is_err()
                {
                    return; // the window is closed
                }
            }
        })
        .detach();
}

/// The card of a message: one for what is not used, one for each text of the others.
struct Shown;

/// The id of the card of what is not used.
const NOT_USED: &str = "not-used";

/// Shows messages in a window.
pub(crate) struct MessageCards {
    /// What is in the card about what is not used, as long as it is on the screen. There is one such card:
    /// cards lie on top of each other, so the second one would hide the first.
    not_used: Rc<RefCell<Vec<Message>>>,
    /// The errors of that card, for whoever reads what the person sees.
    on_screen: OnScreen,
}

impl MessageCards {
    pub(crate) fn show(&self, message: Message, window: &mut Window, cx: &mut App) {
        self.show_card(message, window, cx);
        let shown = self.not_used.borrow();
        let errors = shown
            .iter()
            .flat_map(|message| message.errors.iter().cloned());
        *self
            .on_screen
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = errors.collect();
    }

    fn show_card(&self, message: Message, window: &mut Window, cx: &mut App) {
        let title = message.title();
        let kind = message.kind;
        let notification = match kind {
            MessageKind::NotTrue => {
                let mut not_used = self.not_used.borrow_mut();
                let count =
                    |shown: &[Message]| shown.iter().map(|one| one.errors.len()).sum::<usize>();
                let before = count(&not_used);
                for shown in not_used.iter_mut() {
                    shown.errors.retain(|error| !message.errors.contains(error));
                }
                not_used.retain(|shown| !shown.errors.is_empty());
                if count(&not_used) == before {
                    return;
                }
                if not_used.is_empty() {
                    drop(not_used);
                    window.remove_notification1::<Shown>(NOT_USED, cx);
                    window.refresh();
                    return;
                }
                let (closed, screen) = (self.not_used.clone(), self.on_screen.clone());
                card(text(&not_used))
                    .id1::<Shown>(NOT_USED)
                    .autohide(false)
                    .on_close(move |window, _| {
                        closed.borrow_mut().clear();
                        screen
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .clear();
                        window.refresh();
                    })
            }
            MessageKind::NotUsed => {
                let mut not_used = self.not_used.borrow_mut();
                if !not_used.contains(&message) {
                    not_used.push(message);
                }
                let (closed, screen) = (self.not_used.clone(), self.on_screen.clone());
                card(text(&not_used))
                    .id1::<Shown>(NOT_USED)
                    .autohide(false)
                    .on_close(move |window, _| {
                        closed.borrow_mut().clear();
                        screen
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .clear();
                        window.refresh();
                    })
            }
            MessageKind::CommandRefused | MessageKind::CommandFailed => {
                let text = text(&[message]);
                // The same message again replaces the one that is shown.
                let mut hasher = DefaultHasher::new();
                (kind, &text).hash(&mut hasher);
                let key = format!("{:x}", hasher.finish());
                card(text)
                    .id1::<Shown>(SharedString::from(key))
                    .on_close(|window, _| window.refresh())
            }
        };
        let notification = notification.title(title).with_type(match kind {
            MessageKind::CommandRefused => NotificationType::Warning,
            MessageKind::CommandFailed | MessageKind::NotUsed | MessageKind::NotTrue => {
                NotificationType::Error
            }
        });
        push_card(window, notification, cx);
    }
}

/// Shows a card. The bars of the documents keep their text out of the way of the cards (`cards_width`); their
/// views are cached by the dock, so the window is drawn anew when a card comes — and, by the `on_close` of
/// each card, when it goes (docs/decisions/0047).
pub(crate) fn push_card(window: &mut Window, card: Notification, cx: &mut App) {
    window.push_notification(card, cx);
    window.refresh();
}

/// How much of the right side of the window the cards take while one is shown, with their margin; `None`
/// without cards. The bars above the text of a document keep their text and buttons out of it, so that a card
/// never hides them (docs/decisions/0047).
pub fn cards_width(window: &mut Window, cx: &mut App) -> Option<gpui_kit::Pixels> {
    if window.notifications(cx).is_empty() {
        return None;
    }
    let settings = &cx.theme().notification;
    Some(settings.width + settings.margins.right)
}

fn card(text: SharedString) -> Notification {
    Notification::new().content(move |_, _, _| {
        div()
            .id(MESSAGE_ID)
            .test_support()
            .role(Role::Alert)
            .aria_label(text.clone())
            .text_size(crate::look::TEXT_SIZE)
            .child(text.clone())
            .into_any_element()
    })
}

/// A line for an error: first the first one of every message, so that each message is heard.
fn text(messages: &[Message]) -> SharedString {
    let errors = messages
        .iter()
        .flat_map(|message| message.errors.iter().enumerate());
    let mut errors: Vec<(usize, &ApiError)> = errors.collect();
    errors.sort_by_key(|(index, _)| *index);
    let named = errors.iter().take(ERRORS_SHOWN);
    let mut lines: Vec<String> = named.map(|(_, error)| line(error)).collect();
    let more = errors.len().saturating_sub(ERRORS_SHOWN);
    if more > 0 {
        lines.push(t!("messages.more", count = more).into_owned());
    }
    lines.join("\n").into()
}

/// The title of the card of what is not used, as the person reads it: what the control API gives for an error
/// WebCyclone showed about a plugin (docs/decisions/0107).
pub fn not_used_title() -> String {
    t!("messages.not_used").into_owned()
}

/// The line of an error in a card, as the person reads it.
pub fn error_line(error: &ApiError) -> String {
    line(error)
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
