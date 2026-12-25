//! What the application does that a person waits for, or that goes on behind their back (UI-10): the indicator of
//! operations in the status bar and its list read it (docs/decisions/0115).
//!
//! An operation is begun by whoever does the work and ends with the [`Operation`] it got: dropping it ends the
//! operation, so one that is begun and never ended cannot be — a call, a task, a download, a plugin that goes takes its
//! operations with it. What the core knows by itself — a command of a plugin, a search, the loading of a plugin, a
//! download — is begun by the core; a plugin says how far the call whose code runs has come (`status-bar.progress`,
//! [`CallOperation`]).
//!
//! The rules of what a person sees are here, the same for every window:
//!
//! - an operation is shown once it has gone on for [`SHOWN_AFTER`]: a shorter one is never shown, nothing blinks;
//! - a shown one stays at least [`SHOWN_AT_LEAST`], also when it ends sooner, so that it can be read — unless it ended
//!   with an error or was stopped: then it goes at once, the notifications tell about the error;
//! - the subscribers hear of the changes at most once in [`TOLD_EVERY`]: a plugin that reports its progress a thousand
//!   times a second wakes the thread that draws ten times a second, and what it reported replaces what it reported
//!   before, so the memory does not grow;
//! - nothing runs while there are no operations: no timer, no task.
//!
//! An operation of a project is shown in the windows of that project, one of the process in every window.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use crate::{
    api::{
        status_bar::ProgressReport,
        texts::{Label, Message},
    },
    labels, lock,
    point::TrustLevel,
    registry::Registry,
    runtime::{self, Runtime},
    updates::{Subscribers, Updates},
};

pub(crate) mod call;
#[cfg(test)]
mod tests;
mod writes;

pub use call::{CallOperation, call_operation, report_for};
pub use writes::show_waiting_writes;

/// How long an operation goes on before it is shown.
pub const SHOWN_AFTER: Duration = Duration::from_millis(500);

/// How long a shown operation stays at least, unless it ended with an error or was stopped.
pub const SHOWN_AT_LEAST: Duration = Duration::from_millis(1000);

/// How often the subscribers hear of changes at most.
pub const TOLD_EVERY: Duration = Duration::from_millis(100);

/// What stops an operation when a person presses its button: the core drops the future of the work, cancels the
/// download, the search, the tests. Code of the core that only cancels and wakes; it runs without a lock of the store.
pub type Stop = Arc<dyn Fn() + Send + Sync>;

/// What an operation is called, or what it does now.
#[derive(Clone)]
pub enum OperationText {
    /// Said by the core: the interface has the words.
    Core(CoreText),
    /// A text of a plugin: the title of its command, what it reported. The registry of its project has its strings.
    Plugin {
        registry: Registry,
        plugin: String,
        label: Label,
    },
}

impl OperationText {
    /// A text of `plugin`; data longer than a label may be is cut (`labels::bound`).
    pub fn of_plugin(registry: &Registry, plugin: &str, mut label: Label) -> Self {
        if let Label::Data(data) = &mut label {
            labels::bound(data, &mut Vec::new());
        }
        Self::Plugin {
            registry: registry.clone(),
            plugin: plugin.to_owned(),
            label,
        }
    }

    /// A message of `plugin`.
    pub fn message(registry: &Registry, plugin: &str, message: Message) -> Self {
        Self::of_plugin(registry, plugin, Label::Message(message))
    }

    fn shown(&self, locale: &str) -> ShownText {
        match self {
            Self::Core(text) => ShownText::Core(text.clone()),
            Self::Plugin {
                registry,
                plugin,
                label,
            } => ShownText::Text(match label {
                Label::Message(message) => registry.message(plugin, message, locale),
                Label::Data(data) => data.clone(),
            }),
        }
    }
}

/// What the core does, named by the interface in its language (QA-4). The values are data: names, paths, the text
/// searched for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoreText {
    /// The host of third-party plugins makes a version of one: converts its TypeScript, compiles it, runs its top
    /// level (`plugin.loading`, docs/decisions/0104, 0109).
    LoadingPlugin { name: String },
    /// The engine of third-party plugins is compiled, the first time on this machine or after an update.
    PreparingPlugins,
    /// The module of the version in Rust of a third-party plugin is compiled for this machine, the first time it runs
    /// here or after an update of the application (docs/decisions/0126): the name of the plugin.
    CompilingPlugin { name: String },
    /// The service `downloads` gets a file: the id of its contribution.
    Downloading { download: String },
    /// Find in Files: the text searched for.
    Searching { text: String },
    /// Run Plugin Tests: the name of the plugin.
    TestingPlugin { name: String },
    /// A write the system refused waits for its next try (`core::writes`, docs/decisions/0114): the name of its file.
    WaitingToWrite { file: String },
    /// How many times a write was tried.
    Tries { count: u32 },
    /// The toolchain of Rust that builds the ports of plugins is downloaded and installed (docs/decisions/0127): its
    /// version.
    InstallingRust { version: String },
    /// The sources in Rust of a plugin are built (docs/decisions/0127): the name of the plugin.
    BuildingPort { name: String },
    /// The sources in Rust of a plugin are checked, without a module (docs/decisions/0129): the name of the plugin.
    CheckingPort { name: String },
    /// Data shown as it is, such as the path of a file.
    Data(String),
}

/// A text to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShownText {
    /// The interface says it in its language.
    Core(CoreText),
    /// Already in the language: a text of a plugin or data.
    Text(String),
}

/// An operation to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownOperation {
    /// The number the store gave it: [`Operations::stop`] takes it.
    pub id: u64,
    pub title: ShownText,
    /// What exactly it does now: a file, a phase.
    pub detail: Option<ShownText>,
    /// How much is done, from 0 to 1; `None`: unknown, the bar says only that it goes on.
    pub fraction: Option<f32>,
    /// A person may stop it: the list has a button.
    pub can_stop: bool,
    /// Which third-party plugin does it, `Name (id)`: the list says so, a plugin does not speak as the application
    /// (docs/decisions/0084). `None` for the core and the built-in plugins.
    pub from: Option<String>,
    /// It is over and stays until it has been shown for [`SHOWN_AT_LEAST`].
    pub ended: bool,
}

/// An operation that is over, for who waits for the end of long ones.
#[derive(Clone)]
pub struct EndedOperation {
    pub id: u64,
    /// Whose it is; `None`: of the process.
    pub project: Option<Arc<Path>>,
    title: OperationText,
    plugin: Option<(Registry, String)>,
    /// From its beginning, also while it was not shown.
    pub lasted: Duration,
    pub has_failed: bool,
}

/// What an operation that is over was called and whose it was, in a language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownEnd {
    pub title: ShownText,
    /// As [`ShownOperation::from`].
    pub from: Option<String>,
}

impl EndedOperation {
    pub fn shown(&self, locale: &str) -> ShownEnd {
        ShownEnd {
            title: self.title.shown(locale),
            from: third_party(self.plugin.as_ref(), locale),
        }
    }
}

/// Is told of every operation that ends by itself, on the thread it ends on; not of one that a person stopped.
pub type HearsEnds = dyn Fn(&EndedOperation) + Send + Sync;

/// Which third-party plugin it is, `Name (id)`.
fn third_party(plugin: Option<&(Registry, String)>, locale: &str) -> Option<String> {
    let (registry, plugin) = plugin?;
    let info = registry.plugin(plugin)?;
    if info.trust != TrustLevel::ThirdParty {
        return None;
    }
    let name = registry.plugin_name(plugin, locale)?;
    Some(format!("{name} ({plugin})"))
}

/// The operations of the process. A clone is the same store; what is begun through a clone made by
/// [`Operations::of_project`] is of that project.
#[derive(Clone)]
pub struct Operations {
    inner: Arc<Inner>,
    project: Option<Arc<Path>>,
}

struct Inner {
    runtime: Arc<dyn Runtime>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    last: u64,
    running: BTreeMap<u64, Running>,
    /// The ids whose change the subscribers have not heard of.
    changed: BTreeSet<u64>,
    /// When the subscribers heard last.
    told_at: Option<Instant>,
    /// An alarm tells them later.
    telling: bool,
    subscribers: Subscribers<u64>,
    /// Who hears of the ends; one that is gone is forgotten at the next end.
    hears: Vec<Weak<HearsEnds>>,
    /// How many times the subscribers were told: for tests of the rate.
    told: u64,
}

struct Running {
    project: Option<Arc<Path>>,
    title: OperationText,
    detail: Option<OperationText>,
    fraction: Option<f32>,
    stop: Option<Stop>,
    /// Which plugin does it, for the name of a third-party one.
    plugin: Option<(Registry, String)>,
    began: Instant,
    /// Since when it is shown.
    shown: Option<Instant>,
    ended: bool,
}

impl Operations {
    /// An empty store whose alarms run on `runtime`.
    pub fn new(runtime: Arc<dyn Runtime>) -> Self {
        Self {
            inner: Arc::new(Inner {
                runtime,
                state: Mutex::default(),
            }),
            project: None,
        }
    }

    /// The same store: what is begun through the clone is of the project at `root`, shown in its windows only.
    pub fn of_project(&self, root: &Path) -> Self {
        Self {
            inner: self.inner.clone(),
            project: Some(Arc::from(root)),
        }
    }

    /// The same store: what is begun through the clone is of the process, shown in every window.
    pub fn of_process(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            project: None,
        }
    }

    /// The project of what is begun through this clone; `None`: the process.
    pub fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    /// Begins an operation: shown after [`SHOWN_AFTER`] if it still goes on; ended when the returned value is
    /// dropped. Returns at once, on any thread.
    pub fn begin(&self, title: OperationText) -> Operation {
        let plugin = match &title {
            OperationText::Plugin {
                registry, plugin, ..
            } => Some((registry.clone(), plugin.clone())),
            OperationText::Core(_) => None,
        };
        let began = self.inner.runtime.now();
        let id = {
            let mut state = lock(&self.inner.state);
            state.last += 1;
            let id = state.last;
            state.running.insert(
                id,
                Running {
                    project: self.project.clone(),
                    title,
                    detail: None,
                    fraction: None,
                    stop: None,
                    plugin,
                    began,
                    shown: None,
                    ended: false,
                },
            );
            id
        };
        let inner = Arc::downgrade(&self.inner);
        runtime::alarm(&*self.inner.runtime, SHOWN_AFTER, move || {
            if let Some(inner) = inner.upgrade() {
                inner.show(id);
            }
        });
        Operation {
            inner: Arc::downgrade(&self.inner),
            id,
        }
    }

    /// What a window of the project at `project` shows, in a language: the operations of that project and of the
    /// process, the one shown longest first. `None`: the operations of the process only.
    pub fn shown(&self, locale: &str, project: Option<&Path>) -> Vec<ShownOperation> {
        let state = lock(&self.inner.state);
        let mut shown: Vec<_> = state
            .running
            .iter()
            .filter_map(|(id, running)| {
                let since = running.shown?;
                let of_window = match &running.project {
                    None => true,
                    Some(own) => project.is_some_and(|project| **own == *project),
                };
                of_window.then_some((since, *id, running))
            })
            .collect();
        shown.sort_by_key(|(since, id, _)| (*since, *id));
        shown
            .into_iter()
            .map(|(_, id, running)| ShownOperation {
                id,
                title: running.title.shown(locale),
                detail: running.detail.as_ref().map(|detail| detail.shown(locale)),
                fraction: running.fraction,
                can_stop: running.stop.is_some() && !running.ended,
                from: third_party(running.plugin.as_ref(), locale),
                ended: running.ended,
            })
            .collect()
    }

    /// The ids of the operations that change from now on, at most once in [`TOLD_EVERY`].
    pub fn subscribe(&self) -> Updates<u64> {
        lock(&self.inner.state).subscribers.add()
    }

    /// `hears` is told of the operations that end from now on, as long as somebody else keeps it.
    pub fn hear_ends(&self, hears: &Arc<HearsEnds>) {
        lock(&self.inner.state).hears.push(Arc::downgrade(hears));
    }

    /// A person pressed the button of an operation: it goes at once and its work is stopped. `false` when it cannot
    /// be stopped (any more): it has no button, it is over, it is not there.
    pub fn stop(&self, id: u64) -> bool {
        let stop = {
            let mut state = lock(&self.inner.state);
            let Some(running) = state.running.get(&id) else {
                return false;
            };
            if running.ended {
                return false;
            }
            let Some(stop) = running.stop.clone() else {
                return false;
            };
            let removed = state.running.remove(&id);
            if removed.is_some_and(|removed| removed.shown.is_some()) {
                self.inner.tell(&mut state, id);
            }
            stop
        };
        stop();
        true
    }

    /// How many operations are begun and not over, shown or not: for tests.
    pub fn running(&self) -> usize {
        let state = lock(&self.inner.state);
        state
            .running
            .values()
            .filter(|running| !running.ended)
            .count()
    }

    /// How many times the subscribers were told: for tests of the rate.
    pub fn told(&self) -> u64 {
        lock(&self.inner.state).told
    }
}

impl Inner {
    /// It has gone on long enough to be shown.
    fn show(self: &Arc<Self>, id: u64) {
        let mut state = lock(&self.state);
        let now = self.runtime.now();
        let Some(running) = state.running.get_mut(&id) else {
            return;
        };
        if running.ended || running.shown.is_some() {
            return;
        }
        running.shown = Some(now);
        self.tell(&mut state, id);
    }

    /// Changes what the operation shows; tells the subscribers if it is shown.
    fn change(self: &Arc<Self>, id: u64, change: impl FnOnce(&mut Running)) {
        let mut state = lock(&self.state);
        let Some(running) = state.running.get_mut(&id) else {
            return;
        };
        if running.ended {
            return;
        }
        change(running);
        if running.shown.is_some() {
            self.tell(&mut state, id);
        }
    }

    /// The work is over: who waits for the ends hears of it, with nothing locked.
    fn end(self: &Arc<Self>, id: u64, failed: bool) {
        let (ended, hears) = {
            let mut state = lock(&self.state);
            let Some(running) = state.running.get(&id).filter(|running| !running.ended) else {
                return;
            };
            let ended = EndedOperation {
                id,
                project: running.project.clone(),
                title: running.title.clone(),
                plugin: running.plugin.clone(),
                lasted: self.runtime.now().saturating_duration_since(running.began),
                has_failed: failed,
            };
            state.hears.retain(|hears| hears.strong_count() > 0);
            let hears: Vec<_> = state.hears.iter().filter_map(Weak::upgrade).collect();
            (ended, hears)
        };
        self.go(id, failed);
        for hears in hears {
            hears(&ended);
        }
    }

    /// It goes from what is shown: an operation that was not shown goes without a word, one that ended with an error goes at
    /// once, else it stays until it has been shown long enough.
    fn go(self: &Arc<Self>, id: u64, failed: bool) {
        let mut state = lock(&self.state);
        let now = self.runtime.now();
        let Some(running) = state.running.get_mut(&id) else {
            return;
        };
        let Some(shown) = running.shown else {
            state.running.remove(&id);
            return;
        };
        let until = shown + SHOWN_AT_LEAST;
        if failed || now >= until {
            state.running.remove(&id);
            self.tell(&mut state, id);
            return;
        }
        running.ended = true;
        running.stop = None;
        self.tell(&mut state, id);
        let inner = Arc::downgrade(self);
        runtime::alarm(&*self.runtime, until - now, move || {
            if let Some(inner) = inner.upgrade() {
                let mut state = lock(&inner.state);
                if state.running.remove(&id).is_some() {
                    inner.tell(&mut state, id);
                }
            }
        });
    }

    /// The subscribers hear of the change now, or when [`TOLD_EVERY`] has gone by since they heard last.
    fn tell(self: &Arc<Self>, state: &mut State, id: u64) {
        state.changed.insert(id);
        if state.telling {
            return;
        }
        let now = self.runtime.now();
        let next = state.told_at.map(|at| at + TOLD_EVERY);
        match next {
            Some(next) if now < next => {
                state.telling = true;
                let inner = Arc::downgrade(self);
                runtime::alarm(&*self.runtime, next - now, move || {
                    if let Some(inner) = inner.upgrade() {
                        let mut state = lock(&inner.state);
                        state.telling = false;
                        let now = inner.runtime.now();
                        Self::flush(&mut state, now);
                    }
                });
            }
            _ => Self::flush(state, now),
        }
    }

    fn flush(state: &mut State, now: Instant) {
        let changed = std::mem::take(&mut state.changed);
        if changed.is_empty() {
            return;
        }
        state.told_at = Some(now);
        state.told += 1;
        state.subscribers.notify(changed);
    }
}

/// An operation that goes on: dropping it ends it.
pub struct Operation {
    inner: Weak<Inner>,
    id: u64,
}

impl Operation {
    /// The number the store gave it.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// What it is called from now on.
    pub fn set_title(&self, title: OperationText) {
        self.change(|running| running.title = title);
    }

    /// What it does now and how much of it is done: from 0 to 1, `None` when that is not known.
    pub fn report(&self, detail: Option<OperationText>, fraction: Option<f32>) {
        let fraction = fraction.and_then(clamp);
        self.change(|running| {
            running.detail = detail;
            running.fraction = fraction;
        });
    }

    /// What stops it when a person presses its button; `None`: it has no button.
    pub fn set_stop(&self, stop: Option<Stop>) {
        self.change(|running| running.stop = stop);
    }

    /// Everything it shows at once: one change for the subscribers.
    pub fn update(
        &self,
        title: OperationText,
        detail: Option<OperationText>,
        fraction: Option<f32>,
        stop: Option<Stop>,
    ) {
        let fraction = fraction.and_then(clamp);
        self.change(|running| {
            running.title = title;
            running.detail = detail;
            running.fraction = fraction;
            running.stop = stop;
        });
    }

    /// It ended with an error: it goes at once, the notifications say what happened.
    pub fn fail(mut self) {
        let inner = std::mem::take(&mut self.inner);
        if let Some(inner) = inner.upgrade() {
            inner.end(self.id, true);
        }
    }

    fn change(&self, change: impl FnOnce(&mut Running)) {
        if let Some(inner) = self.inner.upgrade() {
            inner.change(self.id, change);
        }
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.end(self.id, false);
        }
    }
}

/// A fraction a plugin reported, as it is drawn: from 0 to 1; not a number is unknown.
pub(crate) fn clamp(fraction: f32) -> Option<f32> {
    (!fraction.is_nan()).then(|| fraction.clamp(0.0, 1.0))
}

/// What a plugin reported, made into the texts of an operation: `progress` with its messages checked.
pub(crate) struct Reported {
    pub(crate) title: Option<OperationText>,
    pub(crate) detail: Option<OperationText>,
    pub(crate) fraction: Option<f32>,
    pub(crate) stoppable: bool,
}

impl Reported {
    pub(crate) fn of(registry: &Registry, plugin: &str, progress: ProgressReport) -> Self {
        let text = |label| OperationText::of_plugin(registry, plugin, label);
        Self {
            title: progress.title.map(text),
            detail: progress.detail.map(text),
            // `f64` of the contract; the bar needs no more.
            fraction: progress
                .fraction
                .and_then(|fraction| clamp(fraction as f32)),
            stoppable: progress.stoppable,
        }
    }
}
