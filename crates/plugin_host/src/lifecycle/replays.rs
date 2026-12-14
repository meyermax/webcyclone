//! The tests of a plugin of a project: its recordings replayed against its code as its folder has it now (AG-11,
//! AG-3, docs/decisions/0098).
//!
//! Nothing of the plugin that runs is touched: its code is made anew from its sources — or from its snapshot when it
//! is frozen — and runs in instances of a host of its own ([`PluginHost::sibling`](crate::PluginHost::sibling)) with
//! the limits of the live one, on threads of its own: the live instance is not reloaded and does not see the
//! replay, and the threads of the live plugins are never taken by it. Nothing is written: no file of the settings,
//! no state of the plugin, not even the key of the fingerprints, which is read when it is there.

use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

use super::{
    PluginState,
    frozen::{self, in_snapshot},
    project::Project,
};
use crate::{
    Code, manifest,
    recording::{
        self,
        replay::{self, Bounds, Recorded, Replayed, Replays},
    },
};

/// The most recordings one test replays.
pub const MOST_RECORDINGS: usize = 32;

/// The most bytes of the files of the recordings one test replays.
pub const MOST_BYTES: u64 = 32 << 20;

/// What the gate of a port found (docs/decisions/0131): the recordings replayed against the module, and the handlers
/// the contributions need that no recording calls.
#[derive(Clone, Debug)]
pub struct ModuleTested {
    /// Each recording replayed against the module; none when a recording is not of the snapshot.
    pub tested: Tested,
    pub uncovered: Vec<String>,
    /// The fingerprint of the snapshot the recordings were compared with.
    pub snapshot: String,
    /// The recordings the frozen TypeScript — the specification — does not replay as they were recorded, each as
    /// `plugins.test` gives it: they were made on other code than the snapshot, and the module is not replayed against
    /// any recording then (review A of stage 6, finding 2).
    pub not_of_the_snapshot: Vec<Replayed>,
}

impl ModuleTested {
    /// The gate passes the module: every recording is of the snapshot, every handler is called by one, and the module
    /// replays every one without a difference.
    pub fn passed(&self) -> bool {
        self.not_of_the_snapshot.is_empty() && self.uncovered.is_empty() && self.tested.passed()
    }
}

/// What a test of a plugin found.
#[derive(Clone, Debug)]
pub struct Tested {
    pub plugin: String,
    /// Its code was its snapshot (PL-21), else its sources.
    pub frozen: bool,
    /// Each recording, in the order of their names or as asked, `repeat` times.
    pub recordings: Vec<Replayed>,
}

impl Tested {
    pub fn passed(&self) -> bool {
        self.recordings.iter().all(Replayed::passed)
    }
}

impl Project {
    /// See [`super::ProjectPlugins::test_module`]. Runs on a thread of its own: it reads the disk.
    pub(super) async fn test_module(
        self: Arc<Self>,
        id: String,
        module: crate::Module,
        bounds: Bounds,
    ) -> Result<ModuleTested, ApiError> {
        let folder = self.folder_of_frozen(&id)?;
        let read = {
            let (folder, id) = (folder.clone(), id.clone());
            super::in_thread("plugin tests", move || -> Result<_, ApiError> {
                let snapshot = frozen::read(&folder, &id)?;
                let recorded = recordings(&folder, &id, None)?;
                Ok((snapshot, recorded))
            })
        };
        let (snapshot, recorded) = read.await.ok_or_else(|| no_thread(&id))??;
        let uncovered = uncovered_of(&folder, &id, &snapshot);
        // The same recordings against the frozen TypeScript first: a recording it does not pass was made on other code,
        // a draft changed for it or a file written by hand, and would check the module against what the specification
        // does not do (review A of stage 6, finding 2).
        let host = self.process.host().sibling();
        let typescript = self.code_for_test(&id, &folder, true, &host).await?;
        let specification = self
            .replay_on(
                &id,
                folder.clone(),
                true,
                typescript,
                recorded.clone(),
                &bounds,
                1,
                host,
            )
            .await?;
        let not_of_the_snapshot: Vec<Replayed> = specification
            .recordings
            .into_iter()
            .filter(|replayed| !replayed.passed())
            .collect();
        if !not_of_the_snapshot.is_empty() {
            return Ok(ModuleTested {
                tested: Tested {
                    plugin: id,
                    frozen: true,
                    recordings: Vec::new(),
                },
                uncovered,
                snapshot: snapshot.fingerprint,
                not_of_the_snapshot,
            });
        }
        let tested = self
            .replay(
                &id,
                folder,
                true,
                Code::Module(module),
                recorded,
                &bounds,
                1,
            )
            .await?;
        Ok(ModuleTested {
            tested,
            uncovered,
            snapshot: snapshot.fingerprint,
            not_of_the_snapshot,
        })
    }

    /// See [`super::ProjectPlugins::uncovered`].
    pub(super) async fn uncovered(
        self: Arc<Self>,
        id: String,
        needs_recordings: bool,
    ) -> Result<Vec<String>, ApiError> {
        let folder = self.folder_of_frozen(&id)?;
        let read = super::in_thread("plugin tests", move || -> Result<_, ApiError> {
            let snapshot = frozen::read(&folder, &id)?;
            // The gate refuses no recordings and a recording it cannot replay, as `plugins.test` does.
            if needs_recordings {
                recordings(&folder, &id, None)?;
            }
            Ok(uncovered_of(&folder, &id, &snapshot))
        });
        read.await.ok_or_else(|| no_thread("plugin tests"))?
    }

    /// The folder of the global plugin `id` that is frozen.
    fn folder_of_frozen(&self, id: &str) -> Result<std::path::PathBuf, ApiError> {
        let status = self
            .statuses()
            .into_iter()
            .find(|status| status.id == id && status.origin == super::Origin::Global)
            .ok_or_else(|| not_found(id))?;
        if !status.frozen {
            return Err(super::port::not_frozen(id));
        }
        Ok(status.folder)
    }

    /// See [`super::ProjectPlugins::test`]. Runs on a thread of its own: it reads the disk.
    pub(super) async fn test(
        self: Arc<Self>,
        id: String,
        names: Option<Vec<String>>,
        bounds: Bounds,
        repeat: u32,
    ) -> Result<Tested, ApiError> {
        let mut statuses: Vec<_> = self
            .statuses()
            .into_iter()
            .filter(|status| status.id == id)
            .collect();
        // The global one, as the registry has it (PL-20).
        statuses.sort_by_key(|status| status.origin);
        let Some(status) = statuses.into_iter().next() else {
            return Err(not_found(&id));
        };
        if let PluginState::Disabled | PluginState::SafeMode | PluginState::UntrustedProject =
            &status.state
        {
            let (why, fix) = super::project::waits_for(&status.state);
            return Err(ErrorCode::PluginNotNow.error(
                format!("plugin {id}"),
                format!("the tests of the plugin cannot run: {why}, and none of its code runs"),
                "a plugin whose code may run",
                fix,
            ));
        }
        let folder = status.folder.clone();
        let read = {
            let (folder, id) = (folder.clone(), id.clone());
            super::in_thread("plugin tests", move || recordings(&folder, &id, names))
        };
        let recorded = read.await.ok_or_else(|| no_thread(&id))??;
        let frozen = status.frozen;
        let host = self.process.host().sibling();
        let code = self.code_for_test(&id, &folder, frozen, &host).await?;
        self.replay_on(&id, folder, frozen, code, recorded, &bounds, repeat, host)
            .await
    }

    /// Replays `recorded` against `code` on a host of its own.
    #[allow(clippy::too_many_arguments)]
    async fn replay(
        &self,
        id: &str,
        folder: std::path::PathBuf,
        frozen: bool,
        code: Code,
        recorded: Vec<Arc<Recorded>>,
        bounds: &Bounds,
        repeat: u32,
    ) -> Result<Tested, ApiError> {
        let host = self.process.host().sibling();
        self.replay_on(id, folder, frozen, code, recorded, bounds, repeat, host)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn replay_on(
        &self,
        id: &str,
        folder: std::path::PathBuf,
        frozen: bool,
        code: Code,
        recorded: Vec<Arc<Recorded>>,
        bounds: &Bounds,
        repeat: u32,
        host: crate::PluginHost,
    ) -> Result<Tested, ApiError> {
        let id = id.to_owned();
        let data = self.process.data().cloned();
        let key = {
            let data = data.clone();
            super::in_thread("plugin tests", move || {
                recording::existing_key(data.as_deref())
            })
        };
        let key = key.await.ok_or_else(|| no_thread(&id))?;
        let replays = Replays {
            host,
            plugin: id.clone(),
            code,
            project: self.root.clone(),
            plugin_folder: folder,
            data,
            home: std::env::var_os("HOME").map(PathBuf::from),
            key,
        };
        let mut done = Vec::new();
        for recorded in recorded {
            for _ in 0..repeat.max(1) {
                done.push(replays.replay(recorded.clone(), bounds).await);
            }
        }
        Ok(Tested {
            plugin: id,
            frozen,
            recordings: done,
        })
    }

    /// The code of the plugin as its folder has it now, made anew: its snapshot when it is frozen — bytecode from
    /// the cache, else compiled on `host` —, else its sources converted.
    async fn code_for_test(
        &self,
        id: &str,
        folder: &std::path::Path,
        frozen: bool,
        host: &crate::PluginHost,
    ) -> Result<Code, ApiError> {
        let drafts = self.process.0.drafts.clone();
        if !frozen {
            let read = {
                let (folder, id) = (folder.to_owned(), id.to_owned());
                super::in_thread("plugin tests", move || {
                    manifest::read_with_files(&folder, &id, "")
                })
            };
            let (read, _) = read.await.ok_or_else(|| no_thread(id))??;
            let Some(main) = read.manifest.main.clone() else {
                return Err(no_code(id, manifest::MANIFEST));
            };
            let draft = drafts.make(id, folder.to_owned(), main, None).await;
            return match draft {
                Ok(Some(draft)) => Ok(draft.code),
                Ok(None) => Err(no_code(id, manifest::MANIFEST)),
                Err(failed) => Err(failed
                    .errors
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| no_code(id, ""))),
            };
        }
        let snapshot = {
            let (folder, id) = (folder.to_owned(), id.to_owned());
            super::in_thread("plugin tests", move || frozen::read(&folder, &id))
        };
        let snapshot = snapshot.await.ok_or_else(|| no_thread(id))??;
        let Some(main) = snapshot.main.clone() else {
            return Err(no_code(id, &in_snapshot(manifest::MANIFEST)));
        };
        let cache = self.process.bytecode().clone();
        let cached = {
            let (id, key) = (id.to_owned(), snapshot.fingerprint.clone());
            super::in_thread("plugin bytecode", move || cache.read(&id, &key))
        };
        if let Some(Some(bytecode)) = cached.await {
            return Ok(Code::Bytecode(bytecode));
        }
        let code = drafts.snapshot(id, snapshot.modules.clone(), main).await;
        let code =
            code.map_err(|errors| errors.into_iter().next().unwrap_or_else(|| no_code(id, "")))?;
        let Some((files, main, links)) = frozen::snapshot_code(&code) else {
            return Err(no_code(id, ""));
        };
        let bytecode = host
            .compile(id, replay::nothing(), files, &main, links)
            .await?;
        Ok(Code::Bytecode(bytecode))
    }
}

/// The recordings to replay, read and checked: every one of the folder, or the ones named.
fn recordings(
    folder: &std::path::Path,
    id: &str,
    names: Option<Vec<String>>,
) -> Result<Vec<Arc<Recorded>>, ApiError> {
    let names: Vec<String> = match names.filter(|names| !names.is_empty()) {
        Some(names) => {
            let mut seen = BTreeSet::new();
            names
                .into_iter()
                .filter(|name| seen.insert(name.clone()))
                .collect()
        }
        None => recording::list(folder)
            .into_iter()
            .map(|file| file.name)
            .collect(),
    };
    if names.is_empty() {
        return Err(ErrorCode::RecordingNone.error(
            format!("plugin {id}"),
            "the plugin has no recordings to replay",
            "a plugin with recordings in `recordings/` of its folder",
            "record its calls first: Record Plugin Calls, or recording.start and recording.stop",
        ));
    }
    if names.len() > MOST_RECORDINGS {
        return Err(too_many(
            id,
            format!("{} recordings are asked for", names.len()),
        ));
    }
    let mut bytes = 0u64;
    let mut read = Vec::with_capacity(names.len());
    for name in names {
        let recorded = replay::read(folder, id, &name)?;
        bytes += recorded.bytes;
        if bytes > MOST_BYTES {
            return Err(too_many(
                id,
                format!("the recordings asked for have more than {MOST_BYTES} bytes together"),
            ));
        }
        read.push(Arc::new(recorded));
    }
    Ok(read)
}

fn too_many(id: &str, message: String) -> ApiError {
    ErrorCode::RecordingTooMany.error(
        format!("plugin {id}"),
        format!("{message}: nothing was replayed"),
        format!("at most {MOST_RECORDINGS} recordings and {MOST_BYTES} bytes of them in one test"),
        "name fewer recordings at a time with `recordings`",
    )
}

fn not_found(id: &str) -> ApiError {
    ErrorCode::PluginNotFound.error(
        format!("plugin {id}"),
        format!("no third-party plugin `{id}` is found in this project"),
        "the id of a plugin of the window Plugins",
        "check the id: it is the name of the folder of the plugin",
    )
}

fn no_code(id: &str, file: &str) -> ApiError {
    ErrorCode::PluginNotNow.error(
        format!("plugin {id}, {file}"),
        "the plugin has no code to test: its manifest names no `main`",
        "a plugin with `implementation` and `main` in its manifest",
        "give the plugin code, record it, then test it",
    )
}

fn no_thread(id: &str) -> ApiError {
    ErrorCode::PluginNotNow.error(
        format!("plugin {id}"),
        "no thread could be made to read the folder of the plugin",
        "a thread for the tests",
        "close some programs and try again",
    )
}

/// The handlers of the start of the port — the ones the contributions of the snapshot reach — that no recording calls,
/// in the order of the SDK: the one rule of the task of a port (step 3, `port::Facts::uncovered`), of the gate and of
/// `plugins.port-info` (AG-14, docs/decisions/0130, 0131). Reads the recordings again: the facts of the task read them.
pub(super) fn uncovered_of(
    folder: &std::path::Path,
    id: &str,
    snapshot: &frozen::Snapshot,
) -> Vec<String> {
    crate::port::facts(folder, id, snapshot)
        .uncovered()
        .into_iter()
        .map(str::to_owned)
        .collect()
}
