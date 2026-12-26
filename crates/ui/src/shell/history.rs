//! The tool window Notifications (U12, UI-86, docs/decisions/0188): every card the window had, also the ones that are gone.
//! What still waits for the person — a notification with buttons that nobody pressed — is above, under Suggestions; the rest
//! is under Timeline, the latest first. The button of the window has a dot while something in it was not read.
//!
//! The notifications are kept by the core (`NotificationStore`), the messages of the window — a command that did not work,
//! what is not used — here. Neither is written to the disk: the history lasts as long as the window of the project.

pub mod kinds;

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::{Duration, SystemTime},
};

use rune::{Color, El, ScrollSpec, TextStyle, Tx, TxHandler, WakeKey, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    HISTORY, ShownAction,
    api::{
        commands::Command,
        diagnostics::Severity,
        errors::ApiError,
        icons::Icon,
        manifest::Contribution,
        themes::ColorRole,
        tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
    },
};
use webcyclone_view_api::{ContentTab, ContentTabs, Look, NativeView, NativeViews};

use self::kinds::{How, Kind, Quiet};
use crate::{
    icons,
    messages::{Message, MessageKind, error_line},
    project::Project,
    scroll_bars,
    surface::{self, CONTROL_RADIUS, Face},
    window::State,
};

/// The id of the window.
pub const WINDOW: &str = "ui.notifications";
/// Shows and hides it.
pub const TOGGLE: &str = "ui.toggle-notifications";
/// The keys of its elements.
pub const LIST_KEY: &str = "notifications-list";
pub const SUGGESTIONS_KEY: &str = "notifications-suggestions";
pub const TIMELINE_KEY: &str = "notifications-timeline";
pub const CLEAR_KEY: &str = "notifications-clear-all";
/// The dot on its button at the edge of the window.
pub const UNREAD_KEY: &str = "notifications-unread";
/// The ids of the tabs of its content: what was shown, and how the person hears of each kind (U40).
pub const HISTORY_TAB: &str = "history";
pub const KINDS_TAB: &str = "kinds";

const PADDING: f32 = 12.;
/// The time of an entry is counted from now: the window looks again when the first of them changes.
const WAKE: WakeKey = WakeKey::new(0x5512_0001);

/// The command, the window and the setting of the kinds, for the plugin `ui`.
pub(crate) fn contributions() -> [Contribution; 4] {
    let toggle = Command {
        id: TOGGLE.into(),
        title_key: "commands.toggle_notifications".into(),
        condition: None,
        parameters: Vec::new(),
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "notifications.title".into(),
        location: Dock::Right,
        // The contract has no bell: the button draws its own (`icons::bell`), a list of windows the nearest there is.
        icon: Some(Icon::Severity(Severity::Information)),
        toggle_command: TOGGLE.into(),
        content: ContentKind::Native(NativeContent { key_context: None }),
        open_at_start: false,
        actions: Vec::new(),
    };
    let signals = super::signals::contribution();
    [toggle.into(), window.into(), kinds::contribution(), signals]
}

/// Whose an entry is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Notification { id: String, show: u64 },
    Message(u64),
}

impl Source {
    /// The key of the element of the entry.
    pub fn key(&self) -> String {
        match self {
            Self::Notification { show, .. } => format!("notifications-entry-{show}"),
            Self::Message(number) => format!("notifications-message-{number}"),
        }
    }
}

/// The keys of the buttons of an entry, and of its cross.
pub fn action_key(entry: &str, index: usize) -> String {
    format!("{entry}-action-{index}")
}

pub fn remove_key(entry: &str) -> String {
    format!("{entry}-remove")
}

/// One card that was shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub source: Source,
    pub severity: Severity,
    pub title: Option<String>,
    pub text: String,
    /// The third-party plugin that said it (docs/decisions/0084).
    pub from: Option<String>,
    /// The buttons that still do what they say.
    pub actions: Vec<ShownAction>,
    /// It waits for the person: nobody has pressed its buttons.
    pub is_suggestion: bool,
    pub is_read: bool,
    pub(super) at: SystemTime,
}

/// A message of the window, kept.
struct Said {
    number: u64,
    message: Message,
    at: SystemTime,
    is_read: bool,
}

/// What the window shows. The shell puts it, the view draws it.
#[derive(Default)]
pub struct History {
    /// The latest first.
    entries: Vec<Entry>,
    /// The latest last, at most [`HISTORY`].
    said: VecDeque<Said>,
    last: u64,
    /// The kinds that are no cards, as the setting says.
    quiet: Quiet,
    kinds: Vec<Kind>,
    /// Grows with every change.
    version: u64,
    /// How old the latest one is, as the status bar says it.
    age: Option<Age>,
}

impl History {
    /// Reads how the person hears of the kinds. Whether it changed.
    pub(super) fn read_the_choices(&mut self, project: &Project) -> bool {
        let quiet = kinds::quiet(&project.settings);
        if quiet == self.quiet {
            return false;
        }
        let ids = quiet.keys().cloned().collect();
        project.services.notifications.set_quiet(ids);
        self.quiet = quiet;
        true
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The latest one, and how long ago it was.
    pub(super) fn latest(&self) -> Option<(&Entry, String)> {
        let latest = self.entries.first()?;
        Some((latest, ago(latest.at, SystemTime::now())))
    }

    /// The most severe of what was not read.
    pub fn unread(&self) -> Option<Severity> {
        let unread = self.entries.iter().filter(|entry| !entry.is_read);
        unread.map(|entry| entry.severity).min()
    }

    /// A message of the window.
    pub(super) fn hear(&mut self, message: &Message) {
        match message.kind {
            MessageKind::NotTrue => {
                for said in &mut self.said {
                    if said.message.kind == MessageKind::NotUsed {
                        let errors = &mut said.message.errors;
                        errors.retain(|error| !message.errors.contains(error));
                    }
                }
                self.said.retain(|said| !said.message.errors.is_empty());
                return;
            }
            // Its card takes the same message once too.
            MessageKind::NotUsed if self.said.iter().any(|said| said.message == *message) => {
                return;
            }
            _ => {}
        }
        if self.said.len() == HISTORY {
            self.said.pop_front();
        }
        self.last += 1;
        self.said.push_back(Said {
            number: self.last,
            message: message.clone(),
            at: SystemTime::now(),
            is_read: false,
        });
    }

    /// The person closed the card of these messages.
    pub(super) fn read_messages(&mut self, which: impl Fn(&Message) -> bool) {
        let read = self.said.iter_mut().filter(|said| which(&said.message));
        read.for_each(|said| said.is_read = true);
    }

    /// Reads the notifications of the project again. Whether something changed.
    pub(super) fn refresh(&mut self, project: &Project) -> bool {
        let past = project.services.notifications.past(&rust_i18n::locale());
        let past = past.into_iter().filter(|past| {
            let how = self.quiet.get(&past.notification.id);
            how != Some(&How::Off)
        });
        let notifications = past.map(|past| {
            let shown = past.notification;
            let actions = match past.can_act {
                true => shown.actions,
                false => Vec::new(),
            };
            Entry {
                source: Source::Notification {
                    id: shown.id,
                    show: shown.show,
                },
                severity: shown.severity,
                title: None,
                text: shown.text,
                from: shown.from,
                is_suggestion: !actions.is_empty() && !past.is_answered,
                actions,
                is_read: past.is_read,
                at: past.at,
            }
        });
        let said = self.said.iter().rev().map(|said| {
            let lines = said.message.errors.iter().map(error_line);
            Entry {
                source: Source::Message(said.number),
                severity: match said.message.kind {
                    MessageKind::CommandRefused => Severity::Warning,
                    _ => Severity::Error,
                },
                title: Some(said.message.title()),
                text: lines.collect::<Vec<_>>().join("\n"),
                from: None,
                actions: Vec::new(),
                is_suggestion: false,
                is_read: said.is_read,
                at: said.at,
            }
        });
        let mut entries: Vec<Entry> = notifications.chain(said).collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.at));
        let kinds = kinds::all(project, &self.quiet);
        let changed = entries != self.entries || kinds != self.kinds;
        if changed {
            (self.entries, self.kinds) = (entries, kinds);
            self.version += 1;
        }
        changed
    }

    /// The person took these entries out.
    fn forget(&mut self, project: &Project, which: impl Fn(&Entry) -> bool) {
        for entry in self.entries.iter().filter(|entry| which(entry)) {
            match &entry.source {
                Source::Notification { show, .. } => project.services.notifications.forget(*show),
                Source::Message(number) => self.said.retain(|said| said.number != *number),
            }
        }
        self.refresh(project);
    }

    fn ages(&self, now: SystemTime) -> Vec<Age> {
        let ages = self.entries.iter().map(|entry| Age::of(entry.at, now));
        ages.collect()
    }
}

/// How long ago something was, as the window says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Age {
    Now,
    Minutes(u64),
    Hours(u64),
    Days(u64),
}

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// The seconds since then; none when the clock of the system was put back.
fn seconds(at: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(at).unwrap_or_default().as_secs()
}

/// How long ago something was, in words: `5 min ago`.
pub(crate) fn ago(at: SystemTime, now: SystemTime) -> String {
    Age::of(at, now).text()
}

impl Age {
    fn of(at: SystemTime, now: SystemTime) -> Self {
        match seconds(at, now) {
            past if past < MINUTE => Self::Now,
            past if past < HOUR => Self::Minutes(past / MINUTE),
            past if past < DAY => Self::Hours(past / HOUR),
            past => Self::Days(past / DAY),
        }
    }

    /// How long this is still said of what was at `at`.
    fn lasts(at: SystemTime, now: SystemTime) -> Duration {
        let past = seconds(at, now);
        let step = match past {
            past if past < HOUR => MINUTE,
            past if past < DAY => HOUR,
            _ => DAY,
        };
        Duration::from_secs(step - past % step)
    }

    fn text(self) -> String {
        match self {
            Self::Now => t!("notifications.just_now"),
            Self::Minutes(count) => t!("notifications.minutes_ago", count = count),
            Self::Hours(count) => t!("notifications.hours_ago", count = count),
            Self::Days(count) => t!("notifications.days_ago", count = count),
        }
        .into_owned()
    }
}

/// The start of a frame: the notifications changed (`is_news`), and what is seen is read. Whether something changed.
pub(super) fn poll(s: &mut State, is_news: bool, tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let is_in_the_bar = super::last_message::is_seen(s);
    let mut history = s.shell.history.borrow_mut();
    let mut changed = is_news && history.refresh(project);
    let now = SystemTime::now();
    let latest = history.entries.first().filter(|_| is_in_the_bar);
    let latest = latest.map(|latest| latest.at);
    let age = latest.map(|at| Age::of(at, now));
    changed |= std::mem::replace(&mut history.age, age) != age;
    if !s.shell.shown.iter().any(|shown| shown == WINDOW) {
        if let Some(at) = latest {
            tx.wake_after_key(WAKE, Age::lasts(at, now));
        }
        return changed;
    }
    if history.unread().is_some() {
        project.services.notifications.read_all();
        history.read_messages(|_| true);
        changed |= history.refresh(project);
    }
    let next = history.entries.iter().map(|it| Age::lasts(it.at, now));
    if let Some(next) = next.min() {
        tx.wake_after_key(WAKE, next);
    }
    changed
}

/// The view of the window, for the native views of the project.
pub(crate) fn views(history: &Rc<RefCell<History>>) -> NativeViews {
    let history = history.clone();
    let mut views = NativeViews::new();
    views.add(WINDOW, move |_| {
        Box::new(View {
            history: history.clone(),
            has_kinds: Cell::default(),
            drawn: RefCell::default(),
        })
    });
    views
}

struct View {
    history: Rc<RefCell<History>>,
    /// The tab of the kinds is shown.
    has_kinds: Cell<bool>,
    /// The version of the history that was drawn last, and how old its entries were; `None`: it has to be drawn.
    drawn: RefCell<Option<(u64, Vec<Age>)>>,
}

impl View {
    /// What was shown, or that nothing was.
    fn list(&self, history: &History, ages: &[Age], look: &Look) -> El {
        let entries = history.entries.iter().zip(ages);
        let (suggestions, timeline): (Vec<_>, Vec<_>) =
            entries.partition(|(entry, _)| entry.is_suggestion);
        let mut list = col().key(LIST_KEY).role("list");
        if history.entries.is_empty() {
            let nothing = t!("notifications.nothing").into_owned();
            let nothing = text(nothing.clone())
                .role("status")
                .label(nothing)
                .wrap()
                .color(look.muted());
            list = list.child(col().w_full().padding(PADDING).child(nothing));
        }
        if !suggestions.is_empty() {
            let title = t!("notifications.suggestions");
            list = list.child(heading(SUGGESTIONS_KEY, &title, look));
            list = list.children(suggestions.into_iter().map(|it| entry(it, look)));
        }
        if !timeline.is_empty() {
            let title = t!("notifications.timeline");
            let clear = surface::button(
                CLEAR_KEY,
                t!("notifications.clear_all").into_owned(),
                Face::Ghost,
                look,
                TxHandler::new(|s: &mut State, _: &mut Tx| forget(s, |entry| !entry.is_suggestion)),
            );
            let heading = heading(TIMELINE_KEY, &title, look).child(surface::small(clear));
            list = list.child(heading);
            list = list.children(timeline.into_iter().map(|it| entry(it, look)));
        }
        list
    }
}

impl NativeView for View {
    fn title(&self) -> String {
        t!("notifications.title").into_owned()
    }

    fn view(&self, look: &Look) -> El {
        let history = self.history.borrow();
        let ages = history.ages(SystemTime::now());
        let content = match self.has_kinds.get() {
            true => col()
                .key(KINDS_TAB)
                .children(kinds::view(&history.kinds, look)),
            false => self.list(&history, &ages, look),
        };
        *self.drawn.borrow_mut() = Some((history.version, ages));
        let content = content
            .w_full()
            .h_full()
            .min_h(0.)
            .pb(PADDING)
            .scroll(ScrollSpec::default());
        scroll_bars::down(content, look).w_full().h_full().min_h(0.)
    }

    fn poll(&self, _now: f64) -> bool {
        let drawn = self.drawn.borrow();
        let Some((version, ages)) = &*drawn else {
            return true;
        };
        let history = self.history.borrow();
        history.version != *version || history.ages(SystemTime::now()) != *ages
    }

    fn content_tabs(&self) -> Option<ContentTabs> {
        let tab = |id: &str, label: String| ContentTab {
            id: id.into(),
            label,
        };
        let tabs = vec![
            tab(HISTORY_TAB, t!("notifications.history").into_owned()),
            tab(KINDS_TAB, t!("notifications.kinds").into_owned()),
        ];
        let selected = match self.has_kinds.get() {
            true => KINDS_TAB,
            false => HISTORY_TAB,
        };
        Some(ContentTabs {
            tabs,
            selected: selected.into(),
        })
    }

    fn select_tab(&self, id: &str) -> Result<(), ApiError> {
        if ![HISTORY_TAB, KINDS_TAB].contains(&id) {
            return Err(webcyclone_view_api::not_open(&format!("tab {id}")));
        }
        self.has_kinds.set(id == KINDS_TAB);
        *self.drawn.borrow_mut() = None;
        Ok(())
    }
}

fn heading(key: impl Into<String>, title: &str, look: &Look) -> El {
    let title = text(title.to_owned())
        .role("heading")
        .font(TextStyle::new(12., 600.))
        .color(look.muted());
    row()
        .key(key.into())
        .w_full()
        .h(32.)
        .px(PADDING)
        .center_y()
        .child(title)
        .child(el().grow(1.))
}

/// The icon of its severity, what it says with its buttons and when it was, and the cross that takes it out.
fn entry((entry, age): (&Entry, &Age), look: &Look) -> El {
    let key = entry.source.key();
    let plain = |words: &str, size: f32, weight: f32, color: Color| {
        text(words.to_owned())
            .wrap_anywhere()
            .selectable(true)
            .font(TextStyle::new(size, weight))
            .color(color)
    };
    let mut words = col().grow(1.).min_w(0.).gap(4.);
    if let Some(title) = &entry.title {
        words = words.child(plain(title, 13., 600., look.panel_text()).key("title"));
    }
    words = words.child(plain(&entry.text, 13., 400., look.panel_text()).key("text"));
    if let Some(from) = &entry.from {
        words = words.child(plain(from, 12., 400., look.muted()).key("from"));
    }
    if !entry.actions.is_empty() {
        let buttons = entry.actions.iter().enumerate();
        let buttons =
            buttons.map(|(index, action)| button(&key, &entry.source, index, action, look));
        words = words.child(row().key("actions").flex_wrap().gap(8.).children(buttons));
    }
    words = words.child(plain(&age.text(), 12., 400., look.muted()).key("age"));
    let (source, remove) = (
        entry.source.clone(),
        t!("notifications.remove").into_owned(),
    );
    let cross = el()
        .key(remove_key(&key))
        .size(20., 20.)
        .radius(CONTROL_RADIUS)
        .center()
        .hover(look.button_hover())
        .role("button")
        .label(remove.clone())
        .help(remove)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State, _: &mut Tx| forget(s, |entry| entry.source == source))
        .child(
            icons::close()
                .element(look.dark, 14., Some(look.muted()))
                .a11y_hidden(),
        );
    let severity = icons::element(&Icon::Severity(entry.severity), look.dark, 16.);
    row()
        .key(key)
        .role("listitem")
        .label(match &entry.title {
            Some(title) => format!("{title}. {}", entry.text),
            None => entry.text.clone(),
        })
        .w_full()
        .px(PADDING)
        .py(8.)
        .gap(8.)
        .child(el().pt(1.).child(severity.a11y_hidden()))
        .child(words)
        .child(cross)
}

/// A button of a notification: the first one is the main one, as in its card, but without the accent: there may be many.
fn button(key: &str, source: &Source, index: usize, action: &ShownAction, look: &Look) -> El {
    let (source, command) = (source.clone(), action.command.clone());
    let pressed = TxHandler::new(move |s: &mut State, _: &mut Tx| {
        if let (Some(project), Source::Notification { id, .. }) = (&s.project, &source) {
            project.services.notifications.answer(id);
        }
        super::run_command(s, &command);
    });
    let (key, title) = (action_key(key, index), action.title.clone());
    surface::small(surface::button(&key, title, Face::Plain, look, pressed))
}

/// The person takes entries out of the history.
fn forget(s: &mut State, which: impl Fn(&Entry) -> bool) {
    if let Some(project) = &s.project {
        s.shell.history.borrow_mut().forget(project, which);
    }
}

/// The color of the dot of what was not read.
pub(super) fn dot(severity: Severity, look: &Look) -> Color {
    match severity {
        Severity::Error => look.color(ColorRole::Error),
        Severity::Warning => look.color(ColorRole::Warning),
        Severity::Information | Severity::Hint => look.accent(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U12: the age is said in whole units and lasts until the next one.
    #[test]
    fn u12_an_age_is_said_in_whole_units() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(DAY);
        let cases = [
            (0, Age::Now, 60),
            (59, Age::Now, 1),
            (60, Age::Minutes(1), 60),
            (HOUR - 1, Age::Minutes(59), 1),
            (HOUR, Age::Hours(1), HOUR),
            (DAY - 1, Age::Hours(23), 1),
            (2 * DAY + 5, Age::Days(2), DAY - 5),
        ];
        for (past, age, lasts) in cases {
            let now = at + Duration::from_secs(past);
            assert_eq!(Age::of(at, now), age, "{past}");
            assert_eq!(Age::lasts(at, now), Duration::from_secs(lasts), "{past}");
        }
        // The clock of the system was put back.
        assert_eq!(Age::of(at, SystemTime::UNIX_EPOCH), Age::Now);
    }
}
