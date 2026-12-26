//! The values of a stopped program, as the inspector describes them (R7, R9, docs/decisions/0203).

use serde_json::{Value, json};

use super::{breakpoints::quoted, isolate::Answer};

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
    /// The beginning of what is in an object: `{a: 1, b: "x", …}`.
    pub preview: Option<String>,
    /// How the inspector knows an object while the program stands.
    pub object: Option<String>,
    /// The value itself, when it is none of an object: `None` for the ones that JSON has not, such as `NaN`.
    pub value: Option<Value>,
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
            preview: object.get("preview").and_then(preview),
            value: object.get("value").cloned(),
            class: text("className"),
            object: text("objectId"),
            text: shown,
            kind,
        }
    }
}

impl Remote {
    /// Whether there is something to open in it.
    pub fn has_more(&self) -> bool {
        self.object.is_some() && self.subtype.as_deref() != Some("null")
    }

    /// As the inspector takes a value that is given back to the program (`Runtime.CallArgument`).
    pub(super) fn argument(&self) -> Value {
        match (&self.object, &self.value) {
            (Some(object), _) => json!({"objectId": object}),
            (None, Some(value)) => json!({"value": value}),
            // `undefined` is an argument without anything.
            (None, None) if self.kind == "undefined" => json!({}),
            (None, None) => json!({"unserializableValue": self.text}),
        }
    }

    /// As a person writes it in the code: a string is in quotes.
    pub fn as_code(&self) -> String {
        match self.kind.as_str() {
            "string" => quoted(&self.text),
            _ => self.text.clone(),
        }
    }
}

/// The beginning of what is in an object, out of its `Runtime.ObjectPreview`; `None`: the text of the object says it all.
fn preview(preview: &Value) -> Option<String> {
    let subtype = text_of(preview, "subtype");
    // A date, an expression and an error are their texts; the size of a map is in its text too.
    if matches!(
        subtype,
        Some("null" | "date" | "regexp" | "error" | "promise" | "proxy")
    ) {
        return None;
    }
    let is_a_list = matches!(subtype, Some("array" | "typedarray"));
    let shown = |of: &Value| {
        let value = text_of(of, "value").unwrap_or_default();
        match text_of(of, "type") {
            Some("string") => quoted(value),
            Some("function") => "ƒ".to_owned(),
            Some("accessor") => "(…)".to_owned(),
            // What is deeper has its class only.
            _ if value.is_empty() => text_of(of, "subtype").unwrap_or("{…}").to_owned(),
            _ => value.to_owned(),
        }
    };
    let mut parts: Vec<String> = Vec::new();
    let entries = preview.get("entries").and_then(Value::as_array);
    for entry in entries.into_iter().flatten() {
        let part = |name: &str| {
            let part = entry.get(name)?;
            let description = text_of(part, "description").unwrap_or_default();
            Some(match text_of(part, "type") {
                Some("string") => quoted(description),
                _ => description.to_owned(),
            })
        };
        parts.push(match (part("key"), part("value")) {
            (Some(key), Some(value)) => format!("{key} => {value}"),
            (key, value) => value.or(key).unwrap_or_default(),
        });
    }
    if entries.is_none() {
        let properties = preview.get("properties").and_then(Value::as_array);
        for property in properties.into_iter().flatten() {
            let name = text_of(property, "name").unwrap_or_default();
            parts.push(
                match is_a_list && name.bytes().all(|byte| byte.is_ascii_digit()) {
                    true => shown(property),
                    false => format!("{name}: {}", shown(property)),
                },
            );
        }
    }
    if preview.get("overflow").and_then(Value::as_bool) == Some(true) {
        parts.push("…".to_owned());
    }
    let (open, close) = if is_a_list { ('[', ']') } else { ('{', '}') };
    Some(format!("{open}{}{close}", parts.join(", ")))
}

/// A part of an object, or a variable of a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: String,
    pub of: Of,
    /// `None`: a function works it out ([`Property::getter`]).
    pub value: Option<Remote>,
    /// The function that works the value out, when somebody asks for it.
    pub getter: Option<String>,
    pub is_writable: bool,
}

/// What a property is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Of {
    /// Of the object itself.
    Own,
    /// `#name` of its class.
    Private,
    /// What the inspector says of the object: `[[Prototype]]`, `[[Entries]]`.
    Internal,
}

impl Property {
    fn of(property: &Value, of: Of) -> Option<Self> {
        let getter = property.get("get").filter(|get| {
            // An accessor without a getter has an `undefined` in its place.
            text_of(get, "type") == Some("function")
        });
        Some(Self {
            name: text_of(property, "name")?.to_owned(),
            of,
            value: property.get("value").map(Remote::of),
            getter: getter.and_then(|get| text_of(get, "objectId").map(str::to_owned)),
            is_writable: property.get("writable").and_then(Value::as_bool) == Some(true),
        })
    }

    /// Out of the answer of `Runtime.getProperties`: the ones of the object in its order, then what is inside of it.
    pub(super) fn all(answer: &Value) -> Vec<Self> {
        let of = |name: &str, of: Of| {
            let there = answer
                .get(name)
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            there.filter_map(move |property| Self::of(property, of))
        };
        let own = of("result", Of::Own);
        let private = of("privateProperties", Of::Private);
        let internal = of("internalProperties", Of::Internal);
        own.chain(private).chain(internal).collect()
    }
}

/// The value of an expression: what `evaluateOnCallFrame` and the like answer. An error of the expression is its text.
pub(super) fn worked_out(answer: Answer) -> Result<Remote, String> {
    let answer = answer?;
    let value = Remote::of(&answer["result"]);
    match answer.get("exceptionDetails") {
        None => Ok(value),
        Some(details) => Err(match value.text.as_str() {
            "" | "undefined" => text_of(details, "text").unwrap_or("Uncaught").to_owned(),
            text => first_lines(text).to_owned(),
        }),
    }
}

/// The text of an error without its stack: the lines before the first `    at `.
pub fn first_lines(text: &str) -> &str {
    let end = text.find("\n    at ");
    end.map_or(text, |end| &text[..end])
}

/// The text of a field.
pub(super) fn text_of<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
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

    /// R9: the beginning of an object, as the real inspector gives it: names, a list, a map, what is deeper.
    #[test]
    fn r9_the_preview_of_an_object() {
        let of = |preview: Value| {
            let object =
                json!({"type": "object", "objectId": "1", "description": "x", "preview": preview});
            Remote::of(&object).preview
        };
        let item = |name: &str, kind: &str, value: &str| json!({"name": name, "type": kind, "value": value});
        let object = json!({"type": "object", "overflow": true, "properties": [
            item("a b", "number", "1"), item("s", "string", "x\"y"), item("f", "function", ""),
            item("get", "accessor", ""), item("deep", "object", "Item"),
        ]});
        assert_eq!(
            of(object).unwrap(),
            r#"{a b: 1, s: "x\"y", f: ƒ, get: (…), deep: Item, …}"#
        );
        let list = json!({"subtype": "array", "properties": [
            item("0", "number", "1"), item("1", "string", "two"), item("2", "undefined", "undefined"),
            item("extra", "number", "7"),
        ]});
        assert_eq!(of(list).unwrap(), r#"[1, "two", undefined, extra: 7]"#);
        let map = json!({"subtype": "map", "properties": [item("size", "number", "2")], "entries": [
            {"key": {"type": "string", "description": "a"}, "value": {"type": "number", "description": "1"}},
            {"key": {"type": "object", "description": "Object"}, "value": {"type": "string", "description": "b"}},
        ]});
        assert_eq!(of(map).unwrap(), r#"{"a" => 1, Object => "b"}"#);
        let set = json!({"subtype": "set", "entries": [{"value": {"type": "number", "description": "5"}}]});
        assert_eq!(of(set).unwrap(), "{5}");
        assert_eq!(of(json!({"subtype": "date", "properties": []})), None);
        assert_eq!(of(json!({"properties": []})).unwrap(), "{}");
    }

    /// R9: the parts of an object: its own ones, the private ones of its class, what the inspector says of it; a value that
    /// a function works out is not there until somebody asks.
    #[test]
    fn r9_the_parts_of_an_object() {
        let answer = json!({
            "result": [
                {"name": "n", "value": {"type": "number", "value": 3, "description": "3"}, "writable": true, "isOwn": true},
                {"name": "bad", "get": {"type": "function", "objectId": "7"}, "set": {"type": "undefined"}},
                {"name": "sink", "get": {"type": "undefined"}, "set": {"type": "function", "objectId": "8"}},
            ],
            "privateProperties": [{"name": "#secret", "value": {"type": "number", "value": 1, "description": "1"}}],
            "internalProperties": [{"name": "[[Prototype]]", "value": {"type": "object", "objectId": "9", "description": "Item"}}],
        });
        let all = Property::all(&answer);
        let names: Vec<(&str, Of)> = all.iter().map(|it| (it.name.as_str(), it.of)).collect();
        let expected = [
            ("n", Of::Own),
            ("bad", Of::Own),
            ("sink", Of::Own),
            ("#secret", Of::Private),
            ("[[Prototype]]", Of::Internal),
        ];
        assert_eq!(names, expected);
        assert!(all[0].is_writable && all[0].value.as_ref().unwrap().text == "3");
        assert_eq!(
            (all[1].getter.as_deref(), &all[1].value),
            (Some("7"), &None)
        );
        assert_eq!(all[2].getter, None);
        assert_eq!(Property::all(&json!({})), []);
    }

    /// R10: an expression that failed is its error without the stack; what goes back to the program keeps its kind.
    #[test]
    fn r10_the_value_of_an_expression() {
        let number = json!({"result": {"type": "number", "value": 6, "description": "6"}});
        assert_eq!(worked_out(Ok(number)).unwrap().text, "6");
        let failed = json!({
            "result": {"type": "object", "subtype": "error", "description": "ReferenceError: nope is not defined\n    at eval"},
            "exceptionDetails": {"text": "Uncaught"},
        });
        let error = "ReferenceError: nope is not defined";
        assert_eq!(worked_out(Ok(failed)), Err(error.into()));
        let thrown =
            json!({"result": {"type": "undefined"}, "exceptionDetails": {"text": "Uncaught"}});
        assert_eq!(worked_out(Ok(thrown)), Err("Uncaught".into()));
        assert_eq!(worked_out(Err("gone".into())), Err("gone".into()));

        let argument = |object: Value| Remote::of(&object).argument();
        assert_eq!(
            argument(json!({"type": "string", "value": "a"})),
            json!({"value": "a"})
        );
        assert_eq!(
            argument(json!({"type": "object", "objectId": "5"})),
            json!({"objectId": "5"})
        );
        assert_eq!(argument(json!({"type": "undefined"})), json!({}));
        let null = json!({"type": "object", "subtype": "null", "value": null});
        assert_eq!(argument(null), json!({"value": null}));
        let big = json!({"type": "bigint", "unserializableValue": "12n", "description": "12n"});
        assert_eq!(argument(big.clone()), json!({"unserializableValue": "12n"}));
        assert_eq!(Remote::of(&big).as_code(), "12n");
        assert_eq!(
            Remote::of(&json!({"type": "string", "value": "a\"b"})).as_code(),
            r#""a\"b""#
        );
    }
}
