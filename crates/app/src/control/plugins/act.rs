//! `plugins.create`, `plugins.reload`, `plugins.freeze`, `plugins.unfreeze` (step 5 of stage 5, AG-3, AG-4, AG-5;
//! docs/decisions/0092, 0097): what an agent does to a plugin.
//!
//! - **Create**: the template of the SDK this binary has ([`template`]), with the id and the name of the agent, checked
//!   by the rules of the core for a third-party plugin; a global plugin only, in a new folder — one that is there is
//!   `plugin.exists` and is not touched. One change of the repository of the configuration; every open project
//!   registers it at once, a draft, with nothing granted: what it asks for waits for the person.
//! - **Reload**: the reload of the window Plugins, of a plugin of the project too — it changes no file. The answer is
//!   the plugin after it: its manifest read again, its code loaded anew when it was loaded.
//! - **Freeze, unfreeze**: the ones of the window Plugins, of a global plugin only, each one change — the snapshot
//!   `frozen/` written or removed, in the turn of the change. Unfreezing asks nothing: its change rolls back with the
//!   snapshot (question 2 of the report of step 2, a working assumption).

use std::path::{Path, PathBuf};

use gpui_kit::App;
use rust_i18n::t;
use webcyclone_config_repository::{Written, write_file};
use webcyclone_control_api::{
    Call, Handlers, Pending,
    commands::acting as calls,
    plugins::{
        Plugin, PluginAnswer, PluginInput, PluginsCreate, PluginsCreateAnswer, PluginsCreateInput,
        PluginsFreeze, PluginsReload, PluginsUnfreeze, acting,
    },
};
use webcyclone_core::{
    GrantPlace, TrustLevel, api::errors::ApiError, third_party_plugin_id, third_party_plugin_name,
};
use webcyclone_plugin_host::lifecycle::{
    Origin, PluginState, PluginStatus, ProjectPlugins, frozen::FROZEN,
};

use super::super::acting::{project_of, wait};
use crate::{agent_changes, plugins_service::PluginsService, projects};

mod template;

pub(super) fn register(handlers: &mut Handlers<App>) {
    handlers.long::<PluginsCreate>(create);
    handlers.long::<PluginsReload>(reload);
    handlers.long::<PluginsFreeze>(|cx, call, input| frozen(cx, call, input, true));
    handlers.long::<PluginsUnfreeze>(|cx, call, input| frozen(cx, call, input, false));
}

fn create(cx: &mut App, call: Call, input: PluginsCreateInput) -> Pending<PluginsCreateAnswer> {
    let PluginsCreateInput { id, name } = input;
    let name = name.unwrap_or_else(|| id.clone());
    let checked = (|| -> Result<PathBuf, ApiError> {
        third_party_plugin_id(&id)?;
        third_party_plugin_name(&name, &format!("plugins.create: name of {id}"))?;
        let paths = projects::process(cx)
            .user
            .ok_or_else(agent_changes::no_settings)?;
        let folder = paths.plugins().join(&id);
        // A `stat`, as the opening of a project does: said before anything is committed; checked again below.
        if folder.exists() {
            return Err(acting::exists(&id, &folder));
        }
        Ok(folder)
    })();
    let folder = match checked {
        Ok(folder) => folder,
        Err(error) => return Pending::ready(Err(error)),
    };
    let files = template::files(&id, &name);
    let names: Vec<String> = files.iter().map(|(path, _)| (*path).to_owned()).collect();
    // The question about its permissions says that an agent made it (PL-15, docs/decisions/0102).
    let answers = projects::process(cx)
        .plugins
        .borrow()
        .as_ref()
        .map(|plugins| plugins.answers().clone());
    let subject = t!("agent_changes.created", plugin = id).into_owned();
    let waiting = call.clone();
    let made = id.clone();
    let changed = agent_changes::change(
        cx,
        &call,
        "plugins.create",
        &subject,
        vec![format!("plugins/{id}/")],
        move |root| {
            if !waiting.may_start() {
                return Err(calls::not_started(&format!("plugin {made}")));
            }
            let plugins = root.join("plugins");
            let folder = plugins.join(&made);
            std::fs::create_dir_all(&plugins).map_err(|_| acting::exists(&made, &folder))?;
            // Never over a folder that is there: one that came meanwhile is not touched.
            std::fs::create_dir(&folder).map_err(|_| acting::exists(&made, &folder))?;
            // Before the plugin is registered: a mark that cannot be written holds in this run.
            if let Some(answers) = &answers {
                let _ = answers.note_created_by_agent(&made, &GrantPlace::Global);
            }
            files
                .iter()
                .map(|(path, text)| {
                    write_file(root, &format!("plugins/{made}/{path}"), text.as_bytes())
                })
                .collect()
        },
    );
    Pending::new(async move {
        let applied = changed.await?;
        Ok(PluginsCreateAnswer {
            id,
            folder: folder.display().to_string(),
            files: names,
            change: applied.commit.unwrap_or_default(),
        })
    })
}

/// The third-party plugin `id` of the project of the call: its plugins, the service that says them, and its status, the
/// global one first.
pub(super) fn third_party(
    cx: &App,
    call: &Call,
    id: &str,
) -> Result<(ProjectPlugins, PluginsService, PluginStatus), ApiError> {
    let app = project_of(cx, call)?;
    if app
        .registry
        .plugin(id)
        .is_some_and(|info| info.trust == TrustLevel::BuiltIn)
    {
        return Err(acting::built_in(id));
    }
    let status = status_of(&app.plugins, id).ok_or_else(|| not_found(&app.plugins, id))?;
    Ok((app.plugins.clone(), app.plugins_service.clone(), status))
}

/// No third-party plugin `id` in the project: the refusal names the nearest ids of the ones that are (AG-6).
pub(super) fn not_found(plugins: &ProjectPlugins, id: &str) -> ApiError {
    let statuses = plugins.statuses();
    acting::not_found(id, statuses.iter().map(|status| status.id.as_str()))
}

/// The status of the plugin `id` in the project: the global one when both have the id (PL-20).
pub(super) fn status_of(plugins: &ProjectPlugins, id: &str) -> Option<PluginStatus> {
    let mut statuses: Vec<PluginStatus> = plugins
        .statuses()
        .into_iter()
        .filter(|status| status.id == id)
        .collect();
    statuses.sort_by_key(|status| status.origin);
    statuses.into_iter().next()
}

/// The plugin as `plugins.list` gives it.
pub(super) fn answer(service: &PluginsService, status: PluginStatus) -> Plugin {
    Plugin::of(service.summary(status))
}

fn reload(cx: &mut App, call: Call, input: PluginInput) -> Pending<PluginAnswer> {
    let PluginInput { plugin: id } = input;
    let (plugins, service, _) = match third_party(cx, &call, &id) {
        Ok(found) => found,
        Err(error) => return Pending::ready(Err(error)),
    };
    Pending::new(async move {
        // Ends when the code of a woken plugin is loaded anew or failed, with its status told; at once for one that
        // sleeps: the status after it is the answer (item 8 of the fixes of review A, docs/decisions/0102).
        plugins.reload(&id).await?;
        let changes = plugins.subscribe();
        loop {
            let status = status_of(&plugins, &id).ok_or_else(|| not_found(&plugins, &id))?;
            // A folder read again is registered by the task of the project a moment later.
            if status.state != PluginState::Found {
                return Ok(PluginAnswer {
                    plugin: answer(&service, status),
                    change: None,
                });
            }
            // A change of a status wakes this; nothing else does (docs/decisions/0066).
            if changes.recv().await.is_err() {
                return Err(calls::gone(&format!("plugin {id}")));
            }
        }
    })
}

/// Freezes (`freeze`) or unfreezes a global plugin as one change: the files of `frozen/` written or removed.
fn frozen(cx: &mut App, call: Call, input: PluginInput, freeze: bool) -> Pending<PluginAnswer> {
    let PluginInput { plugin: id } = input;
    let (plugins, service, status) = match third_party(cx, &call, &id) {
        Ok(found) => found,
        Err(error) => return Pending::ready(Err(error)),
    };
    if status.origin == Origin::Project {
        return Pending::ready(Err(acting::of_a_project(&id)));
    }
    let (method, subject) = match freeze {
        true => (
            "plugins.freeze",
            t!("agent_changes.froze", plugin = id).into_owned(),
        ),
        false => (
            "plugins.unfreeze",
            t!("agent_changes.unfroze", plugin = id).into_owned(),
        ),
    };
    let acting_on = plugins.clone();
    let waiting = call.clone();
    let named = id.clone();
    let changed = agent_changes::change(
        cx,
        &call,
        method,
        &subject,
        vec![format!("plugins/{id}/")],
        move |root| {
            if !waiting.may_start() {
                return Err(calls::not_started(&format!("plugin {named}")));
            }
            snapshot_changed(root, &named, || match freeze {
                true => wait(acting_on.freeze(&named)),
                false => wait(acting_on.unfreeze(&named)),
            })
        },
    );
    Pending::new(async move {
        let applied = changed.await?;
        let status = status_of(&plugins, &id).ok_or_else(|| not_found(&plugins, &id))?;
        Ok(PluginAnswer {
            plugin: answer(&service, status),
            change: applied.commit,
        })
    })
}

/// What `change` — a freeze or an unfreeze of the global plugin `id` — did to `frozen/` of its folder in the
/// directory of the settings `root`: the files written and the ones removed, for the commit of the change.
pub(super) fn snapshot_changed(
    root: &Path,
    id: &str,
    change: impl FnOnce() -> Result<(), ApiError>,
) -> Result<Vec<Written>, ApiError> {
    let snapshot = format!("plugins/{id}/{FROZEN}");
    let before = files_in(&root.join(&snapshot));
    change()?;
    let after = files_in(&root.join(&snapshot));
    let written = after.iter().map(|path| {
        let bytes = std::fs::read(root.join(&snapshot).join(path)).ok();
        Written {
            path: format!("{snapshot}/{path}"),
            bytes,
        }
    });
    let removed = before
        .iter()
        .filter(|path| !after.contains(path))
        .map(|path| Written {
            path: format!("{snapshot}/{path}"),
            bytes: None,
        });
    Ok(written.chain(removed).collect())
}

/// The files under `folder`, relative, with `/`; none when there is no folder.
fn files_in(folder: &Path) -> Vec<String> {
    fn walk(folder: &Path, prefix: &str, found: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = format!("{prefix}{name}");
            match entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                true => walk(&entry.path(), &format!("{relative}/"), found),
                false => found.push(relative),
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, "", &mut found);
    found.sort();
    found
}
