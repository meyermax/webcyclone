//! The secrets of the plugins (PL-14, `secrets`, docs/decisions/0068, 0073): a plugin keeps its own tokens in
//! the keychain of the system, never in a file of the plugin, of the settings or of the project.
//!
//! - One service of the keychain a plugin, `WebCyclone plugin <id>`, the name of the secret as the account: what
//!   Keychain Access shows to people. The plugin names only the secret; the core puts its id in
//!   ([`SecretService::of`]), so a plugin reaches no secret of another one.
//! - The calls of the keychain may wait for the user: the system may show its window and ask for the password
//!   of the keychain. They run on a thread of their own, one after another, and the plugin waits at an `await`
//!   for at most [`CALL_LIMIT`], not the 5 s of a command (AR-4).
//! - The seam for the tests is the store of `keyring-core`: the product gives the keychain of macOS
//!   ([`SecretService::of_the_system`]), the tests the store in memory (`keyring_core::mock`). A build of tests
//!   — the unit tests of this crate (`cfg(test)`) and every crate that turns the feature `testing` on — never
//!   calls the keychain: the tests do not touch the keychain of the user (decision 0068). Other systems: an
//!   error that says the build has no keychain.

use std::{
    sync::{Arc, LazyLock, OnceLock, mpsc},
    time::Duration,
};

use keyring_core::{CredentialStore, Entry, Error as StoreError};

use crate::{
    api::{BoxFuture, errors::ApiError, secrets::Secrets},
    error::ErrorCode,
    runtime::Runtime,
};

/// The longest name of a secret, in bytes.
pub const NAME_LIMIT: usize = 128;
/// The largest secret: a token, a key, a password; not a file.
pub const VALUE_LIMIT: usize = 16 * 1024;
/// How long a call may wait for the keychain: the system may ask the user for the password of the keychain.
pub const CALL_LIMIT: Duration = Duration::from_secs(120);

/// The keychain of the process. A clone is the same.
#[derive(Clone)]
pub struct SecretService {
    inner: Arc<Inner>,
}

struct Inner {
    /// The store, or why there is none.
    store: Result<Arc<CredentialStore>, &'static str>,
    /// The thread of the calls, started by the first one.
    jobs: OnceLock<Option<mpsc::Sender<Job>>>,
    /// The calls run in the task of the caller: for a store in memory, which never waits, in the tests on the
    /// executor of GPUI, which a thread of the system must not wake.
    inline: bool,
}

struct Job {
    service: String,
    name: String,
    action: Action,
    answer: async_channel::Sender<Result<Option<String>, ApiError>>,
}

enum Action {
    Get,
    Set(String),
    Delete,
}

impl SecretService {
    /// The secrets in `store`, called on a thread of their own.
    pub fn new(store: Arc<CredentialStore>) -> Self {
        Self::with(Ok(store), false)
    }

    /// The secrets in a store that never waits, such as the one in memory of the tests, called in the task of
    /// the caller.
    pub fn in_the_caller(store: Arc<CredentialStore>) -> Self {
        Self::with(Ok(store), true)
    }

    fn with(store: Result<Arc<CredentialStore>, &'static str>, inline: bool) -> Self {
        Self {
            inner: Arc::new(Inner {
                store,
                jobs: OnceLock::new(),
                inline,
            }),
        }
    }

    /// The keychain of the user, one for the process. Nothing is asked of it until a plugin calls.
    pub fn of_the_system() -> Self {
        static SYSTEM: LazyLock<SecretService> =
            LazyLock::new(|| SecretService::with(system_store(), false));
        SYSTEM.clone()
    }

    /// The service as `plugin` calls it: its secrets and no other; a call waits for at most [`CALL_LIMIT`] of
    /// `runtime`.
    pub fn of(&self, plugin: &str, runtime: Arc<dyn Runtime>) -> PluginSecrets {
        self.of_placed(plugin, None, runtime)
    }

    /// The same for the plugin of the project at `project` (its real root): the service of the keychain names the
    /// project too, apart from a plugin of another project with the same id (docs/decisions/0084).
    pub fn of_placed(
        &self,
        plugin: &str,
        project: Option<&std::path::Path>,
        runtime: Arc<dyn Runtime>,
    ) -> PluginSecrets {
        PluginSecrets {
            plugin: plugin.to_owned(),
            keychain: match project {
                None => keychain_service(plugin),
                Some(project) => keychain_service_of_project(plugin, project),
            },
            service: self.clone(),
            runtime,
        }
    }

    fn jobs(&self) -> Option<&mpsc::Sender<Job>> {
        let store = self.inner.store.as_ref().ok()?.clone();
        let jobs = self.inner.jobs.get_or_init(move || {
            let (jobs, received) = mpsc::channel::<Job>();
            let thread = std::thread::Builder::new().name("secrets".into());
            let serving = thread.spawn(move || {
                while let Ok(job) = received.recv() {
                    let answer = run(&store, &job);
                    let _ = job.answer.try_send(answer);
                }
            });
            serving.ok().map(|_| jobs)
        });
        jobs.as_ref()
    }
}

/// The name of the service of the keychain of a plugin.
pub fn keychain_service(plugin: &str) -> String {
    format!("WebCyclone plugin {plugin}")
}

/// The name of the service of the keychain of the plugin of a project (docs/decisions/0084).
pub fn keychain_service_of_project(plugin: &str, project: &std::path::Path) -> String {
    format!(
        "WebCyclone plugin {plugin} of the project {}",
        project.display()
    )
}

#[cfg(all(target_os = "macos", not(any(test, feature = "testing"))))]
fn system_store() -> Result<Arc<CredentialStore>, &'static str> {
    // Makes no call of the keychain: an entry does, when a plugin asks.
    match apple_native_keyring_store::keychain::Store::new() {
        Ok(store) => Ok(store),
        Err(_) => Err("the keychain of the system cannot be opened"),
    }
}

/// The tests never reach the keychain of the user (decision 0068); the store of the system still builds.
#[cfg(all(target_os = "macos", any(test, feature = "testing")))]
fn system_store() -> Result<Arc<CredentialStore>, &'static str> {
    use apple_native_keyring_store as _;
    Err("a build for the tests does not use the keychain of the system")
}

#[cfg(not(target_os = "macos"))]
fn system_store() -> Result<Arc<CredentialStore>, &'static str> {
    Err("this build of WebCyclone keeps secrets in the keychain of macOS only")
}

/// One call of the keychain, on its thread.
fn run(store: &Arc<CredentialStore>, job: &Job) -> Result<Option<String>, ApiError> {
    let place = format!("{}, secret {}", job.service, job.name);
    let entry = Entry::new_in_store(store, &job.service, &job.name)
        .map_err(|error| failed(&place, &error))?;
    match &job.action {
        Action::Get => match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(StoreError::NoEntry) => Ok(None),
            Err(error) => Err(failed(&place, &error)),
        },
        Action::Set(value) => entry
            .set_password(value)
            .map(|()| None)
            .map_err(|error| failed(&place, &error)),
        Action::Delete => match entry.delete_credential() {
            Ok(()) | Err(StoreError::NoEntry) => Ok(None),
            Err(error) => Err(failed(&place, &error)),
        },
    }
}

fn failed(place: &str, error: &StoreError) -> ApiError {
    match error {
        StoreError::NoStorageAccess(_) => ErrorCode::SecretsNoAccess.error(
            place,
            format!("the keychain refused: {error}"),
            "a keychain that is unlocked and lets WebCyclone in",
            "unlock the keychain, and allow WebCyclone when the system asks",
        ),
        _ => ErrorCode::SecretsFailed.error(
            place,
            format!("the keychain failed: {error}"),
            "a keychain that works",
            "check the keychain in Keychain Access, then try again",
        ),
    }
}

/// The secrets of one plugin: what `secrets` is for it.
pub struct PluginSecrets {
    plugin: String,
    /// The service of the keychain: [`keychain_service`] or [`keychain_service_of_project`].
    keychain: String,
    service: SecretService,
    runtime: Arc<dyn Runtime>,
}

impl PluginSecrets {
    fn call(
        &self,
        name: String,
        action: Action,
    ) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        let place = format!("plugin {}, secret {}", self.plugin, name.escape_debug());
        if name.is_empty() || name.len() > NAME_LIMIT || name.chars().any(char::is_control) {
            let error = ErrorCode::SecretsInvalidName.error(
                place,
                format!("the name has {} bytes or a control character", name.len()),
                format!("1 to {NAME_LIMIT} bytes without control characters"),
                "use a shorter name without control characters",
            );
            return Box::pin(async { Err(error) });
        }
        if let Action::Set(value) = &action
            && value.len() > VALUE_LIMIT
        {
            let error = ErrorCode::SecretsTooBig.error(
                place,
                format!("the secret has {} bytes", value.len()),
                format!("at most {VALUE_LIMIT} bytes"),
                "keep a file of the plugin in its own place and only its key here",
            );
            return Box::pin(async { Err(error) });
        }
        if self.service.inner.inline
            && let Ok(store) = &self.service.inner.store
        {
            let (answer, _) = async_channel::bounded(1);
            let job = Job {
                service: self.keychain.clone(),
                name,
                action,
                answer,
            };
            let done = run(store, &job);
            return Box::pin(async move { done });
        }
        let Some(jobs) = self.service.jobs() else {
            let why = self.service.inner.store.as_ref().err().copied();
            let why = why.unwrap_or("there is no thread for the calls of the keychain");
            let error = ErrorCode::SecretsUnsupported.error(
                place,
                format!("this build of WebCyclone keeps no secrets: {why}"),
                "a build of WebCyclone for macOS",
                "keep the secret where the user gives it to the plugin each time",
            );
            return Box::pin(async { Err(error) });
        };
        let (answer, answered) = async_channel::bounded(1);
        let job = Job {
            service: self.keychain.clone(),
            name,
            action,
            answer,
        };
        let sent = jobs.send(job);
        let timer = self.runtime.timer(CALL_LIMIT);
        Box::pin(async move {
            if sent.is_err() {
                return Err(ErrorCode::SecretsFailed.error(
                    place,
                    "the thread of the calls of the keychain has ended",
                    "a thread for the calls of the keychain",
                    "start WebCyclone again",
                ));
            }
            let answered = async { answered.recv().await.ok() };
            let late = async {
                timer.await;
                None
            };
            match futures_lite::future::or(answered, late).await {
                Some(answer) => answer,
                None => Err(ErrorCode::SecretsTimeout.error(
                    place,
                    format!("the keychain did not answer in {} s", CALL_LIMIT.as_secs()),
                    "an answer of the keychain, or of the user in the window of the system",
                    "answer the window of the system, unlock the keychain, then try again",
                )),
            }
        })
    }
}

impl Secrets for PluginSecrets {
    fn get(&self, name: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        self.call(name, Action::Get)
    }

    fn set(&self, name: String, value: String) -> BoxFuture<'_, Result<(), ApiError>> {
        let call = self.call(name, Action::Set(value));
        Box::pin(async move { call.await.map(drop) })
    }

    fn delete(&self, name: String) -> BoxFuture<'_, Result<(), ApiError>> {
        let call = self.call(name, Action::Delete);
        Box::pin(async move { call.await.map(drop) })
    }
}

#[cfg(test)]
mod tests;
