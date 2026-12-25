//! What the column shows of a commit (G47, GT-129, docs/decisions/0198): the revision, the date, the author and how the name
//! is written, and what the ground of a line says. Each is a setting, and the menu of the column has them all.

use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        manifest::Contribution,
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
};

use super::super::code_view::{
    menu::{self, Line},
    settings::{choice, is_on},
};
use crate::window::State;

pub const REVISION: &str = "editor.blame-revision";
pub const DATE: &str = "editor.blame-date";
pub const AUTHOR: &str = "editor.blame-author";
pub const COLORS: &str = "editor.blame-colors";

/// A longer name of an author is cut in the column.
const NAME: usize = 20;
/// How many signs of a revision are shown.
const SHORT: usize = 8;

/// How the author is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Name {
    Hidden,
    /// `AP`
    Initials,
    /// `Anna`
    First,
    /// `Petrova`
    Last,
    #[default]
    Full,
}

const NAMES: [(&str, Name, &str); 5] = [
    ("full", Name::Full, "editor.blame.names.full"),
    ("first-name", Name::First, "editor.blame.names.first"),
    ("last-name", Name::Last, "editor.blame.names.last"),
    ("initials", Name::Initials, "editor.blame.names.initials"),
    ("hidden", Name::Hidden, "editor.blame.names.hidden"),
];

/// What the ground of a line says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colors {
    /// The newer the commit the stronger the ground.
    #[default]
    Order,
    /// Each author has a color.
    Author,
    Nothing,
}

const GROUNDS: [(&str, Colors, &str); 3] = [
    ("order", Colors::Order, "editor.blame.colors.order"),
    ("author", Colors::Author, "editor.blame.colors.author"),
    ("nothing", Colors::Nothing, "editor.blame.colors.nothing"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shows {
    pub has_revision: bool,
    pub has_date: bool,
    pub name: Name,
    pub colors: Colors,
}

impl Default for Shows {
    fn default() -> Self {
        Self {
            has_revision: false,
            has_date: true,
            name: Name::default(),
            colors: Colors::default(),
        }
    }
}

impl Shows {
    pub fn of(settings: &SettingsStore) -> Self {
        let (name, colors) = (choice(settings, AUTHOR), choice(settings, COLORS));
        let name = NAMES.iter().find(|(value, ..)| *value == name);
        let colors = GROUNDS.iter().find(|(value, ..)| *value == colors);
        Self {
            has_revision: is_on(settings, REVISION),
            has_date: is_on(settings, DATE),
            name: name.map(|(_, name, _)| *name).unwrap_or_default(),
            colors: colors.map(|(_, colors, _)| *colors).unwrap_or_default(),
        }
    }

    /// The words of a commit in the column.
    pub fn words(&self, revision: &str, date: &str, author: &str) -> String {
        let revision = self
            .has_revision
            .then(|| revision.chars().take(SHORT).collect::<String>());
        let date = self.has_date.then(|| date.to_owned());
        let words: Vec<String> = [revision, date, self.name.of(author)]
            .into_iter()
            .flatten()
            .collect();
        words.join(" ")
    }
}

impl Name {
    /// A name as it is written; `None`: it is not.
    fn of(self, author: &str) -> Option<String> {
        let mut words = author.split_whitespace();
        let name = match self {
            Self::Hidden => return None,
            Self::Initials => {
                let first = words.filter_map(|word| word.chars().next());
                first.flat_map(char::to_uppercase).collect()
            }
            Self::First => words.next().unwrap_or(author).to_owned(),
            Self::Last => words.next_back().unwrap_or(author).to_owned(),
            Self::Full => author.to_owned(),
        };
        Some(match name.chars().count() > NAME {
            true => name.chars().take(NAME - 1).chain(['…']).collect(),
            false => name,
        })
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let switch = |key: &str, default: bool, description: &str| -> Contribution {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    };
    let list = |key: &str, description: &str, choices: Vec<(&str, &str)>| -> Contribution {
        let default = Value::Text(choices[0].0.into());
        let choices = choices.into_iter().map(|(value, title)| SettingChoice {
            value: Value::Text(value.into()),
            title_key: title.into(),
        });
        Setting {
            key: key.into(),
            kind: ValueKind::Text,
            default,
            description_key: description.into(),
            choices: choices.collect(),
            program: false,
        }
        .into()
    };
    vec![
        switch(REVISION, false, "editor.blame.settings.revision"),
        switch(DATE, true, "editor.blame.settings.date"),
        list(
            AUTHOR,
            "editor.blame.settings.author",
            NAMES.map(|(value, _, title)| (value, title)).into(),
        ),
        list(
            COLORS,
            "editor.blame.settings.colors",
            GROUNDS.map(|(value, _, title)| (value, title)).into(),
        ),
    ]
}

/// The lines of the menu of the column that change it.
pub(super) fn lines(s: &State) -> Vec<Line> {
    let names = [
        t!("editor.blame.names.full"),
        t!("editor.blame.names.first"),
        t!("editor.blame.names.last"),
        t!("editor.blame.names.initials"),
        t!("editor.blame.names.hidden"),
    ];
    let colors = [
        t!("editor.blame.colors.order"),
        t!("editor.blame.colors.author"),
        t!("editor.blame.colors.nothing"),
    ];
    let mut lines = vec![
        Line::Title(t!("editor.blame.view").into_owned()),
        menu::switch(s, t!("editor.blame.revision").into_owned(), REVISION),
        menu::switch(s, t!("editor.blame.date").into_owned(), DATE),
        Line::Title(t!("editor.blame.author").into_owned()),
    ];
    let of_names = NAMES.iter().zip(names);
    lines.extend(
        of_names.map(|((value, ..), title)| menu::choice(s, title.into_owned(), AUTHOR, value)),
    );
    lines.push(Line::Title(t!("editor.blame.ground").into_owned()));
    let of_colors = GROUNDS.iter().zip(colors);
    lines.extend(
        of_colors.map(|((value, ..), title)| menu::choice(s, title.into_owned(), COLORS, value)),
    );
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-129: what is shown of a commit and how the name is written.
    #[test]
    fn g47_gt129_what_the_column_shows() {
        let words = |shows: Shows| shows.words("1a2b3c4d5e6f", "24.12.2026", "Анна Мария Петрова");
        let shows = Shows::default();
        assert_eq!(words(shows), "24.12.2026 Анна Мария Петрова");
        let named = |name| Shows { name, ..shows };
        assert_eq!(words(named(Name::Initials)), "24.12.2026 АМП");
        assert_eq!(words(named(Name::First)), "24.12.2026 Анна");
        assert_eq!(words(named(Name::Last)), "24.12.2026 Петрова");
        assert_eq!(words(named(Name::Hidden)), "24.12.2026");
        let revision = Shows {
            has_revision: true,
            has_date: false,
            ..shows
        };
        assert_eq!(words(revision), "1a2b3c4d Анна Мария Петрова");
        let nothing = Shows {
            has_date: false,
            name: Name::Hidden,
            ..shows
        };
        assert_eq!(words(nothing), "");
        assert_eq!(Name::First.of("anna").as_deref(), Some("anna"));
        assert_eq!(Name::Initials.of("").as_deref(), Some(""));
    }
}
