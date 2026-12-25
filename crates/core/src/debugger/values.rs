//! The values of a stopped program, as the inspector describes them (R7, R9, docs/decisions/0203).

use serde_json::Value;

/// A value of the program. An object is a reference: what is in it is asked for when a person opens it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Remote {
    /// `object`, `string`, `undefined`…, as `typeof` says it.
    pub kind: String,
    /// `array`, `null`, `map`, `error`… of an object.
    pub subtype: Option<String>,
    /// The name of the class of an object.
    pub class: Option<String>,
    /// What a person reads: `Array(3)`, `"text"`, `-0`.
    pub text: String,
    /// How the inspector knows an object while the program stands.
    pub object: Option<String>,
}

impl Remote {
    /// Of a `Runtime.RemoteObject`.
    pub(super) fn of(object: &Value) -> Self {
        let text = |name: &str| text_of(object, name).map(str::to_owned);
        let kind = text("type").unwrap_or_default();
        let shown = match (object.get("value"), text("description")) {
            (Some(Value::String(value)), _) => value.clone(),
            // `NaN`, `-0` and big integers have no value in JSON.
            (_, Some(description)) => description,
            (Some(value), None) => value.to_string(),
            (None, None) => text("unserializableValue").unwrap_or_else(|| kind.clone()),
        };
        Self {
            subtype: text("subtype"),
            class: text("className"),
            object: text("objectId"),
            text: shown,
            kind,
        }
    }
}

/// The text of a field.
pub(super) fn text_of<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// R9: the text of a value of each kind.
    #[test]
    fn r9_the_text_of_a_value() {
        let of = |object: Value| Remote::of(&object).text;
        assert_eq!(of(json!({"type": "string", "value": "a\nb"})), "a\nb");
        assert_eq!(
            of(json!({"type": "number", "value": 1, "description": "1"})),
            "1"
        );
        let not_a_number =
            json!({"type": "number", "unserializableValue": "NaN", "description": "NaN"});
        assert_eq!(of(not_a_number), "NaN");
        assert_eq!(of(json!({"type": "boolean", "value": true})), "true");
        assert_eq!(of(json!({"type": "undefined"})), "undefined");
        let null = json!({"type": "object", "subtype": "null", "value": null});
        assert_eq!(of(null), "null");
        let list = Remote::of(&json!({
            "type": "object", "subtype": "array", "className": "Array", "description": "Array(2)", "objectId": "7"
        }));
        assert_eq!(
            (list.text.as_str(), list.object.as_deref()),
            ("Array(2)", Some("7"))
        );
        assert_eq!(list.subtype.as_deref(), Some("array"));
        assert_eq!(list.class.as_deref(), Some("Array"));
    }
}
