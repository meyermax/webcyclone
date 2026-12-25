//! What Find Usages looks for, and where (N32, docs/decisions/0182): the usages that the language server says, the name as
//! a text, the files that count, and what becomes of the answer. Each is a setting, so that Find Usages does the same
//! until its dialog says something else ([`super::dialog`]).

use std::collections::HashSet;

use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        manifest::Contribution,
        search::SearchOptions,
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
};

use crate::{
    editor::code_view::settings::{choice, is_on, set},
    find_in_files::{
        live::Asked,
        within::{self, Area, FileSet},
    },
    show_usages::rows::is_of_a_library,
    window::State,
};

const USAGES: &str = "editor.find-usages-of-the-code";
const TEXTS: &str = "editor.find-usages-in-texts";
const SCOPE: &str = "editor.find-usages-scope";
const SKIPS_ONE: &str = "editor.find-usages-skip-one";
const NEW_TAB: &str = "editor.find-usages-in-new-tab";

/// The files that count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    /// Without the packages it depends on.
    Project,
    /// One of [`Files::ALL`]: the usages are not looked for in a scope, [`FileSet::Named`].
    Set(FileSet),
}

impl Files {
    pub const ALL: [Self; 7] = [
        Self::Set(FileSet::Everything),
        Self::Project,
        Self::Set(FileSet::Production),
        Self::Set(FileSet::Tests),
        Self::Set(FileSet::Changed),
        Self::Set(FileSet::Open),
        Self::Set(FileSet::Current),
    ];

    pub fn title(self) -> String {
        match self {
            Self::Project => t!("show_usages.project").into_owned(),
            Self::Set(set) => set.title(),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Set(set) => set.name(),
        }
    }

    /// The key of the title in the window of the settings.
    fn title_key(self) -> &'static str {
        match self {
            Self::Project => "editor.find.usages_in_project",
            Self::Set(FileSet::Everything | FileSet::Named) => "editor.find.usages_everywhere",
            Self::Set(FileSet::Production) => "editor.find.usages_in_production",
            Self::Set(FileSet::Tests) => "editor.find.usages_in_tests",
            Self::Set(FileSet::Changed) => "editor.find.usages_in_changed",
            Self::Set(FileSet::Open) => "editor.find.usages_in_open",
            Self::Set(FileSet::Current) => "editor.find.usages_in_current",
        }
    }

    /// Whether a file counts, as the files are now; `current`: the one where the person asked.
    pub fn admit<'a>(self, s: &State, current: &'a str) -> impl Fn(&str) -> bool + use<'a> {
        let named: HashSet<String> = match self {
            Self::Set(FileSet::Open) => s.editor.tabs.iter().map(|tab| tab.name.clone()).collect(),
            Self::Set(FileSet::Changed) => within::changed(s).into_iter().collect(),
            _ => HashSet::new(),
        };
        let tests = s.tool_windows.marks().tests().clone();
        move |path| match self {
            Self::Project => !is_of_a_library(path),
            Self::Set(FileSet::Everything | FileSet::Named) => true,
            Self::Set(FileSet::Production) => !is_of_a_library(path) && !tests.have(path),
            Self::Set(FileSet::Tests) => !is_of_a_library(path) && tests.have(path),
            Self::Set(FileSet::Current) => path == current,
            Self::Set(FileSet::Open | FileSet::Changed) => named.contains(path),
        }
    }
}

/// How the usages are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub usages: bool,
    /// The name as a word in the texts of the files, in the comments and in the strings too.
    pub texts: bool,
    pub files: Files,
    /// One usage opens at once.
    pub skips_one: bool,
    /// Another search gets a tab of its own; else it takes the place of the last one that is not pinned.
    pub new_tab: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            usages: true,
            texts: false,
            files: Files::Set(FileSet::Everything),
            skips_one: false,
            new_tab: true,
        }
    }
}

impl Options {
    pub fn read(settings: &SettingsStore) -> Self {
        let files = choice(settings, SCOPE);
        let files = Files::ALL.into_iter().find(|it| it.name() == files);
        Self {
            usages: is_on(settings, USAGES),
            texts: is_on(settings, TEXTS),
            files: files.unwrap_or(Self::default().files),
            skips_one: is_on(settings, SKIPS_ONE),
            new_tab: is_on(settings, NEW_TAB),
        }
    }

    fn values(self) -> [(&'static str, Value); 5] {
        [
            (USAGES, Value::Boolean(self.usages)),
            (TEXTS, Value::Boolean(self.texts)),
            (SCOPE, Value::Text(self.files.name().into())),
            (SKIPS_ONE, Value::Boolean(self.skips_one)),
            (NEW_TAB, Value::Boolean(self.new_tab)),
        ]
    }

    /// Find Usages does so from now on.
    pub fn keep(self, s: &mut State) {
        let Some(before) = s.project.as_ref().map(|it| Self::read(&it.settings)) else {
            return;
        };
        let values = self.values().into_iter().zip(before.values());
        for ((key, value), (_, before)) in values {
            if value != before {
                set(s, key, value);
            }
        }
    }

    /// How the name is looked for as a text; `current`: the file where the person asked.
    pub fn text(self, name: &str, current: &str) -> Asked {
        let options = SearchOptions {
            directory: None,
            match_case: true,
            whole_word: true,
            regular_expression: false,
            files: Vec::new(),
        };
        let mut asked = Asked::of(name.to_owned(), options);
        asked.within.area = match self.files {
            Files::Project => Area::All,
            Files::Set(set) => Area::Set(set, Some(current.to_owned())),
        };
        asked
    }
}

pub(super) fn settings() -> impl Iterator<Item = Contribution> {
    let descriptions = [
        "editor.find.usages_of_the_code",
        "editor.find.usages_in_texts",
        "editor.find.usages_scope",
        "editor.find.usages_skip_one",
        "editor.find.usages_new_tab",
    ];
    let values = Options::default().values().into_iter();
    values
        .zip(descriptions)
        .map(|((key, default), description)| {
            let is_choice = matches!(default, Value::Text(_));
            let choices = Files::ALL.map(|files| SettingChoice {
                value: Value::Text(files.name().into()),
                title_key: files.title_key().into(),
            });
            Setting {
                key: key.into(),
                kind: match is_choice {
                    true => ValueKind::Text,
                    false => ValueKind::Boolean,
                },
                default,
                description_key: description.into(),
                choices: if is_choice {
                    choices.into()
                } else {
                    Vec::new()
                },
                program: false,
            }
            .into()
        })
}
