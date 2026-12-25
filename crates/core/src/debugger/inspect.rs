//! What a person looks at while a program stands (R9, R10, docs/decisions/0203): what is in an object, the value of an
//! expression, another value in the place of one. The program works all of it out itself. The answers come for as long as
//! the program stands where it stood: a step makes the objects of the stop before it unknown.

use std::time::Duration;

use serde_json::json;

use super::{
    breakpoints::quoted,
    isolate::Frame,
    session::{Session, ThreadKey},
    values::{Property, Remote, worked_out},
};

/// The names under which the inspector keeps the objects, to let them go together.
const GROUP: &str = "webcyclone";

/// How an expression is worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Manner {
    /// It fails instead of changing something in the program: for a value that nobody asked for by a press, as the one
    /// under the pointer.
    pub changes_nothing: bool,
    /// The program gives it up after this time and says so: what is worked out by itself must not keep the program.
    pub within: Option<Duration>,
}

/// Where a value stands that gets another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A variable of a scope of the frame, by the number of the scope.
    Variable { scope: usize, name: String },
    /// A part of an object.
    Part { object: String, name: String },
}

/// `this[name]` without the text of the name in the code.
const SET_PART: &str = "function (name, value) { this[name] = value; return this[name]; }";
const AS_JSON: &str =
    "function () { try { return JSON.stringify(this, null, 2) } catch { return undefined } }";
const GET_PART: &str = "function (name) { return this[name]; }";
/// Reads variables, each apart: one that has no value yet fails alone.
const NOW: &str = "(all => { const now = Object.create(null); \
                   for (const [name, get] of all) { try { now[name] = get() } catch {} } return now })";

impl Session {
    /// The parts of an object, or the variables of a scope by its object.
    pub async fn parts(&self, thread: &ThreadKey, object: &str) -> Result<Vec<Property>, String> {
        let params = json!({"objectId": object, "ownProperties": true, "generatePreview": true});
        let answer = self.ask(thread, "Runtime.getProperties", params).await?;
        Ok(Property::all(&answer))
    }

    /// The value of a part that a function works out.
    pub async fn part(
        &self,
        thread: &ThreadKey,
        object: &str,
        name: &str,
    ) -> Result<Remote, String> {
        let params = json!({
            "objectId": object, "functionDeclaration": GET_PART, "arguments": [{"value": name}],
            "generatePreview": true, "silent": true, "objectGroup": GROUP,
        });
        worked_out(self.ask(thread, "Runtime.callFunctionOn", params).await)
    }

    /// An object as JSON; `None`: it has no such text, as one with a ring in it, or it says nothing, as a map.
    pub async fn json_of(&self, thread: &ThreadKey, object: &str) -> Option<String> {
        let params = json!({"objectId": object, "functionDeclaration": AS_JSON, "silent": true});
        let text = worked_out(self.ask(thread, "Runtime.callFunctionOn", params).await);
        let text = text.ok().filter(|text| text.kind == "string")?.text;
        (text != "{}").then_some(text)
    }

    /// The value of an expression in a frame, or in the program as a whole for a frame that has no values any more. Several
    /// lines of code are their last value.
    pub async fn evaluate(
        &self,
        thread: &ThreadKey,
        frame: Option<&Frame>,
        expression: &str,
        manner: Manner,
    ) -> Result<Remote, String> {
        let expression = as_an_expression(expression);
        let mut params = json!({
            "expression": expression, "objectGroup": GROUP, "includeCommandLineAPI": true, "silent": true,
            "generatePreview": true, "throwOnSideEffect": manner.changes_nothing,
        });
        if let Some(within) = manner.within {
            params["timeout"] = json!(within.as_millis() as u64);
        }
        let method = match frame.and_then(|frame| frame.id.as_deref()) {
            Some(id) => {
                params["callFrameId"] = id.into();
                "Debugger.evaluateOnCallFrame"
            }
            None => "Runtime.evaluate",
        };
        worked_out(self.ask(thread, method, params).await)
    }

    /// The value of code in a program that goes on, as in its own console: what has to be waited for is, and what the code
    /// declares stays.
    pub async fn run_code(&self, thread: &ThreadKey, code: &str) -> Result<Remote, String> {
        let params = json!({
            "expression": as_an_expression(code), "objectGroup": GROUP, "includeCommandLineAPI": true, "silent": true,
            "generatePreview": true, "replMode": true, "awaitPromise": true,
        });
        worked_out(self.ask(thread, "Runtime.evaluate", params).await)
    }

    /// The variables of a frame as they are now, by their names; one that has no value yet is not there. The object of a
    /// scope says how they were when the program stopped, whatever was changed since.
    pub async fn variables(
        &self,
        thread: &ThreadKey,
        frame: &Frame,
        names: &[&str],
    ) -> Result<Vec<Property>, String> {
        let names = names.iter().filter(|name| is_a_name(name));
        let read = names.map(|name| format!("[{}, () => {name}]", quoted(name)));
        let read = read.collect::<Vec<_>>().join(", ");
        let expression = format!("{NOW}([{read}])");
        let now = self.evaluate(thread, Some(frame), &expression, Manner::default());
        match now.await?.object {
            Some(object) => self.parts(thread, &object).await,
            None => Ok(Vec::new()),
        }
    }

    /// Gives a variable or a part of an object the value of an expression; the value that is there then.
    pub async fn set_value(
        &self,
        thread: &ThreadKey,
        frame: &Frame,
        place: &Place,
        expression: &str,
    ) -> Result<Remote, String> {
        let value = self
            .evaluate(thread, Some(frame), expression, Manner::default())
            .await?;
        match place {
            Place::Variable { scope, name } => {
                let params = json!({
                    "scopeNumber": scope, "variableName": name, "newValue": value.argument(), "callFrameId": frame.id,
                });
                self.ask(thread, "Debugger.setVariableValue", params)
                    .await?;
                Ok(value)
            }
            Place::Part { object, name } => {
                let params = json!({
                    "objectId": object, "functionDeclaration": SET_PART,
                    "arguments": [{"value": name}, value.argument()],
                    "generatePreview": true, "silent": true, "objectGroup": GROUP,
                });
                worked_out(self.ask(thread, "Runtime.callFunctionOn", params).await)
            }
        }
    }
}

/// A person who writes `{a: 1}` means an object, not a block with a label.
fn as_an_expression(text: &str) -> String {
    let text = text.trim();
    match text.starts_with('{') && text.ends_with('}') {
        true => format!("({text})"),
        false => text.to_owned(),
    }
}

fn is_a_name(name: &str) -> bool {
    let mut signs = name.chars();
    let first = signs.next();
    first.is_some_and(|first| first.is_alphabetic() || matches!(first, '_' | '$'))
        && signs.all(|sign| sign.is_alphanumeric() || matches!(sign, '_' | '$'))
}

/// The way to a part from the code: `order.items[0]["the name"]`, for a watch and for the clipboard.
pub fn path_to(whole: &str, name: &str) -> String {
    let is_a_number = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit());
    let is_a_name = is_a_name(name.strip_prefix('#').unwrap_or(name));
    match (whole, is_a_number, is_a_name) {
        ("", _, _) => name.to_owned(),
        (whole, true, _) => format!("{whole}[{name}]"),
        (whole, _, true) => format!("{whole}.{name}"),
        (whole, ..) => format!("{whole}[{}]", quoted(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r9_the_way_to_a_part() {
        assert_eq!(path_to("", "order"), "order");
        assert_eq!(path_to("order", "items"), "order.items");
        assert_eq!(path_to("order.items", "0"), "order.items[0]");
        assert_eq!(path_to("o", "a \"b"), r#"o["a \"b"]"#);
        assert_eq!(path_to("o", "#secret"), "o.#secret");
        assert_eq!(path_to("o", "1a"), r#"o["1a"]"#);
        assert_eq!(path_to("o", ""), r#"o[""]"#);
    }

    #[test]
    fn r10_an_object_is_no_block() {
        assert_eq!(as_an_expression(" {a: 1} "), "({a: 1})");
        assert_eq!(as_an_expression("{ let a = 1 }\na"), "{ let a = 1 }\na");
        assert_eq!(as_an_expression("a + 1"), "a + 1");
    }
}
