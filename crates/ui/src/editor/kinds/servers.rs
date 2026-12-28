//! Who answers for TypeScript and JavaScript when a plugin of the person brings a language server for them too (PL-11, L2,
//! docs/decisions/0215): the one of the project first and the one of the plugin where that has nothing to say, or one of them
//! alone. The person chooses in a list over the status bar; the choice holds where the plugin is, elsewhere it says nothing.
//! The program behind the window does what is chosen (`crates/app/src/language_servers.rs`).

use rust_i18n::t;
use webcyclone_core::{
    SettingsLayer,
    api::{
        errors::ApiError,
        language_servers::LanguageServer,
        settings::Setting,
        values::{Value, ValueKind},
    },
    client_of_server,
};

use super::lists;
use crate::{
    editor::{
        language::tools,
        menu::view::{List, open_list},
    },
    menus::{Item, Line},
    whose,
    window::State,
};

/// The id of the server of a plugin that answers alone, [`PROGRAM`] for the one of the project alone; empty: both.
pub const SETTING: &str = "editor.typescript-answers";
pub const PROGRAM: &str = "program";
/// Opens the list.
pub const CHOOSE: &str = "editor.choose-typescript-server";
/// The languages it is about.
pub const LANGUAGES: [&str; 4] = [
    "typescript",
    "typescriptreact",
    "javascript",
    "javascriptreact",
];

/// The ids of the rows: `only:` goes on with the id of the server; the ones that start a server anew are commands.
const BOTH: &str = "both";
const ONLY: &str = "only:";
/// The list stands over the items of the plugins.
const OVER: &str = "status-right";

/// Whether a server is for some of the languages.
pub fn is_for_typescript(server: &LanguageServer) -> bool {
    let mut languages = server.languages.iter();
    languages.any(|language| LANGUAGES.contains(&language.as_str()))
}

/// The servers of plugins for the languages: their ids and names, in the order they came.
fn servers_of(s: &State) -> Vec<(String, String)> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let registry = &project.registry;
    let all = registry.all::<LanguageServer>().into_iter();
    let own = all.filter(|entry| is_for_typescript(&entry.value));
    let named = own.map(|entry| {
        let plugin = entry.plugin.as_str();
        let title = registry.text(plugin, &entry.value.title_key, "en");
        // A plugin may call its server as the one of the program is called.
        let title = match whose::beside(registry, plugin, &title) {
            Some(whose) => format!("{title} ({whose})"),
            None => title,
        };
        (entry.value.id.clone(), title)
    });
    named.collect()
}

fn chosen(s: &State) -> String {
    let settings = s.project.as_ref().map(|project| &project.settings);
    match settings.and_then(|settings| settings.value_in(SettingsLayer::User, SETTING)) {
        Some(Value::Text(chosen)) => chosen,
        _ => String::new(),
    }
}

/// The list; `false`: no plugin has such a server, or there is no text in front.
pub(super) fn choose(s: &mut State) -> bool {
    let servers = servers_of(s);
    if servers.is_empty() {
        return false;
    }
    let now = chosen(s);
    let is_there = |id: &str| servers.iter().any(|(server, _)| server == id);
    // A choice of a server that is not here says nothing here.
    let now = Some(now).filter(|now| now == PROGRAM || is_there(now));
    let both = t!("editor.kinds.servers.both").into_owned();
    let program = t!("editor.kinds.servers.program").into_owned();
    let mut lines = vec![
        lists::row(BOTH.into(), both, now.is_none()),
        lists::row(PROGRAM.into(), program, now.as_deref() == Some(PROGRAM)),
    ];
    for (id, name) in &servers {
        let words = t!("editor.kinds.servers.only", name = name).into_owned();
        let is_now = now.as_ref() == Some(id);
        lines.push(lists::row(format!("{ONLY}{id}"), words, is_now));
    }
    let line = match &now {
        None => 0,
        Some(now) if now == PROGRAM => 1,
        Some(now) => 2 + servers.iter().position(|(id, _)| id == now).unwrap_or(0),
    };
    lines.push(Line::Separator);
    for (id, name) in &servers {
        let words = t!("editor.kinds.servers.restart", name = name).into_owned();
        let command = format!("{}.restart", client_of_server(id));
        lines.push(Line::Item(Item::new(command, words)));
    }
    let list = List {
        lines,
        line,
        over: Some(OVER),
        chosen: Some(|s, row| {
            let to = match (row, row.strip_prefix(ONLY)) {
                (BOTH, _) => "",
                (PROGRAM, _) => PROGRAM,
                (_, Some(server)) => server,
                // A command.
                (_, None) => return false,
            };
            if let Err(error) = set(s, to)
                && let Some(project) = &s.project
            {
                project.messages.command_failed(error);
            }
            // What the person loses with the choice, where they look now.
            if let Some((_, name)) = servers_of(s).into_iter().find(|(id, _)| id == to) {
                let words = t!("editor.kinds.servers.no_symbols", name = name).into_owned();
                tools::say(&mut s.editor, words);
            }
            true
        }),
    };
    open_list(s, list);
    true
}

/// The choice is the person's, whatever a project says.
fn set(s: &State, to: &str) -> Result<(), ApiError> {
    if let Some(project) = &s.project {
        let to = Value::Text(to.to_owned());
        project
            .settings
            .set(SettingsLayer::User, SETTING, to)?
            .detach();
    }
    Ok(())
}

/// The setting of the choice, for the manifest of the plugin.
pub(super) fn contribution() -> Setting {
    Setting {
        key: SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(String::new()),
        description_key: "editor.kinds.settings.typescript_answers".into(),
        choices: Vec::new(),
        program: false,
    }
}
