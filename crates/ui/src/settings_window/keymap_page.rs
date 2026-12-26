//! The page of the keymap (UI-1): every action with the keys that run it, where and from which layer, and
//! what is wrong with the keys: a conflict with another binding, a shortcut of the system, typing.

use std::collections::{BTreeMap, HashMap};

use rust_i18n::t;
use webcyclone_core::{
    Binding, CommandCatalog, ContextKeys, Keymap, Keys, Reserved, Source, SystemShortcut,
};

use super::model::CHANGED;
use crate::{palettes::keys::label, projects::menu::table};

/// A row: one binding, or an action without any.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct KeymapRow {
    pub(super) title: String,
    pub(super) command: String,
    /// The menu that the action is in, else its plugin (UI-135), and the place of it among the others.
    pub(super) section: String,
    order: usize,
    pub(super) keys: Option<Keys>,
    /// When the binding works, as it is written.
    pub(super) context: Option<String>,
    pub(super) source: Option<Source>,
    /// Where the binding comes from, for people.
    pub(super) source_text: String,
    pub(super) issues: Vec<Issue>,
}

#[cfg(test)]
impl KeymapRow {
    /// A row with this place among the others, for the tests of what is made of rows.
    pub(super) fn of(section: &str, order: usize, command: &str, keys: &str) -> Self {
        Self {
            title: command.to_owned(),
            command: command.to_owned(),
            section: section.to_owned(),
            order,
            keys: Some(Keys::parse(keys).unwrap()),
            context: None,
            source: None,
            source_text: String::new(),
            issues: Vec::new(),
        }
    }
}

/// What is wrong with the keys of a binding.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Issue {
    /// Another action takes the keys where both work.
    LosesTo(String),
    /// The keys run this action where another one is bound to them too.
    WinsOver(String),
    Reserved(Reserved),
}

impl KeymapRow {
    pub(super) fn has_issues(&self) -> bool {
        !self.issues.is_empty()
    }

    /// The keys as the keymap file writes them.
    pub(super) fn keys_text(&self) -> String {
        self.keys
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    /// Whether the row is what a query asks for: the title or the id of the action, or the keys, written as
    /// in the file (`cmd-shift-a`, `cmd shift a`) or with the signs of the keys in any order (`⌘⇧A`).
    pub(super) fn matches(&self, query: &str) -> bool {
        if query.contains(CHANGED) {
            let is_yours = matches!(self.source, Some(Source::User { .. }));
            return is_yours && self.matches(&query.replace(CHANGED, " "));
        }
        let query = normalized(query);
        if query.is_empty() {
            return true;
        }
        let texts = [self.title.clone(), self.command.clone(), self.keys_text()];
        if texts.iter().any(|text| normalized(text).contains(&query)) {
            return true;
        }
        let Some(keys) = &self.keys else {
            return false;
        };
        if !query.contains(SIGNS) {
            return false;
        }
        let mut signs: Vec<char> = label(keys).to_lowercase().chars().collect();
        query
            .chars()
            .filter(|sign| !sign.is_whitespace())
            .all(|sign| {
                let found = signs.iter().position(|shown| *shown == sign);
                found.map(|found| signs.remove(found)).is_some()
            })
    }

    /// The text of the issues, one sentence each.
    pub(super) fn issue_text(&self) -> String {
        let issues = self.issues.iter().map(Issue::text);
        issues.collect::<Vec<_>>().join(" ")
    }
}

impl Issue {
    pub(super) fn text(&self) -> String {
        let text = match self {
            Self::LosesTo(other) => t!("settings_window.keymap.loses_to", action = other),
            Self::WinsOver(other) => t!("settings_window.keymap.wins_over", action = other),
            Self::Reserved(Reserved::Typing) => t!("settings_window.keymap.typing"),
            Self::Reserved(Reserved::System(shortcut)) => {
                t!("settings_window.keymap.system", what = system(*shortcut))
            }
        };
        text.into_owned()
    }
}

/// The signs of the modifiers as the palettes show them.
const SIGNS: [char; 5] = ['⌘', '⌃', '⌥', '⇧', '⇪'];

/// Lower case, with dashes and pluses as spaces and the spaces single: `Cmd-Shift-A` is `cmd shift a`.
fn normalized(text: &str) -> String {
    let text = text.to_lowercase().replace(['-', '+'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Puts rows in the order of their sections: the menus in their order, then the plugins by their names. The rows of a
/// section stay in the order they have.
pub(super) fn by_sections(rows: &[KeymapRow], shown: &mut [usize]) {
    // A menu is where its first command is; the ones of a plugin have no number.
    let mut places: HashMap<&str, usize> = HashMap::new();
    for row in rows {
        let place = places.entry(&row.section).or_insert(row.order);
        *place = row.order.min(*place);
    }
    shown.sort_by_cached_key(|at| {
        let section = rows[*at].section.as_str();
        (places.get(section).copied(), section.to_lowercase())
    });
}

/// The rows of a keymap: the actions in the order of their titles, each with its bindings, the strongest
/// first. `plugin_name` gives the name of a plugin for the source of a binding, `plugin_of` the plugin of a command.
pub(super) fn rows(
    keymap: &Keymap,
    catalog: &CommandCatalog,
    plugin_of: impl Fn(&str) -> Option<String>,
    plugin_name: impl Fn(&str) -> String,
    locale: &str,
) -> Vec<KeymapRow> {
    let actions = catalog.actions(&ContextKeys::default(), locale);
    let titles: BTreeMap<&str, &str> = actions
        .iter()
        .map(|action| (action.id.as_str(), action.title.as_str()))
        .collect();
    let title = |command: &str| {
        titles
            .get(command)
            .map_or(command, |title| title)
            .to_owned()
    };

    let menus = table::places();
    let section = |command: &str| match menus.get(command) {
        Some((order, menu)) => (*order, menu.clone()),
        None => {
            let plugin = plugin_of(command).map(|plugin| plugin_name(&plugin));
            (usize::MAX, plugin.unwrap_or_default())
        }
    };

    let bindings = keymap.bindings();
    let mut issues: Vec<Vec<Issue>> = vec![Vec::new(); bindings.len()];
    let index = |binding: &Binding| bindings.iter().position(|known| known == binding);
    for conflict in keymap.conflicts() {
        if let Some(loser) = index(&conflict.loser) {
            issues[loser].push(Issue::LosesTo(title(&conflict.winner.command)));
        }
        if let Some(winner) = index(&conflict.winner) {
            let issue = Issue::WinsOver(title(&conflict.loser.command));
            if !issues[winner].contains(&issue) {
                issues[winner].push(issue);
            }
        }
    }
    for clash in keymap.clashes() {
        if let Some(clashing) = index(&clash.binding) {
            issues[clashing].push(Issue::Reserved(clash.reserved));
        }
    }

    let mut rows: Vec<KeymapRow> = Vec::new();
    for (binding, issues) in bindings.iter().zip(issues).rev() {
        let source_text = match &binding.source {
            Source::Default => t!("settings_window.keymap.default").into_owned(),
            Source::Plugin(plugin) => {
                let name = plugin_name(plugin.as_str());
                t!("settings_window.keymap.plugin", plugin = name).into_owned()
            }
            Source::User { line } => t!("settings_window.keymap.user", line = line).into_owned(),
        };
        let (order, section) = section(&binding.command);
        rows.push(KeymapRow {
            title: title(&binding.command),
            command: binding.command.clone(),
            section,
            order,
            keys: Some(binding.keys.clone()),
            context: binding.context.as_ref().map(ToString::to_string),
            source: Some(binding.source.clone()),
            source_text,
            issues,
        });
    }
    for action in &actions {
        if !rows.iter().any(|row| row.command == action.id) {
            let (order, section) = section(&action.id);
            rows.push(KeymapRow {
                title: action.title.clone(),
                command: action.id.clone(),
                section,
                order,
                keys: None,
                context: None,
                source: None,
                source_text: String::new(),
                issues: Vec::new(),
            });
        }
    }
    // Stable: the bindings of an action stay the strongest first.
    rows.sort_by(|a, b| {
        a.title
            .cmp(&b.title)
            .then_with(|| a.command.cmp(&b.command))
    });
    rows
}

/// What a shortcut of the system does, for the row and for the window that gives a command its keys.
pub(crate) fn system(shortcut: SystemShortcut) -> String {
    use SystemShortcut::*;
    let text = match shortcut {
        HideApplication => t!("settings_window.system.hide_application"),
        HideOthers => t!("settings_window.system.hide_others"),
        Minimize => t!("settings_window.system.minimize"),
        SwitchApplication => t!("settings_window.system.switch_application"),
        SwitchWindow => t!("settings_window.system.switch_window"),
        Spotlight => t!("settings_window.system.spotlight"),
        InputSource => t!("settings_window.system.input_source"),
        CharacterViewer => t!("settings_window.system.character_viewer"),
        Screenshot => t!("settings_window.system.screenshot"),
        ForceQuit => t!("settings_window.system.force_quit"),
        LockScreen => t!("settings_window.system.lock_screen"),
        Overview => t!("settings_window.system.overview"),
        SwitchDesktop => t!("settings_window.system.switch_desktop"),
        CloseWindow => t!("settings_window.system.close_window"),
        WindowMenu => t!("settings_window.system.window_menu"),
        SecureAttention => t!("settings_window.system.secure_attention"),
        TaskManager => t!("settings_window.system.task_manager"),
        StartMenu => t!("settings_window.system.start_menu"),
        RunCommand => t!("settings_window.system.run_command"),
        Terminal => t!("settings_window.system.terminal"),
        VirtualConsole => t!("settings_window.system.virtual_console"),
        SystemKey => t!("settings_window.system.system_key"),
    };
    text.into_owned()
}
