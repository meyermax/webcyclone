//! `plugins.port-activate` and `plugins.port-info` (step 6 of stage 6, AG-14, AG-6, SEC-1; docs/decisions/0125, 0131):
//! the gate of the recordings, the record of what it checked, the port of a plugin in detail.
//!
//! The gate turns the version in Rust of a frozen global plugin on only when it built and every recording of the
//! plugin replays against it, in an instance of its own, as against its TypeScript (`plugins.test`). Then the record of
//! what was checked goes into the data of the application — where no plugin and no file of the configuration reach —,
//! and the module and the mark of it into the folder of the plugin, as one change of an agent; the host runs the module
//! by the record alone (`lifecycle::port::judge`), without a restart: the version of the TypeScript goes first.
//! Otherwise the answer says why and the TypeScript runs on. The work is off the main thread (AR-4): the build on a
//! thread of its own under the watchdog, the replay on a host of its own, each an operation of the project with a
//! button; an agent that goes away stops them.

use std::{future::Future as _, pin::pin, task::Poll, time::Duration};

use gpui_kit::{App, AppContext as _};
use rust_i18n::t;
use webcyclone_config_repository::Written;
use webcyclone_control_api::{
    Call, Handlers, Pending,
    commands::acting as calls,
    methods::plugins::{
        Build, CompilerState, PluginInput, PluginsPortActivate, PluginsPortActivateAnswer,
        PluginsPortInfo, PluginsPortInfoAnswer, PortChecked, PortMachine, Replayed,
    },
    plugins::acting,
    types::Error,
};
use webcyclone_core::{
    ErrorCode,
    api::{errors::ApiError, plugins::PortState},
    rust_build::{self, BUILDS, BuildRequest, Mode},
    rust_toolchain::ToolchainState,
    writes::{self, Kind, Patience, Place},
};
use webcyclone_plugin_host::{
    Module,
    lifecycle::{
        Origin, PluginState, PluginStatus, ProjectPlugins,
        port::{self, MARK, MODULE},
    },
    recording::replay::Bounds,
    set,
};

use super::{
    act::{answer, not_found, status_of, third_party},
    check::{build, laid_out_set},
};
use crate::{agent_changes, plugins_service::PluginsService, projects};

/// The differences that fail after which a recording is replayed no further.
const MOST_DIFFERENCES: usize = 200;

/// How long before the limit of the method the replay stops, so that the answer still goes.
const MARGIN: Duration = Duration::from_secs(2);

pub(super) fn register(handlers: &mut Handlers<App>) {
    handlers.long::<PluginsPortActivate>(activate);
    handlers.long::<PluginsPortInfo>(info);
}

/// What the gate works with, found on the main thread.
pub(crate) struct Gate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) folder: std::path::PathBuf,
    pub(crate) data: std::path::PathBuf,
    pub(crate) plugins: ProjectPlugins,
    pub(crate) service: PluginsService,
}

fn activate(cx: &mut App, call: Call, input: PluginInput) -> Pending<PluginsPortActivateAnswer> {
    let PluginInput { plugin: id } = input;
    let found = (|| -> Result<_, ApiError> {
        let (plugins, service, status) = third_party(cx, &call, &id)?;
        if status.origin == Origin::Project {
            return Err(acting::of_a_project(&id));
        }
        if !status.frozen {
            return Err(port::not_frozen(&id));
        }
        // The host reads `rust/` of the folder — a directory, not a link — where it reads `frozen/`.
        if status.port == PortState::None {
            return Err(rust_build::no_port(&id, &status.folder));
        }
        let data = projects::process(cx)
            .user
            .map(|paths| paths.data_dir().to_owned())
            .ok_or_else(|| rust_build::no_data_directory(&id))?;
        let app = super::super::acting::project_of(cx, &call)?;
        Ok((
            Gate {
                name: status.name.clone().unwrap_or_else(|| id.clone()),
                id: id.clone(),
                folder: status.folder,
                data,
                plugins,
                service,
            },
            app,
        ))
    })();
    let (gate, app) = match found {
        Ok(found) => found,
        Err(error) => return Pending::ready(Err(error)),
    };
    let toolchain = app.rust_toolchain.clone();
    let operations = app.registry.operations();
    let background = cx.background_executor().clone();
    let (reply, pending) = Pending::reply();
    cx.spawn(async move |cx| {
        let deadline = call
            .deadline()
            .checked_sub(MARGIN)
            .unwrap_or_else(std::time::Instant::now);
        // The sender lives as long as the work: the replay ends where it is when the agent goes away, when the person
        // presses the button of its operation, and at the limit (`Bounds::stop`).
        let (stopping, stop) = async_channel::bounded::<()>(1);
        let checked = check(
            &gate, toolchain, operations, background, deadline, &stopping, stop,
        );
        // The agent went away: the build and the replay are stopped by the drop of their futures.
        let checked = {
            let mut checked = pin!(checked);
            let mut cancelled = pin!(call.cancelled());
            std::future::poll_fn(|context| {
                if let Poll::Ready(checked) = checked.as_mut().poll(context) {
                    return Poll::Ready(Some(checked));
                }
                match cancelled.as_mut().poll(context) {
                    Poll::Ready(()) => Poll::Ready(None),
                    Poll::Pending => Poll::Pending,
                }
            })
            .await
        };
        // Closed for every copy, the one of the button of the operation too: a replay still running ends.
        stopping.close();
        let result = match checked {
            None => Err(calls::gone(&format!("plugin {}", gate.id))),
            Some(Err(error)) => Err(error),
            Some(Ok(Checked::Refused(error, outcome))) => refused(&gate, error, outcome),
            Some(Ok(Checked::Passed(record, bytes, outcome))) => {
                turn_on(&gate, &call, record, bytes, outcome, cx).await
            }
        };
        reply.send(result);
    })
    .detach();
    pending
}

/// The gate itself (docs/decisions/0131), for an agent (`plugins.port-activate`) and for a person (Turn On the Rust
/// Version, `crate::port`): what no recording calls, the toolchain, the set, the build, every recording replayed
/// against the module in an instance of its own. Writes nothing; the plugin that runs is not touched. `stopping` and
/// `stop`: the channel the operation of the replay closes, the button of the person.
pub(crate) async fn check(
    gate: &Gate,
    toolchain: webcyclone_core::rust_toolchain::RustToolchain,
    operations: Option<webcyclone_core::Operations>,
    background: gpui_kit::BackgroundExecutor,
    deadline: std::time::Instant,
    stopping: &async_channel::Sender<()>,
    stop: async_channel::Receiver<()>,
) -> Result<Checked, ApiError> {
    // What no recording calls is said before anything is built (docs/decisions/0131).
    let uncovered = gate.plugins.uncovered(&gate.id, true).await?;
    if !uncovered.is_empty() {
        return Ok(Checked::Refused(
            port::uncovered_handlers(&gate.id, &uncovered),
            Outcome {
                uncovered,
                ..Outcome::default()
            },
        ));
    }
    // The toolchain — the person is asked when it is missing —, the set.
    let ready = background.spawn({
        let (id, data) = (gate.id.clone(), gate.data.clone());
        async move {
            let root = toolchain.require()?;
            let set = laid_out_set(&id, &data.join(set::SETS)).await?;
            Ok::<_, ApiError>((root, set, toolchain.pinned().version.clone()))
        }
    });
    let (root, set, compiler) = ready.await?;
    let request = BuildRequest::new(
        &gate.id,
        &gate.folder.join("rust").join("src"),
        set,
        &root,
        &gate.data.join(BUILDS),
        Mode::Build,
    );
    let built = rust_build::build_in_background(request, &gate.name, operations.as_ref()).await;
    let built = match built {
        Ok(built) => built,
        Err(error) if is_of_the_build(&error) => {
            return Ok(Checked::Refused(error, Outcome::default()));
        }
        Err(error) => return Err(error),
    };
    let errors = built
        .messages
        .iter()
        .filter(|message| message.level == rust_build::Level::Error)
        .count();
    let module = built.module.clone();
    // What was built: the sources of the copy under its lock, not `rust/src/` as it is by now — an edit meanwhile makes
    // the record not match the folder, `stale`, and never names sources that were not built (review A, finding 4).
    let sources = built.sources.clone();
    let shown = build(built);
    let Some(module) = module.filter(|_| shown.passed) else {
        return Ok(Checked::Refused(
            port::build_failed(&gate.id, errors),
            Outcome {
                build: shown,
                ..Outcome::default()
            },
        ));
    };
    let bytes = background
        .spawn({
            let (id, path) = (gate.id.clone(), module.path.clone());
            async move {
                std::fs::read(&path).map_err(|error| port::module_unreadable(&id, &path, &error))
            }
        })
        .await?;
    // Every recording against the module, in an instance of its own; the plugin that runs is not touched.
    let _operation = operations.as_ref().map(|operations| {
        let title = webcyclone_core::CoreText::TestingPlugin {
            name: gate.name.clone(),
        };
        let operation = operations.begin(webcyclone_core::OperationText::Core(title));
        let stopping = stopping.clone();
        operation.set_stop(Some(std::sync::Arc::new(move || {
            stopping.close();
        })));
        operation
    });
    let bounds = Bounds {
        deadline,
        stop,
        differences: MOST_DIFFERENCES,
    };
    let tested = gate
        .plugins
        .test_module(&gate.id, Module::new(&module.sha256, bytes.clone()), bounds)
        .await?;
    if !tested.not_of_the_snapshot.is_empty() {
        let differing: Vec<String> = tested
            .not_of_the_snapshot
            .iter()
            .map(|replayed| replayed.name.clone())
            .collect();
        let error = port::recordings_of_other_code(&gate.id, &differing);
        let outcome = Outcome {
            build: shown,
            uncovered: tested.uncovered,
            recordings: super::test::answer(webcyclone_plugin_host::lifecycle::Tested {
                recordings: tested.not_of_the_snapshot,
                ..tested.tested
            })
            .recordings,
            failed_before: None,
        };
        return Ok(Checked::Refused(error, outcome));
    }
    // The same module failed in its work here before: it may be turned on again, and the answer says so.
    let failed_before = background
        .spawn({
            let (data, id, sha256) = (gate.data.clone(), gate.id.clone(), module.sha256.clone());
            async move {
                port::FellBack::read(&data, &id)
                    .filter(|memory| memory.module == sha256)
                    .map(|memory| memory.reason)
            }
        })
        .await;
    let names: Vec<String> = tested
        .tested
        .recordings
        .iter()
        .map(|replayed| replayed.name.clone())
        .collect();
    let differing: Vec<String> = tested
        .tested
        .recordings
        .iter()
        .filter(|replayed| !replayed.passed())
        .map(|replayed| replayed.name.clone())
        .collect();
    let total = names.len();
    let outcome = Outcome {
        build: shown,
        uncovered: tested.uncovered.clone(),
        recordings: super::test::answer(tested.tested).recordings,
        failed_before,
    };
    if !outcome.uncovered.is_empty() {
        let error = port::uncovered_handlers(&gate.id, &outcome.uncovered);
        return Ok(Checked::Refused(error, outcome));
    }
    if !differing.is_empty() {
        let error = port::replay_differs(&gate.id, &differing, total);
        return Ok(Checked::Refused(error, outcome));
    }
    let record = port::Checked {
        snapshot: tested.snapshot,
        sources,
        module: module.sha256.clone(),
        contract: webcyclone_core::api::VERSION.to_owned(),
        compiler,
        set: set::sha256().to_owned(),
        recordings: names,
    };
    Ok(Checked::Passed(record, bytes, outcome))
}

/// What the gate checked: refused with why, or passed with the record and the bytes of the module.
pub(crate) enum Checked {
    Refused(ApiError, Outcome),
    Passed(port::Checked, Vec<u8>, Outcome),
}

/// What the answer shows of the build and of the replay.
pub(crate) struct Outcome {
    pub(crate) build: Build,
    pub(crate) uncovered: Vec<String>,
    pub(crate) recordings: Vec<Replayed>,
    /// This module failed in its work before (the memory of its fall-back): why. Said when it is turned on again.
    pub(crate) failed_before: Option<ApiError>,
}

impl Default for Outcome {
    /// Nothing built, nothing replayed.
    fn default() -> Self {
        Self {
            build: Build {
                passed: false,
                messages: Vec::new(),
                not_shown: 0,
            },
            uncovered: Vec::new(),
            recordings: Vec::new(),
            failed_before: None,
        }
    }
}

/// A build that could not run or was stopped: said in `refused`, the TypeScript runs on.
fn is_of_the_build(error: &ApiError) -> bool {
    error.code == ErrorCode::PortBuildFailed.as_str()
        || error.code == ErrorCode::PortBuildStopped.as_str()
}

/// The answer when the gate did not turn the version in Rust on.
fn refused(
    gate: &Gate,
    error: ApiError,
    outcome: Outcome,
) -> Result<PluginsPortActivateAnswer, ApiError> {
    Ok(PluginsPortActivateAnswer {
        plugin: answer_of(gate, status_of(&gate.plugins, &gate.id))?,
        active: false,
        refused: Some(Error::from(error)),
        build: outcome.build,
        uncovered: outcome.uncovered,
        recordings: outcome.recordings,
        failed_before: None,
        change: None,
    })
}

/// The plugin as `plugins.list` gives it; one that went meanwhile is not found.
fn answer_of(
    gate: &Gate,
    status: Option<PluginStatus>,
) -> Result<webcyclone_control_api::plugins::Plugin, ApiError> {
    let status = status.ok_or_else(|| not_found(&gate.plugins, &gate.id))?;
    Ok(answer(&gate.service, status))
}

/// The record into the data of the application first, then the module and the mark into the folder of the plugin as
/// one change of an agent: the host that reads the folder after the change finds the record that matches it. Then the
/// plugin is read again in this project — its version of the TypeScript goes first — and the answer is its state.
async fn turn_on(
    gate: &Gate,
    call: &Call,
    record: port::Checked,
    bytes: Vec<u8>,
    outcome: Outcome,
    cx: &mut gpui_kit::AsyncApp,
) -> Result<PluginsPortActivateAnswer, ApiError> {
    if !call.may_start() {
        return Err(calls::not_started(&format!("plugin {}", gate.id)));
    }
    let records = gate.data.join(port::RECORDS);
    let written = {
        let (record, data, id) = (record.clone(), gate.data.clone(), gate.id.clone());
        writes::write(
            &records,
            Place::Data,
            Kind::Whole,
            Patience::Again,
            None,
            move || record.write(&data, &id),
        )
    };
    written
        .await
        .map_err(|error| port::record_not_written(&gate.id, &records, &error))?;
    let mark = record.text(&gate.id);
    let id = gate.id.clone();
    let waiting = call.clone();
    let changed = cx.update(|cx| {
        let subject = t!("agent_changes.turned_on_rust", plugin = id).into_owned();
        agent_changes::change(
            cx,
            call,
            "plugins.port-activate",
            &subject,
            vec![
                format!("plugins/{id}/{MODULE}"),
                format!("plugins/{id}/{MARK}"),
            ],
            move |root| {
                if !waiting.may_start() {
                    return Err(calls::not_started(&format!("plugin {id}")));
                }
                let write = |path: &str, bytes: &[u8]| {
                    webcyclone_config_repository::write_file(
                        root,
                        &format!("plugins/{id}/{path}"),
                        bytes,
                    )
                };
                let module: Written = write(MODULE, &bytes)?;
                let mark: Written = write(MARK, mark.as_bytes())?;
                Ok(vec![module, mark])
            },
        )
    });
    let applied = changed.await?;
    // The folder read again, the module chosen by the record: the version that answers goes first.
    let status = reloaded(gate).await?;
    let active = status.port == PortState::Active;
    let refused = match &status.port {
        PortState::Stale(error) => Some(Error::from(error.clone())),
        _ => None,
    };
    Ok(PluginsPortActivateAnswer {
        plugin: answer_of(gate, Some(status))?,
        active,
        refused,
        build: outcome.build,
        uncovered: outcome.uncovered,
        recordings: outcome.recordings,
        failed_before: outcome.failed_before.map(Error::from),
        change: applied.commit,
    })
}

/// The person's Turn On the Rust Version, after the gate passed (docs/decisions/0133): the record into the data of the
/// application first, then the module and the mark into the folder — the person's write, not a change of an agent —,
/// then the plugin read again in this project. `Err`: why its version in Rust is not on.
pub(crate) async fn turn_on_by_person(
    gate: &Gate,
    record: port::Checked,
    bytes: Vec<u8>,
) -> Result<(), ApiError> {
    let records = gate.data.join(port::RECORDS);
    let written = {
        let (record, data, id) = (record.clone(), gate.data.clone(), gate.id.clone());
        writes::write(
            &records,
            Place::Data,
            Kind::Whole,
            Patience::Again,
            None,
            move || record.write(&data, &id),
        )
    };
    written
        .await
        .map_err(|error| port::record_not_written(&gate.id, &records, &error))?;
    let mark = record.text(&gate.id);
    let folder = gate.folder.clone();
    let rust = folder.join(port::RUST);
    let written = writes::write(
        &rust,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        move || port::write_turned_on(&folder, &bytes, &mark),
    );
    written
        .await
        .map_err(|error| port::module_not_written(&gate.id, &rust, &error))?;
    let status = reloaded(gate).await?;
    match status.port {
        PortState::Active => Ok(()),
        PortState::Stale(error) | PortState::FellBack(error) => Err(error),
        _ => Err(port::not_on_after_writing(&gate.id, &gate.folder)),
    }
}

/// The plugin read again in the project of `gate`, and its status once it is registered again.
async fn reloaded(gate: &Gate) -> Result<PluginStatus, ApiError> {
    gate.plugins.reload(&gate.id).await?;
    let changes = gate.plugins.subscribe();
    loop {
        let status =
            status_of(&gate.plugins, &gate.id).ok_or_else(|| not_found(&gate.plugins, &gate.id))?;
        if status.state != PluginState::Found {
            return Ok(status);
        }
        if changes.recv().await.is_err() {
            return Err(calls::gone(&format!("plugin {}", gate.id)));
        }
    }
}

fn info(cx: &mut App, call: Call, input: PluginInput) -> Pending<PluginsPortInfoAnswer> {
    let PluginInput { plugin: id } = input;
    let found = (|| -> Result<_, ApiError> {
        let (plugins, service, status) = third_party(cx, &call, &id)?;
        let app = super::super::acting::project_of(cx, &call)?;
        let data = projects::process(cx)
            .user
            .map(|paths| paths.data_dir().to_owned());
        Ok((plugins, service, status, app.rust_toolchain.clone(), data))
    })();
    let (plugins, service, status, toolchain, data) = match found {
        Ok(found) => found,
        Err(error) => return Pending::ready(Err(error)),
    };
    let port = answer(&service, status.clone()).port;
    let has_port = status.port != PortState::None;
    let global = status.origin == Origin::Global;
    let frozen = status.frozen;
    let sources = has_port.then(|| status.folder.join("rust").join("src").display().to_string());
    // What is read of the disk — the record, the recordings, the toolchain, the sandbox — is read off the main thread.
    let read = cx.background_spawn(async move {
        let checked = plugins.checked(&id).map(|checked| PortChecked {
            snapshot: checked.snapshot,
            sources: checked.sources,
            module: checked.module,
            contract: checked.contract,
            compiler: checked.compiler,
            recordings: checked.recordings,
        });
        let uncovered = match has_port && global && frozen {
            true => plugins.uncovered(&id, false).await.unwrap_or_default(),
            false => Vec::new(),
        };
        let compiler = match toolchain.state() {
            ToolchainState::Installed(_) => CompilerState::Installed,
            ToolchainState::Missing => CompilerState::Missing,
            ToolchainState::Downloading => CompilerState::Downloading,
        };
        let sandbox =
            data.is_some_and(|data| rust_build::sandbox_works(&data.join(BUILDS)).is_ok());
        PluginsPortInfoAnswer {
            plugin: id,
            port,
            sources,
            checked,
            uncovered,
            machine: PortMachine { compiler, sandbox },
        }
    });
    Pending::new(async move { Ok(read.await) })
}
