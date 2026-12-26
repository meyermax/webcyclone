//! The abbreviations of actions (U59, UI-133, docs/decisions/0191): a short word that brings one action to the top of Find
//! Action and Search Everywhere. They are one setting, `gp = git.push; pl = git.pull`; the window that gives an action its
//! keys changes it.

use webcyclone_core::{
    SettingsStore,
    api::{
        settings::Setting,
        values::{Value, ValueKind},
    },
};

use crate::{
    editor::code_view::settings::{self, choice},
    window::State,
};

pub const SETTING: &str = "ui.abbreviations";

pub(crate) fn setting() -> Setting {
    Setting {
        key: SETTING.into(),
        kind: ValueKind::Text,
        default: "".into(),
        description_key: "settings.abbreviations".into(),
        choices: Vec::new(),
        program: false,
    }
}

/// The words with their commands, in their order; what is no pair is left out.
fn read(written: &str) -> Vec<(&str, &str)> {
    let pairs = written.split(';').filter_map(|pair| pair.split_once('='));
    pairs
        .map(|(word, command)| (word.trim(), command.trim()))
        .filter(|(word, command)| !word.is_empty() && !command.is_empty())
        .collect()
}

/// The setting with the words of a command, separated by spaces, in the place of the ones it had.
fn with(written: &str, command: &str, words: &str) -> String {
    let others = read(written).into_iter().filter(|(_, of)| *of != command);
    let own = words.split([' ', ',', ';', '=']);
    let own = own.filter(|word| !word.is_empty());
    let all = others.chain(own.map(|word| (word, command)));
    let all: Vec<String> = all
        .map(|(word, command)| format!("{word} = {command}"))
        .collect();
    all.join("; ")
}

/// The words of a command, separated by spaces.
pub fn of(settings: &SettingsStore, command: &str) -> String {
    let written = choice(settings, SETTING);
    let own = read(&written).into_iter().filter(|(_, of)| *of == command);
    let own: Vec<&str> = own.map(|(word, _)| word).collect();
    own.join(" ")
}

/// Gives a command other words; none takes the ones it has away.
pub(crate) fn give(s: &mut State, command: &str, words: &str) {
    let Some(project) = &s.project else {
        return;
    };
    let written = choice(&project.settings, SETTING);
    let changed = with(&written, command, words);
    settings::set(s, SETTING, Value::Text(changed));
}

/// The commands that a query is the word of.
pub(crate) fn meant(settings: &SettingsStore, query: &str) -> Vec<String> {
    let query = query.trim().to_lowercase();
    let written = choice(settings, SETTING);
    let meant = read(&written).into_iter();
    let meant = meant.filter(|(word, _)| !query.is_empty() && word.to_lowercase() == query);
    meant.map(|(_, command)| command.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-133: a command has as many words as the person gives it, the other commands keep theirs, and what is no pair is
    /// no word.
    #[test]
    fn u59_ui133_the_words_of_a_command() {
        let written = "gp = git.push;pl=git.pull; ; nothing; = git.fetch";
        assert_eq!(read(written), [("gp", "git.push"), ("pl", "git.pull")]);
        let changed = with(written, "git.push", " up  push, ");
        assert_eq!(changed, "pl = git.pull; up = git.push; push = git.push");
        assert_eq!(with(&changed, "git.push", ""), "pl = git.pull");
        assert_eq!(with("", "git.pull", ""), "");
        assert_eq!(
            with("", "git.pull", "a=b;c"),
            "a = git.pull; b = git.pull; c = git.pull"
        );
    }
}
