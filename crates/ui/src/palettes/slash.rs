//! The groups of commands of Search Everywhere (N56, NV-66, docs/decisions/0185): `/` at the start of a query lists the
//! settings and the plugins with commands, `/git ` the commands of one of them, `/settings ` the settings with their
//! values. A setting that is on or off is turned by Enter in its row, another one is opened in the window of the
//! settings.

use std::collections::BTreeSet;

use rune::Tx;
use webcyclone_core::{
    ContextKeys, SettingsLayer,
    api::{
        icons::{ActionIcon, Icon},
        settings::{Setting, Settings as _},
        values::Value,
    },
    fuzzy_score,
};

use super::{Decor, Row, Target, actions, find_actions, matched, refresh};
use crate::{project::Project, settings_window, window::State};

/// The group of the settings, before the ones of the plugins.
const SETTINGS: &str = "settings";

/// The group a query begins with, and what is looked for in it once a space ended its name. A second `/` makes the
/// query a path.
fn parts(query: &str) -> Option<(&str, Option<&str>)> {
    let rest = query.trim_start().strip_prefix('/')?;
    if rest.contains('/') {
        return None;
    }
    Some(match rest.split_once(' ') {
        Some((group, wanted)) => (group, Some(wanted.trim())),
        None => (rest, None),
    })
}

/// The plugin of a command.
fn plugin_of(command: &str) -> &str {
    command.rsplit_once('.').map_or("", |(plugin, _)| plugin)
}

/// The rows of a query; `None`: it asks for no group there is, and is looked for as any other.
pub(super) fn rows(query: &str, project: &Project, context: &ContextKeys) -> Option<Vec<Row>> {
    let (group, wanted) = parts(query)?;
    let group = group.to_lowercase();
    let Some(wanted) = wanted else {
        let rows = groups(&group, project, context);
        return (!rows.is_empty()).then_some(rows);
    };
    if group == SETTINGS {
        return Some(settings(wanted, project));
    }
    let of_the_group = |row: &Row| match &row.target {
        Target::Action(command) => plugin_of(command) == group,
        _ => false,
    };
    if !find_actions("", project, context).iter().any(of_the_group) {
        return None;
    }
    let found = find_actions(wanted, project, context).into_iter();
    Some(found.filter(of_the_group).collect())
}

/// The groups whose names begin so.
fn groups(start: &str, project: &Project, context: &ContextKeys) -> Vec<Row> {
    let actions = find_actions("", project, context);
    let plugins = actions.iter().filter_map(|row| match &row.target {
        Target::Action(command) => Some(plugin_of(command).to_owned()),
        _ => None,
    });
    let plugins: BTreeSet<String> = plugins.collect();
    let plugins = plugins.into_iter().map(|plugin| {
        let name = project.registry.plugin_name(&plugin, "en");
        (plugin, name.unwrap_or_default())
    });
    let title = rust_i18n::t!("commands.open_settings").into_owned();
    let all = std::iter::once((SETTINGS.to_owned(), title)).chain(plugins);
    let found = all.filter(|(group, _)| group.starts_with(start));
    let rows = found.map(|(group, title)| Row {
        label: format!("/{group}"),
        matches: Vec::new(),
        detail: Some(title),
        keys: None,
        available: true,
        group: None,
        target: Target::Group(group),
        decor: Decor::default(),
    });
    rows.collect()
}

/// The settings by their keys, or by the words that say what they are.
fn settings(wanted: &str, project: &Project) -> Vec<Row> {
    let words: Vec<String> = wanted.split_whitespace().map(str::to_lowercase).collect();
    let entries = project.registry.all::<Setting>().into_iter();
    let mut found: Vec<(i64, Row)> = entries
        .filter_map(|entry| {
            let setting = &entry.value;
            let plugin = entry.plugin.as_str();
            let says = project
                .registry
                .text(plugin, &setting.description_key, "en");
            let lower = says.to_lowercase();
            let is_said = words.iter().all(|word| lower.contains(word));
            let score = match fuzzy_score(wanted, &setting.key) {
                Some(score) => i64::from(score),
                None if is_said => i64::MIN,
                None => return None,
            };
            let row = Row {
                matches: matched(wanted, &setting.key),
                label: setting.key.clone(),
                detail: Some(says),
                keys: None,
                available: true,
                group: None,
                target: Target::Setting(setting.key.clone()),
                decor: Decor {
                    icon: Some(Icon::Action(ActionIcon::Settings).into()),
                    is_on: is_on(project, &setting.key),
                    ..Decor::default()
                },
            };
            Some((score, row))
        })
        .collect();
    found.sort_by(|(score, row), (other, another)| {
        other.cmp(score).then_with(|| row.label.cmp(&another.label))
    });
    found.into_iter().map(|(_, row)| row).collect()
}

/// Whether a setting is on; `None`: it is not one that is on or off.
pub(super) fn is_on(project: &Project, key: &str) -> Option<bool> {
    match project.settings.get(key.to_owned()) {
        Ok(Value::Boolean(is_on)) => Some(is_on),
        _ => None,
    }
}

/// Turns a setting that is on or off where its value is now, so that the change is seen, as in the window of the
/// settings.
pub(super) fn turn(project: &Project, key: &str) {
    let settings = &project.settings;
    let is_on = is_on(project, key) == Some(true);
    let layer = settings.origin(key).ok().flatten();
    let layer = layer.unwrap_or(SettingsLayer::User);
    match settings.set(layer, key, Value::Boolean(!is_on)) {
        Ok(call) => call.detach(),
        Err(error) => project.messages.command_refused(error),
    }
}

/// A group goes into the field with the space after which its commands are listed.
pub(super) fn choose_group(s: &mut State, group: &str) {
    if let Some(palette) = &mut s.palettes.open {
        let text = format!("/{group} ");
        palette.query = rune::TextEdit::new(&text);
        palette.query.set_caret(text.len());
        refresh(s, true);
    }
}

/// A setting that is on or off is turned, and the list stays; another one is shown in its window.
pub(super) fn choose_setting(s: &mut State, key: &str, tx: &mut Tx) {
    let Some(project) = &s.project else {
        return;
    };
    if is_on(project, key).is_some() {
        turn(project, key);
        return;
    }
    // It closes the palette.
    settings_window::open_with(s, key, tx);
}

/// The rows of the settings and of the commands that turn something follow their values. Whether one of them changed.
pub(super) fn poll(s: &mut State) -> bool {
    let (Some(palette), Some(project)) = (&s.palettes.open, &s.project) else {
        return false;
    };
    let changed = palette.rows.iter().any(|row| match &row.target {
        Target::Setting(key) => row.decor.is_on != is_on(project, key),
        _ => false,
    }) || actions::is_stale(s);
    if changed {
        refresh(s, false);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N56, NV-66: the name of a group ends at a space; a path is no group.
    #[test]
    fn n56_nv66_the_parts_of_a_query() {
        assert_eq!(parts("/"), Some(("", None)));
        assert_eq!(parts("/git"), Some(("git", None)));
        assert_eq!(parts("/git "), Some(("git", Some(""))));
        assert_eq!(parts("/git  new branch"), Some(("git", Some("new branch"))));
        assert_eq!(parts("/src/main.ts"), None);
        assert_eq!(parts("src/"), None);
        assert_eq!(plugin_of("acme.tools.greet"), "acme.tools");
    }
}
