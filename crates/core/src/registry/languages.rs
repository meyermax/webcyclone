//! Whose files are whose when a plugin of the person and the program have a language for them (L14, PL-11, SEC-1,
//! docs/decisions/0207, 0215). A plugin is code of somebody else: it takes no file from the program by being there. Until the
//! person gives it the files of its language, they are in the one of the program, and so is the name when both have one.

use std::collections::BTreeSet;

use super::{Registry, State, check::is_of_the_program, tables::Stored as _};
use crate::{api::languages::Language, lock};

/// A plugin and the id of its language.
pub type OfAPlugin = (String, String);

/// A language of a plugin of the person whose files, or some of them, are in a language of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contested {
    pub plugin: String,
    /// The id of the language of the plugin.
    pub language: String,
    /// The patterns of the files both want: `*.toml`, `Cargo.lock`. All of the ones of the plugin when the languages have
    /// one id.
    pub names: Vec<String>,
    /// The ids of the languages of the program that have them.
    pub of: Vec<String>,
    /// The person gave the files to the plugin.
    pub is_given: bool,
}

impl Registry {
    /// The person gave these languages of plugins the files that the program has a language for, and no others.
    pub fn give_the_files_to(&self, given: BTreeSet<OfAPlugin>) {
        let mut state = lock(&self.state);
        state.given = given;
        state.rank_the_languages();
    }

    /// The languages of the plugins of the person that want files of the program, in the order the plugins came.
    pub fn contested_languages(&self) -> Vec<Contested> {
        let state = lock(&self.state);
        let all = Language::table(&state.tables).all();
        let (program, others): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|entry| is_of_the_program(&entry.plugin));
        let contested = others.into_iter().filter_map(|entry| {
            let own = &entry.value;
            let (mut names, mut of) = (Vec::new(), Vec::new());
            for theirs in program.iter().map(|entry| &entry.value) {
                let is_called_the_same = theirs.id == own.id;
                let extensions = own.extensions.iter();
                let extensions = extensions
                    .filter(|one| is_called_the_same || theirs.extensions.contains(one))
                    .map(|one| format!("*.{one}"));
                let whole = own.file_names.iter();
                let whole = whole
                    .filter(|one| is_called_the_same || theirs.file_names.contains(one))
                    .cloned();
                let before = names.len();
                names.extend(extensions.chain(whole));
                if is_called_the_same || names.len() > before {
                    of.push(theirs.id.clone());
                }
            }
            names.sort();
            names.dedup();
            let plugin = entry.plugin.to_string();
            (!of.is_empty()).then(|| Contested {
                is_given: state.given.contains(&(plugin.clone(), own.id.clone())),
                language: own.id.clone(),
                plugin,
                names,
                of,
            })
        });
        contested.collect()
    }

    /// The languages of plugins, the ones whose names count first: the ones the person gave their files, the ones of the
    /// program, the others.
    pub(super) fn languages_by_rank(&self) -> Vec<Language> {
        let state = lock(&self.state);
        let mut all = Language::table(&state.tables).all();
        all.sort_by_key(|entry| state.rank_of(entry.plugin.as_str(), &entry.value.id));
        all.into_iter().map(|entry| entry.value.clone()).collect()
    }
}

impl State {
    fn rank_of(&self, plugin: &str, language: &str) -> u8 {
        let is_given = |(own, id): &OfAPlugin| own == plugin && id == language;
        match plugin.contains('.') {
            true if self.given.iter().any(is_given) => 0,
            false => 1,
            true => 2,
        }
    }

    /// A language came, went or was given its files.
    pub(super) fn rank_the_languages(&mut self) {
        let mut tables = std::mem::take(&mut self.tables);
        Language::table_mut(&mut tables)
            .rank_by(|entry| self.rank_of(entry.plugin.as_str(), &entry.value.id));
        self.tables = tables;
    }
}
