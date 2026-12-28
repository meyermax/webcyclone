//! What the settings window shows, read from the stores of the project: when it opens and when they change.

use std::{borrow::Cow, collections::HashMap};

use rust_i18n::t;
use webcyclone_core::{
    Change, ExtensionPoint, SettingsLayer, SettingsSeverity,
    api::{
        commands::Command,
        errors::ApiError,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use super::{
    fields::shown,
    keymap_page::{self, KeymapRow},
    names,
    pages::{self, Page, Place},
};
use crate::{color_schemes, fonts, project::Project};

/// A page in the tree at the left: the ones of the program first, in their order, then the ones of the plugins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PageRow {
    pub(super) page: Page,
    pub(super) name: String,
    pub(super) depth: usize,
}

/// A setting as a row shows it.
#[derive(Clone, Debug)]
pub(super) struct SettingRow {
    pub(super) key: String,
    pub(super) page: Page,
    /// The heading it is under.
    pub(super) group: Option<String>,
    /// Its short name, or its description when it has none (UI-117).
    pub(super) name: String,
    /// What the name does not say.
    pub(super) comment: Option<String>,
    pub(super) description: String,
    /// What the search looks in: the pages it is on, its heading, its name, its description, its plugin and its key.
    words: String,
    pub(super) kind: ValueKind,
    /// The value it has without a file, as the row says it.
    pub(super) default: String,
    pub(super) value: Value,
    /// The layer that gives the value; `None` is the default.
    pub(super) origin: Option<SettingsLayer>,
    /// The values it may have, with their names.
    pub(super) choices: Vec<(Value, String)>,
    /// It names a program or what a program gets: only a person changes it, and never for a project (SEC-2).
    pub(super) is_of_a_program: bool,
}

/// The word of the search that leaves what is not as it came: the settings of the files, the keys of the person.
pub(crate) const CHANGED: &str = "@changed";

impl SettingRow {
    /// Whether the query names it: every word of the query, in any order. The word [`CHANGED`] is of the ones that a file of
    /// the person or of the project says (UI-129).
    pub(super) fn matches(&self, query: &str) -> bool {
        let words = query.to_lowercase();
        words.split_whitespace().all(|word| match word == CHANGED {
            true => self.origin.is_some(),
            false => self.words.contains(word),
        })
    }

    /// Whether the query is about its name, its heading or its key, and not only about what is said of it.
    pub(super) fn is_named(&self, query: &str) -> bool {
        let heading = self.group.as_deref().unwrap_or_default();
        let own = [heading, &self.name, &self.key].join(" ").to_lowercase();
        let query = query.to_lowercase();
        let mut words = query.split_whitespace().filter(|word| *word != CHANGED);
        words.all(|word| own.contains(word))
    }

    /// Whether a person may set it for the project (UI-125): the file of a project comes with its repository, so it names
    /// no program.
    pub(super) fn may_be_of_a_project(&self) -> bool {
        !self.is_of_a_program && !pages::is_only_yours(&self.key)
    }

    /// The layer a change goes to: the project when the person changes its settings, else the one that gives the value
    /// now, so that the change is seen.
    pub(super) fn layer(&self, scope: SettingsLayer) -> SettingsLayer {
        match scope {
            SettingsLayer::Project if self.may_be_of_a_project() => SettingsLayer::Project,
            _ => self.origin.unwrap_or(SettingsLayer::User),
        }
    }

    /// The layer Reset takes the value from: a person who changes the settings of the project leaves their own alone.
    pub(super) fn reset_from(&self, scope: SettingsLayer) -> Option<SettingsLayer> {
        self.origin
            .filter(|origin| scope == SettingsLayer::User || *origin == scope)
    }

    /// Whether its value is the path of a program, which a dialog of the system finds (UI-117).
    pub(super) fn is_a_path(&self) -> bool {
        self.is_of_a_program && self.kind == ValueKind::Text && self.choices.is_empty()
    }

    /// Whether the value is written in a field, not chosen.
    pub(super) fn has_text(&self) -> bool {
        self.choices.is_empty() && self.kind != ValueKind::Boolean
    }
}

/// What the stores say.
#[derive(Default)]
pub(super) struct Model {
    /// The pages with settings, their own or of the pages inside, and the keymap, as the tree has them.
    pub(super) pages: Vec<PageRow>,
    /// All settings, in the order of the pages.
    pub(super) rows: Vec<SettingRow>,
    /// Every action with its keys, and how many conflicts there are.
    pub(super) keymap: Vec<KeymapRow>,
    pub(super) conflicts: usize,
    /// What is wrong with the files of the settings and with the one of the keymap.
    pub(super) problems: Vec<ApiError>,
    pub(super) keymap_problems: Vec<ApiError>,
}

impl Model {
    /// `families` and `schemes`: what the font and the colors of the code are chosen from.
    pub(super) fn read(project: &Project, families: &fonts::Families, schemes: &[String]) -> Self {
        let (registry, settings) = (&project.registry, &project.settings);
        let locale = rust_i18n::locale();
        let locale: &str = &locale;
        let name = |plugin: &str| {
            let name = registry.plugin_name(plugin, locale);
            name.unwrap_or_else(|| plugin.to_owned())
        };
        let title = |page: &Page| match page {
            Page::Own(_) => page.title().unwrap_or_default().into_owned(),
            Page::Plugin(plugin) => name(plugin),
        };
        let mut rows = registry
            .all::<Setting>()
            .into_iter()
            .filter(|entry| !pages::is_of_the_page(&entry.value.key))
            .filter_map(|entry| {
                let plugin = entry.plugin.to_string();
                let setting = &entry.value;
                let value = settings.get(setting.key.clone()).ok()?;
                let choices = setting.choices.iter().map(|choice| {
                    let title = registry.text(&plugin, &choice.title_key, locale);
                    (choice.value.clone(), title)
                });
                let description = registry.text(&plugin, &setting.description_key, locale);
                // A plugin of the person has no place of the program, whatever its key is.
                let place = pages::place_of(&setting.key);
                let short = place.as_ref().and_then(|_| names::name_of(&setting.key));
                let (page, group, order) = match place {
                    Some(Place { page, group, order }) => (page, group, order),
                    None => (Page::Plugin(plugin.clone()), None, usize::MAX),
                };
                let mut way = page.parents();
                way.push(page.clone());
                let mut words: Vec<String> = way.iter().map(title).collect();
                words.extend(group.clone());
                words.extend(short.as_deref().map(str::to_owned));
                words.extend([description.clone(), name(&plugin), setting.key.clone()]);
                let comment = short.is_some() && !names::is_clear(&setting.key);
                let mut row = SettingRow {
                    key: setting.key.clone(),
                    page,
                    group,
                    name: short.map_or_else(|| description.clone(), Cow::into_owned),
                    comment: comment.then(|| description.clone()),
                    description,
                    words: words.join(" ").to_lowercase(),
                    kind: setting.kind,
                    default: shown(&setting.default),
                    value,
                    origin: settings.origin(&setting.key).ok().flatten(),
                    choices: choices.collect(),
                    is_of_a_program: setting.program,
                };
                if row.key == fonts::FONT_FAMILY_SETTING {
                    choose_the_font(&mut row, &families.code, fonts::FAMILIES.1);
                }
                if row.key == fonts::UI_FONT_SETTING {
                    choose_the_font(&mut row, &families.interface, fonts::FAMILIES.0);
                }
                if row.key == color_schemes::SETTING {
                    choose_the_scheme(&mut row, schemes);
                }
                Some((order, row))
            })
            .collect::<Vec<_>>();
        // The ones without a place stay in the order they came.
        rows.sort_by_key(|(order, _)| *order);
        let rows: Vec<SettingRow> = rows.into_iter().map(|(_, row)| row).collect();
        let pages = tree(&rows, &title);
        // A key without a setting is only a note.
        let diagnostics = settings.diagnostics().into_iter();
        let problems = diagnostics
            .filter(|found| found.severity == SettingsSeverity::Error)
            .map(|found| found.error);
        let keymap = project.keymap.keymap();
        let catalog = project.runner.catalog();
        let commands = registry.all::<Command>().into_iter();
        let plugins: HashMap<String, String> = commands
            .map(|entry| (entry.value.id.clone(), entry.plugin.to_string()))
            .collect();
        let plugin_of = |command: &str| plugins.get(command).cloned();
        Self {
            pages,
            rows,
            keymap: keymap_page::rows(&keymap, catalog, plugin_of, name, locale),
            conflicts: keymap.conflicts().len(),
            problems: problems.collect(),
            keymap_problems: keymap.problems().to_vec(),
        }
    }
}

/// The pages with these settings, the ones without settings and the pages they are inside of.
fn tree(rows: &[SettingRow], title: &dyn Fn(&Page) -> String) -> Vec<PageRow> {
    let mut pages = vec![Page::KEYMAP, Page::TRUSTED, Page::BACKUP];
    pages.extend(Page::TRUSTED.parents());
    for row in rows {
        for page in row.page.parents().into_iter().chain([row.page.clone()]) {
            if !pages.contains(&page) {
                pages.push(page);
            }
        }
    }
    pages.sort_by_key(pages::order);
    let row = |page: Page| PageRow {
        name: title(&page),
        depth: page.parents().len(),
        page,
    };
    pages.into_iter().map(row).collect()
}

/// RS-3: the family of a font is chosen from a list. The empty value is the standard family; a family of the computer that
/// is not in the list — a proportional one for the code — was written into the file by the person and stays in the list
/// while it is the value.
fn choose_the_font(row: &mut SettingRow, families: &[String], standard: &str) {
    row.default = standard.to_owned();
    let current = match &row.value {
        Value::Text(family) if !family.trim().is_empty() => family.trim().to_owned(),
        _ => standard.to_owned(),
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

/// U44: the colors of the code are chosen from a list: the ones of the theme and the schemes of the person. A name without
/// a scheme stays in the list while it is the value.
fn choose_the_scheme(row: &mut SettingRow, schemes: &[String]) {
    let of_the_theme = t!("quick_switch.as_the_theme").into_owned();
    row.default.clone_from(&of_the_theme);
    let current = match &row.value {
        Value::Text(name) => name.clone(),
        _ => String::new(),
    };
    let known = schemes
        .iter()
        .find(|name| name.eq_ignore_ascii_case(&current));
    let is_known = current.is_empty() || known.is_some();
    if let Some(known) = known {
        row.value = Value::Text(known.clone());
    }
    let names = schemes.iter().cloned();
    let names = names.chain((!is_known).then_some(current));
    let names = names.map(|name| (Value::Text(name.clone()), name));
    row.choices = std::iter::once((Value::Text(String::new()), of_the_theme))
        .chain(names)
        .collect();
}
