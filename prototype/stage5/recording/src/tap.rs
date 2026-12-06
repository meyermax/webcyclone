//! What the generated recorder calls: the recording side (`Tap`) and the replaying side (`Answers`).

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::json::Json;

/// The arguments of a call by their names in the TypeScript of the SDK.
pub type Args = Vec<(&'static str, Value)>;

/// A function of the contract and its class of AG-10 (`classes.txt`).
#[derive(Clone, Copy, Debug)]
pub struct Function {
    /// `<interface>.<function>`.
    pub name: &'static str,
    /// A handler of the plugin, which the core calls; else a service, which the plugin calls.
    pub handler: bool,
    pub is_async: bool,
    pub params: &'static [&'static str],
    pub class: &'static str,
    pub kind: &'static str,
    pub parts: &'static [&'static str],
}

/// Where the recording of a plugin goes.
pub trait Tap: Send + Sync + 'static {
    /// The core calls a handler of the plugin.
    fn call_begin(&self, function: &'static str, args: Args) -> u64;
    /// `None`: the call was dropped before it ended (the core cancelled it).
    fn call_end(&self, call: u64, answer: Option<Value>);
    /// A service is called. `None`: the host itself called it, not the code of the plugin; it is not recorded.
    fn host_begin(&self, function: &'static str, args: &dyn Fn() -> Args) -> Option<u64>;
    fn host_end(&self, host: u64, answer: Value);
}

/// Where a replay takes the answers of the services.
pub trait Answers: Send + Sync + 'static {
    /// The recorded answer to this call; `None`: the recording has none, and the function answers its zero.
    fn host(&self, function: &'static str, args: &dyn Fn() -> Args) -> Option<Value>;
    /// A recorded answer that is not a value of the type of the function: an edit by hand that went wrong.
    fn bad_answer(&self, function: &'static str, problem: String);
}

/// A call of a handler that is recorded when it ends, or as cancelled when its future is dropped before.
pub struct Calling {
    tap: Arc<dyn Tap>,
    call: Option<u64>,
}

impl Calling {
    pub fn new(tap: Arc<dyn Tap>, function: &'static str, args: Args) -> Self {
        let call = tap.call_begin(function, args);
        Self { tap, call: Some(call) }
    }

    pub fn end(&mut self, answer: Value) {
        if let Some(call) = self.call.take() {
            self.tap.call_end(call, Some(answer));
        }
    }
}

impl Drop for Calling {
    fn drop(&mut self) {
        if let Some(call) = self.call.take() {
            self.tap.call_end(call, None);
        }
    }
}

/// The answer of a replayed service: the recorded one, or the zero of its type.
pub fn answer<T: Json>(answers: &dyn Answers, function: &'static str, recorded: Option<Value>) -> T {
    match recorded {
        Some(value) => T::from_json(&value, "answer").unwrap_or_else(|problem| {
            answers.bad_answer(function, problem);
            T::zero()
        }),
        None => T::zero(),
    }
}

/// A field of a record: `none` is left out, as TypeScript leaves out `undefined`.
pub fn put(map: &mut Map<String, Value>, key: &str, value: Value) {
    if !value.is_null() {
        map.insert(key.to_owned(), value);
    }
}

/// A case of a variant.
pub fn tagged(tag: &str, value: Option<Value>) -> Value {
    let mut map = Map::new();
    map.insert("tag".into(), Value::String(tag.to_owned()));
    if let Some(value) = value.filter(|value| !value.is_null()) {
        map.insert("val".into(), value);
    }
    Value::Object(map)
}
