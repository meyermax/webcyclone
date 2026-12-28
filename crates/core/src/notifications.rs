//! Messages that the user can act on: the service `notifications` of the host and what the interface
//! reads (PL-9).
//!
//! The rule of the core for how long one stays (question 19 of docs/decisions/0050, step 11 of stage 3,
//! docs/decisions/0061): what only informs — the severity `information` and no buttons, such as "Pushed" —
//! hides by itself [`HIDES_AFTER`] after it was shown; the interface counts that time only while the pointer
//! is not over its card. A warning, an error and a notification with buttons stay until they are closed or
//! hidden. Whatever was shown stays in [`NotificationStore::history`].
//!
//! The person reads the history in a window (U12, docs/decisions/0188), so an entry of it knows whether it was read and
//! whether its buttons still mean something: the plugin that hides a notification says that what it was about is over; the
//! person who closes it ([`NotificationStore::close`]) has only read it.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime},
};

use crate::{
    api::{
        diagnostics::Severity,
        errors::ApiError,
        notifications::{Notification, Notifications},
        texts::{Message, MessageArgument},
    },
    error::ErrorCode,
    id::ContributionId,
    lock,
    registry::{Entry, Registry},
    updates::{Subscribers, Updates},
};

/// How long a notification that only informs stays on the screen while the pointer is not over it.
pub const HIDES_AFTER: Duration = Duration::from_secs(10);

/// How many notifications the history keeps, the oldest go first.
pub const HISTORY: usize = 100;

/// How many of them a third-party plugin has at most, and how many of its notifications are on the screen at once
/// (PL-16, docs/decisions/0216): one that never stops takes neither the history of the others nor the window. Its older
/// ones go first; one that leaves the screen stays in the history.
pub const HISTORY_OF_A_PLUGIN: usize = 20;
pub const SHOWN_OF_A_PLUGIN: usize = 3;

/// Is asked with the arguments of a notification before it is shown, on the thread that shows it; `false`: it is neither
/// shown nor kept.
pub type AskedFirst = dyn Fn(&[MessageArgument]) -> bool + Send + Sync;

/// The notifications that are shown. A clone is the same store.
#[derive(Clone)]
pub struct NotificationStore {
    registry: Registry,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    shown: BTreeMap<ContributionId, Shown>,
    last: u64,
    /// Counts every call of `show`, also of one with the same arguments.
    shows: u64,
    history: VecDeque<Past>,
    /// The kinds the person does not want on the screen.
    quiet: BTreeSet<String>,
    /// Who is asked before one of a kind is shown.
    asked: BTreeMap<String, Weak<AskedFirst>>,
    subscribers: Subscribers<String>,
}

/// A notification as it was shown once: what the history keeps.
struct Past {
    id: ContributionId,
    arguments: Vec<MessageArgument>,
    /// The call of `show` it is from: it is still on the screen while the shown one is of that call.
    show: u64,
    at: SystemTime,
    is_read: bool,
    /// The person pressed one of its buttons.
    is_answered: bool,
    /// The plugin hid it: what it was about is over.
    is_over: bool,
}

#[derive(PartialEq, Eq)]
struct Shown {
    /// The one that was shown later has the bigger number.
    number: u64,
    arguments: Vec<MessageArgument>,
    /// Which call of `show` it is from: the time to hide counts from it.
    show: u64,
}

/// A notification to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownNotification {
    pub id: String,
    pub severity: Severity,
    pub text: String,
    /// Which third-party plugin shows it, `Name (id)`: the card says so, a plugin does not speak as WebCyclone
    /// (docs/decisions/0084). `None` for the core and the built-in plugins.
    pub from: Option<String>,
    pub actions: Vec<ShownAction>,
    /// It only informs, so it hides by itself after [`HIDES_AFTER`] ([`NotificationStore::hide_shown`]).
    pub hides_by_itself: bool,
    /// Which call of `show` it is from: one more with the same text counts the time again.
    pub show: u64,
}

/// A notification of the history: what was drawn, when, and whether it is on the screen now (the control API,
/// docs/decisions/0107).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastNotification {
    pub notification: ShownNotification,
    /// The id of the plugin that contributes it.
    pub plugin: String,
    /// The arguments it was shown with.
    pub arguments: Vec<MessageArgument>,
    pub at: SystemTime,
    /// Not closed, hidden, gone by itself or shown again since.
    pub shown: bool,
    /// The person closed it, pressed its button or saw it in the history.
    pub is_read: bool,
    /// The person pressed one of its buttons.
    pub is_answered: bool,
    /// Its buttons do what they say: the plugin has not hidden it, and it was not shown again since, which may be about
    /// something else.
    pub can_act: bool,
}

/// A button of a notification. Pressing it runs the command and hides the notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownAction {
    pub title: String,
    pub command: String,
}

impl NotificationStore {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            state: Arc::default(),
        }
    }

    /// What to draw in a language, in the order it was shown. A notification of a plugin that is removed is
    /// not there; the changes of the registry say when that happens.
    pub fn shown(&self, locale: &str) -> Vec<ShownNotification> {
        let state = lock(&self.state);
        let mut shown: Vec<_> = state.shown.iter().collect();
        shown.sort_by_key(|(_, shown)| shown.number);
        let shown = shown
            .into_iter()
            .filter_map(|(id, shown)| self.to_draw(*id, &shown.arguments, shown.show, locale))
            .filter(|shown| !state.quiet.contains(&shown.id));
        shown.collect()
    }

    /// What was shown, also what is hidden now, the latest first: at most [`HISTORY`]. A notification of a
    /// plugin that is removed is not there.
    pub fn history(&self, locale: &str) -> Vec<ShownNotification> {
        let state = lock(&self.state);
        let past = state.history.iter().rev();
        let past = past.filter_map(|past| self.to_draw(past.id, &past.arguments, 0, locale));
        past.collect()
    }

    /// The same with when each was shown, which plugin contributes it and whether it is on the screen now: one is
    /// while the notification shown is of the same call of `show`.
    pub fn past(&self, locale: &str) -> Vec<PastNotification> {
        let state = lock(&self.state);
        let mut later = BTreeSet::new();
        let past = state.history.iter().rev().filter_map(|past| {
            let is_the_last = later.insert(past.id);
            let entry = self.registry.get::<Notification>(past.id)?;
            let notification = self.to_draw(past.id, &past.arguments, past.show, locale)?;
            let shown = state
                .shown
                .get(&past.id)
                .is_some_and(|shown| shown.show == past.show)
                && !state.quiet.contains(&notification.id);
            Some(PastNotification {
                notification,
                plugin: entry.plugin.to_string(),
                arguments: past.arguments.clone(),
                at: past.at,
                shown,
                is_read: past.is_read,
                is_answered: past.is_answered,
                can_act: is_the_last && !past.is_over,
            })
        });
        past.collect()
    }

    /// The kinds of notifications — their ids — the person does not want on the screen (U40, docs/decisions/0188): they are
    /// in the history only. What was shown of a kind that comes back to the screen is old, and stays there.
    pub fn set_quiet(&self, quiet: BTreeSet<String>) {
        let mut state = lock(&self.state);
        if state.quiet == quiet {
            return;
        }
        let was_quiet = std::mem::replace(&mut state.quiet, quiet);
        let changed = was_quiet.symmetric_difference(&state.quiet).cloned();
        let mut changed: Vec<String> = changed.collect();
        // A kind of which nothing is shown changes nothing on the screen.
        changed.retain(|id| {
            let entry = self.registry.find::<Notification>(id);
            entry.is_some_and(|entry| match state.quiet.contains(id) {
                true => state.shown.contains_key(&entry.id),
                false => state.shown.remove(&entry.id).is_some(),
            })
        });
        if !changed.is_empty() {
            state.subscribers.notify(changed);
        }
    }

    /// Every notification of the kind asks `asked` first (U40), as long as somebody else keeps it.
    pub fn ask_first(&self, kind: &str, asked: &Arc<AskedFirst>) {
        let asked = Arc::downgrade(asked);
        lock(&self.state).asked.insert(kind.to_owned(), asked);
    }

    /// The person closed the notification: it is hidden and read, and what it was about goes on.
    pub fn close(&self, notification: &str) {
        self.read(notification, false);
    }

    /// The same for the person who pressed one of its buttons.
    pub fn answer(&self, notification: &str) {
        self.read(notification, true);
    }

    fn read(&self, notification: &str, is_answered: bool) {
        let Ok(entry) = self.entry(notification) else {
            return;
        };
        let mut state = lock(&self.state);
        let of_it = state.history.iter_mut().filter(|past| past.id == entry.id);
        for past in of_it {
            past.is_read = true;
            past.is_answered |= is_answered;
        }
        state.shown.remove(&entry.id);
        state.subscribers.notify([notification.to_owned()]);
    }

    /// The person sees the history: everything in it is read. Whether something was not.
    pub fn read_all(&self) -> bool {
        let mut state = lock(&self.state);
        let mut changed = false;
        for past in state.history.iter_mut().filter(|past| !past.is_read) {
            past.is_read = true;
            changed = true;
        }
        changed
    }

    /// Takes the entry of that call of `show` out of the history, and its card with it.
    pub fn forget(&self, show: u64) {
        let mut state = lock(&self.state);
        let Some(at) = state.history.iter().position(|past| past.show == show) else {
            return;
        };
        let id = state.history.remove(at).map(|past| past.id);
        state
            .shown
            .retain(|shown_id, shown| Some(*shown_id) != id || shown.show != show);
        let entry = id.and_then(|id| self.registry.get::<Notification>(id));
        if let Some(entry) = entry {
            state.subscribers.notify([entry.value.id.clone()]);
        }
    }

    /// Hides a notification that hides by itself, if it is still the one of that call of `show`: the interface
    /// calls it when [`HIDES_AFTER`] went by. Another one, or one shown again meanwhile, stays.
    pub fn hide_shown(&self, notification: &str, show: u64) {
        let Ok(entry) = self.entry(notification) else {
            return;
        };
        if !hides_by_itself(&entry.value) {
            return;
        }
        let mut state = lock(&self.state);
        let is_that_one = state
            .shown
            .get(&entry.id)
            .is_some_and(|shown| shown.show == show);
        if is_that_one {
            state.shown.remove(&entry.id);
            state.subscribers.notify([notification.to_owned()]);
        }
    }

    fn to_draw(
        &self,
        id: ContributionId,
        arguments: &[MessageArgument],
        show: u64,
        locale: &str,
    ) -> Option<ShownNotification> {
        let entry = self.registry.get::<Notification>(id)?;
        let plugin = entry.plugin.as_str();
        let text = Message {
            key: entry.value.text_key.clone(),
            arguments: arguments.to_vec(),
        };
        let actions = entry.value.actions.iter().map(|action| ShownAction {
            title: self.registry.text(plugin, &action.title_key, locale),
            command: action.command.clone(),
        });
        let info = self.registry.plugin(plugin);
        let from = info
            .filter(|info| info.trust == crate::point::TrustLevel::ThirdParty)
            .map(|info| {
                let name = self.registry.text(plugin, &info.name_key, locale);
                format!("{name} ({plugin})")
            });
        Some(ShownNotification {
            id: entry.value.id.clone(),
            severity: entry.value.severity,
            text: self.registry.message(plugin, &text, locale),
            from,
            actions: actions.collect(),
            hides_by_itself: hides_by_itself(&entry.value),
            show,
        })
    }

    /// The ids of the notifications that change from now on.
    pub fn subscribe(&self) -> Updates<String> {
        lock(&self.state).subscribers.add()
    }

    fn is_third_party(&self, entry: &Entry<Notification>) -> bool {
        let info = self.registry.plugin(entry.plugin.as_str());
        info.is_some_and(|info| info.trust == crate::point::TrustLevel::ThirdParty)
    }

    /// Puts what was shown into the history, the oldest out when it is full: the oldest of the plugin when a third-party
    /// one has its share.
    fn remember(
        &self,
        state: &mut State,
        entry: &Entry<Notification>,
        arguments: Vec<MessageArgument>,
        show: u64,
    ) {
        let history = &mut state.history;
        if self.is_third_party(entry) {
            let is_of_it = |past: &Past| {
                let owner = self.registry.get::<Notification>(past.id);
                owner.is_some_and(|owner| owner.plugin == entry.plugin)
            };
            let of_it: Vec<usize> = (0..history.len())
                .filter(|at| is_of_it(&history[*at]))
                .collect();
            if of_it.len() >= HISTORY_OF_A_PLUGIN {
                history.remove(of_it[0]);
            }
        }
        if history.len() == HISTORY {
            history.pop_front();
        }
        history.push_back(Past {
            id: entry.id,
            arguments,
            show,
            at: SystemTime::now(),
            is_read: false,
            is_answered: false,
            is_over: false,
        });
    }

    fn entry(&self, notification: &str) -> Result<Arc<Entry<Notification>>, ApiError> {
        let found = self.registry.find::<Notification>(notification);
        found.ok_or_else(|| {
            ErrorCode::NotificationsUnknown.error(
                format!("notification {notification}"),
                "there is no such notification",
                "the id of a registered notification",
                "correct the id or enable the plugin that has the notification",
            )
        })
    }
}

/// The service of the host.
impl Notifications for NotificationStore {
    fn show(
        &self,
        notification: String,
        mut arguments: Vec<MessageArgument>,
    ) -> Result<(), ApiError> {
        let entry = self.entry(&notification)?;
        // The history keeps the arguments: not megabytes of each.
        self.registry
            .bound_arguments(entry.plugin.as_str(), &mut arguments);
        // With nothing locked: who is asked may look at the store.
        let asked = lock(&self.state).asked.get(&notification).cloned();
        if let Some(asked) = asked.and_then(|asked| asked.upgrade())
            && !asked(&arguments)
        {
            return Ok(());
        }
        let entries = self.registry.all::<Notification>();
        let mut state = lock(&self.state);
        // Of the notifications that are gone.
        state
            .shown
            .retain(|id, _| entries.iter().any(|entry| entry.id == *id));
        state.shows += 1;
        let show = state.shows;
        let number = match state.shown.get_mut(&entry.id) {
            // The same again: nothing changes, but what hides by itself counts its time again.
            Some(shown) if shown.arguments == arguments => {
                if !hides_by_itself(&entry.value) {
                    return Ok(());
                }
                shown.show = show;
                self.remember(&mut state, &entry, arguments, show);
                state.subscribers.notify([notification]);
                return Ok(());
            }
            // It stays where it is.
            Some(shown) => shown.number,
            None => {
                state.last += 1;
                state.last
            }
        };
        self.remember(&mut state, &entry, arguments.clone(), show);
        let shown = Shown {
            number,
            arguments,
            show,
        };
        state.shown.insert(entry.id, shown);
        let mut changed = vec![notification];
        if self.is_third_party(&entry) {
            let of_it = entries.iter().filter(|it| it.plugin == entry.plugin);
            let mut of_it: Vec<_> = of_it
                .filter_map(|it| Some((state.shown.get(&it.id)?.number, it)))
                .collect();
            of_it.sort_by_key(|(number, _)| *number);
            let more = of_it.len().saturating_sub(SHOWN_OF_A_PLUGIN);
            for (_, oldest) in &of_it[..more] {
                state.shown.remove(&oldest.id);
                changed.push(oldest.value.id.clone());
            }
        }
        state.subscribers.notify(changed);
        Ok(())
    }

    fn hide(&self, notification: String) -> Result<(), ApiError> {
        let entry = self.entry(&notification)?;
        let mut state = lock(&self.state);
        let mut changed = state.shown.remove(&entry.id).is_some();
        let of_it = state
            .history
            .iter_mut()
            .filter(|past| past.id == entry.id && !past.is_over);
        for past in of_it {
            (past.is_over, past.is_read) = (true, true);
            changed = true;
        }
        if changed {
            state.subscribers.notify([notification]);
        }
        Ok(())
    }
}

/// The rule of the core: what only informs hides by itself.
fn hides_by_itself(notification: &Notification) -> bool {
    notification.severity == Severity::Information && notification.actions.is_empty()
}

#[cfg(test)]
mod tests;
