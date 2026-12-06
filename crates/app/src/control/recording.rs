//! `recording.*` (step 7 of stage 5, docs/decisions/0095): the recording of the calls of a plugin, which the host of
//! plugins makes (`webcyclone_plugin_host::recording`) and the window of the project shows to the person
//! (`crate::recordings`). The agent records only a global plugin: the recordings of a plugin of a project would be
//! written into the repository of the project (`control.project-plugin`). Nothing here gives the agent more than the
//! plugin got with its permissions.

use std::path::{Path, PathBuf};

use gpui_kit::App;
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

use crate::{application::Application, projects};

pub(super) fn register(handlers: &mut Handlers<App>) {
    handlers.long::<RecordingStart>(start);
    handlers.long::<RecordingStop>(stop);
    handlers.long::<RecordingList>(list);
}

fn start(cx: &mut App, call: Call, input: RecordingStartInput) -> Pending<RecordingStartAnswer> {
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

fn stop(cx: &mut App, call: Call, input: RecordingInput) -> Pending<RecordingStopAnswer> {
    let RecordingInput { plugin } = input;
    let plugins = match acting_on(cx, &call, &plugin) {
        Ok(plugins) => plugins,
        Err(error) => return Pending::ready(Err(error)),
    };
    Pending::new(async move {
        let kept = plugins.stop_recording(&plugin).await?;
        let recording = Recording {
            name: kept.name,
            calls: kept.calls,
            bytes: kept.bytes,
            ended: Some(kept.ended),
        };
        // The commit of the file in the repository of the configuration comes with step 6.
        Ok(RecordingStopAnswer {
            plugin,
            recording,
            change: None,
        })
    })
}

/// The recordings in the folder of the plugin — of an open project where it is, the global one first, else of the
/// folder of the global plugins — and the one being made in an open project, read on a thread of their own (AR-4).
fn list(cx: &mut App, _call: Call, input: RecordingInput) -> Pending<RecordingListAnswer> {
    let RecordingInput { plugin } = input;
    let mut folder: Option<PathBuf> = None;
    let mut now = None;
    for app in projects::projects_in_open_order(cx) {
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
    let global = projects::process(cx)
        .user
        .map(|paths| paths.plugins().join(&plugin));
    let Some(folder) = folder.or(global.filter(|folder| is_plugin_folder(folder))) else {
        return Pending::ready(Err(refusals::not_found(&plugin)));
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
fn acting_on(cx: &App, call: &Call, plugin: &str) -> Result<ProjectPlugins, ApiError> {
    let root = call.project().unwrap_or(Path::new(""));
    let app = project(cx, root).ok_or_else(|| refusals::project_closed(root))?;
    let built_in = app.registry.plugin(plugin);
    if built_in.is_some_and(|info| info.trust == TrustLevel::BuiltIn) {
        return Err(refusals::built_in(plugin));
    }
    let statuses = app.plugins.statuses().into_iter();
    let origin = statuses
        .filter(|status| status.id == plugin)
        .map(|status| status.origin)
        .min();
    match origin {
        None => Err(refusals::not_found(plugin)),
        Some(Origin::Project) => Err(refusals::of_a_project(plugin)),
        Some(Origin::Global) => Ok(app.plugins.clone()),
    }
}

/// The open project with this root, as `app.info` lists it.
fn project(cx: &App, root: &Path) -> Option<Application> {
    let open = projects::projects_in_open_order(cx).into_iter();
    open.into_iter().find(|app| {
        let given = app.paths.root();
        given == root || projects::real_path(given) == root
    })
}
