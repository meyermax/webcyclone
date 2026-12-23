//! What the settings window shows, read from the stores of the project: when it opens and when they change.

use rust_i18n::t;
use webcyclone_core::{
    Change, ExtensionPoint, SettingsLayer, SettingsSeverity,
    api::{
        errors::ApiError,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use super::{
    fields::shown,
    keymap_page::{self, KeymapRow},
};
use crate::{fonts, project::Project};

/// A page of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Keymap,
    /// The settings of a plugin, by its id.
    Plugin(String),
}

/// A setting as a row shows it.
#[derive(Clone, Debug)]
pub(super) struct SettingRow {
    pub(super) key: String,
    pub(super) plugin: String,
    /// The name of the plugin.
    pub(super) section: String,
    pub(super) description: String,
    pub(super) kind: ValueKind,
    /// The value it has without a file, as the row says it.
    pub(super) default: String,
    pub(super) value: Value,
    /// The layer that gives the value; `None` is the default.
    pub(super) origin: Option<SettingsLayer>,
    /// The values it may have, with their names.
    pub(super) choices: Vec<(Value, String)>,
}

impl SettingRow {
    /// Whether the query names it: by the name of its plugin, its description or its key. Every word of the query, in any
    /// order.
    pub(super) fn matches(&self, query: &str) -> bool {
        let text = format!("{} {} {}", self.section, self.description, self.key).to_lowercase();
        let words = query.to_lowercase();
        words.split_whitespace().all(|word| text.contains(word))
    }

    /// The layer a change goes to: the one that gives the value now, so that the change is seen.
    pub(super) fn layer(&self) -> SettingsLayer {
        self.origin.unwrap_or(SettingsLayer::User)
    }

    /// Whether the value is written in a field, not chosen.
    pub(super) fn has_text(&self) -> bool {
        self.choices.is_empty() && self.kind != ValueKind::Boolean
    }
}

/// What the stores say.
#[derive(Default)]
pub(super) struct Model {
    /// The pages with their names: the keymap, then the plugins with settings in the order they came.
    pub(super) pages: Vec<(Page, String)>,
    /// All settings, in the order they came.
    pub(super) rows: Vec<SettingRow>,
    /// Every action with its keys, and how many conflicts there are.
    pub(super) keymap: Vec<KeymapRow>,
    pub(super) conflicts: usize,
    /// What is wrong with the files of the settings and with the one of the keymap.
    pub(super) problems: Vec<ApiError>,
    pub(super) keymap_problems: Vec<ApiError>,
}

impl Model {
    /// `families`: what the font of the code is chosen from.
    pub(super) fn read(project: &Project, families: &[String]) -> Self {
        let (registry, settings) = (&project.registry, &project.settings);
        let locale = rust_i18n::locale();
        let locale: &str = &locale;
        let name = |plugin: &str| {
            let name = registry.plugin_name(plugin, locale);
            name.unwrap_or_else(|| plugin.to_owned())
        };
        let rows = registry
            .all::<Setting>()
            .into_iter()
            .filter_map(|entry| {
                let plugin = entry.plugin.to_string();
                let setting = &entry.value;
                let value = settings.get(setting.key.clone()).ok()?;
                let choices = setting.choices.iter().map(|choice| {
                    let title = registry.text(&plugin, &choice.title_key, locale);
                    (choice.value.clone(), title)
                });
                let mut row = SettingRow {
                    key: setting.key.clone(),
                    section: name(&plugin),
                    description: registry.text(&plugin, &setting.description_key, locale),
                    kind: setting.kind,
                    default: shown(&setting.default),
                    value,
                    origin: settings.origin(&setting.key).ok().flatten(),
                    choices: choices.collect(),
                    plugin,
                };
                if row.key == fonts::FONT_FAMILY_SETTING {
                    choose_the_font(&mut row, families);
                }
                Some(row)
            })
            .collect::<Vec<_>>();
        let mut pages = vec![(
            Page::Keymap,
            t!("settings_window.keymap.title").into_owned(),
        )];
        for row in &rows {
            let page = Page::Plugin(row.plugin.clone());
            if !pages.iter().any(|(known, _)| *known == page) {
                pages.push((page, row.section.clone()));
            }
        }
        // A key without a setting is only a note.
        let diagnostics = settings.diagnostics().into_iter();
        let problems = diagnostics
            .filter(|found| found.severity == SettingsSeverity::Error)
            .map(|found| found.error);
        let keymap = project.keymap.keymap();
        Self {
            pages,
            rows,
            keymap: keymap_page::rows(&keymap, project.runner.catalog(), name, locale),
            conflicts: keymap.conflicts().len(),
            problems: problems.collect(),
            keymap_problems: keymap.problems().to_vec(),
        }
    }
}

/// RS-3: the family of the font of the code is chosen from a list. The empty value is the standard family; a family of the
/// computer that is not in the list — a proportional one — was written into the file by the person and stays in the list
/// while it is the value.
fn choose_the_font(row: &mut SettingRow, families: &[String]) {
    row.default = fonts::CODE_FAMILY.to_owned();
    let current = match &row.value {
        Value::Text(family) if !family.trim().is_empty() => family.trim().to_owned(),
        _ => fonts::CODE_FAMILY.to_owned(),
    };
    // The file may have the name as the person writes it, `menlo`.
    let same = |family: &&String| family.eq_ignore_ascii_case(&current);
    let known = families.iter().find(same).cloned();
    let is_known = known.is_some();
    let current = known.unwrap_or(current);
    row.choices = families
        .iter()
        .cloned()
        .chain((!is_known).then(|| current.clone()))
        .map(|family| (Value::Text(family.clone()), family))
        .collect();
    row.value = Value::Text(current);
}

/// Whether a change of the registry changes what the window shows.
pub(super) fn concerns_window(change: &Change) -> bool {
    match change {
        Change::Added { point, .. } | Change::Removed { point, .. } => matches!(
            point,
            ExtensionPoint::Settings | ExtensionPoint::Commands | ExtensionPoint::KeyBindings
        ),
        Change::PluginRegistered(_) | Change::PluginUnregistered(_) => true,
    }
}
