//! The keymap of the application and its changes.

use std::{
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use async_channel::{Receiver, Sender};

use super::{
    Keymap, Keys, Scheme, Trial,
    edit::{self, Edit, NewBinding},
    file::{self, KeymapFile, ParsedFile},
    resolve::{self, Layers, default_keymap},
};
use crate::{
    api::{BoxFuture, commands::Command, errors::ApiError, keymap::Platform},
    call::Call,
    condition::Condition,
    error::ErrorCode,
    lock,
    point::ExtensionPoint,
    registry::{Change, Registry},
    runtime::Runtime,
    settings::watch::{self, Stamp, Watched},
};

/// Keeps the [`Keymap`] in step with the registry and with the keymap file of the user. A clone is
/// the same store.
///
/// All methods return at once and may be called on the thread that draws: the file is read and the
/// bindings are resolved by tasks of the [`Runtime`] (AR-4).
#[derive(Clone)]
pub struct KeymapStore(Arc<Inner>);

struct Inner {
    registry: Registry,
    runtime: Arc<dyn Runtime>,
    platform: Platform,
    default: KeymapFile,
    /// A defect of the application.
    default_errors: Vec<ApiError>,
    /// The ready keymap that the person chose, and its bindings.
    scheme: Mutex<(Scheme, KeymapFile)>,
    user_path: Option<PathBuf>,
    user: Mutex<User>,
    /// Held while a keymap is resolved, so the last one to finish has seen the last change.
    resolving: Mutex<()>,
    keymap: Mutex<Arc<Keymap>>,
    subscribers: Mutex<Vec<Sender<()>>>,
    /// The watch of the file ends: the application is gone.
    stopped: AtomicBool,
}

/// What is known about the file of the user.
#[derive(Default)]
struct User {
    /// The bindings in force. `None` until something could be read.
    file: Option<KeymapFile>,
    /// What is wrong with the file as it is now.
    errors: Vec<ApiError>,
    /// The number of the last reading that was started and of the last one that was used.
    started: u64,
    used: u64,
    /// What the file was when the last reading that was used began. `None` before that.
    stamp: Option<Stamp>,
}

impl KeymapStore {
    /// The keymap without the file of the user: [`reload`](Self::reload) reads it. The file does not
    /// have to exist; without a place for it the user has no bindings.
    pub fn new(
        registry: Registry,
        runtime: Arc<dyn Runtime>,
        platform: Platform,
        user_file: Option<PathBuf>,
    ) -> Self {
        let mut changes = registry.subscribe();
        let default = default_keymap(platform);
        let store = Self(Arc::new(Inner {
            registry,
            runtime,
            platform,
            default: default.file.unwrap_or_default(),
            default_errors: default.errors,
            scheme: Mutex::default(),
            user_path: user_file,
            user: Mutex::default(),
            resolving: Mutex::default(),
            keymap: Mutex::default(),
            subscribers: Mutex::default(),
            stopped: AtomicBool::new(false),
        }));
        store.0.update();

        let inner = Arc::downgrade(&store.0);
        store.0.runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let mut is_ours = concerns_keymap(&change);
                // A plugin comes with many contributions: one keymap for all of them.
                while let Some(change) = changes.try_next() {
                    is_ours |= concerns_keymap(&change);
                }
                let Some(inner) = inner.upgrade() else {
                    return;
                };
                if is_ours {
                    inner.update();
                }
            }
        }));
        store
    }

    /// Puts a ready keymap over the default one (UI-134), in the background.
    pub fn choose(&self, scheme: Scheme) {
        {
            let mut chosen = lock(&self.0.scheme);
            if chosen.0 == scheme {
                return;
            }
            *chosen = (scheme, scheme.file().file.unwrap_or_default());
        }
        let inner = self.0.clone();
        self.0
            .runtime
            .spawn(Box::pin(async move { inner.update() }));
    }

    /// The bindings in force.
    pub fn keymap(&self) -> Arc<Keymap> {
        lock(&self.0.keymap).clone()
    }

    /// Reads the file of the user again, in the background. The future says when the keymap is
    /// updated and what is wrong with the file; the reading does not need it.
    ///
    /// A file with errors does not replace the bindings that are in force. If there are none yet
    /// because the file had errors from the start, its entries without errors are used.
    pub fn reload(&self) -> Reload {
        let number = {
            let mut user = lock(&self.0.user);
            user.started += 1;
            user.started
        };
        let (sender, receiver) = async_channel::bounded(1);
        let inner = self.0.clone();
        self.0.runtime.spawn(Box::pin(async move {
            let (parsed, stamp) = match &inner.user_path {
                // Before the text: a change while it is read is seen by the next look of the watch.
                Some(path) => {
                    let stamp = Stamp::of(path);
                    (read(path), Some(stamp))
                }
                None => (no_bindings(), None),
            };
            let result = match parsed.errors.as_slice() {
                [] => Ok(()),
                errors => Err(errors.to_vec()),
            };
            if inner.use_file(number, parsed, stamp) {
                inner.update();
            }
            // The caller may have dropped the other side.
            let _ = sender.try_send(result);
        }));
        let place = self.0.user_file();
        Reload(Box::pin(async move {
            receiver.recv().await.unwrap_or_else(|_| {
                Err(vec![ErrorCode::CallCancelled.error(
                    format!("file {place}"),
                    "the reading was cancelled before it ended",
                    "a runtime that runs its tasks to the end",
                    "repeat it; nothing to do if the application is quitting",
                )])
            })
        }))
    }

    /// The keymap file of the user, if there is a place for it.
    pub fn user_file(&self) -> Option<&Path> {
        self.0.user_path.as_deref()
    }

    /// Reads the file of the user again whenever it changes on the disk, from now on and for as long as
    /// the store exists: an edit in an editor counts without a restart (UI-1). A file with errors keeps
    /// the bindings in force, as with [`KeymapStore::reload`]; its errors are in [`Keymap::problems`],
    /// and [`KeymapStore::subscribe`] tells about them.
    ///
    /// Call it once: every call starts another watch.
    pub fn watch(&self, interval: Duration) {
        watch::watch(&self.0, &self.0.runtime, interval);
    }

    /// Ends the watch of [`KeymapStore::watch`]: the application quits, and nobody is there to tell. The
    /// task ends at its next look; the store works as before otherwise.
    pub fn stop_watching(&self) {
        self.0.stopped.store(true, Ordering::Relaxed);
    }

    /// Adds `binding` to the keymap file of the user, the rest of the file as it is (AG-3, docs/decisions/0097): an
    /// entry `[[bindings]]` at its end. The call ends with the text written, when the keymap has it in force; a file
    /// with errors is not changed. The change of an agent of the control API: the repository of the configuration
    /// commits exactly this text.
    pub fn bind_written(&self, binding: NewBinding) -> Result<Call<String>, ApiError> {
        self.edit_written(Edit::Bind(binding))
    }

    /// Takes `keys` away from `command` in the keymap file of the user: its bindings of the user are taken out, and a
    /// binding of the default keymap or of a plugin in force is taken away by an entry `[[unbind]]`. Keys that do not
    /// run the command are `keymap.invalid-keys`. The call ends with the text written, as [`KeymapStore::bind_written`].
    pub fn unbind_written(&self, command: &str, keys: &Keys) -> Result<Call<String>, ApiError> {
        self.edit_written(unbind(&self.keymap(), command, keys))
    }

    /// What `keys` would do for `command`, bound in the file of the user (U15): nothing is written.
    pub fn trial(&self, command: &str, keys: &Keys) -> Trial {
        let commands = self.0.registry.all::<Command>().into_iter();
        let mut commands = commands.filter(|entry| entry.value.id == command);
        let condition = commands.next().and_then(|entry| {
            let condition = entry.value.condition.as_deref()?;
            Condition::parse(condition).ok()
        });
        self.keymap()
            .trial(command, keys, condition, self.0.platform)
    }

    /// Binds `keys` to `command` in the keymap file of the user, where its bindings of the lower layers work, and takes
    /// them away from the commands of `from`, all with one write (U15). Keys of a lower layer that the file took away
    /// from the command are given back instead of bound again.
    pub fn assign_written(
        &self,
        command: &str,
        keys: &Keys,
        from: &[(String, Keys)],
    ) -> Result<Call<String>, ApiError> {
        let keymap = self.keymap();
        let mut edits: Vec<Edit> = from
            .iter()
            .map(|(command, keys)| unbind(&keymap, command, keys))
            .collect();
        let loses = self.trial(command, keys).loses;
        let is_free = loses.iter().all(|other| {
            from.iter()
                .any(|(command, keys)| *command == other.command && *keys == other.keys)
        });
        let (command, keys) = (command.to_owned(), keys.clone());
        edits.push(if is_free && keymap.is_below(&command, &keys) {
            Edit::GiveBack { command, keys }
        } else {
            let context = keymap.context_of(&command);
            Edit::Bind(NewBinding {
                context: context.map(|context| context.to_string()),
                command,
                keys,
                platforms: Vec::new(),
            })
        });
        self.edit_written(Edit::All(edits))
    }

    /// Takes everything the keymap file of the user says of `command` out of it: the default keymap and the plugins bind
    /// it again (U15).
    pub fn reset_written(&self, command: &str) -> Result<Call<String>, ApiError> {
        let command = command.to_owned();
        self.edit_written(Edit::Reset { command })
    }

    /// Whether the keymap file of the user says something of `command`.
    pub fn is_changed(&self, command: &str) -> bool {
        let user = lock(&self.0.user);
        user.file.as_ref().is_some_and(|file| {
            file.bindings.iter().any(|entry| entry.command == command)
                || file.unbind.iter().any(|entry| entry.command == command)
        })
    }

    fn edit_written(&self, edit: Edit) -> Result<Call<String>, ApiError> {
        let Some(path) = self.0.user_path.clone() else {
            return Err(ErrorCode::PathsNoConfigDirectory.error(
                "the keymap file of the user",
                "there is no place for the files of the user",
                "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
                "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
            ));
        };
        let number = {
            let mut user = lock(&self.0.user);
            user.started += 1;
            user.started
        };
        let (sender, receiver) = async_channel::bounded(1);
        let inner = self.0.clone();
        self.0.runtime.spawn(Box::pin(async move {
            let name = path.display().to_string();
            // Read, edit and written whole, tried once: the key that is not written stays as it was, and the person
            // changes it again (docs/decisions/0114).
            let (file, named) = (path.clone(), name.clone());
            let written = crate::writes::write(
                &path,
                crate::writes::Place::Data,
                crate::writes::Kind::Change,
                crate::writes::Patience::Once,
                None,
                move || write_edited(&file, &named, &edit),
            );
            let written = match written.await {
                Ok(written) => written,
                Err(error) => Err(unwritable(&name, &error)),
            };
            if let Ok(text) = &written {
                // In force at once, before the call ends: the watch would see it a moment later.
                let stamp = Stamp::of(&path);
                if inner.use_file(number, file::parse(text, &name), Some(stamp)) {
                    inner.update();
                }
            }
            let _ = sender.try_send(written);
        }));
        let place = self.0.user_file();
        Ok(Call(Box::pin(async move {
            receiver.recv().await.unwrap_or_else(|_| {
                Err(ErrorCode::CallCancelled.error(
                    format!("file {place}"),
                    "the change was cancelled before it ended",
                    "a runtime that runs its tasks to the end",
                    "repeat it; nothing to do if the application is quitting",
                ))
            })
        })))
    }

    /// The changes of the keymap from now on.
    pub fn subscribe(&self) -> KeymapChanges {
        let (sender, receiver) = async_channel::bounded(1);
        let mut subscribers = lock(&self.0.subscribers);
        // Subscriptions come and go while nothing changes.
        subscribers.retain(|subscriber| !subscriber.is_closed());
        subscribers.push(sender);
        KeymapChanges(receiver)
    }
}

/// The edit that takes keys away from a command: an entry `[[unbind]]` when a lower layer binds them in force.
fn unbind(keymap: &Keymap, command: &str, keys: &Keys) -> Edit {
    let lower = keymap.bindings().iter().any(|binding| {
        binding.command == command
            && binding.keys == *keys
            && !matches!(binding.source, super::Source::User { .. })
    });
    Edit::Unbind {
        command: command.to_owned(),
        keys: keys.clone(),
        lower,
    }
}

impl Inner {
    fn user_file(&self) -> String {
        let path = self.user_path.as_ref();
        path.map_or_else(String::new, |path| path.display().to_string())
    }

    /// Whether something about the file changed.
    fn use_file(&self, number: u64, parsed: ParsedFile, stamp: Option<Stamp>) -> bool {
        let mut user = lock(&self.user);
        if number < user.used {
            return false; // a later reading was faster
        }
        user.used = number;
        user.stamp = stamp;
        let ParsedFile { file, errors } = parsed;
        if let Some(file) = file
            && (errors.is_empty() || user.file.is_none())
        {
            user.file = Some(file);
        }
        user.errors = errors;
        true
    }

    fn update(&self) {
        let _resolving = lock(&self.resolving);
        let (user, errors) = {
            let user = lock(&self.user);
            (user.file.clone().unwrap_or_default(), user.errors.clone())
        };
        let scheme = lock(&self.scheme).1.clone();
        let layers = Layers {
            platform: self.platform,
            default: &self.default,
            scheme: &scheme,
            user: &user,
            user_file: &self.user_file(),
        };
        let mut keymap = resolve::resolve(&layers, &self.registry);
        let file_errors = self.default_errors.iter().cloned().chain(errors);
        keymap.problems.splice(0..0, file_errors);

        let mut current = lock(&self.keymap);
        if **current == keymap {
            return;
        }
        *current = Arc::new(keymap);
        drop(current);
        // A full channel means that the subscriber has not looked yet.
        lock(&self.subscribers).retain(|subscriber| {
            !matches!(
                subscriber.try_send(()),
                Err(async_channel::TrySendError::Closed(()))
            )
        });
    }
}

impl Watched for Inner {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn has_changed(&self) -> bool {
        let (Some(path), Some(stamp)) = (&self.user_path, lock(&self.user).stamp) else {
            return false;
        };
        // Not under the lock: the system may take its time.
        Stamp::of(path) != stamp
    }

    fn reload(self: Arc<Self>) -> BoxFuture<'static, ()> {
        let reading = KeymapStore(self).reload();
        // The errors are among the problems of the keymap.
        Box::pin(async move { drop(reading.await) })
    }
}

fn concerns_keymap(change: &Change) -> bool {
    match change {
        Change::Added { point, .. } | Change::Removed { point, .. } => {
            matches!(
                point,
                ExtensionPoint::Commands | ExtensionPoint::KeyBindings
            )
        }
        Change::PluginRegistered(_) | Change::PluginUnregistered(_) => false,
    }
}

/// A file that does not exist has no bindings.
fn read(path: &Path) -> ParsedFile {
    let name = path.display().to_string();
    match std::fs::read_to_string(path) {
        Ok(text) => file::parse(&text, &name),
        Err(error) if error.kind() == io::ErrorKind::NotFound => no_bindings(),
        Err(error) => ParsedFile {
            file: None,
            errors: vec![ErrorCode::KeymapUnreadableFile.error(
                format!("file {name}"),
                format!("cannot read the file: {error}"),
                "a readable text file in UTF-8, or no file",
                "correct the file or its permissions",
            )],
        },
    }
}

fn no_bindings() -> ParsedFile {
    ParsedFile {
        file: Some(KeymapFile::default()),
        errors: Vec::new(),
    }
}

/// A reading of the keymap file that was started. `Err` has all the errors of the file.
pub struct Reload(BoxFuture<'static, Result<(), Vec<ApiError>>>);

impl Reload {
    /// Lets the reading run without waiting for it. Its errors are in [`Keymap::problems`].
    pub fn detach(self) {}
}

impl Future for Reload {
    type Output = Result<(), Vec<ApiError>>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0.as_mut().poll(cx)
    }
}

/// The changes since [`KeymapStore::subscribe`]. Dropping it ends the subscription.
#[derive(Debug)]
pub struct KeymapChanges(Receiver<()>);

impl KeymapChanges {
    /// Waits until the keymap is another one than at the last call. `None` when the store is gone.
    pub async fn next(&mut self) -> Option<()> {
        self.0.recv().await.ok()
    }
}

#[cfg(test)]
mod tests;

/// Reads the keymap file of the user, changes its text and writes it whole: the text written. Waits for the disk. One
/// try: the error of the disk carries why it failed.
fn write_edited(path: &Path, name: &str, edit: &Edit) -> io::Result<Result<String, ApiError>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Ok(Err(ErrorCode::KeymapUnreadableFile.error(
                format!("file {name}"),
                format!("cannot read the file: {error}"),
                "a readable text file in UTF-8, or no file",
                "correct the file or its permissions",
            )));
        }
    };
    let edited = match edit::edited(&text, name, edit) {
        Ok(edited) => edited,
        Err(error) => return Ok(Err(error)),
    };
    let partial = path.with_extension(format!("toml.{}", std::process::id()));
    crate::paths::write_whole(path, &partial, edited.as_bytes())?;
    Ok(Ok(edited))
}

/// What the person does about a keymap file that was not written (docs/decisions/0047, 0114).
fn unwritable(name: &str, error: &io::Error) -> ApiError {
    use crate::writes::Failure;
    let fix = match Failure::found_in(error).unwrap_or(Failure::Other) {
        Failure::NoRoom => "make room on the disk, then change the key again".to_owned(),
        Failure::RefusedToProcess => crate::writes::refused_once_fix(
            "change the key again in a minute",
            "quit WebCyclone, start it again and change the key again",
        ),
        Failure::ReadOnlyDisk | Failure::NotPermitted | Failure::Other => {
            "correct the permissions of the file and of its directory".to_owned()
        }
    };
    ErrorCode::KeymapUnwritableFile.error(
        format!("file {name}"),
        format!("cannot write the file: {error}"),
        "a keymap file WebCyclone may write",
        fix,
    )
}
