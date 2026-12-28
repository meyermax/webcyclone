//! A registered plugin.

use std::{
    mem,
    ops::Deref,
    sync::{Mutex, OnceLock},
    thread,
    time::Duration,
};

use semver::{Comparator, Op, Version, VersionReq};

use super::SharedRuntime;
use crate::{
    api::{
        self, Handlers,
        errors::ApiError,
        manifest::{ActivationEvent, Implementation, Permissions},
    },
    call::{Events, Threads},
    error::ErrorCode,
    guard::drop_quietly,
    id::{self, PluginId},
    lock,
    point::TrustLevel,
    strings::Strings,
};

/// What the manifest says about a plugin and how much it is trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: PluginId,
    /// Key of its name, see [`Registry::plugin_name`](super::Registry::plugin_name).
    pub name_key: String,
    pub version: Version,
    /// Who made a third-party plugin, as its manifest says.
    pub author: Option<String>,
    /// The version of the API the plugin is written for.
    pub api_version: Version,
    pub trust: TrustLevel,
    /// What the manifest of a third-party plugin says of its code; absent for a built-in plugin and for one
    /// without code, such as one with themes only (`manifest.implementation`).
    pub code: Option<PluginCode>,
    /// What a third-party plugin asks to be allowed (PL-14); what a person allowed the host keeps. Nothing
    /// for a built-in plugin.
    pub permissions: Permissions,
}

/// The code of a third-party plugin: what the host loads and what wakes it (PL-2, PL-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCode {
    pub implementation: Implementation,
    /// Relative to the folder of the plugin: `src/main.ts`.
    pub main: String,
    /// Besides what its contributions say.
    pub activation: Vec<ActivationEvent>,
}

impl PluginInfo {
    pub(super) fn new(
        id: &str,
        name_key: &str,
        version: &str,
        api_version: &str,
        trust: TrustLevel,
    ) -> Result<Self, ApiError> {
        let place = format!("plugin {id}");
        if !id::is_valid(id) {
            return Err(invalid_id(id));
        }
        let parse = |field: &str, text: &str| {
            Version::parse(text).map_err(|error| {
                ErrorCode::PluginInvalidVersion.error(
                    format!("{place}, {field}"),
                    format!("`{text}` is not a version: {error}"),
                    "a semver version such as `0.1.0`",
                    format!("correct `{field}` in the manifest"),
                )
            })
        };
        let version = parse("version", version)?;
        let api_version = parse("api-version", api_version)?;

        let host = Version::parse(api::VERSION).expect("the version of the WIT package is semver");
        if !is_compatible(&api_version, &host) {
            let newer = api_version > host;
            return Err(ErrorCode::PluginIncompatibleApi.error(
                format!("{place}, api-version"),
                format!(
                    "the plugin is written for the API {api_version}, the application has the API {host}, \
                     which {}",
                    match newer {
                        true => "is older",
                        false => "breaks it: before 1.0 a minor version breaks the API",
                    }
                ),
                format!("a version that the API {host} is compatible with: `^{api_version}` holds for it"),
                match newer {
                    true => "update the application".to_owned(),
                    false => format!(
                        "migrate the plugin to the API {host} as the changelog of the API says, then write \
                         `api-version = \"{host}\"`"
                    ),
                },
            ));
        }
        Ok(Self {
            id: PluginId::new(id),
            name_key: name_key.to_owned(),
            version,
            author: None,
            api_version,
            trust,
            code: None,
            permissions: Permissions::default(),
        })
    }
}

/// Whether a plugin written for the API version `api_version` works with the API of this build (PL-4): what
/// the registry asks of a manifest. A version that is not semver does not.
pub(super) fn supports_api(api_version: &str) -> bool {
    let host = Version::parse(api::VERSION).expect("the version of the WIT package is semver");
    Version::parse(api_version).is_ok_and(|required| is_compatible(&required, &host))
}

/// Whether a plugin written for the API version `required` works with the version `host` (PL-4):
/// the same rule as Cargo's `^required`.
fn is_compatible(required: &Version, host: &Version) -> bool {
    let compatible = VersionReq {
        comparators: vec![Comparator {
            op: Op::Caret,
            major: required.major,
            minor: Some(required.minor),
            patch: Some(required.patch),
            pre: required.pre.clone(),
        }],
    };
    compatible.matches(host)
}

/// What the calls of the handlers of a plugin cost (PL-18).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginStats {
    /// The calls that ended.
    pub calls: u64,
    /// How many of them ended with an error, a panic or a timeout.
    pub errors: u64,
    /// From the start of each call to its end, so the sum may be longer than the time that passed.
    pub total_time: Duration,
    /// Of the longest call.
    pub worst_time: Duration,
    pub last_error: Option<ApiError>,
}

/// Who wants to know that a call of a plugin of a registry ended (PL-18).
#[derive(Default)]
pub(crate) struct CallsEnded(Mutex<Vec<async_channel::Sender<()>>>);

impl CallsEnded {
    pub(super) fn subscribe(&self) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        lock(&self.0).push(sender);
        receiver
    }

    fn notify(&self) {
        lock(&self.0).retain(|subscriber| {
            // Full: a signal waits already.
            !matches!(
                subscriber.try_send(()),
                Err(async_channel::TrySendError::Closed(_))
            )
        });
    }
}

/// How long a call the core makes about a window or a list of a plugin keeps the depth of the call that asked for
/// it (`tool-windows.refresh`, `show`, `toggle`, `pick-lists.show`): a request that comes later is of the core or of a
/// person again (docs/decisions/0087). The limit of a command.
pub const REQUESTED_DEPTH_HOLDS: Duration = Duration::from_secs(5);

/// A plugin and what the core keeps about it.
pub(crate) struct PluginRecord {
    pub(crate) info: PluginInfo,
    pub(crate) strings: Strings,
    pub(crate) handlers: OwnedHandlers,
    pub(crate) events: Events,
    /// Made by the first call.
    pub(crate) threads: OnceLock<Threads>,
    stats: Mutex<PluginStats>,
    /// What a person allowed a third-party plugin (PL-15): nothing until the host says (docs/decisions/0078).
    granted: Mutex<std::sync::Arc<Permissions>>,
    /// Of the registry: told at the end of each call.
    calls: std::sync::Arc<CallsEnded>,
    /// When a person last started a command of the plugin or did something in its window: its dialogs are shown
    /// only shortly after that (docs/decisions/0084).
    person: Mutex<Option<std::time::Instant>>,
    /// Its commands that are started and have not ended, whether they wait for their turn or run: at most
    /// [`Limits::waiting_events`](crate::Limits::waiting_events) (docs/decisions/0087).
    pub(crate) commands_started: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// How deep in a chain of its calls the plugin last asked the core to call it back about one of its windows or
    /// lists, by its id, and when (docs/decisions/0087).
    requested: Mutex<std::collections::BTreeMap<String, (u32, std::time::Instant)>>,
}

impl PluginRecord {
    pub(super) fn new(
        info: PluginInfo,
        strings: Strings,
        handlers: OwnedHandlers,
        calls: std::sync::Arc<CallsEnded>,
    ) -> Self {
        Self {
            info,
            strings,
            handlers,
            events: Events::default(),
            threads: OnceLock::new(),
            stats: Mutex::default(),
            granted: Mutex::default(),
            calls,
            person: Mutex::default(),
            commands_started: std::sync::Arc::default(),
            requested: Mutex::default(),
        }
    }

    pub(crate) fn note_person(&self) {
        *lock(&self.person) = Some(std::time::Instant::now());
    }

    /// An agent started a command of the plugin: nobody waits for it now (docs/decisions/0097).
    pub(crate) fn forget_person(&self) {
        *lock(&self.person) = None;
    }

    pub(super) fn asked_by_person(&self, within: Duration) -> bool {
        lock(&self.person).is_some_and(|at| at.elapsed() <= within)
    }

    /// The plugin asked, from a call `depth` deep, to be called back about `about`, one of its windows or lists: the
    /// call the core makes for it is that deep, the deepest of the ones asked for within
    /// [`REQUESTED_DEPTH_HOLDS`] (docs/decisions/0087).
    pub(super) fn note_requested(&self, about: &str, depth: u32) {
        let now = std::time::Instant::now();
        let mut requested = lock(&self.requested);
        requested.retain(|_, (_, at)| now.saturating_duration_since(*at) <= REQUESTED_DEPTH_HOLDS);
        let noted = requested.entry(about.to_owned()).or_insert((0, now));
        *noted = (noted.0.max(depth), now);
    }

    /// The depth of a call the core makes about `about` now: 0 when the plugin did not ask for it lately.
    pub(crate) fn requested_depth(&self, about: &str) -> u32 {
        let requested = lock(&self.requested);
        let noted = requested.get(about);
        let fresh = noted.filter(|(_, at)| at.elapsed() <= REQUESTED_DEPTH_HOLDS);
        fresh.map_or(0, |(depth, _)| *depth)
    }

    pub(super) fn stats(&self) -> PluginStats {
        lock(&self.stats).clone()
    }

    pub(super) fn granted(&self) -> std::sync::Arc<Permissions> {
        lock(&self.granted).clone()
    }

    pub(super) fn set_granted(&self, granted: Permissions) {
        *lock(&self.granted) = std::sync::Arc::new(granted);
    }

    pub(crate) fn count_call(&self, time: Duration, error: Option<&ApiError>) {
        let mut stats = lock(&self.stats);
        stats.calls += 1;
        stats.total_time += time;
        stats.worst_time = stats.worst_time.max(time);
        if let Some(error) = error {
            stats.errors += 1;
            stats.last_error = Some(error.clone());
        }
        drop(stats);
        self.calls.notify();
    }
}

/// The handlers of a plugin. Their `drop` is foreign code, so whoever drops them does not run it: a task
/// of the runtime does, or a thread while there is no runtime yet.
pub(crate) struct OwnedHandlers {
    handlers: Handlers,
    runtime: SharedRuntime,
}

impl OwnedHandlers {
    pub(super) fn new(handlers: Handlers, runtime: SharedRuntime) -> Self {
        Self { handlers, runtime }
    }
}

impl Deref for OwnedHandlers {
    type Target = Handlers;

    fn deref(&self) -> &Handlers {
        &self.handlers
    }
}

impl Drop for OwnedHandlers {
    fn drop(&mut self) {
        let handlers = Discarded(mem::take(&mut self.handlers));
        if handlers.is_empty() {
            return;
        }
        match self.runtime.get() {
            Some(runtime) => runtime.spawn(Box::pin(async move { drop(handlers) })),
            None => {
                let thread = thread::Builder::new().name("dropped handlers".into());
                // Without a thread they are dropped here: that is slow at worst.
                let _ = thread.spawn(move || drop(handlers));
            }
        }
    }
}

/// Handlers nobody needs any more.
struct Discarded(Handlers);

/// What is done with every handler, so that none is forgotten.
macro_rules! each_handler {
    ($handlers:expr, $handler:ident => $do:expr) => {{
        let Handlers {
            command_handler,
            settings_handler,
            tool_window_handler,
            document_handler,
            project_handler,
            language_handler,
            search_handler,
            background_handler,
            vcs_handler,
            pick_list_handler,
            terminal_handler,
            code_insight_handler,
        } = $handlers;
        [
            {
                let $handler = command_handler;
                $do
            },
            {
                let $handler = settings_handler;
                $do
            },
            {
                let $handler = tool_window_handler;
                $do
            },
            {
                let $handler = document_handler;
                $do
            },
            {
                let $handler = project_handler;
                $do
            },
            {
                let $handler = language_handler;
                $do
            },
            {
                let $handler = search_handler;
                $do
            },
            {
                let $handler = background_handler;
                $do
            },
            {
                let $handler = vcs_handler;
                $do
            },
            {
                let $handler = pick_list_handler;
                $do
            },
            {
                let $handler = terminal_handler;
                $do
            },
            {
                let $handler = code_insight_handler;
                $do
            },
        ]
    }};
}

impl Discarded {
    fn is_empty(&self) -> bool {
        let empty = each_handler!(&self.0, handler => handler.is_none());
        empty.into_iter().all(|is_none| is_none)
    }
}

impl Drop for Discarded {
    fn drop(&mut self) {
        // One by one: a panic of one while another one unwinds would end the process.
        each_handler!(mem::take(&mut self.0), handler => drop_quietly(handler));
    }
}

/// `plugin.invalid-id`: the id is not segments of lowercase letters, digits and single dashes joined with dots.
pub(super) fn invalid_id(id: &str) -> ApiError {
    ErrorCode::PluginInvalidId.error(
        format!("plugin {id}"),
        format!("`{id}` is not an id"),
        "segments joined with dots; a segment is lowercase letters, digits and single dashes",
        "change the id in the manifest, for example `acme.hello`",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl4_versions_are_compatible_by_semver() {
        let compatible = |required: &str, host: &str| {
            let version = |text| Version::parse(text).expect("a version");
            is_compatible(&version(required), &version(host))
        };
        for (required, host) in [
            ("0.1.0", "0.1.0"),
            ("0.1.0", "0.1.9"),
            ("1.2.0", "1.2.0"),
            ("1.2.0", "1.10.3"),
            ("0.2.0-rc.1", "0.2.0-rc.2"),
            ("0.2.0-rc.1", "0.2.0"),
        ] {
            assert!(compatible(required, host), "{required} with {host}");
        }
        for (required, host) in [
            ("0.1.1", "0.1.0"),
            ("0.1.0", "0.2.0"),
            ("0.2.0", "0.1.0"),
            ("0.0.1", "0.0.2"),
            ("1.2.0", "1.1.9"),
            ("1.2.0", "2.0.0"),
            ("0.1.0", "1.0.0"),
            ("0.2.0", "0.2.0-rc.1"),
        ] {
            assert!(!compatible(required, host), "{required} with {host}");
        }
    }
}
