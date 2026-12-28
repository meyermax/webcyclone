//! The settings (UI-6): the default values that plugins contribute, then the file of the user, then
//! the file of the project.
//!
//! [`SettingsStore`] answers from memory. The disk is read and written by tasks of the [`Runtime`], one
//! after another, so the order of changes and repeated reading never mix (AR-4).

use std::{
    collections::BTreeMap,
    mem,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_channel::Receiver;
use futures_lite::future;

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        settings::{Setting, Settings},
        values::Value,
    },
    call::{Call, Calls},
    error::ErrorCode,
    id::ContributionId,
    lock,
    paths::Paths,
    point::ExtensionPoint,
    registry::{Change, Entry, Registry},
    runtime::{self, Runtime},
};

mod diagnostic;
mod document;
mod edit;
mod file;
mod layer;
mod subscription;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
pub(crate) mod watch;

pub use diagnostic::{SettingsDiagnostic, SettingsSeverity};
pub use layer::SettingsLayer;
pub use subscription::{FileChanges, SettingChange, SettingChanges};
pub use watch::WATCH_INTERVAL;

use diagnostic::Problem;
use document::{Contents, same};
use layer::Layer;
use subscription::{FileSubscribers, Subscribers};
use watch::{Stamp, Watched};

/// Whom the person gives their files to: a project says nothing of it, and its value is as if it were not there (SEC-1,
/// docs/decisions/0215).
const OF_THE_PERSON: [&str; 2] = ["editor.files-of-plugins", "editor.typescript-answers"];

/// Whether the value of a layer counts for a setting.
fn counts(layer: SettingsLayer, key: &str) -> bool {
    layer != SettingsLayer::Project || !OF_THE_PERSON.contains(&key)
}

/// How long a [`Call`] of the store waits for the disk.
const DISK_LIMIT: Duration = Duration::from_secs(5);

/// The files of the layers. Without a file the layer is empty and cannot be changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsFiles {
    pub user: Option<PathBuf>,
    pub project: Option<PathBuf>,
}

impl SettingsFiles {
    /// The files of the user and of a project, at their usual places.
    pub fn new(paths: &Paths, project: Option<&Path>) -> Self {
        Self {
            user: Some(paths.settings()),
            project: project.map(Paths::project_settings),
        }
    }
}

/// The current values of the settings in a [`Registry`]. A clone is the same store.
///
/// It is the service `settings` of the host. All methods return at once and may be called on any
/// thread, on the one that draws too.
///
/// The store and the plugins refer to each other through the services of the host: it is freed
/// after the plugins are unregistered.
#[derive(Clone)]
pub struct SettingsStore(Arc<Shared>);

struct Shared {
    calls: Calls,
    runtime: Arc<dyn Runtime>,
    disk_limit: Duration,
    layers: Mutex<Layers>,
    reported: Mutex<Reported>,
    /// Closed when the last operation with the disk that was started ends.
    last_operation: Mutex<Option<Receiver<()>>>,
    file_subscribers: Mutex<FileSubscribers>,
    /// The watch of the files ends: the application is gone.
    stopped: AtomicBool,
    /// Hears of the file of the user written by `set` and `reset`: not by a change of an agent, which says what it
    /// wrote itself (`set_written`). The repository of the configuration takes it as the person's
    /// (docs/decisions/0094).
    heard: Mutex<Option<HearWrites>>,
}

/// Who hears of the writes of the file of the user ([`SettingsStore::hear_user_writes`]).
pub type HearWrites = Arc<dyn Fn(&Path) + Send + Sync>;

/// A check of the values of a setting beyond its kind and its choices ([`SettingsStore::check_values`]): what the
/// declaration of a setting cannot say, such as a range or the fonts of the computer (UI-15). It may run on any
/// thread and with the values under a lock: it is quick and asks nothing of the settings.
pub type ValueCheck = Arc<dyn Fn(&Value) -> Result<(), ValueRefusal> + Send + Sync>;

/// Why a [`ValueCheck`] does not take a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueRefusal {
    /// What is wrong with the value, such as `the size is 200`.
    pub message: String,
    /// What the setting takes, such as `a number from 6 to 72`.
    pub expected: String,
}

/// Only for a moment: what is under this lock answers `get`.
struct Layers {
    /// From the strongest one.
    layers: Vec<Layer>,
    last_change: u64,
    /// The checks of the values of some settings, by their keys.
    checks: BTreeMap<String, ValueCheck>,
}

/// Held while changes are found and sent, so they are sent in the order they happen.
#[derive(Default)]
struct Reported {
    /// The values that are known outside, with the contribution each one belongs to.
    values: BTreeMap<String, (ContributionId, Value)>,
    subscribers: Subscribers,
}

impl SettingsStore {
    /// Until [`SettingsStore::reload`] reads the files for the first time, the settings have their
    /// default values.
    pub fn new(calls: Calls, runtime: Arc<dyn Runtime>, files: SettingsFiles) -> Self {
        Self::with_disk_limit(calls, runtime, files, DISK_LIMIT)
    }

    fn with_disk_limit(
        calls: Calls,
        runtime: Arc<dyn Runtime>,
        files: SettingsFiles,
        disk_limit: Duration,
    ) -> Self {
        let SettingsFiles { user, project } = files;
        let layers = [
            project.map(|file| Layer::new(SettingsLayer::Project, file)),
            user.map(|file| Layer::new(SettingsLayer::User, file)),
        ];
        let mut changes = calls.registry().subscribe();
        let store = Self(Arc::new(Shared {
            calls,
            runtime: runtime.clone(),
            disk_limit,
            layers: Mutex::new(Layers {
                layers: layers.into_iter().flatten().collect(),
                last_change: 0,
                checks: BTreeMap::new(),
            }),
            reported: Mutex::default(),
            last_operation: Mutex::default(),
            file_subscribers: Mutex::default(),
            stopped: AtomicBool::new(false),
            heard: Mutex::default(),
        }));
        let shared = Arc::downgrade(&store.0);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                if let Change::Added { point, .. } | Change::Removed { point, .. } = change
                    && point == ExtensionPoint::Settings
                {
                    shared.report();
                }
            }
        }));
        store
    }

    /// Reads the files, for the first time or again. The call ends when they are read; what is wrong
    /// with them is in [`SettingsStore::diagnostics`] and is not an error of the call.
    ///
    /// A file with an error keeps the values it had before. Without a file the layer is empty.
    pub fn reload(&self) -> Call<()> {
        let mut last_operation = lock(&self.0.last_operation);
        self.start(&mut last_operation, "settings files", |shared| async move {
            let files: Vec<_> = {
                let layers = lock(&shared.layers);
                let layers = layers.layers.iter();
                layers
                    .map(|layer| (layer.layer, layer.file.clone()))
                    .collect()
            };
            for (layer, file) in files {
                // The problem is remembered in the layer.
                let _ = shared.read(layer, &file);
                shared.update(layer, |layer| layer.write_problem = None);
            }
            shared.report();
            lock(&shared.file_subscribers).notify();
            Ok(())
        })
    }

    /// Sets a value in a layer. It has an effect at once; the call ends when it is in the file. If
    /// it cannot be written, the call ends with an error, the value is taken back and
    /// [`SettingsStore::diagnostics`] says why.
    ///
    /// The file is created when there is none. The rest of it, with comments and formatting, stays as
    /// it is.
    pub fn set(
        &self,
        layer: SettingsLayer,
        key: &str,
        value: impl Into<Value>,
    ) -> Result<Call<()>, ApiError> {
        let value = self.checked(key, value.into())?;
        self.change(layer, key, Some(value), None)
    }

    /// [`SettingsStore::set`] that also says what it wrote: the call ends with the text of the file as it was
    /// written, `None` when the file stayed as it was. The repository of the configuration commits exactly these
    /// bytes as the change of an agent, not the file as it is a moment later (docs/decisions/0094).
    pub fn set_written(
        &self,
        layer: SettingsLayer,
        key: &str,
        value: impl Into<Value>,
    ) -> Result<Call<Option<String>>, ApiError> {
        let value = self.checked(key, value.into())?;
        self.change_written(layer, key, Some(value))
    }

    /// [`SettingsStore::reset`] that says what it wrote, as [`SettingsStore::set_written`] does.
    pub fn reset_written(
        &self,
        layer: SettingsLayer,
        key: &str,
    ) -> Result<Call<Option<String>>, ApiError> {
        self.0.find(key)?;
        self.change_written(layer, key, None)
    }

    /// The value, if a setting with the key takes it: its kind and its choices — what `set` checks before anything is
    /// written, for a caller that checks first (`settings.set` of the control API, docs/decisions/0097).
    pub fn check(&self, key: &str, value: Value) -> Result<Value, ApiError> {
        self.checked(key, value)
    }

    /// The value, if a setting with the key takes it.
    fn checked(&self, key: &str, value: Value) -> Result<Value, ApiError> {
        let place = format!("setting {key}");
        let setting = self.0.find(key)?;
        let kind = setting.value.kind;
        if value.kind() != kind {
            return Err(ErrorCode::SettingsWrongKind.error(
                place,
                format!("the value is of the kind {}", value.kind()),
                layer::expected(kind),
                "pass a value of the right kind",
            ));
        }
        if !layer::is_choice(&setting.value, &value) {
            return Err(ErrorCode::SettingsNotAChoice.error(
                place,
                format!("the value is {}", layer::shown(&value)),
                layer::choices(&setting.value),
                "pass one of the choices",
            ));
        }
        // Outside of the lock: the check of a font may look at the fonts of the computer the first time.
        let check = lock(&self.0.layers).checks.get(key).cloned();
        if let Some(Err(refusal)) = check.map(|check| check(&value)) {
            return Err(ErrorCode::SettingsValueRefused.error(
                place,
                refusal.message,
                refusal.expected,
                "pass a value it expects",
            ));
        }
        Ok(value)
    }

    /// Adds a check of the values of a setting, or replaces the one it had (UI-15). A value it refuses is as a value
    /// that is not a choice: `set` refuses it, a file that has it says so in [`SettingsStore::diagnostics`], and the
    /// value of the next layer, or the default, is used. The subscribers hear of a value that changes so, and the
    /// ones of the files are told to look at the diagnostics again.
    pub fn check_values(&self, key: &str, check: ValueCheck) {
        lock(&self.0.layers).checks.insert(key.to_owned(), check);
        self.0.report();
        lock(&self.0.file_subscribers).notify();
    }

    /// Removes the value of a setting from a layer: the next layer or the default counts again (UI-6). It
    /// has an effect at once; the call ends when the line is gone from the file. The rest of the file,
    /// with comments and formatting, stays as it is.
    ///
    /// A setting that the layer does not set is not an error; the file is not touched then.
    pub fn reset(&self, layer: SettingsLayer, key: &str) -> Result<Call<()>, ApiError> {
        self.0.find(key)?;
        self.change(layer, key, None, None)
    }

    /// Tells `hear` the path of the file of the user each time `set` or `reset` wrote it: what a person changes in
    /// the window Settings or with a command. A change of an agent (`set_written`) is not told. `hear` runs on a
    /// thread of the disk and waits for nothing.
    pub fn hear_user_writes(&self, hear: HearWrites) {
        *lock(&self.0.heard) = Some(hear);
    }

    /// [`SettingsStore::change`] whose call ends with the text written.
    fn change_written(
        &self,
        layer: SettingsLayer,
        key: &str,
        value: Option<Value>,
    ) -> Result<Call<Option<String>>, ApiError> {
        let (told, written) = async_channel::bounded(1);
        let call = self.change(layer, key, value, Some(told))?;
        Ok(Call(Box::pin(async move {
            call.0.await?;
            Ok(written.try_recv().ok().flatten())
        })))
    }

    /// Sets or removes a value; `value` has been checked. `told` gets the text written.
    fn change(
        &self,
        layer: SettingsLayer,
        key: &str,
        value: Option<Value>,
        told: Option<async_channel::Sender<Option<String>>>,
    ) -> Result<Call<()>, ApiError> {
        let place = format!("setting {key}");
        // Held until the operation is started: the last change is the last one to be written.
        let mut last_operation = lock(&self.0.last_operation);
        let pending = lock(&self.0.layers).add_pending(layer, key, value.clone());
        let (file, change) = pending.ok_or_else(|| {
            let doing = if value.is_some() { "set" } else { "reset" };
            ErrorCode::SettingsNoFile.error(
                place.clone(),
                format!("there is no settings file of the {layer}"),
                "a layer that has a file",
                format!("{doing} the value in another layer"),
            )
        })?;
        let pending = Pending {
            shared: self.0.clone(),
            layer,
            key: key.to_owned(),
            change,
        };
        let call = self.start(&mut last_operation, &place, move |shared| async move {
            let written = shared.write(layer, &file, &pending.key, value).await?;
            match told {
                Some(told) => {
                    let _ = told.try_send(written);
                }
                None if written.is_some() && layer == SettingsLayer::User => {
                    let hear = lock(&shared.heard).clone();
                    if let Some(hear) = hear {
                        hear(&file);
                    }
                }
                None => {}
            }
            Ok(())
        });
        drop(last_operation);
        self.0.report();
        Ok(call)
    }

    /// The strongest layer that gives the setting its current value; `None` when it has its default.
    pub fn origin(&self, key: &str) -> Result<Option<SettingsLayer>, ApiError> {
        let setting = self.0.find(key)?;
        let layers = lock(&self.0.layers);
        let check = layers.checks.get(key);
        let mut found = layers.layers.iter().filter(|own| counts(own.layer, key));
        let origin = found.find(|layer| layer.value(&setting.value, check).is_some());
        Ok(origin.map(|layer| layer.layer))
    }

    /// The value that a layer itself gives the setting, whatever a stronger one says; `None` when it gives none.
    pub fn value_in(&self, layer: SettingsLayer, key: &str) -> Option<Value> {
        let setting = self.0.find(key).ok()?;
        let layers = lock(&self.0.layers);
        let check = layers.checks.get(key);
        let mut all = layers.layers.iter();
        let own = all.find(|own| own.layer == layer)?;
        own.value(&setting.value, check)
    }

    /// The file of a layer, if it has one.
    pub fn file(&self, layer: SettingsLayer) -> Option<PathBuf> {
        let layers = lock(&self.0.layers);
        let mut layers = layers.layers.iter();
        layers
            .find(|known| known.layer == layer)
            .map(|layer| layer.file.clone())
    }

    /// Reads the files again whenever one of them changes on the disk, from now on and for as long as
    /// the store exists: an edit of a file in an editor counts without a restart. A file with an error
    /// keeps the values it had, as with [`SettingsStore::reload`]; [`SettingsStore::subscribe_files`]
    /// says when to look at the diagnostics.
    ///
    /// Call it once: every call starts another watch.
    pub fn watch(&self, interval: Duration) {
        watch::watch(&self.0, &self.0.runtime, interval);
    }

    /// Ends the watch of [`SettingsStore::watch`]: the application quits, and nobody is there to tell. The
    /// task ends at its next look; the store works as before otherwise.
    pub fn stop_watching(&self) {
        self.0.stopped.store(true, Ordering::Relaxed);
    }

    /// The readings of the files from now on, the ones of [`SettingsStore::reload`] and of the watch: the
    /// diagnostics may be other ones after each. A change that cannot be written says so itself.
    pub fn subscribe_files(&self) -> FileChanges {
        lock(&self.0.file_subscribers).add()
    }

    /// What is wrong with the files, and the keys that no setting has. From the weakest layer to the
    /// strongest one, in the order of lines.
    pub fn diagnostics(&self) -> Vec<SettingsDiagnostic> {
        let settings = self.0.registry().all::<Setting>();
        let settings = settings.iter().map(|entry| &entry.value);
        let settings = settings.map(|setting| (setting.key.as_str(), setting));
        let settings = settings.collect();
        let layers = lock(&self.0.layers);
        let checks = &layers.checks;
        let found = layers.layers.iter().rev();
        found
            .flat_map(|layer| layer.diagnostics(&settings, checks))
            .collect()
    }

    /// The changes of current values from now on.
    pub fn subscribe(&self) -> SettingChanges {
        // The registry may have changed a moment ago: that is not from now on.
        self.0.report();
        lock(&self.0.reported).subscribers.add()
    }

    /// Runs an operation with the disk after the ones that were started before it.
    fn start<F: Future<Output = Result<(), ApiError>> + Send + 'static>(
        &self,
        last_operation: &mut Option<Receiver<()>>,
        place: &str,
        operation: impl FnOnce(Arc<Shared>) -> F + Send + 'static,
    ) -> Call<()> {
        let (result, receiver) = async_channel::bounded(1);
        let (end, ended) = async_channel::bounded::<()>(1);
        let previous = last_operation.replace(ended);
        let shared = self.0.clone();
        // What a method of an agent asked: the plugins told of the values it reads are told by the agent
        // (docs/decisions/0102).
        let for_agent = crate::is_for_agent();
        self.0.runtime.spawn(Box::pin(async move {
            if let Some(previous) = previous {
                // Nothing is ever sent.
                let _ = previous.recv().await;
            }
            let ended = ForAgent {
                for_agent,
                work: std::pin::pin!(operation(shared)),
            }
            .await;
            // The caller may have dropped the other side.
            let _ = result.try_send(ended);
            drop(end);
        }));

        let (runtime, place) = (self.0.runtime.clone(), place.to_owned());
        let limit = self.0.disk_limit;
        Call(Box::pin(async move {
            let ended = async {
                receiver.recv().await.unwrap_or_else(|_| {
                    Err(ErrorCode::CallCancelled.error(
                        place.clone(),
                        "the operation was cancelled before it ended",
                        "a runtime that runs its tasks to the end",
                        "repeat the call; nothing to do if the application is quitting",
                    ))
                })
            };
            let time_is_up = async {
                runtime::sleep(&*runtime, limit).await;
                Err(ErrorCode::CallTimeout.error(
                    place.clone(),
                    format!("the disk did not answer within {} ms", limit.as_millis()),
                    "an answer within the limit",
                    "check the disk with the file; the operation goes on and may still succeed",
                ))
            };
            future::or(ended, time_is_up).await
        }))
    }
}

/// What a write of a file of the settings did: the contents written, the stamp and the text when the file changed.
type Written = (Contents, Option<Stamp>, Option<String>);

/// Polls an operation as the call of an agent when it is one, at every poll: what it tells the plugins is the agent's
/// (docs/decisions/0102).
struct ForAgent<'a, F> {
    for_agent: bool,
    work: std::pin::Pin<&'a mut F>,
}

impl<F: Future> Future for ForAgent<'_, F> {
    type Output = F::Output;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<F::Output> {
        let for_agent = self.for_agent;
        let work = self.work.as_mut();
        match for_agent {
            true => crate::for_agent(|| work.poll(cx)),
            false => work.poll(cx),
        }
    }
}

/// The service `settings` of the host.
impl Settings for SettingsStore {
    fn get(&self, key: String) -> Result<Value, ApiError> {
        let setting = self.0.find(&key)?;
        Ok(lock(&self.0.layers).value(&setting.value))
    }
}

impl Shared {
    fn registry(&self) -> &Registry {
        self.calls.registry()
    }

    fn find(&self, key: &str) -> Result<Arc<Entry<Setting>>, ApiError> {
        self.registry().find(key).ok_or_else(|| {
            let settings = self.registry().all::<Setting>();
            let keys = settings.iter().map(|entry| entry.value.key.as_str());
            let near = crate::nearest::nearest(key, keys, 3);
            ErrorCode::SettingsUnknown.error(
                format!("setting {key}"),
                "there is no such setting",
                "the key of a registered setting",
                format!(
                    "correct the key; {}. A setting of a plugin that is turned off or waits for permissions is not \
                     there until the plugin is registered",
                    crate::nearest::the_nearest(&near)
                ),
            )
        })
    }

    /// The current values of all settings.
    fn values(&self) -> BTreeMap<String, (ContributionId, Value)> {
        let settings = self.registry().all::<Setting>();
        let layers = lock(&self.layers);
        let values = settings.iter().map(|entry| {
            let value = layers.value(&entry.value);
            (entry.value.key.clone(), (entry.id, value))
        });
        values.collect()
    }

    /// Finds the values that are not what is known outside and tells the subscribers and the plugins.
    fn report(&self) {
        let mut reported = lock(&self.reported);
        let values = self.values();
        let before = mem::replace(&mut reported.values, values.clone());

        for key in before.keys().filter(|key| !values.contains_key(*key)) {
            reported.subscribers.notify(&SettingChange {
                key: key.clone(),
                value: None,
            });
        }
        for (key, (id, value)) in values {
            let before = before.get(&key);
            if before.is_none_or(|(_, before)| !same(before, &value)) {
                reported.subscribers.notify(&SettingChange {
                    key: key.clone(),
                    value: Some(value.clone()),
                });
            }
            let is_new_to_owner = match before {
                Some((before_id, before)) if *before_id == id => !same(before, &value),
                // All the plugin knows about a setting it has just contributed is the default.
                _ => self
                    .registry()
                    .get::<Setting>(id)
                    .is_some_and(|entry| !same(&entry.value.default, &value)),
            };
            // To the plugin this value was found for: the setting may belong to another one by now.
            if is_new_to_owner && let Some(call) = self.calls.contributed_setting_changed(id, value)
            {
                call.detach();
            }
        }
    }

    /// Runs the part of an operation that reads a file. The problem is also remembered in the layer.
    fn read(&self, layer: SettingsLayer, file: &Path) -> Result<String, Problem> {
        // Before the text: a change while it is read is seen by the next look of the watch.
        let stamp = Stamp::of(file);
        let text = file::read(file).map(Option::unwrap_or_default);
        match text.and_then(|text| Ok((Contents::parse(&text)?, text))) {
            Ok((contents, text)) => {
                self.update(layer, |layer| {
                    layer.contents = contents;
                    layer.read_problem = None;
                    layer.stamp = Some(stamp);
                });
                Ok(text)
            }
            Err(problem) => {
                self.update(layer, |layer| {
                    layer.read_problem = Some(problem.clone());
                    layer.stamp = Some(stamp);
                });
                Err(problem)
            }
        }
    }

    /// Runs the operation that sets a value in a file. The file is read again: it may have been
    /// changed elsewhere, and that must not be lost. Returns the text written, `None` when the file stayed as it
    /// was. Tried once: the value that is not written is taken back at once, and the person sets it again
    /// (docs/decisions/0047, 0114).
    fn write(
        self: &Arc<Self>,
        layer: SettingsLayer,
        file: &Path,
        key: &str,
        value: Option<Value>,
    ) -> impl Future<Output = Result<Option<String>, ApiError>> + Send + use<> {
        let place = match layer {
            SettingsLayer::User => crate::writes::Place::Data,
            SettingsLayer::Project => crate::writes::Place::Project,
        };
        let (shared, target, setting) = (self.clone(), file.to_owned(), key.to_owned());
        let written = crate::writes::write(
            file,
            place,
            crate::writes::Kind::Change,
            crate::writes::Patience::Once,
            None,
            move || shared.write_now(layer, &target, &setting, value.as_ref(), place),
        );
        let (shared, file, key) = (self.clone(), file.to_owned(), key.to_owned());
        async move {
            let written = match written.await {
                // A file that cannot be read says so in its layer already: it is not written over.
                Ok(Err(unread)) => {
                    return Err(unread.in_file(SettingsSeverity::Error, layer, &file).error);
                }
                Ok(Ok(written)) => written,
                Err(error) => Err(file::unwritten(&error)),
            };
            shared.written(layer, &file, &key, written)
        }
    }

    /// One try of [`Self::write`]: read, edit, write. `Ok(Err(_))`: the file cannot be read.
    fn write_now(
        &self,
        layer: SettingsLayer,
        file: &Path,
        key: &str,
        value: Option<&Value>,
        place: crate::writes::Place,
    ) -> std::io::Result<Result<Result<Written, Problem>, Problem>> {
        let text = match self.read(layer, file) {
            Ok(text) => text,
            Err(problem) => return Ok(Err(problem)),
        };
        let edited = match value {
            Some(value) => edit::set(&text, key, value),
            None => edit::remove(&text, key),
        };
        let edited = match edited {
            Ok(edited) => edited,
            Err(problem) => return Ok(Ok(Err(problem))),
        };
        let is_changed = edited != text;
        if is_changed {
            file::replace(file, &edited, place)?;
        }
        Ok(Ok(Contents::parse(&edited).map(|contents| {
            (
                contents,
                is_changed.then(|| Stamp::of(file)),
                is_changed.then_some(edited),
            )
        })))
    }

    /// What a write did, in the layer.
    fn written(
        &self,
        layer: SettingsLayer,
        file: &Path,
        key: &str,
        written: Result<Written, Problem>,
    ) -> Result<Option<String>, ApiError> {
        let error = |problem: Problem| problem.in_file(SettingsSeverity::Error, layer, file).error;
        match written {
            Ok((contents, stamp, edited)) => {
                self.update(layer, |layer| {
                    layer.contents = contents;
                    layer.write_problem = None;
                    // What the application wrote itself is not a change to read again.
                    layer.stamp = stamp.or(layer.stamp);
                });
                Ok(edited)
            }
            Err(problem) => {
                let key = Some(key.to_owned());
                let problem = Problem { key, ..problem };
                self.update(layer, |layer| layer.write_problem = Some(problem.clone()));
                Err(error(problem))
            }
        }
    }

    fn update(&self, layer: SettingsLayer, update: impl FnOnce(&mut Layer)) {
        let mut layers = lock(&self.layers);
        if let Some(layer) = layers.of(layer) {
            update(layer);
        }
    }
}

impl Watched for Shared {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn has_changed(&self) -> bool {
        let files: Vec<_> = {
            let layers = lock(&self.layers);
            let layers = layers.layers.iter();
            let read = layers.filter_map(|layer| Some((layer.file.clone(), layer.stamp?)));
            read.collect()
        };
        // Not under the lock: the system may take its time.
        files.iter().any(|(file, stamp)| Stamp::of(file) != *stamp)
    }

    fn reload(self: Arc<Self>) -> BoxFuture<'static, ()> {
        let reading = SettingsStore(self).reload();
        // What is wrong with the files is in the diagnostics.
        Box::pin(async move { drop(reading.await) })
    }
}

/// A value that is being written. However the operation ends, then it is the file that counts.
struct Pending {
    shared: Arc<Shared>,
    layer: SettingsLayer,
    key: String,
    change: u64,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.shared.update(self.layer, |layer| {
            // A later change of the same setting is still to be written.
            let last = layer.pending.get(&self.key);
            if last.is_some_and(|(last, _)| *last == self.change) {
                layer.pending.remove(&self.key);
            }
        });
        self.shared.report();
    }
}

impl Layers {
    fn of(&mut self, layer: SettingsLayer) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|known| known.layer == layer)
    }

    /// The current value: from the strongest layer that has one, else the default.
    fn value(&self, setting: &Setting) -> Value {
        let check = self.checks.get(&setting.key);
        let layers = self.layers.iter();
        let mut layers = layers.filter(|own| counts(own.layer, &setting.key));
        let value = layers.find_map(|layer| layer.value(setting, check));
        value.unwrap_or_else(|| setting.default.clone())
    }

    /// Puts a value over the contents of the file while it is being written. The result is the file
    /// and the number of the change.
    fn add_pending(
        &mut self,
        layer: SettingsLayer,
        key: &str,
        value: Option<Value>,
    ) -> Option<(PathBuf, u64)> {
        let change = self.last_change + 1;
        let layer = self.of(layer)?;
        layer.pending.insert(key.to_owned(), (change, value));
        let file = layer.file.clone();
        self.last_change = change;
        Some((file, change))
    }
}
