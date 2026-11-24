//! Short ways to build and to read the generated types.

use std::{error::Error, fmt};

use crate::{
    commands::{Argument, Command},
    errors::ApiError,
    keymap::KeyBinding,
    manifest::Contribution,
    settings::Setting,
    themes::{Color, Theme},
    tool_windows::ToolWindow,
    values::{Value, ValueKind},
};

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            code,
            place,
            message,
            expected,
            fix,
        } = self;
        write!(
            f,
            "{code}: {place}: {message}; expected: {expected}; fix: {fix}"
        )
    }
}

impl Error for ApiError {}

impl Value {
    pub fn kind(&self) -> ValueKind {
        match self {
            Self::Boolean(_) => ValueKind::Boolean,
            Self::Integer(_) => ValueKind::Integer,
            Self::Number(_) => ValueKind::Number,
            Self::Text(_) => ValueKind::Text,
            Self::Texts(_) => ValueKind::Texts,
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<Vec<String>> for Value {
    fn from(value: Vec<String>) -> Self {
        Self::Texts(value)
    }
}

impl fmt::Display for ValueKind {
    /// The name the kind has in the WIT files.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Text => "text",
            Self::Texts => "texts",
        })
    }
}

impl Argument {
    pub fn new(name: impl Into<String>, value: impl Into<Value>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

impl Color {
    /// An opaque color: `Color::rgb(0x1e1f22)`.
    pub const fn rgb(rgb: u32) -> Self {
        Self::rgba(rgb << 8 | 0xff)
    }

    /// `Color::rgba(0x1e1f2280)`.
    pub const fn rgba(rgba: u32) -> Self {
        let [red, green, blue, alpha] = rgba.to_be_bytes();
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }
}

impl From<Command> for Contribution {
    fn from(command: Command) -> Self {
        Self::Command(command)
    }
}

impl From<KeyBinding> for Contribution {
    fn from(key_binding: KeyBinding) -> Self {
        Self::KeyBinding(key_binding)
    }
}

impl From<Setting> for Contribution {
    fn from(setting: Setting) -> Self {
        Self::Setting(setting)
    }
}

impl From<ToolWindow> for Contribution {
    fn from(tool_window: ToolWindow) -> Self {
        Self::ToolWindow(tool_window)
    }
}

impl From<Theme> for Contribution {
    fn from(theme: Theme) -> Self {
        Self::Theme(theme)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag6_an_error_says_its_code_place_expectation_and_fix() {
        let error = ApiError {
            code: "area.reason".into(),
            place: "plugin a".into(),
            message: "it broke".into(),
            expected: "a whole one".into(),
            fix: "glue it".into(),
        };
        assert_eq!(
            error.to_string(),
            "area.reason: plugin a: it broke; expected: a whole one; fix: glue it"
        );
    }

    #[test]
    fn ar2_a_value_knows_its_kind_and_the_kind_has_the_name_from_the_wit_files() {
        let kinds = [
            (Value::from(true), "boolean"),
            (Value::from(1), "integer"),
            (Value::from(1.5), "number"),
            (Value::from("a"), "text"),
            (Value::from("a".to_owned()), "text"),
            (Value::from(vec!["a".to_owned()]), "texts"),
        ];
        for (value, kind) in kinds {
            assert_eq!(value.kind().to_string(), kind);
        }
    }

    #[test]
    fn ui5_a_color_is_read_from_its_usual_hexadecimal_form() {
        let color = Color::rgba(0x01020304);
        assert_eq!(
            (color.red, color.green, color.blue, color.alpha),
            (1, 2, 3, 4)
        );
        assert_eq!(Color::rgb(0xffe080), Color::rgba(0xffe080ff));
    }
}
