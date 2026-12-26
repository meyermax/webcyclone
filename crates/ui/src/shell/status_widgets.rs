//! What the status bar shows (U57, UI-90, docs/decisions/0192): a press of the right button on it opens a list of its
//! items with a check beside the ones that are there, and the whole bar can be hidden. Both are settings of the person.
//!
//! An item that is hidden leaves an empty element with its key in its place: the lists that open over an item, such as
//! the one of the indentations or of the branches, stay where they were, however they are opened.

use std::collections::BTreeSet;

use rune::{El, Tx, el};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        commands::Command,
        manifest::Contribution,
        settings::{Setting, Settings as _},
        status_bar::StatusItem,
        values::{Value, ValueKind},
    },
};

use super::{
    last_message,
    status_bar::{
        CARET_KEY, COLUMNS_KEY, ENCODING_KEY, INDENTATION_KEY, LINE_BREAKS_KEY, LOCK_KEY,
        POWER_KEY, SCHEMA_KEY, item_key,
    },
    status_order,
};
use crate::{
    editor::code_view::{
        menu::{self, Act, Item, Line, Menu, Place},
        settings,
    },
    project::Project,
    window::State,
};

/// Command that opens the list of the items.
pub const WIDGETS: &str = "ui.status-bar-widgets";
/// Command that shows and hides the bar.
pub const TOGGLE: &str = "ui.toggle-status-bar";
/// The commands, both done by the window.
pub const COMMANDS: [&str; 2] = [WIDGETS, TOGGLE];

/// Whether the bar is there.
pub const SHOWN_SETTING: &str = "ui.status-bar";
/// The names of the items that are not: `caret`, `encoding`, the id of an item of a plugin.
pub const HIDDEN_SETTING: &str = "ui.hidden-status-widgets";

/// The key of the bar.
pub const BAR: &str = "status-bar";
/// Before the names of the items of the editor and the ids of the ones of plugins in the keys of their elements.
const OF_THE_EDITOR: &str = "status-";

/// The settings and the commands, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let setting = |key: &str, kind, default, description: &str| {
        Setting {
            key: key.into(),
            kind,
            default,
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    };
    let command = |id: &str, title: &str| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    [
        setting(
            SHOWN_SETTING,
            ValueKind::Boolean,
            Value::Boolean(true),
            "settings.status_bar",
        ),
        setting(
            HIDDEN_SETTING,
            ValueKind::Texts,
            Value::Texts(Vec::new()),
            "settings.hidden_status_widgets",
        ),
        status_order::contribution(),
        command(WIDGETS, "commands.status_bar_widgets"),
        command(TOGGLE, "commands.toggle_status_bar"),
    ]
    .into_iter()
}

/// What of the bar the person does not want to see.
pub(super) struct Hidden {
    pub(super) is_bar: bool,
    names: BTreeSet<String>,
}

/// Whether the whole bar is not to be seen now.
pub(crate) fn is_hidden(s: &State) -> bool {
    Hidden::of(s).is_bar
}

impl Hidden {
    pub(super) fn of(s: &State) -> Self {
        let settings = s.project.as_ref().map(|project| &project.settings);
        let is_hidden = settings.is_some_and(|it| !settings::is_on(it, SHOWN_SETTING));
        Self {
            is_bar: is_hidden || s.view_modes.is_quiet(),
            names: settings.map(names).unwrap_or_default(),
        }
    }

    /// Whether the item with this key of its element is not to be seen.
    pub(super) fn has(&self, key: &str) -> bool {
        self.is_bar || self.names.contains(name_of(key))
    }
}

fn names(settings: &SettingsStore) -> BTreeSet<String> {
    match settings.get(HIDDEN_SETTING.into()) {
        Ok(Value::Texts(names)) => names.into_iter().collect(),
        _ => BTreeSet::new(),
    }
}

/// The name of an item in the setting, by the key of its element.
pub(super) fn name_of(key: &str) -> &str {
    let of_a_plugin = key.strip_prefix(&item_key(""));
    of_a_plugin
        .or_else(|| key.strip_prefix(OF_THE_EDITOR))
        .unwrap_or(key)
}

/// What an item that is hidden leaves in its place.
pub(super) fn place_of(key: String) -> El {
    el().key(key).w(0.).h_full().a11y_hidden()
}

/// Every item there may be: the key of its element and what the list calls it.
fn items(project: &Project) -> Vec<(String, String)> {
    let of_the_editor = [
        (CARET_KEY, t!("status_widgets.caret")),
        (LINE_BREAKS_KEY, t!("status_widgets.line_breaks")),
        (ENCODING_KEY, t!("status_widgets.encoding")),
        (INDENTATION_KEY, t!("status_widgets.indentation")),
        (SCHEMA_KEY, t!("status_widgets.schema")),
        (LOCK_KEY, t!("status_widgets.lock")),
        (COLUMNS_KEY, t!("status_widgets.columns")),
        (POWER_KEY, t!("status_widgets.power")),
        (last_message::KEY, t!("status_widgets.message")),
    ];
    let of_the_editor = of_the_editor.map(|(key, title)| (key.to_owned(), title.into_owned()));
    let entries = project.registry.all::<StatusItem>();
    let of_plugins = entries.iter().map(|entry| {
        let (plugin, id) = (entry.plugin.as_str(), entry.value.id.as_str());
        let name = project.registry.plugin_name(plugin, &rust_i18n::locale());
        let name = name.unwrap_or_else(|| plugin.to_owned());
        let is_the_only_one = entries
            .iter()
            .filter(|it| it.plugin == entry.plugin)
            .count()
            == 1;
        let title = match id.rsplit_once('.') {
            Some((_, item)) if !is_the_only_one => {
                t!("status_widgets.one_of_a_plugin", plugin = name, item = item).into_owned()
            }
            _ => name,
        };
        (item_key(id), title)
    });
    of_the_editor.into_iter().chain(of_plugins).collect()
}

/// The list of the items with the bar itself at the end.
fn lines(project: &Project) -> Vec<Line> {
    let hidden = names(&project.settings);
    let items = items(project).into_iter().map(|(key, title)| {
        let name = name_of(&key);
        let is_shown = !hidden.contains(name);
        let mut others = hidden.clone();
        match is_shown {
            true => others.insert(name.to_owned()),
            false => others.remove(name),
        };
        Line::Item(Item {
            title,
            is_checked: is_shown,
            act: Act::Set(HIDDEN_SETTING, Value::Texts(others.into_iter().collect())),
        })
    });
    let is_shown = settings::is_on(&project.settings, SHOWN_SETTING);
    let bar = Line::Item(Item {
        title: t!("status_widgets.bar").into_owned(),
        is_checked: is_shown,
        act: Act::Set(SHOWN_SETTING, Value::Boolean(!is_shown)),
    });
    let title = Line::Title(t!("status_widgets.title").into_owned());
    let mut lines = vec![title];
    lines.extend(items);
    lines.extend([Line::Separator, bar]);
    lines
}

/// Opens the list at a point of the window, or at the end of the bar.
pub(super) fn open(s: &mut State, place: Option<(f32, f32)>, tx: &mut Tx) {
    let Some(lines) = s.project.as_ref().map(lines) else {
        return;
    };
    let place = match place {
        Some((x, y)) => Place::At(x, y),
        None => Place::Under(BAR.into()),
    };
    menu::open_over_the_window(s, Menu::new(place, lines), tx);
}

/// Runs a command of the bar; `false`: it is not one of them.
pub(super) fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    match command {
        WIDGETS => open(s, None, tx),
        TOGGLE => {
            let project = s.project.as_ref();
            let is_shown =
                project.is_none_or(|project| settings::is_on(&project.settings, SHOWN_SETTING));
            settings::set(s, SHOWN_SETTING, Value::Boolean(!is_shown));
        }
        _ => return false,
    }
    true
}
