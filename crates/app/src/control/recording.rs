//! `recording.*` (step 7 of stage 5, docs/decisions/0095): the recording of the calls of a plugin, which the host of
//! plugins makes (`webcyclone_plugin_host::recording`) and the window of the project shows to the person
//! (`crate::recordings`). The agent records only a global plugin: the recordings of a plugin of a project would be
//! written into the repository of the project (`control.project-plugin`). Nothing here gives the agent more than the
//! plugin got with its permissions.
//!
//! The file a `recording.stop` of an agent writes is a change of the agent (AG-4, docs/decisions/0094, 0098): it is
//! written inside the change, and its commit is the bytes of the file; `changes.rollback` takes it away. A recording a
//! person stops is theirs (`plugins_service`), one that ends on its own is found on the disk by the next change.

use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
};

use rust_i18n::t;
use webcyclone_config_repository::Written;
use webcyclone_control_api::table::Effect;
use webcyclone_control_api::{
    Call, Handlers, Pending,
    methods::recording::{
        Recording, RecordingInput, RecordingList, RecordingListAnswer, RecordingStart,
        RecordingStartAnswer, RecordingStartInput, RecordingStop, RecordingStopAnswer, refusals,
    },
};
use webcyclone_core::{TrustLevel, api::errors::ApiError};
use webcyclone_plugin_host::{
    lifecycle::{Origin, ProjectPlugins},
    recording,
};
use webcyclone_ui::State;

use crate::{
    agent_changes,
    projects::{self, Application},
};

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<RecordingStart>(start);
    handlers.long::<RecordingStop>(stop);
    handlers.long::<RecordingList>(list);
}

fn start(cx: &mut State, call: Call, input: RecordingStartInput) -> Pending<RecordingStartAnswer> {
    let RecordingStartInput { plugin, name } = input;
    let plugins = match acting_on(cx, &call, &plugin) {
        Ok(plugins) => plugins,
        Err(error) => return Pending::ready(Err(error)),
    };
    Pending::new(async move {
        let recording = plugins.start_recording(&plugin, name).await?;
        Ok(RecordingStartAnswer { plugin, recording })
    })
}

fn stop(cx: &mut State, call: Call, input: RecordingInput) -> Pending<RecordingStopAnswer> {
    let RecordingInput { plugin } = input;
    let plugins = match acting_on(cx, &call, &plugin) {
        Ok(plugins) => plugins,
        Err(error) => return Pending::ready(Err(error)),
    };
    let declared: Vec<String> = Effect::Recording
        .configuration()
        .iter()
        .map(|path| path.replace("<plugin>", &plugin))
        .collect();
    let (kept_sender, kept) = async_channel::bounded(1);
    let id = plugin.clone();
    // On the thread of the repository, in the turn of the change: the recording ends and its file is written, and
    // the commit is the bytes of that file.
    let write = move |root: &Path| -> Result<Vec<Written>, ApiError> {
        let ended = block_on(plugins.stop_recording(&id))?;
        let file = &ended.file;
        let relative = file
            .strip_prefix(root)
            .ok()
            .map(|path| path.to_string_lossy().replace('\\', "/"));
        let bytes = std::fs::read(file).ok();
        let _ = kept_sender.try_send(ended.clone());
        Ok(relative
            .map(|path| Written { path, bytes })
            .into_iter()
            .collect())
    };
    let subject = t!("agent_changes.recorded", plugin = plugin).into_owned();
    let applied = agent_changes::change(cx, &call, "recording.stop", &subject, declared, write);
    Pending::new(async move {
        let applied = applied.await;
        // The recording ended and is kept even when the repository could not commit it: the answer says so.
        let kept = kept.recv().await.map_err(|_| match &applied {
            Err(error) => error.clone(),
            Ok(_) => refusals::not_read(&plugin),
        })?;
        let applied = applied?;
        let recording = Recording {
            name: kept.name,
            calls: kept.calls,
            bytes: kept.bytes,
            ended: Some(kept.ended),
        };
        Ok(RecordingStopAnswer {
            plugin,
            recording,
            change: applied.commit,
        })
    })
}

/// Waits for `future` on this thread: the thread of the repository waits for the end of the recording, which other
/// threads write.
fn block_on<F: Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::park();
    }
}

/// The recordings in the folder of the plugin — of an open project where it is, the global one first, else of the
/// folder of the global plugins — and the one being made in an open project, read on a thread of their own (AR-4).
fn list(cx: &mut State, _call: Call, input: RecordingInput) -> Pending<RecordingListAnswer> {
    let RecordingInput { plugin } = input;
    let mut folder: Option<PathBuf> = None;
    let mut now = None;
    let mut known: Vec<String> = Vec::new();
    for app in projects::projects_in_open_order(cx) {
        known.extend(app.plugins.statuses().into_iter().map(|status| status.id));
        let mut statuses: Vec<_> = app
            .plugins
            .statuses()
            .into_iter()
            .filter(|status| status.id == plugin)
            .collect();
        statuses.sort_by_key(|status| status.origin);
        if let Some(status) = statuses.into_iter().next() {
            folder.get_or_insert(status.folder);
        }
        now = now.or_else(|| app.plugins.recording_now(&plugin));
    }
    let global = crate::program::of_window(cx)
        .user
        .as_ref()
        .map(|paths| paths.plugins().join(&plugin));
    let Some(folder) = folder.or(global.filter(|folder| is_plugin_folder(folder))) else {
        return Pending::ready(Err(refusals::not_found(
            &plugin,
            known.iter().map(String::as_str),
        )));
    };
    let (reply, pending) = Pending::reply();
    let named = plugin.clone();
    let spawned = std::thread::Builder::new()
        .name("recording list".into())
        .spawn(move || {
            let mut recordings: Vec<Recording> = recording::list(&folder)
                .into_iter()
                .map(|file| Recording {
                    name: file.name,
                    calls: file.calls,
                    bytes: file.bytes,
                    ended: file.ended,
                })
                .collect();
            if let Some(now) = now {
                recordings.push(Recording {
                    name: now.name,
                    calls: now.calls,
                    bytes: now.bytes,
                    ended: None,
                });
                recordings.sort_by(|a, b| a.name.cmp(&b.name));
            }
            reply.send(Ok(RecordingListAnswer { plugin, recordings }));
        });
    match spawned {
        Ok(_) => pending,
        Err(_) => Pending::ready(Err(refusals::not_read(&named))),
    }
}

/// A folder of a plugin: a directory with its manifest. Reads the disk: a `stat` on the main thread, as the opening
/// of a project does.
fn is_plugin_folder(folder: &Path) -> bool {
    folder.join("plugin.toml").is_file()
}

/// The plugins of the project of the call, for a global third-party plugin of it.
fn acting_on(cx: &State, call: &Call, plugin: &str) -> Result<ProjectPlugins, ApiError> {
    let root = call.project().unwrap_or(Path::new(""));
    let app = project(cx, root).ok_or_else(|| refusals::project_closed(root))?;
    let built_in = app.registry.plugin(plugin);
    if built_in.is_some_and(|info| info.trust == TrustLevel::BuiltIn) {
        return Err(refusals::built_in(plugin));
    }
    let statuses = app.plugins.statuses();
    let origin = statuses
        .iter()
        .filter(|status| status.id == plugin)
        .map(|status| status.origin)
        .min();
    match origin {
        None => Err(refusals::not_found(
            plugin,
            statuses.iter().map(|status| status.id.as_str()),
        )),
        Some(Origin::Project) => Err(refusals::of_a_project(plugin)),
        Some(Origin::Global) => Ok(app.plugins.clone()),
    }
}

/// The open project with this root, as `app.info` lists it.
fn project(cx: &State, root: &Path) -> Option<Application> {
    let open = projects::projects_in_open_order(cx).into_iter();
    open.into_iter().find(|app| {
        let given = app.paths.root();
        given == root || projects::real_path(given) == root
    })
}
