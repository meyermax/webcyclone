//! What wakes a plugin (PL-3). At the start of the application no third-party code runs: the core knows the
//! contributions from `plugin.toml` and shows them; the plugin is loaded when one of its triggers happens.
//!
//! Most triggers follow from the contributions, so the manifest names only what does not:
//!
//! | Contribution | Trigger | Before the plugin is woken |
//! | --- | --- | --- |
//! | `command` | the command is run: Find Action, its keys, a menu, a button of a window, a status item, a button of a notification, a chosen item of a list, `commands.execute` of anyone | shown in Find Action with its title and condition; keys and menus work |
//! | `tool-window` | the window is shown and the core asks for its content | in the list of windows, with its button |
//! | `document-listener` | a document of one of its languages opens; one that is open when the plugin is found wakes it after the start | — |
//! | `language-provider` | as the listener: a document of its languages | — |
//! | `search-source` | the first search of its kind | the tab of Search Everywhere asks it then |
//! | `setting` | nothing: the plugin reads the value when it is woken | in the settings window |
//! | `project-listener` | nothing: told only while the plugin is awake | — |
//! | `status-item` | nothing: empty until the plugin says what it shows | not shown |
//! | `notification`, `key-binding`, `menu-item`, `theme` | nothing: data | themes work without code |
//!
//! Explicit events, `activation = [...]`: `language:<language>` (wake on a document of a language without
//! listening to it), `project-file:<path>` (the project has this file, such as `package.json`; looked at after
//! the start), `after-start` (once, after the window of the project has drawn its first frame and the core is
//! idle — a question to the owner: PL-3 forbids code "at the start", not after it).

use std::ops::Range;

use toml::Spanned;
use webcyclone_core::LANGUAGES;
use webcyclone_plugin_api::{errors::ApiError, manifest::Contribution, search::SearchKind};

use crate::{error, plugin_toml::PluginToml};

/// An event the manifest names itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    Language(String),
    ProjectFile(String),
    AfterStart,
}

/// What wakes a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trigger {
    Command(String),
    ToolWindow(String),
    /// Empty: any language.
    Language(String),
    AnyLanguage,
    Search(SearchKind),
    ProjectFile(String),
    AfterStart,
}

/// Something that happened in the application.
#[derive(Clone)]
pub enum Event<'a> {
    CommandRun(&'a str),
    ToolWindowShown(&'a str),
    DocumentOpened { language: &'a str },
    Search(SearchKind),
    /// The start is over and the plugin was found then; `files` says which of the named files the project has.
    StartOver { has_file: &'a dyn Fn(&str) -> bool },
    SettingChanged(&'a str),
    FilesChanged,
}

pub(crate) fn parse(
    events: &[Spanned<String>],
    at: &dyn Fn(Range<usize>) -> String,
) -> Result<Vec<Activation>, ApiError> {
    events
        .iter()
        .map(|event| {
            let text = event.get_ref().as_str();
            let parsed = match text.split_once(':') {
                Some(("language", language)) if LANGUAGES.contains(&language) => Some(Activation::Language(language.into())),
                Some(("project-file", path)) if is_relative(path) => Some(Activation::ProjectFile(path.into())),
                None if text == "after-start" => Some(Activation::AfterStart),
                _ => None,
            };
            parsed.ok_or_else(|| {
                error(
                    "manifest.invalid-activation",
                    at(event.span()),
                    format!("`{text}` is not an activation event"),
                    format!(
                        "`language:<language>` with one of {}, `project-file:<path in the project>` or `after-start`",
                        LANGUAGES.join(", ")
                    ),
                    "the commands, windows, listeners and search sources wake the plugin by themselves: remove the event or correct it",
                )
            })
        })
        .collect()
}

fn is_relative(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('/') && path.split('/').all(|name| !name.is_empty() && name != "." && name != "..")
}

/// Everything that wakes the plugin: what its contributions give and what it names. A plugin without code
/// has none.
pub fn triggers(plugin: &PluginToml) -> Vec<Trigger> {
    if plugin.implementation.is_none() {
        return Vec::new();
    }
    let mut triggers = Vec::new();
    let mut add = |trigger: Trigger| {
        if !triggers.contains(&trigger) {
            triggers.push(trigger);
        }
    };
    for contribution in &plugin.manifest.contributions {
        match contribution {
            Contribution::Command(command) => add(Trigger::Command(command.id.clone())),
            Contribution::ToolWindow(window) => add(Trigger::ToolWindow(window.id.clone())),
            Contribution::DocumentListener(listener) if listener.languages.is_empty() => add(Trigger::AnyLanguage),
            Contribution::DocumentListener(listener) => {
                listener.languages.iter().for_each(|language| add(Trigger::Language(language.clone())))
            }
            Contribution::LanguageProvider(provider) => {
                provider.languages.iter().for_each(|language| add(Trigger::Language(language.clone())))
            }
            Contribution::SearchSource(source) => add(Trigger::Search(source.kind.clone())),
            _ => {}
        }
    }
    for event in &plugin.activation {
        add(match event {
            Activation::Language(language) => Trigger::Language(language.clone()),
            Activation::ProjectFile(path) => Trigger::ProjectFile(path.clone()),
            Activation::AfterStart => Trigger::AfterStart,
        });
    }
    triggers
}

/// Whether the event wakes a plugin with these triggers.
pub fn wakes(triggers: &[Trigger], event: &Event) -> bool {
    triggers.iter().any(|trigger| match (trigger, event) {
        (Trigger::Command(id), Event::CommandRun(run)) => id == run,
        (Trigger::ToolWindow(id), Event::ToolWindowShown(shown)) => id == shown,
        (Trigger::Language(language), Event::DocumentOpened { language: opened }) => language == opened,
        (Trigger::AnyLanguage, Event::DocumentOpened { .. }) => true,
        (Trigger::Search(kind), Event::Search(asked)) => kind == asked,
        (Trigger::ProjectFile(path), Event::StartOver { has_file }) => has_file(path),
        (Trigger::AfterStart, Event::StartOver { .. }) => true,
        _ => false,
    })
}
