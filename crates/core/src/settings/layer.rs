//! A layer of settings: one file.

use std::{collections::BTreeMap, fmt, path::PathBuf};

use super::{
    ValueCheck, ValueRefusal,
    diagnostic::{Problem, SettingsDiagnostic, SettingsSeverity},
    document::{Contents, Entry, Found},
    watch::Stamp,
};
use crate::{
    api::{
        settings::Setting,
        values::{Value, ValueKind},
    },
    error::ErrorCode,
};

/// Whose settings. The value of the project is stronger than the one of the user, and that one is
/// stronger than the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettingsLayer {
    User,
    Project,
}

impl fmt::Display for SettingsLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::User => "user",
            Self::Project => "project",
        })
    }
}

/// What is known about the file. Before it is read it is the same as an empty one.
pub(super) struct Layer {
    pub(super) layer: SettingsLayer,
    pub(super) file: PathBuf,
    /// What the file said when it was read without errors for the last time.
    pub(super) contents: Contents,
    /// Why the file could not be read after that.
    pub(super) read_problem: Option<Problem>,
    /// Why the last change could not be written.
    pub(super) write_problem: Option<Problem>,
    /// The values that are being written, each with the number of its change. `None` is a value that is
    /// being removed.
    pub(super) pending: BTreeMap<String, (u64, Option<Value>)>,
    /// What the file was when it was read or written last. `None` before that.
    pub(super) stamp: Option<Stamp>,
}

impl Layer {
    pub(super) fn new(layer: SettingsLayer, file: PathBuf) -> Self {
        Self {
            layer,
            file,
            contents: Contents::default(),
            read_problem: None,
            write_problem: None,
            pending: BTreeMap::new(),
            stamp: None,
        }
    }

    /// The value of the setting, unless it is not set here, has another kind, is not a choice or its check
    /// refuses it.
    pub(super) fn value(&self, setting: &Setting, check: Option<&ValueCheck>) -> Option<Value> {
        let value = match self.pending.get(&setting.key) {
            Some((_, Some(value))) if value.kind() == setting.kind => Some(value.clone()),
            Some((_, None)) => None,
            _ => self.contents.value(&setting.key, setting.kind),
        };
        let value = value.filter(|value| is_choice(setting, value));
        value.filter(|value| check.is_none_or(|check| check(value).is_ok()))
    }

    /// `settings`: the ones there are, by their keys; `checks`: of the values of some of them.
    pub(super) fn diagnostics(
        &self,
        settings: &BTreeMap<&str, &Setting>,
        checks: &BTreeMap<String, ValueCheck>,
    ) -> Vec<SettingsDiagnostic> {
        let mut found = Vec::new();
        match &self.read_problem {
            // The lines of the earlier text say nothing about the file as it is now.
            Some(problem) => found.push((SettingsSeverity::Error, problem.clone())),
            None => {
                let entries = self.contents.entries.iter();
                found.extend(
                    entries.filter_map(|(key, entry)| self.examine(key, entry, settings, checks)),
                );
                found.sort_by_key(|(_, problem)| problem.line);
            }
        }
        let write_problem = self.write_problem.clone();
        found.extend(write_problem.map(|problem| (SettingsSeverity::Error, problem)));

        let found = found.into_iter();
        found
            .map(|(severity, problem)| problem.in_file(severity, self.layer, &self.file))
            .collect()
    }

    fn examine(
        &self,
        key: &str,
        entry: &Entry,
        settings: &BTreeMap<&str, &Setting>,
        checks: &BTreeMap<String, ValueCheck>,
    ) -> Option<(SettingsSeverity, Problem)> {
        let is_table = matches!(entry.found, Found::Table);
        let Some(&setting) = settings.get(key) else {
            // What is in a table is examined on its own.
            return (!is_table).then(|| (SettingsSeverity::Note, unknown(key, entry)));
        };
        let kind = setting.kind;
        if let Some(value) = entry.found.value(kind) {
            if !is_choice(setting, &value) {
                let problem = not_a_choice(setting, &value, entry);
                return Some((SettingsSeverity::Error, problem));
            }
            let refusal = checks.get(key).and_then(|check| check(&value).err());
            return refusal.map(|refusal| (SettingsSeverity::Error, refused(key, refusal, entry)));
        }
        // The table of a plugin whose id is the key of a setting of another one.
        let inside = format!("{key}.");
        let has_settings_inside = || settings.keys().any(|other| other.starts_with(&inside));
        (!is_table || !has_settings_inside())
            .then(|| (SettingsSeverity::Error, wrong_kind(key, kind, entry)))
    }
}

fn unknown(key: &str, entry: &Entry) -> Problem {
    Problem {
        code: ErrorCode::SettingsUnknown,
        line: Some(entry.line),
        column: None,
        key: Some(key.to_owned()),
        message: "no registered plugin has this setting".to_owned(),
        expected: "the key of a registered setting".into(),
        fix: "correct the key or enable the plugin that has the setting; otherwise nothing: the line \
              stays in the file",
    }
}

fn wrong_kind(key: &str, kind: ValueKind, entry: &Entry) -> Problem {
    Problem {
        code: ErrorCode::SettingsWrongKind,
        line: Some(entry.line),
        column: None,
        key: Some(key.to_owned()),
        message: format!("the value is {}", entry.found.describe()),
        expected: expected(kind).into(),
        fix: "write a value of this kind or remove the line; until then the value of the next layer is \
              used",
    }
}

fn not_a_choice(setting: &Setting, value: &Value, entry: &Entry) -> Problem {
    Problem {
        code: ErrorCode::SettingsNotAChoice,
        line: Some(entry.line),
        column: None,
        key: Some(setting.key.clone()),
        message: format!("the value is {}", shown(value)),
        expected: choices(setting).into(),
        fix: "write one of them or remove the line; until then the value of the next layer is used",
    }
}

fn refused(key: &str, refusal: ValueRefusal, entry: &Entry) -> Problem {
    Problem {
        code: ErrorCode::SettingsValueRefused,
        line: Some(entry.line),
        column: None,
        key: Some(key.to_owned()),
        message: refusal.message,
        expected: refusal.expected.into(),
        fix: "write a value it expects or remove the line; until then the value of the next layer is used",
    }
}

/// Whether the setting may have the value, which is of its kind.
pub(super) fn is_choice(setting: &Setting, value: &Value) -> bool {
    let choices = &setting.choices;
    choices.is_empty() || choices.iter().any(|choice| choice.value == *value)
}

/// `one of "server", "prettier"`
pub(super) fn choices(setting: &Setting) -> String {
    let values = setting.choices.iter().map(|choice| shown(&choice.value));
    format!("one of {}", values.collect::<Vec<_>>().join(", "))
}

/// The way it is written in a file.
pub(super) fn shown(value: &Value) -> String {
    match value {
        Value::Boolean(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::Text(value) => format!("{value:?}"),
        Value::Texts(values) => format!("{values:?}"),
    }
}

pub(super) fn expected(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Boolean => "a value of the kind boolean, for example `true`",
        ValueKind::Integer => "a value of the kind integer, for example `10`",
        ValueKind::Number => "a value of the kind number, for example `1.5`",
        ValueKind::Text => "a value of the kind text, for example `\"abc\"`",
        ValueKind::Texts => "a value of the kind texts, for example `[\"abc\", \"def\"]`",
    }
}
