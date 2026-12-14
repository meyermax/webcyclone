//! Port to Rust (AG-12, docs/decisions/0125, 0130): what begins the port of a third-party plugin, for an agent and for
//! a person, and the command of the person.
//!
//! - [`begin`] — the one code of both: the host writes `rust/` of the folder of the frozen plugin
//!   (`webcyclone_plugin_host::port`), `rust/TASK.md` with the text of the control API (`port_task`), and the answer is
//!   the task with what was written. `plugins.port` of the control API (`control::plugins::port`) freezes a draft and
//!   calls it in a change of the repository of the configuration; the person's command does the same without one: what
//!   a person changes in the folder is the person's.
//! - [`PORT_PLUGIN`] — the person's command, run by Port to Rust of the window Plugins and of Find Action (the command
//!   `plugins.port` of the built-in plugin `plugins`, which knows which plugins it fits) with the id of the plugin as
//!   its argument: required, so neither Find Action nor keys show it, as `app.plugin-permissions` for Review
//!   Permissions. Only a person runs either (`core::PERSON_ONLY_COMMANDS`). It begins the port, then starts Claude Code
//!   in a tab of the terminal of the project — the command [`START_AGENT`] of the built-in plugin `agent` — with the
//!   text of the task as its first message ([`PROMPT`]). A notification says where the task is, also when Claude Code
//!   does not start: the plugin `agent` says why with a card of its own, and a build without it is said here.

use gpui_kit::{App, WindowId};
use webcyclone_control_api::{plugins::PortTask, port_task};
use webcyclone_core::api::{
    commands::Argument, errors::ApiError, notifications::Notifications as _,
    texts::MessageArgument, values::Value,
};
use webcyclone_plugin_host::{
    lifecycle::{PluginStatus, ProjectPlugins},
    port::{Begun, Facts},
};
use webcyclone_ui::commands;

use crate::{Application, projects};

/// The command of the person: begins the port of the plugin of the argument `plugin` and starts Claude Code with its
/// task.
pub const PORT_PLUGIN: &str = "app.port-plugin";
/// The argument of [`PORT_PLUGIN`].
pub const PLUGIN: &str = "plugin";
/// The port is begun and Claude Code gets the task: where the task is.
pub const PORT_BEGUN: &str = "app.port-begun";
/// The port is begun, and this WebCyclone has no Claude Code: where the task is.
pub const PORT_BEGUN_WITHOUT_AGENT: &str = "app.port-begun-without-agent";
/// The port did not begin: why, and what to do.
pub const PORT_NOT_BEGUN: &str = "app.port-not-begun";

/// The command of the built-in plugin `agent` that starts Claude Code in a tab of the terminal, and its argument with
/// the first message of the session; a test of the application compares them with the plugin's.
pub const START_AGENT: &str = "agent.start-claude-code";
pub const PROMPT: &str = "prompt";

/// What the control API makes the task of: the facts of the host, with the name the plugin has in the interface.
pub(crate) fn facts_of(facts: &Facts, name: &str) -> port_task::Facts {
    port_task::Facts {
        id: facts.id.clone(),
        name: name.to_owned(),
        folder: facts.folder.clone(),
        modules: facts.modules.clone(),
        handlers: facts
            .handlers
            .iter()
            .map(|reached| port_task::Handler {
                name: reached.handler.name.to_owned(),
                method: reached.handler.method.to_owned(),
                by: reached.by.clone(),
            })
            .collect(),
        recordings: facts
            .recordings
            .iter()
            .map(|recording| port_task::Recording {
                name: recording.name.clone(),
                file: recording.file.clone(),
                calls: recording.calls,
                handlers: recording
                    .handlers
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect(),
                unreadable: recording
                    .unreadable
                    .as_ref()
                    .map(|error| format!("{}: {}", error.code, error.message)),
            })
            .collect(),
    }
}

/// Begins the port of the frozen plugin `id`, whose name in the interface is `name`: `rust/` written, the task and
/// what the host did. Waits for the plugins of the project; not on the thread that draws.
pub(crate) async fn begin(
    plugins: &ProjectPlugins,
    id: &str,
    name: &str,
) -> Result<(PortTask, Begun), ApiError> {
    let named = name.to_owned();
    let begun = plugins
        .begin_port(id, move |facts| {
            port_task::task_file(&facts_of(facts, &named))
        })
        .await?;
    let mut task = port_task::task(&facts_of(&begun.facts, name));
    task.written = begun.written.clone();
    Ok((task, begun))
}

/// The name of a plugin in the interface: its id while its manifest is not read.
pub(crate) fn name_of(status: &PluginStatus) -> String {
    status.name.clone().unwrap_or_else(|| status.id.clone())
}

/// The command of the window of the project.
pub(crate) fn add_commands(here: WindowId, cx: &mut App) {
    commands::add_window_command(
        here,
        PORT_PLUGIN,
        move |args: Vec<Argument>, _, cx: &mut App| {
            run(here, &args, cx);
            Ok(())
        },
        cx,
    );
}

fn run(here: WindowId, args: &[Argument], cx: &mut App) {
    let Some(project) = projects::project_of(here, cx) else {
        return;
    };
    let named = args.iter().find(|arg| arg.name == PLUGIN);
    let Some(Value::Text(id)) = named.map(|arg| arg.value.clone()) else {
        return;
    };
    // The global one when both have the id (PL-20).
    let mut statuses: Vec<PluginStatus> = project
        .plugins
        .statuses()
        .into_iter()
        .filter(|status| status.id == id)
        .collect();
    statuses.sort_by_key(|status| status.origin);
    let status = statuses.into_iter().next();
    let name = status.as_ref().map_or_else(|| id.clone(), name_of);
    // One that is no third-party plugin of the project: the host says so, and the person reads it.
    let draft = status.is_some_and(|status| !status.frozen);
    cx.spawn(async move |_| {
        let begun = async {
            if draft {
                project.plugins.freeze(&id).await?;
            }
            begin(&project.plugins, &id, &name).await
        };
        match begun.await {
            Ok((task, begun)) => started(&project, &name, task, &begun),
            Err(error) => tell(
                &project,
                PORT_NOT_BEGUN,
                vec![
                    argument("name", name),
                    argument("message", error.message),
                    argument("fix", error.fix),
                ],
            ),
        }
    })
    .detach();
}

/// The port is begun: Claude Code gets the task, and the person sees where it is.
fn started(project: &Application, name: &str, task: PortTask, begun: &Begun) {
    let prompt = Argument::new(PROMPT, task.text);
    let notification = match project
        .runner
        .execute_by_person(START_AGENT.into(), vec![prompt])
    {
        Ok(()) => PORT_BEGUN,
        // No plugin `agent` in this build: the task waits for an agent the person starts.
        Err(_) => PORT_BEGUN_WITHOUT_AGENT,
    };
    tell(
        project,
        notification,
        vec![
            argument("name", name.to_owned()),
            argument("task", begun.task.display().to_string()),
        ],
    );
}

fn tell(project: &Application, notification: &str, arguments: Vec<MessageArgument>) {
    let told = project
        .services
        .notifications
        .show(notification.into(), arguments);
    if let Err(error) = told {
        project.messages.not_used(vec![error]);
    }
}

fn argument(name: &str, value: String) -> MessageArgument {
    MessageArgument {
        name: name.into(),
        value,
    }
}

/// The command of the person: turns the version in Rust of the plugin of the argument `plugin` on — the gate of
/// `plugins.port-activate`, the same check — and says what became of it (AG-15, AG-16, docs/decisions/0133). What it
/// writes into the folder is the person's, as Port to Rust. Run by Turn On the Rust Version of the window Plugins and of
/// Find Action, with the id: required, so neither Find Action nor keys show it.
pub const PORT_ACTIVATE_PLUGIN: &str = "app.port-activate-plugin";
/// The version in Rust is on.
pub const PORT_TURNED_ON: &str = "app.port-turned-on";
/// It is on, and this same module failed in its work before: why it failed then (review A of stage 6, question 4).
pub const PORT_TURNED_ON_FAILED_BEFORE: &str = "app.port-turned-on-failed-before";
/// It is not: why, and what to do.
pub const PORT_NOT_TURNED_ON: &str = "app.port-not-turned-on";
/// A version in Rust failed in its work and its TypeScript runs (AG-16): the plugin, why, and Show in Plugins.
pub const PORT_FELL_BACK: &str = "app.port-fell-back";
/// The command of the button of [`PORT_FELL_BACK`]: the window Plugins on the plugin that fell back.
pub const SHOW_FELL_BACK: &str = "plugins.show-fell-back";

/// The commands of the window of the project.
pub(crate) fn add_activate_command(here: WindowId, cx: &mut App) {
    commands::add_window_command(
        here,
        PORT_ACTIVATE_PLUGIN,
        move |args: Vec<Argument>, _, cx: &mut App| {
            turn_on(here, &args, cx);
            Ok(())
        },
        cx,
    );
}

fn turn_on(here: WindowId, args: &[Argument], cx: &mut App) {
    use crate::control::plugins::gate::{self, Checked, Gate};
    let Some(project) = projects::project_of(here, cx) else {
        return;
    };
    let named = args.iter().find(|arg| arg.name == PLUGIN);
    let Some(Value::Text(id)) = named.map(|arg| arg.value.clone()) else {
        return;
    };
    let status = project.plugins.statuses().into_iter().find(|status| {
        status.id == id && status.origin == webcyclone_plugin_host::lifecycle::Origin::Global
    });
    let name = status.as_ref().map_or_else(|| id.clone(), name_of);
    let not_turned_on = |project: &Application, name: &str, error: ApiError| {
        tell(
            project,
            PORT_NOT_TURNED_ON,
            vec![
                argument("name", name.to_owned()),
                argument("message", error.message),
                argument("fix", error.fix),
            ],
        )
    };
    let found = (|| -> Result<Gate, ApiError> {
        let status = status.ok_or_else(|| {
            webcyclone_control_api::plugins::acting::not_found(&id, std::iter::empty())
        })?;
        if !status.frozen {
            return Err(webcyclone_plugin_host::lifecycle::port::not_frozen(&id));
        }
        if status.port == webcyclone_core::api::plugins::PortState::None {
            return Err(webcyclone_core::rust_build::no_port(&id, &status.folder));
        }
        let data = projects::process(cx)
            .user
            .map(|paths| paths.data_dir().to_owned())
            .ok_or_else(|| webcyclone_core::rust_build::no_data_directory(&id))?;
        Ok(Gate {
            id: id.clone(),
            name: name.clone(),
            folder: status.folder,
            data,
            plugins: project.plugins.clone(),
            service: project.plugins_service.clone(),
        })
    })();
    let gate = match found {
        Ok(gate) => gate,
        Err(error) => return not_turned_on(&project, &name, error),
    };
    let toolchain = project.rust_toolchain.clone();
    let operations = project.registry.operations();
    let background = cx.background_executor().clone();
    cx.spawn(async move |_| {
        let (stopping, stop) = async_channel::bounded::<()>(1);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(360);
        let checked = gate::check(
            &gate, toolchain, operations, background, deadline, &stopping, stop,
        )
        .await;
        stopping.close();
        let turned = match checked {
            Err(error) | Ok(Checked::Refused(error, _)) => Err(error),
            Ok(Checked::Passed(record, bytes, outcome)) => {
                gate::turn_on_by_person(&gate, record, bytes)
                    .await
                    .map(|()| outcome.failed_before)
            }
        };
        match turned {
            Ok(None) => tell(&project, PORT_TURNED_ON, vec![argument("name", name)]),
            Ok(Some(before)) => tell(
                &project,
                PORT_TURNED_ON_FAILED_BEFORE,
                vec![argument("name", name), argument("message", before.message)],
            ),
            Err(error) => not_turned_on(&project, &name, error),
        }
    })
    .detach();
}

/// Tells the person of each fall-back of a version in Rust of a plugin of the project, once, with Show in Plugins
/// (AG-16, docs/decisions/0133).
pub(crate) fn follow_fall_backs(
    plugins: ProjectPlugins,
    notifications: webcyclone_core::NotificationStore,
    messages: webcyclone_ui::Messages,
    runtime: &std::sync::Arc<dyn webcyclone_core::Runtime>,
) {
    let fall_backs = plugins.fall_backs();
    runtime.spawn(Box::pin(async move {
        while let Ok(fell) = fall_backs.recv().await {
            let name = plugins
                .statuses()
                .into_iter()
                .find(|status| status.id == fell.plugin)
                .map_or_else(|| fell.plugin.clone(), |status| name_of(&status));
            let arguments = vec![
                argument("name", name),
                argument("message", fell.reason.message.clone()),
            ];
            if let Err(error) = notifications.show(PORT_FELL_BACK.into(), arguments) {
                messages.not_used(vec![error]);
            }
        }
    }));
}
