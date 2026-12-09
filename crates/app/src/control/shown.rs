//! What the methods that read what the person sees of the plugins share (docs/decisions/0107): whose things they
//! read, and what a refusal of a plugin that cannot answer says of its state.
//!
//! **Whose.** The rule of `plugins.log` (step 4 of stage 5, docs/decisions/0096): the plugins of the project whose
//! statuses its host of third-party plugins has — `global` and `project` in `plugins.list`, the ones the window
//! Plugins lists below the built-in ones. A contribution is read when its plugin is one of them; a contribution of the
//! core or of a built-in plugin is refused (`plugin.built-in`), not given empty as `plugins.log` gives the console of
//! a built-in plugin: what WebCyclone shows is about the person's project — files, version control, messages of git.

use std::collections::BTreeSet;

use webcyclone_control_api::plugins::acting;
use webcyclone_core::{
    TrustLevel,
    api::{
        errors::ApiError,
        plugins::{PluginState, Plugins as _},
    },
};

use crate::application::Application;

/// The ids of the third-party plugins of the project: the statuses of its host, and the plugins its registry has as
/// third-party — the same ones in the application, where only the host registers a third-party plugin.
pub(super) fn third_party(app: &Application) -> BTreeSet<String> {
    let statuses = app.plugins.statuses();
    let mut ids: BTreeSet<String> = statuses.into_iter().map(|status| status.id).collect();
    let registered = app.registry.plugins().into_iter();
    let registered = registered.filter(|info| info.trust == TrustLevel::ThirdParty);
    ids.extend(registered.map(|info| info.id.to_string()));
    ids
}

/// Whether a contribution of `plugin` is one of a third-party plugin of the project: the registry has the plugin as
/// third-party.
pub(super) fn is_theirs(app: &Application, plugin: &str) -> bool {
    let info = app.registry.plugin(plugin);
    info.is_some_and(|info| info.trust == TrustLevel::ThirdParty)
}

/// The plugins a method reads about: the one `plugin` names, or every third-party plugin of the project. A built-in
/// plugin is refused with `built_in`; an id of no plugin of the project is `plugin.not-found` with the nearest ids.
pub(super) fn plugins_named(
    app: &Application,
    plugin: Option<&str>,
    built_in: impl FnOnce(&str) -> ApiError,
) -> Result<BTreeSet<String>, ApiError> {
    let theirs = third_party(app);
    let Some(plugin) = plugin else {
        return Ok(theirs);
    };
    if theirs.contains(plugin) {
        return Ok(BTreeSet::from([plugin.to_owned()]));
    }
    let info = app.registry.plugin(plugin);
    if info.is_some_and(|info| info.trust == TrustLevel::BuiltIn) {
        return Err(built_in(plugin));
    }
    Err(acting::not_found(plugin, theirs.iter().map(String::as_str)))
}

/// The codes of a call that did not get an answer from the code of the plugin — it waits, loads, did not answer in
/// time, trapped —: the method is refused with them. Any other error is what the handler answered, and the window
/// shows it.
pub(super) fn is_unanswered(code: &str) -> bool {
    code.starts_with("call.")
        || code.starts_with("engine.")
        || matches!(
            code,
            "plugin.not-now"
                | "plugin.loading"
                | "plugin.trap"
                | "plugin.stack-overflow"
                | "plugin.out-of-memory"
                | "plugin.engine"
                | "plugin.unknown"
        )
}

/// The refusal of a call the plugin did not answer, with its state now, as `plugins.list` says it (AG-6).
pub(super) fn with_state(
    error: ApiError,
    plugins: &crate::plugins_service::PluginsService,
    plugin: &str,
) -> ApiError {
    let all = plugins.all().unwrap_or_default();
    let mut error = error;
    if let Some(summary) = all.iter().find(|summary| summary.id == plugin) {
        let state = match &summary.state {
            PluginState::Found => "found",
            PluginState::Sleeping => "sleeping",
            PluginState::WaitsForWindow => "waits-for-window",
            PluginState::Running => "running",
            PluginState::WaitsForPermissions => "waits-for-permissions",
            PluginState::Failed(_) => "failed",
            PluginState::Disabled => "disabled",
            PluginState::SafeMode => "safe-mode",
            PluginState::UntrustedProject => "untrusted-project",
        };
        error = webcyclone_control_api::tool_windows::refusals::with_state(error, state);
    }
    error
}
