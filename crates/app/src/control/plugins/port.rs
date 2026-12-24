//! `plugins.port` (step 3 of stage 6, AG-12; docs/decisions/0125, 0130): begins the port of a global third-party
//! plugin to Rust and answers its task. One change of the repository of the configuration: a draft is frozen first as
//! `plugins.freeze` freezes it, with its refusals, then `rust/` is written by the code the person's command runs too
//! (`crate::port::begin`) — `rust/src/lib.rs` when it is not there, `rust/TASK.md` anew. The answer comes when the
//! host reads the folder again: its port is `project`.

use std::sync::{Arc, Mutex};

use rust_i18n::t;
use webcyclone_config_repository::Written;
use webcyclone_control_api::{
    Call, Handlers, Pending,
    commands::acting as calls,
    plugins::{PluginInput, PluginsPort, PluginsPortAnswer, PortTask, acting},
};
use webcyclone_core::api::plugins::PortState;
use webcyclone_plugin_host::{
    lifecycle::Origin,
    port::{SOURCES, TASK},
};
use webcyclone_ui::State;

use super::{
    super::acting::wait,
    act::{answer, not_found, snapshot_changed, status_of, third_party},
};
use crate::{agent_changes, port};

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<PluginsPort>(begin);
}

fn begin(cx: &mut State, call: Call, input: PluginInput) -> Pending<PluginsPortAnswer> {
    let PluginInput { plugin: id } = input;
    let (plugins, service, status) = match third_party(cx, &call, &id) {
        Ok(found) => found,
        Err(error) => return Pending::ready(Err(error)),
    };
    if status.origin == Origin::Project {
        return Pending::ready(Err(acting::of_a_project(&id)));
    }
    let name = port::name_of(&status);
    let subject = t!("agent_changes.ported", plugin = id).into_owned();
    let task: Arc<Mutex<Option<PortTask>>> = Arc::default();
    let (acting_on, waiting, named, told) =
        (plugins.clone(), call.clone(), id.clone(), task.clone());
    let changed = agent_changes::change(
        cx,
        &call,
        "plugins.port",
        &subject,
        vec![format!("plugins/{id}/")],
        move |root| {
            if !waiting.may_start() {
                return Err(calls::not_started(&format!("plugin {named}")));
            }
            // A draft is frozen first, as `plugins.freeze` freezes it: one change with the start of the port.
            let mut written = match status.frozen {
                true => Vec::new(),
                false => snapshot_changed(root, &named, || wait(acting_on.freeze(&named)))?,
            };
            let (task, begun) = wait(port::begin(&acting_on, &named, &name))?;
            let folder = format!("plugins/{named}");
            let mut files: Vec<String> = begun
                .written
                .iter()
                .map(|file| format!("{SOURCES}/{file}"))
                .collect();
            files.push(TASK.to_owned());
            written.extend(files.into_iter().map(|file| Written {
                bytes: std::fs::read(begun.facts.folder.join(&file)).ok(),
                path: format!("{folder}/{file}"),
            }));
            *told
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(task);
            Ok(written)
        },
    );
    Pending::new(async move {
        let applied = changed.await?;
        let task = task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .ok_or_else(|| calls::gone(&format!("plugin {id}")))?;
        // The host reads the folder again after the port: its answer is the plugin with the project of its port.
        let changes = plugins.subscribe();
        loop {
            let status = status_of(&plugins, &id).ok_or_else(|| not_found(&plugins, &id))?;
            if status.port != PortState::None {
                return Ok(PluginsPortAnswer {
                    plugin: answer(&service, status),
                    change: applied.commit,
                    task,
                });
            }
            // A change of a status wakes this; nothing else does (docs/decisions/0066).
            if changes.recv().await.is_err() {
                return Err(calls::gone(&format!("plugin {id}")));
            }
        }
    })
}
