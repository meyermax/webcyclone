//! How a value of a setting is shown in a field and read back from it.

use rust_i18n::t;
use webcyclone_core::api::values::{Value, ValueKind};

/// The text of a field. A list of texts has an item on each line: an item may have a comma or a space in it.
pub(super) fn text_of(value: &Value) -> String {
    match value {
        Value::Boolean(value) => value.to_string(),
        Value::Integer(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::Text(value) => value.clone(),
        Value::Texts(values) => values.join("\n"),
    }
}

/// The value of the text of a field, or what to tell the person.
pub(super) fn value_of(kind: ValueKind, text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    match kind {
        ValueKind::Boolean => match trimmed {
            "true" => Ok(true.into()),
            "false" => Ok(false.into()),
            _ => Err(t!("settings_window.not_a_boolean").into_owned()),
        },
        ValueKind::Integer => trimmed
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| t!("settings_window.not_an_integer").into_owned()),
        ValueKind::Number => match trimmed.parse::<f64>() {
            Ok(number) if number.is_finite() => Ok(number.into()),
            _ => Err(t!("settings_window.not_a_number").into_owned()),
        },
        ValueKind::Text => Ok(text.into()),
        ValueKind::Texts => {
            let items = text.lines().map(str::trim);
            let items = items.filter(|item| !item.is_empty()).map(str::to_owned);
            Ok(Value::Texts(items.collect()))
        }
    }
}

/// How a value is written in the settings file, for the line under a setting.
pub(super) fn shown(value: &Value) -> String {
    match value {
        Value::Text(text) => format!("{text:?}"),
        Value::Texts(texts) => format!("{texts:?}"),
        value => text_of(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-6: a value and the text of its field are one another.
    #[test]
    fn rs3_ui6_a_field_shows_a_value_and_reads_it_back() {
        for value in [
            Value::from(true),
            Value::from(false),
            Value::from(-12),
            Value::from(1.5),
            Value::from("a, text"),
            Value::Texts(vec!["one, and".into(), "--two=2,3".into()]),
            Value::Texts(Vec::new()),
        ] {
            let text = text_of(&value);
            assert_eq!(value_of(value.kind(), &text), Ok(value.clone()), "{text}");
        }
        assert_eq!(value_of(ValueKind::Integer, " 7 "), Ok(7.into()));
        assert_eq!(value_of(ValueKind::Number, "3"), Ok(3.0.into()));
        assert_eq!(value_of(ValueKind::Text, " x "), Ok(" x ".into()));
        assert_eq!(
            value_of(ValueKind::Texts, "a\n\n b \n"),
            Ok(Value::Texts(vec!["a".into(), "b".into()]))
        );
    }

    /// AG-6: a text that is no value of the kind says what is expected.
    #[test]
    fn rs3_ag6_a_text_that_is_not_a_value_of_the_kind_is_named() {
        for (kind, text) in [
            (ValueKind::Integer, "1.5"),
            (ValueKind::Integer, ""),
            (ValueKind::Integer, "ten"),
            (ValueKind::Number, "nan"),
            (ValueKind::Number, "inf"),
            (ValueKind::Boolean, "yes"),
        ] {
            let expected = match kind {
                ValueKind::Integer => t!("settings_window.not_an_integer"),
                ValueKind::Number => t!("settings_window.not_a_number"),
                _ => t!("settings_window.not_a_boolean"),
            };
            assert_eq!(value_of(kind, text), Err(expected.into_owned()), "{text}");
        }
        assert_eq!(shown(&"x".into()), "\"x\"");
        assert_eq!(shown(&500.into()), "500");
    }
}
