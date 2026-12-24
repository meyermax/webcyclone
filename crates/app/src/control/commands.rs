//! `commands.*` (step 5 of stage 5, AG-2, AG-3, AG-5; docs/decisions/0092, 0097): the commands of the registry of a
//! project with their keys and whether an agent may run them, and running one as Find Action does.
//!
//! - What is closed to an agent is `webcyclone_control_api::policy`: the server refuses its rows before this handler,
//!   which asks again with what it knows of the project (the answers of confirmations, unsaved documents), and gives
//!   the core the same rule for what a plugin starts in the agent's call.
//! - Whether a command is available is read in the context of the window of the project where the person is, without
//!   moving the focus.
//! - The command runs on the main thread in the turn of a change of the repository of the configuration
//!   (`agent_changes::change`): the edits found on the disk are committed first, and what the command wrote in the
//!   settings or the keymap of the user is the agent's change, which `changes.rollback` takes; nothing written, no
//!   change. The thread of the repository waits for the command; the main thread waits for nothing (AR-4).

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Instant,
};

use rust_i18n::t;
use webcyclone_config_repository::Written;
use webcyclone_control_api::{
    Call, Handlers, Pending,
    commands::{
        Binding, Command, CommandsExecute, CommandsExecuteAnswer, CommandsExecuteInput,
        CommandsList, CommandsListAnswer, Layer, Parameter, acting,
    },
    policy::{self, Facts},
};
use webcyclone_core::{Keymap, Keys, Source, api::errors::ApiError, is_action};
use webcyclone_ui::State;
use webcyclone_ui::commands::{AgentRun, run_for_agent};

use super::acting::{agent_rule, context_of, project_of, unless_not_registered, unsaved, wait};
use crate::{agent_changes, program};

/// What a command writes in the configuration, as `table::Effect::Command` says.
const WRITTEN: [&str; 2] = ["settings.toml", "keymap.toml"];

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.main::<CommandsList>(|cx, call, input| {
        let app = project_of(cx, call)?;
        let context = context_of(cx);
        let keymap = app.keymap.keymap();
        let unsaved = unsaved(app.documents.store());
        let registry = &app.registry;
        let catalog = app.runner.catalog();
        let entries = registry
            .all::<webcyclone_core::api::commands::Command>()
            .into_iter();
        let commands = entries
            .filter(|entry| {
                let plugin = input.plugin.as_deref();
                plugin.is_none_or(|plugin| entry.plugin.as_str() == plugin)
            })
            .map(|entry| {
                let command = &entry.value;
                let facts = Facts {
                    confirmation_answer: registry.is_confirmation_answer(&command.id),
                    unsaved,
                };
                let closed = policy::closed(&command.id, facts);
                Command {
                    id: command.id.clone(),
                    title: registry.text(entry.plugin.as_str(), &command.title_key, "en"),
                    plugin: entry.plugin.to_string(),
                    parameters: command
                        .parameters
                        .iter()
                        .map(|parameter| Parameter {
                            name: parameter.name.clone(),
                            kind: parameter.kind.into(),
                            required: parameter.required,
                        })
                        .collect(),
                    condition: command.condition.clone(),
                    available: catalog.check(&command.id, &context).is_ok(),
                    action: is_action(command),
                    keys: keys_of(&keymap, &command.id),
                    closed: closed.map(|(code, _, _)| code.as_str().to_owned()),
                }
            })
            .collect();
        Ok(CommandsListAnswer { commands })
    });
    handlers.long::<CommandsExecute>(execute);
}

/// The keys that run `command` now, the strongest first, each with the binding that gives it.
pub(super) fn keys_of(keymap: &Keymap, command: &str) -> Vec<Binding> {
    let bindings = keymap.bindings();
    keymap
        .shortcuts(command)
        .iter()
        .filter_map(|keys: &Keys| {
            let mut of_it = bindings.iter().rev();
            let binding =
                of_it.find(|binding| binding.command == command && binding.keys == *keys)?;
            let (layer, plugin, line) = match &binding.source {
                Source::Default => (Layer::Default, None, None),
                Source::Plugin(plugin) => (Layer::Plugin, Some(plugin.to_string()), None),
                Source::User { line } => (Layer::User, None, u32::try_from(*line).ok()),
            };
            Some(Binding {
                keys: keys.to_string(),
                context: binding.context.as_ref().map(ToString::to_string),
                layer,
                plugin,
                line,
            })
        })
        .collect()
}

fn execute(
    cx: &mut State,
    call: Call,
    input: CommandsExecuteInput,
) -> Pending<CommandsExecuteAnswer> {
    let app = match project_of(cx, &call) {
        Ok(app) => app,
        Err(error) => return Pending::ready(Err(error)),
    };
    let id = input.command.clone();
    let registry = app.registry.clone();
    let facts = Facts {
        confirmation_answer: registry.is_confirmation_answer(&id),
        unsaved: unsaved(app.documents.store()),
    };
    if let Err(error) = policy::may_execute(&id, facts) {
        return Pending::ready(Err(error));
    }
    // Unknown or not available here: said before anything is committed, with what the agent can do about it.
    let context = context_of(cx);
    if let Err(error) = app.runner.catalog().check(&id, &context) {
        let error = match error.code.as_str() {
            "commands.unknown" => {
                unless_not_registered(&app, "command", &id, "commands.list", error)
            }
            "commands.unavailable" => {
                let entry = registry.find::<webcyclone_core::api::commands::Command>(&id);
                let condition = entry.and_then(|entry| entry.value.condition.clone());
                acting::unavailable(error, condition.as_deref())
            }
            _ => error,
        };
        return Pending::ready(Err(error));
    }
    let kinds = registry.find::<webcyclone_core::api::commands::Command>(&id);
    let args = input.arguments(|name| {
        let parameters = kinds.as_ref().map(|entry| entry.value.parameters.clone());
        let parameter = parameters?
            .into_iter()
            .find(|parameter| parameter.name == name);
        parameter.map(|parameter| parameter.kind)
    });
    // What the plugin starts in this call is the agent's: the core asks the same rule (AG-5).
    registry.set_agent_rule(agent_rule(&app));

    // The command waits for its turn in the queue of the repository, then runs on the main thread.
    let (go, turn) = async_channel::bounded::<()>(1);
    let (ended, end) = async_channel::bounded::<Result<u64, ApiError>>(1);
    let root = app.root.clone();
    let running = id.clone();
    let main = cx.main_thread();
    // Every step on the main thread is the agent's: what the command makes run there — the events of the documents it
    // edits, a plugin it wakes — is a call of the agent (docs/decisions/0102).
    program::spawn(
        cx,
        webcyclone_core::ForAgent::new(async move {
            if turn.recv().await.is_err() {
                return; // its turn never came: nothing runs
            }
            let began = Instant::now();
            let asked = running.clone();
            let started = main.update(move |s, tx| {
                // The window may have another project by now.
                let is_open = s
                    .project
                    .as_ref()
                    .is_some_and(|project| project.root == root);
                is_open.then(|| run_for_agent(s, &asked, args, tx))
            });
            let result = match started.await {
                Ok(Some(Ok(AgentRun::Done(done)))) => done,
                Ok(Some(Ok(AgentRun::Started(call)))) => call.await,
                Ok(Some(Err(error))) => Err(error),
                Ok(None) | Err(_) => Err(acting::gone(&format!("command {running}"))),
            };
            let milliseconds = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = ended.send(result.map(|()| milliseconds)).await;
        }),
    );

    let took = Arc::new(Mutex::new(0));
    let noted = took.clone();
    let waiting = call.clone();
    let subject = t!("agent_changes.ran", command = id).into_owned();
    let declared = WRITTEN.iter().map(|path| (*path).to_owned()).collect();
    let named = subject.clone();
    let changed = agent_changes::change(
        cx,
        &call,
        "commands.execute",
        &named,
        declared,
        move |root| {
            // Past its deadline or cancelled: what has not started is not done.
            if !waiting.may_start() {
                return Err(acting::not_started(&subject));
            }
            go.send_blocking(()).map_err(|_| acting::gone(&subject))?;
            let milliseconds = wait(end.recv()).map_err(|_| acting::gone(&subject))??;
            *noted.lock().unwrap_or_else(PoisonError::into_inner) = milliseconds;
            WRITTEN
                .iter()
                .map(|path| Written::now(root, path))
                .collect()
        },
    );
    Pending::new(async move {
        let applied = changed.await?;
        let milliseconds = *took.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(CommandsExecuteAnswer {
            command: id,
            milliseconds,
            change: applied.commit,
        })
    })
}
