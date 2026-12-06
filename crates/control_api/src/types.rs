//! The types several methods share, as JSON. Each follows a type of the contract of plugins (`text.wit`,
//! `errors.wit`, `values.wit`; the doc comments of these types are descriptions in the schemas an agent reads, so
//! they name no file of the sources): the control API gives the same data in the same units, described by its own types
//! because it is another API, read as JSON (AG-1; report of the probe of the channel, question 6).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::api::{self, errors::ApiError};

/// No parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// A place in a text: the line and the column in UTF-16 code units, both from zero, as in the contract of plugins.
/// A person reads one more of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub line: u32,
    /// UTF-16 code units from the start of the line.
    pub character: u32,
}

/// From `start` up to and not including `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl From<api::text::Position> for Position {
    fn from(position: api::text::Position) -> Self {
        Self {
            line: position.line,
            character: position.character,
        }
    }
}

impl From<api::text::Range> for Range {
    fn from(range: api::text::Range) -> Self {
        Self {
            start: range.start.into(),
            end: range.end.into(),
        }
    }
}

/// An error to act on: the `data` of an error of JSON-RPC, and an error of a plugin in an answer; the same
/// `ApiError` as in the contract of plugins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Error {
    /// `<area>.<reason>`, stable, never given to another error: `plugin.not-found`.
    pub code: String,
    /// Where it happened: `method plugins.reload, params.plugin`.
    pub place: String,
    /// What happened.
    pub message: String,
    /// What was expected instead.
    pub expected: String,
    /// How to fix it.
    pub fix: String,
    /// Where in the files of a third-party plugin: absent for an error of the control API itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourcePlace>,
}

/// A place in a file of a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourcePlace {
    /// Relative to the folder of the plugin: `src/main.ts`, `plugin.toml`.
    pub path: String,
    pub position: Position,
}

impl From<&ApiError> for Error {
    fn from(error: &ApiError) -> Self {
        Self {
            code: error.code.clone(),
            place: error.place.clone(),
            message: error.message.clone(),
            expected: error.expected.clone(),
            fix: error.fix.clone(),
            source: error.source.as_ref().map(|source| SourcePlace {
                path: source.path.clone(),
                position: source.position.into(),
            }),
        }
    }
}

impl From<ApiError> for Error {
    fn from(error: ApiError) -> Self {
        Self::from(&error)
    }
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        Self {
            code: error.code,
            place: error.place,
            message: error.message,
            expected: error.expected,
            fix: error.fix,
            source: error.source.map(|source| api::errors::SourcePlace {
                path: source.path,
                position: api::text::Position {
                    line: source.position.line,
                    character: source.position.character,
                },
            }),
        }
    }
}

/// The value of a setting or of an argument of a command: a boolean, an integer, a number, a text or a list of
/// texts. A whole number is an integer; where a number is expected, an integer is that number.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Value {
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Texts(Vec<String>),
}

impl From<api::values::Value> for Value {
    fn from(value: api::values::Value) -> Self {
        match value {
            api::values::Value::Boolean(value) => Self::Boolean(value),
            api::values::Value::Integer(value) => Self::Integer(value),
            api::values::Value::Number(value) => Self::Number(value),
            api::values::Value::Text(value) => Self::Text(value),
            api::values::Value::Texts(value) => Self::Texts(value),
        }
    }
}

impl From<Value> for api::values::Value {
    fn from(value: Value) -> Self {
        match value {
            Value::Boolean(value) => Self::Boolean(value),
            Value::Integer(value) => Self::Integer(value),
            Value::Number(value) => Self::Number(value),
            Value::Text(value) => Self::Text(value),
            Value::Texts(value) => Self::Texts(value),
        }
    }
}

/// The kind of a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ValueKind {
    Boolean,
    Integer,
    Number,
    Text,
    Texts,
}

impl From<api::values::ValueKind> for ValueKind {
    fn from(kind: api::values::ValueKind) -> Self {
        match kind {
            api::values::ValueKind::Boolean => Self::Boolean,
            api::values::ValueKind::Integer => Self::Integer,
            api::values::ValueKind::Number => Self::Number,
            api::values::ValueKind::Text => Self::Text,
            api::values::ValueKind::Texts => Self::Texts,
        }
    }
}
