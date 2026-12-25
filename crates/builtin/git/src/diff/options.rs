//! What a person chose for all the differences (G19, G48, docs/decisions/0198): what is not a difference, how a changed
//! line is painted, how many lines are around a change. The choices are settings of the plugin, `git.diff-*`: the lists
//! of the bar of a tab change them, and so do the window of the settings and an agent.

use webcyclone_plugin_api::{
    manifest::Contribution,
    settings::{Setting, SettingChoice, Settings},
    values::{Value, ValueKind},
};

use super::CONTEXT_LINES;

pub const IGNORE: &str = "git.diff-ignore";
pub const HIGHLIGHTING: &str = "git.diff-highlighting";
pub const CONTEXT: &str = "git.diff-context-lines";
pub const WRAPS: &str = "git.diff-soft-wraps";
pub const WHITESPACE: &str = "git.diff-whitespace";
pub const NUMBERS: &str = "git.diff-line-numbers";
pub const NEXT_FILE_AFTER_LAST: &str = "git.diff-next-file-after-last";

/// The numbers of lines around a change that the list offers; the setting has any.
pub const CONTEXTS: [i64; 5] = [1, 3, 5, 10, 25];
/// More lines than this around a change are the whole file.
const MOST_CONTEXT: i64 = 1000;

/// What is not a difference, each one with what the one before it has, except for the imports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ignore {
    #[default]
    Nothing,
    /// The spaces at the ends of a line.
    Trim,
    /// Every space of a line.
    Whitespace,
    /// Lines without a word too.
    BlankLines,
    /// Where the lines are broken, the commas before a bracket and the kind of the quotes: what a formatter changes.
    Formatting,
    /// The order of the imports too.
    Imports,
}

/// How a changed line is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Highlighting {
    #[default]
    Words,
    Lines,
    /// The words, and a change of several lines is as many changes as it has pairs of lines that match.
    Split,
    Characters,
    Nothing,
}

const IGNORES: [(&str, Ignore, &str); 6] = [
    ("nothing", Ignore::Nothing, "diff.ignore.nothing"),
    ("trim", Ignore::Trim, "diff.ignore.trim"),
    ("whitespace", Ignore::Whitespace, "diff.ignore.whitespace"),
    ("blank-lines", Ignore::BlankLines, "diff.ignore.blank-lines"),
    ("formatting", Ignore::Formatting, "diff.ignore.formatting"),
    ("imports", Ignore::Imports, "diff.ignore.imports"),
];

const HIGHLIGHTINGS: [(&str, Highlighting, &str); 5] = [
    ("words", Highlighting::Words, "diff.highlighting.words"),
    ("lines", Highlighting::Lines, "diff.highlighting.lines"),
    ("split", Highlighting::Split, "diff.highlighting.split"),
    (
        "characters",
        Highlighting::Characters,
        "diff.highlighting.characters",
    ),
    (
        "nothing",
        Highlighting::Nothing,
        "diff.highlighting.nothing",
    ),
];

/// The choices, as a difference is made and drawn with them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub ignore: Ignore,
    pub highlighting: Highlighting,
    /// The unchanged lines that stay around a change when the others are folded.
    pub context: usize,
    /// A line longer than its side goes on below itself.
    pub wraps: bool,
    /// The spaces and the tabs are seen.
    pub whitespace: bool,
    pub numbers: bool,
    /// Next Difference at the last one of a file offers the next file.
    pub next_file: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ignore: Ignore::default(),
            highlighting: Highlighting::default(),
            context: CONTEXT_LINES,
            wraps: false,
            whitespace: false,
            numbers: true,
            next_file: true,
        }
    }
}

impl Options {
    pub fn of(settings: &dyn Settings) -> Self {
        let text = |key: &str| match settings.get(key.into()) {
            Ok(Value::Text(text)) => text,
            _ => String::new(),
        };
        let is_on = |key: &str, default: bool| match settings.get(key.into()) {
            Ok(Value::Boolean(is_on)) => is_on,
            _ => default,
        };
        let (ignore, highlighting) = (text(IGNORE), text(HIGHLIGHTING));
        let ignore = IGNORES.iter().find(|(name, ..)| *name == ignore);
        let highlighting = HIGHLIGHTINGS
            .iter()
            .find(|(name, ..)| *name == highlighting);
        let context = match settings.get(CONTEXT.into()) {
            Ok(Value::Integer(lines)) => lines.clamp(0, MOST_CONTEXT) as usize,
            _ => CONTEXT_LINES,
        };
        Self {
            ignore: ignore.map(|(_, ignore, _)| *ignore).unwrap_or_default(),
            highlighting: highlighting.map(|(_, it, _)| *it).unwrap_or_default(),
            context,
            wraps: is_on(WRAPS, false),
            whitespace: is_on(WHITESPACE, false),
            numbers: is_on(NUMBERS, true),
            next_file: is_on(NEXT_FILE_AFTER_LAST, true),
        }
    }
}

/// Whether a setting is one of these.
pub fn is_one(key: &str) -> bool {
    key.starts_with("git.diff-")
}

/// The values of the two lists with the keys of their words, in the order of the lists.
pub fn ignores() -> impl Iterator<Item = (&'static str, &'static str)> {
    IGNORES.iter().map(|(value, _, title)| (*value, *title))
}

/// The key of the words of what is ignored.
pub fn title_of(ignore: Ignore) -> &'static str {
    let one = IGNORES.iter().find(|(_, one, _)| *one == ignore);
    one.map_or("diff.ignore.nothing", |(_, _, title)| title)
}

pub fn highlightings() -> impl Iterator<Item = (&'static str, &'static str)> {
    HIGHLIGHTINGS
        .iter()
        .map(|(value, _, title)| (*value, *title))
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let setting = |key: &str, default: Value, kind, description_key: &str| Setting {
        key: key.into(),
        kind,
        default,
        description_key: description_key.into(),
        choices: Vec::new(),
        program: false,
    };
    let list = |choices: &mut dyn Iterator<Item = (&'static str, &'static str)>| {
        let choices = choices.map(|(value, title)| SettingChoice {
            value: Value::Text(value.into()),
            title_key: title.into(),
        });
        choices.collect::<Vec<_>>()
    };
    let text = |key, default: &str, description, choices| Setting {
        choices,
        ..setting(
            key,
            Value::Text(default.into()),
            ValueKind::Text,
            description,
        )
    };
    let switch = |key, default, description| {
        setting(
            key,
            Value::Boolean(default),
            ValueKind::Boolean,
            description,
        )
    };
    vec![
        text(
            IGNORE,
            "nothing",
            "settings.diff-ignore",
            list(&mut ignores()),
        )
        .into(),
        text(
            HIGHLIGHTING,
            "words",
            "settings.diff-highlighting",
            list(&mut highlightings()),
        )
        .into(),
        setting(
            CONTEXT,
            Value::Integer(CONTEXT_LINES as i64),
            ValueKind::Integer,
            "settings.diff-context-lines",
        )
        .into(),
        switch(WRAPS, false, "settings.diff-soft-wraps").into(),
        switch(WHITESPACE, false, "settings.diff-whitespace").into(),
        switch(NUMBERS, true, "settings.diff-line-numbers").into(),
        switch(
            NEXT_FILE_AFTER_LAST,
            true,
            "settings.diff-next-file-after-last",
        )
        .into(),
    ]
}
