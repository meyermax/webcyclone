//! The cards over the corner of the window, above the status bar at the right (PL-9, REL-1, RU-8, docs/decisions/0030,
//! 0047, 0061): the notifications of plugins (`notifications.wit`), the messages of the window — a command that did
//! not work, what is not used — and the refusal of the system to write. The rules are the ones of `main`
//! (`crates/ui/src/{notification_cards,messages,write_refusal}.rs` there):
//!
//! - a notification has one card, in the order they were shown, the later ones lower; showing it again changes the
//!   same card and counts its time again; a button runs its command and hides it, the cross only hides it;
//! - what only informs hides by itself [`HIDES_AFTER`] after it was shown, counted while the pointer is not over its
//!   card: the pointer stops the time, and leaving starts it again in full;
//! - what is not used is one card for every message of that kind, the first error of each first, five named; it stays
//!   until it is closed, and what was closed does not come back; errors that are not true any more leave it;
//! - a command that did not work or could not run is a card of its own text, which hides by itself like a notification
//!   that informs; the same text again replaces it;
//! - the refusal of the system to write is one card for the window while it lasts;
//! - the question of an agent stands above all of them until it is answered (L13, [`crate::agent_questions`]), and under
//!   it the one of WebCyclone itself (PL-15, [`super::consents`]).
//!
//! A card springs in from the right and out to the right (`Transition` with a `SpringPair`); the window on GPUI showed
//! and hid them at once.

use std::{
    borrow::Cow,
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    time::{Duration, Instant},
};

use rune::{
    Color, Cx, El, ScrollSpec, Spring, SpringPair, TextStyle, Transition, Tx, TxHandler, col, el,
    row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    HIDES_AFTER, ShownAction, ShownNotification,
    api::{
        commands::{Argument, Command},
        diagnostics::Severity,
        errors::ApiError,
        icons::Icon,
        manifest::Contribution,
    },
};

use crate::{
    agent_questions::{Difference, Front, LINES},
    consents, icons, look,
    messages::{Message, MessageKind, error_line},
    project::Project,
    scroll_bars,
    surface::{self, CONTROL_RADIUS, Face},
    theme::{self, Look},
    window::State,
};

/// How many errors the card of what is not used names.
pub const ERRORS_SHOWN: usize = 5;
/// How many cards of commands that failed are shown at once, the last ones.
pub const COMMANDS_SHOWN: usize = 4;
/// The highest text of a card: a longer one scrolls, the cross and the buttons stay in the window
/// (docs/decisions/0216).
const LONGEST_TEXT: f32 = 160.;
/// The longest title of a button of a card, in characters.
const LONGEST_BUTTON: usize = 40;
/// The width of a card, and how far it is from the edge of the window.
pub const WIDTH: f32 = 380.;
const EDGE: f32 = 12.;
/// Between two cards, and between the last one and the status bar.
const GAP: f32 = 8.;
/// However many cards there are, the question of WebCyclone has so much of the height of the window.
const LEAST: f32 = 340.;

/// Commands that close the card at the top, and all of them (U40, UI-89).
pub const CLOSE_FIRST: &str = "ui.close-first-notification";
pub const CLOSE_ALL: &str = "ui.close-all-notifications";
/// Gives the keyboard to the question of the agent: its card does not take it.
pub const GO_TO_QUESTION: &str = "ui.go-to-agent-question";

/// The commands, for the plugin `ui`.
pub(crate) fn contributions() -> [Contribution; 3] {
    let titles = [
        (GO_TO_QUESTION, "commands.go_to_agent_question"),
        (CLOSE_FIRST, "commands.close_first_notification"),
        (CLOSE_ALL, "commands.close_all_notifications"),
    ];
    titles.map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    })
}

/// The key of the stack of the cards.
pub const STACK_KEY: &str = "cards";
/// The key of the card of what is not used.
pub const NOT_USED_KEY: &str = "message-not-used";
/// The question of an agent (L13), its list, and its buttons.
pub const QUESTION_KEY: &str = "agent-question";
const QUESTION_LINES_KEY: &str = "agent-question-lines";
pub const ALLOW_KEY: &str = "agent-question-allow";
pub const DENY_KEY: &str = "agent-question-deny";
pub const SHOW_KEY: &str = "agent-question-show";
/// The highest list of the files or of the command: it scrolls then.
const QUESTION_LINES: f32 = 180.;
/// The command of the plugin git that draws how two texts differ.
const COMPARE_TEXT: &str = "git.compare-text";
/// The key of the card of the refusal of the system to write.
pub const WRITE_REFUSAL_KEY: &str = "write-refusal";

/// The keys of the card of a notification, of its buttons (the main one is 0), of its cross, of the line that says
/// which third-party plugin shows it.
pub fn notification_key(id: &str) -> String {
    format!("notification-{id}")
}

pub fn action_key(id: &str, index: usize) -> String {
    format!("notification-action-{id}-{index}")
}

pub fn close_key(card: &str) -> String {
    format!("{card}-close")
}

pub fn from_key(id: &str) -> String {
    format!("notification-from-{id}")
}

/// How a card springs in and out over the right edge of the window: in with a little bounce, out without one. It is
/// opaque on its way, so the text of the window is not seen through it (RS-12).
pub fn transition() -> Transition {
    Transition::offset(WIDTH + EDGE, 0.)
        .fade_last(0.01)
        .springs(SpringPair::new(
            Spring::new(0.42, 0.18),
            Spring::new(0.28, 0.),
        ))
}

/// A card of a command that did not work or could not run.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandCard {
    pub key: String,
    pub kind: MessageKind,
    pub text: String,
    /// When it hides by itself, on the clock of the window; `None` until the next poll starts its time.
    pub until: Option<f64>,
}

/// The cards of the window.
#[derive(Default)]
pub struct Cards {
    /// The notifications of plugins, in the order they were shown.
    pub notifications: Vec<ShownNotification>,
    /// When a notification that informs hides, by the key of its card: the show it counts for and the time.
    timers: HashMap<String, (u64, f64)>,
    /// The card under the pointer: its time stops.
    pub hovered: Option<String>,
    /// The messages of what is not used in its card.
    pub not_used: Vec<Message>,
    /// The cards of commands.
    pub commands: Vec<CommandCard>,
    /// The system refuses this process to write (`webcyclone_core::writes::is_refused`).
    pub refused: bool,
    /// The person closed the card of the refusal: it comes back with the next refusal.
    pub refusal_closed: bool,
    /// What an agent asks (L13).
    pub question: Option<Front>,
    /// What WebCyclone asks (PL-15).
    pub consent: Option<consents::Shown>,
}

impl Cards {
    /// Reads the notifications of the project again; whether they changed. The time of one shown again starts again.
    pub fn read_notifications(&mut self, project: &Project) -> bool {
        let shown = project.services.notifications.shown(&rust_i18n::locale());
        self.timers.retain(|key, (show, _)| {
            shown.iter().any(|notification| {
                notification_key(&notification.id) == *key && notification.show == *show
            })
        });
        let changed = shown != self.notifications;
        self.notifications = shown;
        changed
    }

    /// Looks which question of an agent is in front now; whether it is another one.
    pub fn read_question(&mut self, project: &Project) -> bool {
        let next = Front::next(
            self.question.as_ref(),
            &project.agent_questions,
            Instant::now(),
        );
        let number = |front: &Option<Front>| front.as_ref().map(|front| front.number);
        let is_another = number(&self.question) != number(&next);
        self.question = next;
        is_another
    }

    /// The same of the questions of WebCyclone.
    pub fn read_consent(&mut self, project: &Project) -> bool {
        let next = consents::Shown::next(self.consent.as_ref(), &project.consents, Instant::now());
        let number = |shown: &Option<consents::Shown>| shown.as_ref().map(|it| it.front.number);
        let is_another = number(&self.consent) != number(&next);
        self.consent = next;
        is_another
    }

    /// The button of the question in front that does no harm.
    pub fn refusal_key(&self) -> Option<&'static str> {
        match (&self.question, &self.consent) {
            (Some(_), _) => Some(DENY_KEY),
            (None, Some(_)) => Some(super::consents::REFUSE_KEY),
            (None, None) => None,
        }
    }

    /// A message of the core.
    pub fn message(&mut self, message: Message, _now: f64) {
        match message.kind {
            MessageKind::NotTrue => {
                for shown in &mut self.not_used {
                    shown.errors.retain(|error| !message.errors.contains(error));
                }
                self.not_used.retain(|shown| !shown.errors.is_empty());
            }
            MessageKind::NotUsed => {
                if !self.not_used.contains(&message) {
                    self.not_used.push(message);
                }
            }
            MessageKind::CommandRefused | MessageKind::CommandFailed => {
                let text = lines(std::slice::from_ref(&message));
                let mut hasher = DefaultHasher::new();
                (message.kind, &text).hash(&mut hasher);
                let key = format!("message-{:x}", hasher.finish());
                // The same message again replaces the one that is shown, and its time starts again.
                self.commands.retain(|card| card.key != key);
                self.commands.push(CommandCard {
                    key,
                    kind: message.kind,
                    text,
                    until: None,
                });
                // A command that fails again and again, each time with other words, does not fill the window.
                let more = self.commands.len().saturating_sub(COMMANDS_SHOWN);
                self.commands.drain(..more);
            }
        }
    }

    /// The errors of the card of what is not used, as it shows them now: what the person sees (docs/decisions/0107).
    pub fn not_used_errors(&self) -> Vec<ApiError> {
        let errors = self
            .not_used
            .iter()
            .flat_map(|message| message.errors.iter());
        errors.cloned().collect()
    }

    /// The time of the cards at `now`: a card that informs starts its time when it is first seen and the pointer is
    /// not over it; one whose time is over hides. Whether something changed.
    pub fn tick(&mut self, project: Option<&Project>, now: f64) -> bool {
        let mut changed = false;
        for notification in &self.notifications {
            let key = notification_key(&notification.id);
            if !notification.hides_by_itself || self.hovered.as_ref() == Some(&key) {
                continue;
            }
            let timer = self
                .timers
                .entry(key)
                .or_insert((notification.show, now + HIDES_AFTER.as_secs_f64()));
            if now >= timer.1 {
                // The store says when it is gone; a notification shown again meanwhile stays.
                if let Some(project) = project {
                    let notifications = &project.services.notifications;
                    notifications.hide_shown(&notification.id, notification.show);
                }
            }
        }
        for card in &mut self.commands {
            if self.hovered.as_ref() == Some(&card.key) {
                card.until = None;
                continue;
            }
            card.until.get_or_insert(now + HIDES_AFTER.as_secs_f64());
        }
        let before = self.commands.len();
        self.commands
            .retain(|card| card.until.is_none_or(|until| now < until));
        changed |= self.commands.len() != before;
        changed
    }

    /// Asks Rune for a poll when the next card hides: a window at rest draws nothing until then.
    pub fn wake(&self, now: f64, tx: &mut Tx) {
        let timers = self.timers.values().map(|(_, until)| *until);
        let commands = self.commands.iter().filter_map(|card| card.until);
        let next = timers
            .chain(commands)
            .filter(|until| *until > now)
            .reduce(f64::min);
        if let Some(next) = next {
            tx.wake_after(Duration::from_secs_f64(next - now));
        }
    }

    /// The pointer came over a card or left it: its time stops, and starts again in full.
    fn hover(&mut self, key: &str, inside: bool) {
        if inside {
            self.hovered = Some(key.to_owned());
            self.timers.remove(key);
            if let Some(card) = self.commands.iter_mut().find(|card| card.key == key) {
                card.until = None;
            }
        } else if self.hovered.as_deref() == Some(key) {
            self.hovered = None;
        }
    }
}

/// The lines of the errors of messages: the first one of every message first, so that each message is heard; five
/// named, then how many more.
pub fn lines(messages: &[Message]) -> String {
    let errors = messages
        .iter()
        .flat_map(|message| message.errors.iter().enumerate());
    let mut errors: Vec<(usize, &ApiError)> = errors.collect();
    errors.sort_by_key(|(index, _)| *index);
    let named = errors.iter().take(ERRORS_SHOWN);
    let mut lines: Vec<String> = named.map(|(_, error)| error_line(error)).collect();
    let more = errors.len().saturating_sub(ERRORS_SHOWN);
    if more > 0 {
        lines.push(t!("messages.more", count = more).into_owned());
    }
    lines.join("\n")
}

/// The stack of the cards over the corner, or nothing.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let cards = &s.shell.cards;
    let mut stack: Vec<El> = Vec::new();
    if let Some(front) = &cards.question {
        stack.push(question_card(s, front));
    }
    if let Some(shown) = &cards.consent {
        stack.push(super::consents::card(s, shown, room_of_the_consent(s, cx)));
    }
    if cards.refused && !cards.refusal_closed {
        stack.push(refusal(s));
    }
    if !cards.not_used.is_empty() {
        let card = message_card(
            s,
            NOT_USED_KEY,
            &t!("messages.not_used"),
            &lines(&cards.not_used),
            Severity::Error,
        );
        stack.push(card);
    }
    for card in &cards.commands {
        let (title, severity) = match card.kind {
            MessageKind::CommandRefused => (t!("messages.command_refused"), Severity::Warning),
            _ => (t!("messages.command_failed"), Severity::Error),
        };
        stack.push(message_card(s, &card.key, &title, &card.text, severity));
    }
    for notification in &cards.notifications {
        stack.push(notification_card(s, notification));
    }
    if stack.is_empty() {
        return None;
    }
    let mut column = col()
        .key(STACK_KEY)
        .pin(
            None,
            None,
            Some(EDGE),
            Some(s.look.measures().status_bar + GAP),
        )
        .w(WIDTH)
        .gap(GAP);
    for card in stack {
        column = column.child(card);
    }
    Some(column)
}

/// How high the question of WebCyclone may be: the window between its title bar and its status bar, without what the other
/// cards take of it.
fn room_of_the_consent(s: &State, cx: &Cx<State>) -> f32 {
    let around = look::TITLE_BAR_HEIGHT + s.look.measures().status_bar + GAP + EDGE;
    let height = |key: &str| cx.layout_size(key).map(|[_, height]| height);
    let all = height(STACK_KEY).unwrap_or_default();
    let others = match height(super::consents::CONSENT_KEY) {
        Some(own) => all - own,
        // It is about to stand among them.
        None if all > 0. => all + GAP,
        None => 0.,
    };
    (cx.window_size().1 - around - others.max(0.)).max(LEAST)
}

/// The frame of a card: the colors of a popup, a soft shadow, the spring in and out, the time that stops under the
/// pointer.
pub(super) fn frame(look: &Look, key: &str, role: &'static str, label: String) -> El {
    let hovered = key.to_owned();
    col()
        .key(key.to_owned())
        .role(role)
        .label(label)
        .w(WIDTH)
        .padding(12.)
        .gap(8.)
        .radius(CONTROL_RADIUS)
        .fill(look.popup())
        .border(1., look.line_on(look.popup()))
        .shadow(
            6.,
            22.,
            Color::BLACK.alpha(if look.dark { 0.4 } else { 0.14 }),
        )
        .transition(transition())
        .preserve_focus_on_press(true)
        .on_hover_change(move |s: &mut State, inside: bool, _tx: &mut Tx| {
            s.shell.cards.hover(&hovered, inside)
        })
}

/// The first row of a card: the icon of its severity, its text, the cross.
fn head(s: &State, card: &str, severity: Severity, title: El, close: Closing) -> El {
    let look = &s.look;
    row()
        .w_full()
        .gap(8.)
        .child(
            el().pt(2.)
                .child(icons::element(&Icon::Severity(severity), look.dark, 14.).a11y_hidden()),
        )
        .child(title.grow(1.).min_w(0.))
        .child(close_button(look, card, close))
}

/// The cross of a card.
pub(super) fn close_button(look: &Look, card: &str, close: Closing) -> El {
    el().key(close_key(card))
        .size(20., 20.)
        .radius(CONTROL_RADIUS)
        .center()
        .hover(look.button_hover())
        .role("button")
        .label(t!("notifications.close").into_owned())
        .keyboard_focus_only()
        .on_press(move |s: &mut State, _tx: &mut Tx| close(s))
        .child(icons::close().element(look.dark, 14., None).a11y_hidden())
}

pub(super) type Closing = Box<dyn Fn(&mut State)>;

/// The question of an agent: who asks what, all of the files or of the command, and the answers. It has no cross: not to
/// answer is an answer too, after a while.
fn question_card(s: &State, front: &Front) -> El {
    // Whatever theme a plugin gave the window: the person sees what they allow.
    let (look, number) = (&theme::of_questions(s), front.number);
    let question = &front.question;
    let muted = |text_: String| {
        text(text_)
            .wrap_anywhere()
            .font(TextStyle::new(12., 400.))
            .color(look.muted())
    };
    let who = t!("agent_questions.asks", who = question.who()).into_owned();
    let label = [who.clone(), question.what().to_owned()];
    let label = label.into_iter().chain(question.lines().iter().cloned());
    let label = label.collect::<Vec<_>>().join("\n");
    let mark = icons::element(&Icon::Severity(Severity::Warning), look.dark, 14.);
    let title = row()
        .w_full()
        .gap(8.)
        .child(el().pt(2.).child(mark.a11y_hidden()))
        .child(
            body_text(look, "agent-question-who", &who, 600.)
                .grow(1.)
                .min_w(0.),
        );
    let mut card = frame(look, QUESTION_KEY, "alertdialog", label)
        .child(title)
        .child(body_text(
            look,
            "agent-question-what",
            question.what(),
            400.,
        ));
    if !question.lines().is_empty() {
        let shown = question.lines().iter().take(LINES).map(|line| {
            text(line.clone())
                .wrap_anywhere()
                .font(TextStyle::new(12., 400.).mono())
                .color(look.popup_text())
        });
        let more = question.lines().len().saturating_sub(LINES);
        let more = (more > 0).then(|| muted(t!("messages.more", count = more).into_owned()));
        let lines = col()
            .key(QUESTION_LINES_KEY)
            .w_full()
            .max_h(QUESTION_LINES)
            .gap(4.)
            .items_start()
            .scroll(ScrollSpec::default())
            .children(shown.chain(more));
        card = card.child(scroll_bars::always(lines, look));
    }
    let button = |key: &str, title: Cow<'_, str>, face, pressed: TxHandler| {
        let title = title.into_owned();
        surface::small(surface::button(key, title, face, look, pressed)).keyboard_focus_only()
    };
    let answer = move |is_allowed| {
        TxHandler::new(move |s: &mut State, _: &mut Tx| answer_the_question(s, number, is_allowed))
    };
    let mut buttons = row()
        .gap(8.)
        .child(button(
            ALLOW_KEY,
            t!("agent_questions.allow"),
            Face::Main,
            answer(true),
        ))
        .child(button(
            DENY_KEY,
            t!("agent_questions.deny"),
            Face::Plain,
            answer(false),
        ));
    if let Some(difference) = question.difference() {
        let difference = difference.clone();
        let show = TxHandler::new(move |s: &mut State, _: &mut Tx| show(s, &difference));
        let show = button(SHOW_KEY, t!("agent_questions.show"), Face::Plain, show);
        buttons = buttons.child(show);
    }
    card.child(buttons)
}

/// The answer of a button: only to the question that it stands under, and not to one that has just come.
fn answer_the_question(s: &mut State, number: u64, is_allowed: bool) {
    let cards = &mut s.shell.cards;
    let front = cards.question.as_ref();
    let Some(front) = front.filter(|front| front.number == number) else {
        return;
    };
    if is_allowed && front.is_too_early(Instant::now()) {
        return;
    }
    if let Some(project) = &s.project {
        project.agent_questions.answer(number, is_allowed);
        cards.read_question(project);
    }
}

/// What would change, in a tab of its own; without the plugin git the list says it.
fn show(s: &State, difference: &Difference) {
    let arguments = vec![
        Argument::new("title", t!("agent_questions.now").into_owned()),
        Argument::new("text", difference.old.clone()),
        Argument::new("new-title", t!("agent_questions.after").into_owned()),
        Argument::new("new-text", difference.new.clone()),
        Argument::new("language", difference.language.clone()),
    ];
    if let Some(project) = &s.project {
        let commands = &project.host.commands;
        let _ = commands.execute(COMPARE_TEXT.into(), arguments);
    }
}

pub(super) fn body_text(look: &Look, card: &str, text_: &str, weight: f32) -> El {
    let words = text(text_.to_owned())
        .wrap_anywhere()
        .font(TextStyle::new(13., weight))
        .color(look.popup_text())
        .a11y_hidden();
    scrolls_when_long(look, card, text_, words)
}

/// `words` as they are, or in a box of its own that scrolls when the text would not fit in it.
fn scrolls_when_long(look: &Look, card: &str, text_: &str, words: El) -> El {
    if text_.len() < 300 && text_.lines().count() <= 8 {
        return words;
    }
    let lines = col()
        .key(format!("{card}-text"))
        .w_full()
        .max_h(LONGEST_TEXT)
        .items_start()
        .scroll(ScrollSpec::default())
        .child(words);
    scroll_bars::down(lines, look)
}

fn notification_card(s: &State, notification: &ShownNotification) -> El {
    let look = &s.look;
    let id = notification.id.clone();
    let key = notification_key(&id);
    let closing = id.clone();
    let mut card = frame(look, &key, "alert", notification.text.clone()).child(head(
        s,
        &key,
        notification.severity,
        body_text(look, &key, &notification.text, 400.),
        Box::new(move |s| {
            if let Some(project) = &s.project {
                project.services.notifications.close(&closing);
            }
        }),
    ));
    // A third-party plugin does not speak as WebCyclone: the card says whose it is (docs/decisions/0084).
    if let Some(from) = &notification.from {
        card = card.child(
            text(from.clone())
                .key(from_key(&id))
                .role("status")
                .label(from.clone())
                .font(TextStyle::new(12., 400.))
                .color(look.muted()),
        );
    }
    if !notification.actions.is_empty() {
        let mut buttons = row().pl(24.).gap(8.);
        for (index, action) in notification.actions.iter().enumerate() {
            buttons = buttons.child(action_button(s, &id, index, action));
        }
        card = card.child(buttons);
    }
    card
}

/// A button of a notification: the first one is the main one, with the accent.
fn action_button(s: &State, id: &str, index: usize, action: &ShownAction) -> El {
    let look = &s.look;
    let face = match index {
        0 => Face::Main,
        _ => Face::Plain,
    };
    let (hidden, command) = (id.to_owned(), action.command.clone());
    let pressed = TxHandler::new(move |s: &mut State, _tx: &mut Tx| {
        if let Some(project) = &s.project {
            project.services.notifications.answer(&hidden);
        }
        super::run_command(s, &command);
    });
    let (key, mut title) = (action_key(id, index), action.title.clone());
    webcyclone_core::cut(&mut title, LONGEST_BUTTON);
    // As in `main`, Tab does not stop at it: a card must not take the focus from what a person types in.
    surface::small(surface::button(&key, title, face, look, pressed))
        .focusable(false)
        .keyboard_focus_only()
}

fn message_card(s: &State, key: &str, title: &str, lines: &str, severity: Severity) -> El {
    let closing = key.to_owned();
    frame(&s.look, key, "alert", format!("{title}. {lines}"))
        .child(head(
            s,
            key,
            severity,
            body_text(&s.look, key, title, 600.),
            Box::new(move |s| close_message(s, &closing)),
        ))
        .child(scrolls_when_long(
            &s.look,
            &format!("{key}-lines"),
            lines,
            text(lines.to_owned())
                .wrap_anywhere()
                .font(TextStyle::new(12., 400.))
                .color(s.look.muted())
                .pl(24.)
                .a11y_hidden(),
        ))
}

/// The person closed the card of a message: what was in the card of what is not used does not come back.
fn close_message(s: &mut State, key: &str) {
    let cards = &mut s.shell.cards;
    let mut history = s.shell.history.borrow_mut();
    if key == NOT_USED_KEY {
        cards.not_used.clear();
        if let Some(project) = &s.project {
            project.messages.set_on_screen(Vec::new());
        }
        history.read_messages(|message| message.kind == MessageKind::NotUsed);
    } else {
        let closed = cards.commands.iter().find(|card| card.key == key);
        if let Some(card) = closed {
            history.read_messages(|message| {
                message.kind == card.kind && lines(std::slice::from_ref(message)) == card.text
            });
        }
        cards.commands.retain(|card| card.key != key);
    }
    if let Some(project) = &s.project {
        history.refresh(project);
    }
}

/// Closes the card at the top, or all of them, as their crosses do.
pub(super) fn close(s: &mut State, all: bool) {
    let cards = &s.shell.cards;
    let has_refusal = cards.refused && !cards.refusal_closed;
    let refusal = has_refusal.then(|| WRITE_REFUSAL_KEY.to_owned());
    let not_used = (!cards.not_used.is_empty()).then(|| NOT_USED_KEY.to_owned());
    let commands = cards.commands.iter().map(|card| card.key.clone());
    let messages = refusal.into_iter().chain(not_used).chain(commands);
    let notifications = cards.notifications.iter().map(|it| it.id.clone());
    // As they are drawn: the messages first.
    let cards = messages.map(Ok).chain(notifications.map(Err));
    let count = if all { usize::MAX } else { 1 };
    let closed: Vec<Result<String, String>> = cards.take(count).collect();
    for card in closed {
        match card {
            Ok(key) if key == WRITE_REFUSAL_KEY => s.shell.cards.refusal_closed = true,
            Ok(key) => close_message(s, &key),
            Err(id) => {
                if let Some(project) = &s.project {
                    project.services.notifications.close(&id);
                }
            }
        }
    }
}

fn refusal(s: &State) -> El {
    let title = t!("write_refusal.title").into_owned();
    let body = match cfg!(target_os = "macos") {
        true => t!("write_refusal.text_mac"),
        false => t!("write_refusal.text"),
    }
    .into_owned();
    frame(
        &s.look,
        WRITE_REFUSAL_KEY,
        "alert",
        format!("{title}. {body}"),
    )
    .child(head(
        s,
        WRITE_REFUSAL_KEY,
        Severity::Error,
        body_text(&s.look, WRITE_REFUSAL_KEY, &title, 600.),
        Box::new(|s| s.shell.cards.refusal_closed = true),
    ))
    .child(
        text(body)
            .wrap_anywhere()
            .font(TextStyle::new(12., 400.))
            .color(s.look.muted())
            .pl(24.)
            .a11y_hidden(),
    )
}

/// The scene `r1-cards`: a notification with buttons from a third-party plugin, one that informs, and the card of what
/// is not used.
pub fn scene_cards(s: &mut State) {
    let cards = &mut s.shell.cards;
    cards.notifications.push(ShownNotification {
        id: "scene.install".into(),
        severity: Severity::Warning,
        text: "The project has a package.json, but its packages are not installed.".into(),
        from: Some("Packages (scene.packages)".into()),
        actions: vec![
            ShownAction {
                title: "Install".into(),
                command: "scene.install".into(),
            },
            ShownAction {
                title: "Not Now".into(),
                command: "scene.later".into(),
            },
        ],
        hides_by_itself: false,
        show: 1,
    });
    cards.notifications.push(ShownNotification {
        id: "scene.pushed".into(),
        severity: Severity::Information,
        text: "Pushed 2 commits to origin/main.".into(),
        from: None,
        actions: Vec::new(),
        hides_by_itself: false,
        show: 2,
    });
    cards.not_used.push(Message {
        kind: MessageKind::NotUsed,
        errors: vec![ApiError {
            code: "settings.wrong-kind".into(),
            place: "settings.toml, line 3".into(),
            message: "`ui.theme` is not a text".into(),
            expected: "a text".into(),
            fix: "write the id of a theme in quotes".into(),
            source: None,
        }],
    });
}

/// The scene `r1-card`: a message of what is not used comes from the core after the window opened, so its card springs
/// in; the benchmark closes it with its cross and counts the frames until the window rests again.
pub fn scene_card_comes(s: &mut State) {
    if let Some(project) = &s.project {
        project.messages.not_used(vec![ApiError {
            code: "settings.wrong-kind".into(),
            place: "settings.toml, line 3".into(),
            message: "`ui.theme` is not a text".into(),
            expected: "a text".into(),
            fix: "write the id of a theme in quotes".into(),
            source: None,
        }]);
    }
}
