//! The files beside the code (L1, docs/decisions/0207): YAML, `.env`, scripts of the shell, SQL, the components of Vue and
//! others. They are languages of the plugin `editor`, as the requests of HTTP and the Dockerfiles are: the list of the
//! built-in ones is a part of the contract of plugins. A plugin of the person that brings one of them has it instead
//! (`languages.taken`). The types of files a person describes are in [`own_type`] (L14).

pub mod envs;
mod languages;
pub mod markup;
mod outline;
pub mod own_type;
pub mod plugin;
#[cfg(test)]
mod tests;
pub mod view;
mod words;

use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use rune::Caret;
use webcyclone_core::{
    Associations, LANGUAGES,
    api::{languages::Language, manifest::Contribution},
    data_files::{json, typing, yaml},
};

pub use languages::{contributions, lexer_of};
use own_type::OwnType;

use super::{
    Tab,
    typing::{
        change::{Change, range_of},
        commands::Here,
    },
};

/// What the person says of the files, for the places that have neither a registry nor a window at hand: a row of what a
/// search found, the colors that the views of plugins ask for. The types are read from one file for all windows, and so
/// are the patterns of the settings of the person; the ones of a project hold there until another window is asked.
#[derive(Default)]
struct Said {
    names: Associations,
    types: Vec<Arc<OwnType>>,
}

static SAID: LazyLock<RwLock<Said>> = LazyLock::new(RwLock::default);

/// The person says other things of the files from now on.
pub fn says(names: Associations, types: Vec<Arc<OwnType>>) {
    *SAID.write().unwrap_or_else(PoisonError::into_inner) = Said { names, types };
}

/// The type of files the person describes, by its id.
pub fn own_type(language: &str) -> Option<Arc<OwnType>> {
    let said = SAID.read().unwrap_or_else(PoisonError::into_inner);
    said.types.iter().find(|own| own.id == language).cloned()
}

/// A key in a file of JSON or of YAML that does more than write its letter (L22).
pub fn typed(here: &Here<'_>, caret: &Caret, character: char) -> Option<Change> {
    let is_for_it = is_json(here.language) && caret.is_empty() && is_short(here.text);
    if !is_for_it || !here.is_on(plugin::SMART_TYPING) {
        return None;
    }
    let typed = match character {
        ':' => typing::colon(here.text, caret.focus),
        sign => typing::opened(here.text, caret.focus, sign),
    };
    typed.map(change_of)
}

/// Enter there: the comma of JSON, the deeper line of YAML.
pub fn entered(here: &Here<'_>, caret: &Caret) -> Option<Change> {
    let is_for_it = caret.is_empty() && is_short(here.text);
    if !is_for_it || !here.is_on(plugin::SMART_TYPING) {
        return None;
    }
    let typed = match here.language {
        "yaml" => typing::enter_in_yaml(here.text, caret.focus),
        language if is_json(language) => typing::enter_in_json(here.text, caret.focus, &here.unit),
        _ => None,
    };
    typed.map(change_of)
}

fn change_of(typed: typing::Typed) -> Change {
    Change::one(typed.range, typed.text, typed.caret)
}

fn is_json(language: &str) -> bool {
    matches!(language, "json" | "jsonc")
}

/// A key does not wait for a long file to be read.
fn is_short(text: &str) -> bool {
    text.len() <= 1024 * 1024
}

/// The way to the key at the caret of a tab, for Copy Reference (LG-069); `None`: the file is of another language.
pub fn way_in(tab: &Tab) -> Option<String> {
    let (text, at) = (&tab.edit.text, tab.edit.focus);
    match tab.language.as_str() {
        "yaml" => typing::way_to(&yaml::parse(text).at(at)?.tree, at),
        language if is_json(language) => typing::way_to(&json::parse(text, true).tree, at),
        _ => None,
    }
}

/// What is pasted into a file of YAML: a way to a key becomes keys in each other (L4); a piece of JSON gets the commas
/// around it (L22). `None`: as it is.
pub fn pasted(here: &Here<'_>, content: &str) -> Option<String> {
    let [caret] = here.carets.as_slice() else {
        return None;
    };
    if is_json(here.language) && is_short(here.text) && here.is_on(plugin::SMART_TYPING) {
        return typing::pasted(here.text, range_of(caret), content);
    }
    let is_for_it = here.language == "yaml" && caret.is_empty();
    (is_for_it && here.is_on(plugin::EXPAND_KEYS))
        .then(|| yaml::expanded(here.text, caret.focus, content))
        .flatten()
}

/// The language of a file by its name where no registry is at hand: what the person says, the built-in ones and the ones
/// of the parts of the editor.
pub fn language_of(path: &str) -> String {
    static OWN: LazyLock<Vec<Language>> = LazyLock::new(|| {
        let own = super::parts::contributions().into_iter();
        // It is a language of the plugin `docker`.
        let own = own.chain(super::docker::language::contributions());
        own.filter_map(|contribution| match contribution {
            Contribution::Language(language) => Some(language),
            _ => None,
        })
        .collect()
    });
    let associated = {
        let said = SAID.read().unwrap_or_else(PoisonError::into_inner);
        said.names.language_of(path).map(str::to_owned)
    };
    let is_known = |language: &String| {
        LANGUAGES.contains(&language.as_str())
            || OWN.iter().any(|own| own.id == *language)
            || own_type(language).is_some()
    };
    if let Some(language) = associated.filter(is_known) {
        return language;
    }
    let built_in = webcyclone_core::language_of(path);
    let found = match built_in {
        "plaintext" => webcyclone_core::language_of_plugins(path, OWN.iter()).unwrap_or(built_in),
        known => known,
    };
    found.to_owned()
}
