//! Whose a thing is that a third-party plugin put into the window: a tool window, its button, a command, an item of the
//! status bar. A plugin does not pass for the program (docs/decisions/0084, 0213), and two plugins may call their windows
//! alike, or as a window of the program is called.

use std::borrow::Cow;

use webcyclone_core::{
    CLIENT_PREFIX, Registry, TrustLevel, api::language_servers::LanguageServer, client_of_server,
};

/// The plugin that a person sees behind a plugin: the program makes the client of a language server, and the server is of the
/// plugin that describes it (docs/decisions/0077, 0215).
fn behind<'a>(registry: &Registry, plugin: &'a str) -> Cow<'a, str> {
    if !plugin.starts_with(CLIENT_PREFIX) {
        return plugin.into();
    }
    let servers = registry.all::<LanguageServer>().into_iter();
    let mut of_the_client = servers.filter(|entry| client_of_server(&entry.value.id) == plugin);
    match of_the_client.next() {
        Some(entry) => entry.plugin.to_string().into(),
        None => plugin.into(),
    }
}

/// The name of a third-party plugin; `None`: the plugin is a part of the program, or is not there.
pub(crate) fn name(registry: &Registry, plugin: &str) -> Option<String> {
    let plugin = behind(registry, plugin);
    let info = registry.plugin(&plugin)?;
    if info.trust != TrustLevel::ThirdParty {
        return None;
    }
    registry.plugin_name(&plugin, &rust_i18n::locale())
}

/// Which third-party plugin it is, `Name (id)`, as its cards and its questions say it.
pub(crate) fn full(registry: &Registry, plugin: &str) -> Option<String> {
    let name = name(registry, plugin)?;
    Some(format!("{name} ({})", behind(registry, plugin)))
}

/// What stands beside `title` of a thing of a third-party plugin: the name of the plugin, or its id where the thing has
/// that name itself.
pub(crate) fn beside(registry: &Registry, plugin: &str, title: &str) -> Option<String> {
    let name = name(registry, plugin)?;
    Some(match name == title {
        true => behind(registry, plugin).into_owned(),
        false => name,
    })
}

/// `title` with whose it is, where there is one line for both: a tooltip.
pub(crate) fn said_with(registry: &Registry, plugin: &str, title: &str) -> String {
    match beside(registry, plugin, title) {
        Some(whose) => format!("{title} — {whose}"),
        None => title.to_owned(),
    }
}
