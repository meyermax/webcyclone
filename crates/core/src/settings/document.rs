//! What the text of a settings file says.

use std::{borrow::Cow, collections::BTreeMap};

use toml_edit::{Document, Item, Key, TableLike, TomlError};

use super::diagnostic::Problem;
use crate::{
    api::values::{Value, ValueKind},
    error::ErrorCode,
};

/// Everything a file sets, by key. The key of a setting is the path of its place joined with dots:
/// `[acme.hello]` and `greet = 1` are `acme.hello.greet`. A name that is not a bare key of TOML stays
/// quoted, so it never equals a key of a setting.
#[derive(Clone, Debug, Default)]
pub(super) struct Contents {
    pub(super) entries: BTreeMap<String, Entry>,
}

#[derive(Clone, Debug)]
pub(super) struct Entry {
    /// Counted from 1.
    pub(super) line: usize,
    pub(super) found: Found,
}

#[derive(Clone, Debug)]
pub(super) enum Found {
    Value(Value),
    Table,
    /// Something no setting can be, described for a person.
    Other(Cow<'static, str>),
}

impl Contents {
    pub(super) fn parse(text: &str) -> Result<Self, Problem> {
        Ok(Self::of(text, &parse(text)?))
    }

    pub(super) fn of(text: &str, document: &Document<&str>) -> Self {
        let line_ends = text.match_indices('\n').map(|(offset, _)| offset);
        let line_ends: Vec<_> = line_ends.collect();
        let mut contents = Self::default();
        contents.add(document.as_table(), "", &line_ends);
        contents
    }

    /// The value of a setting of this kind, if the file has one.
    pub(super) fn value(&self, key: &str, kind: ValueKind) -> Option<Value> {
        self.entries.get(key)?.found.value(kind)
    }

    fn add(&mut self, table: &dyn TableLike, prefix: &str, line_ends: &[usize]) {
        for (name, item) in table.iter() {
            let name_as_written = Key::new(name);
            let name_as_written = name_as_written.display_repr();
            let key = match prefix {
                "" => name_as_written.into_owned(),
                prefix => format!("{prefix}.{name_as_written}"),
            };
            if let Some(table) = item.as_table_like() {
                self.add(table, &key, line_ends);
            }
            let start = table.key(name).and_then(Key::span);
            let start = start.map_or(0, |span| span.start);
            let entry = Entry {
                line: line_ends.partition_point(|end| *end < start) + 1,
                found: Found::of(item),
            };
            self.entries.insert(key, entry);
        }
    }

    /// Whether both say the same, no matter where in the text. Tables count only for what is in them.
    pub(super) fn same(&self, other: &Self) -> bool {
        let values = |contents: &Self| {
            let entries = contents.entries.iter();
            let values = entries.filter(|(_, entry)| !matches!(entry.found, Found::Table));
            values.count()
        };
        let mut entries = self.entries.iter();
        values(self) == values(other)
            && entries.all(|(key, entry)| {
                let found = other.entries.get(key).map(|entry| &entry.found);
                match (&entry.found, found) {
                    (Found::Value(a), Some(Found::Value(b))) => same(a, b),
                    (Found::Other(a), Some(Found::Other(b))) => a == b,
                    (Found::Table, _) => true,
                    _ => false,
                }
            })
    }
}

impl Found {
    fn of(item: &Item) -> Self {
        use toml_edit::Value as Toml;

        match item {
            Item::Value(Toml::Boolean(value)) => Self::Value((*value.value()).into()),
            Item::Value(Toml::Integer(value)) => Self::Value((*value.value()).into()),
            Item::Value(Toml::Float(value)) => Self::Value((*value.value()).into()),
            Item::Value(Toml::String(value)) => Self::Value(value.value().as_str().into()),
            Item::Value(Toml::Datetime(_)) => Self::Other("a date or a time".into()),
            Item::Value(Toml::InlineTable(_)) | Item::Table(_) | Item::None => Self::Table,
            Item::ArrayOfTables(_) => Self::Other("an array of tables".into()),
            Item::Value(Toml::Array(array)) => {
                let mut texts = Vec::new();
                for element in array {
                    let Some(text) = element.as_str() else {
                        let element = element.type_name();
                        return Self::Other(format!("an array with {element} in it").into());
                    };
                    texts.push(text.to_owned());
                }
                Self::Value(texts.into())
            }
        }
    }

    /// This as a value of the kind. An integer is a number too.
    pub(super) fn value(&self, kind: ValueKind) -> Option<Value> {
        match self {
            Self::Value(Value::Integer(value)) if kind == ValueKind::Number => {
                Some((*value as f64).into())
            }
            Self::Value(value) if value.kind() == kind => Some(value.clone()),
            _ => None,
        }
    }

    pub(super) fn describe(&self) -> Cow<'static, str> {
        match self {
            Self::Value(value) => describe(value.kind()).into(),
            Self::Table => "a table".into(),
            Self::Other(description) => description.clone(),
        }
    }
}

fn describe(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Boolean => "a boolean",
        ValueKind::Integer => "an integer",
        ValueKind::Number => "a number with a fraction",
        ValueKind::Text => "a text",
        ValueKind::Texts => "an array of texts",
    }
}

/// Whether a setting with the one value is the same as with the other. `nan` is the same as `nan`.
pub(super) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a == b || (a.is_nan() && b.is_nan()),
        (a, b) => a == b,
    }
}

pub(super) fn parse(text: &str) -> Result<Document<&str>, Problem> {
    Document::parse(text).map_err(|error| syntax_problem(text, &error))
}

fn syntax_problem(text: &str, error: &TomlError) -> Problem {
    let position = error.span().map(|span| position(text, span.start));
    Problem {
        code: ErrorCode::SettingsInvalidFile,
        line: position.map(|(line, _)| line),
        column: position.map(|(_, column)| column),
        key: None,
        message: error.message().to_owned(),
        expected: "a TOML document".into(),
        fix: "correct the syntax and read the settings again; until then the values from before the \
              error are used",
    }
}

/// The line and the column of a byte of the text, counted from 1.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = &text.as_bytes()[..offset.min(text.len())];
    let line_start = before.iter().rposition(|byte| *byte == b'\n');
    let line = &before[line_start.map_or(0, |newline| newline + 1)..];
    (
        before.iter().filter(|byte| **byte == b'\n').count() + 1,
        String::from_utf8_lossy(line).chars().count() + 1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [ValueKind; 5] = [
        ValueKind::Boolean,
        ValueKind::Integer,
        ValueKind::Number,
        ValueKind::Text,
        ValueKind::Texts,
    ];

    /// The values of one line of TOML by the kinds it fits.
    fn values(toml: &str) -> Vec<(ValueKind, Value)> {
        let contents = Contents::parse(&format!("[a]\nb = {toml}")).unwrap();
        let values = KINDS.map(|kind| Some((kind, contents.value("a.b", kind)?)));
        values.into_iter().flatten().collect()
    }

    fn texts(texts: &[&str]) -> Value {
        Value::Texts(texts.iter().map(|text| (*text).to_owned()).collect())
    }

    #[test]
    fn ui6_a_value_fits_its_kind_and_an_integer_is_a_number_too() {
        use ValueKind::{Boolean, Integer, Number, Text, Texts};

        assert_eq!(values("true"), [(Boolean, true.into())]);
        assert_eq!(values("false"), [(Boolean, false.into())]);
        assert_eq!(
            values("-5"),
            [(Integer, (-5).into()), (Number, (-5.0).into())]
        );
        assert_eq!(values("1_000")[0], (Integer, 1000.into()));
        assert_eq!(values("0x10")[0], (Integer, 16.into()));
        assert_eq!(values("1.5"), [(Number, 1.5.into())]);
        assert_eq!(values("inf"), [(Number, f64::INFINITY.into())]);
        assert_eq!(values("\"текст\""), [(Text, "текст".into())]);
        assert_eq!(values("'C:\\x'"), [(Text, "C:\\x".into())]);
        assert_eq!(
            values("\"\"\"\ntwo\nlines\"\"\""),
            [(Text, "two\nlines".into())]
        );
        assert_eq!(values("[\"a\", 'b']"), [(Texts, texts(&["a", "b"]))]);
        assert_eq!(values("[]"), [(Texts, texts(&[]))]);
        for other in ["[1]", "[\"a\", [\"b\"]]", "{ c = 1 }", "2026-11-24"] {
            assert_eq!(values(other), [], "{other}");
        }
    }

    #[test]
    fn ui6_nan_is_not_a_change() {
        assert!(same(&f64::NAN.into(), &f64::NAN.into()));
        assert!(!same(&f64::NAN.into(), &1.0.into()));
        assert!(!same(&1.0.into(), &2.0.into()));
        assert!(!same(&1.0.into(), &1.into()));
    }

    /// The key is the path of the place, whichever way TOML spells it.
    #[test]
    fn ui6_a_key_is_the_path_of_its_place() {
        for text in [
            "[acme.hello]\ngreet = 1",
            "[acme]\nhello.greet = 1",
            "[acme]\nhello = { greet = 1 }",
            "acme.hello.greet = 1",
            "acme = { hello.greet = 1 }",
            "[\"acme\".'hello']\n\"greet\" = 1",
        ] {
            let contents = Contents::parse(text).unwrap();
            let greet = contents.value("acme.hello.greet", ValueKind::Integer);
            assert_eq!(greet, Some(1.into()), "{text}");
        }
        for text in [
            "\"acme.hello.greet\" = 1",
            "[\"acme.hello\"]\ngreet = 1",
            "[acme]\n\"hello.greet\" = 1",
            "[[acme.hello]]\ngreet = 1",
        ] {
            let contents = Contents::parse(text).unwrap();
            let greet = contents.value("acme.hello.greet", ValueKind::Integer);
            assert_eq!(greet, None, "{text}");
        }
    }

    #[test]
    fn ag6_every_entry_has_its_line() {
        let text = "\u{feff}# comment\r\ntop = 1\r\n\r\n[a.b]\r\nc = [\r\n  1,\r\n]\r\nd.e = 2\r\n[[f]]\r\n";
        let contents = Contents::parse(text).unwrap();
        let entries = contents.entries.iter();
        let lines: Vec<_> = entries
            .map(|(key, entry)| (key.as_str(), entry.line, entry.found.describe()))
            .collect();
        assert_eq!(
            lines,
            [
                ("a", 4, "a table".into()),
                ("a.b", 4, "a table".into()),
                ("a.b.c", 5, "an array with integer in it".into()),
                ("a.b.d", 8, "a table".into()),
                ("a.b.d.e", 8, "an integer".into()),
                ("f", 9, "an array of tables".into()),
                ("top", 2, "an integer".into()),
            ]
        );
    }

    #[test]
    fn ag6_a_syntax_error_has_its_place() {
        for (text, line, column) in [
            ("a = \n", 1, 5),
            ("[a]\r\nb = 1\r\n\r\nc == 2\r\n", 4, 4),
            ("[a]\nb = 1\nb = 2", 3, 1),
            ("é = 1 # é\nя = 2", 1, 1),
            ("a = \"é\" x", 1, 9),
            ("[a]\nb = [1,\n", 2, 8),
            ("[a]\nb = 99999999999999999999", 2, 5),
        ] {
            let problem = Contents::parse(text).unwrap_err();
            assert_eq!(problem.code.as_str(), "settings.invalid-file", "{text}");
            assert_eq!(
                (problem.line, problem.column),
                (Some(line), Some(column)),
                "{text}: {}",
                problem.message
            );
        }
    }

    /// A file of the biggest size with as many lines as possible is read in a moment.
    #[test]
    fn ar4_a_big_file_takes_a_time_in_proportion() {
        let lines = (0..100_000).map(|n| format!("a{n}=1\n"));
        let text = lines.collect::<String>();
        let contents = Contents::parse(&text).unwrap();
        assert_eq!(contents.entries["a99999"].line, 100_000);
    }
}
