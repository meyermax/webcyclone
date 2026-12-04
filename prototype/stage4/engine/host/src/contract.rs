//! Question 10, the host side, and question 1 for the host: `bindgen!` of wasmtime 51 over the whole world of
//! the contract 0.3.0 as it is, and the bridge between its types and the types of `webcyclone-plugin-api`.
//!
//! `with` of `bindgen!` maps only interfaces made by `bindgen!` itself and resources, not a record to a type
//! of another crate; the types of `webcyclone-plugin-api` cannot derive `ComponentType`, `Lift`, `Lower`
//! (the crate does not depend on wasmtime, AR-1). So the bridge is two `From` per type, the code below is what
//! our generator would write: per record a field per line, per variant a case per line.

pub mod bindings {
    wasmtime::component::bindgen!({
        path: "../../../../crates/plugin_api/wit",
        world: "plugin",
        imports: { default: async | trappable },
        exports: { default: async },
    });
}

use bindings::webcyclone::plugin as wit;
use webcyclone_plugin_api as api;

// A record of strings.
impl From<wit::errors::ApiError> for api::errors::ApiError {
    fn from(value: wit::errors::ApiError) -> Self {
        Self { code: value.code, place: value.place, message: value.message, expected: value.expected, fix: value.fix }
    }
}

impl From<api::errors::ApiError> for wit::errors::ApiError {
    fn from(value: api::errors::ApiError) -> Self {
        Self { code: value.code, place: value.place, message: value.message, expected: value.expected, fix: value.fix }
    }
}

// A variant.
impl From<wit::values::Value> for api::values::Value {
    fn from(value: wit::values::Value) -> Self {
        match value {
            wit::values::Value::Boolean(v) => Self::Boolean(v),
            wit::values::Value::Integer(v) => Self::Integer(v),
            wit::values::Value::Number(v) => Self::Number(v),
            wit::values::Value::Text(v) => Self::Text(v),
            wit::values::Value::Texts(v) => Self::Texts(v),
        }
    }
}

impl From<api::values::Value> for wit::values::Value {
    fn from(value: api::values::Value) -> Self {
        match value {
            api::values::Value::Boolean(v) => Self::Boolean(v),
            api::values::Value::Integer(v) => Self::Integer(v),
            api::values::Value::Number(v) => Self::Number(v),
            api::values::Value::Text(v) => Self::Text(v),
            api::values::Value::Texts(v) => Self::Texts(v),
        }
    }
}

impl From<api::commands::Argument> for wit::commands::Argument {
    fn from(value: api::commands::Argument) -> Self {
        Self { name: value.name, value: value.value.into() }
    }
}

// Nested records.
impl From<wit::text::Position> for api::text::Position {
    fn from(value: wit::text::Position) -> Self {
        Self { line: value.line, character: value.character }
    }
}

impl From<api::text::Position> for wit::text::Position {
    fn from(value: api::text::Position) -> Self {
        Self { line: value.line, character: value.character }
    }
}

impl From<wit::text::Range> for api::text::Range {
    fn from(value: wit::text::Range) -> Self {
        Self { start: value.start.into(), end: value.end.into() }
    }
}

impl From<api::text::Range> for wit::text::Range {
    fn from(value: api::text::Range) -> Self {
        Self { start: value.start.into(), end: value.end.into() }
    }
}

impl From<wit::text::TextEdit> for api::text::TextEdit {
    fn from(value: wit::text::TextEdit) -> Self {
        Self { range: value.range.into(), new_text: value.new_text }
    }
}

impl From<api::text::TextEdit> for wit::text::TextEdit {
    fn from(value: api::text::TextEdit) -> Self {
        Self { range: value.range.into(), new_text: value.new_text }
    }
}

// A record with `option<list<…>>`.
impl From<api::documents::DocumentChange> for wit::documents::DocumentChange {
    fn from(value: api::documents::DocumentChange) -> Self {
        Self {
            path: value.path,
            previous_version: value.previous_version,
            version: value.version,
            edits: value.edits.map(|edits| edits.into_iter().map(Into::into).collect()),
        }
    }
}

impl From<api::documents::Indentation> for wit::documents::Indentation {
    fn from(value: api::documents::Indentation) -> Self {
        Self { size: value.size, tabs: value.tabs }
    }
}

impl From<api::documents::Document> for wit::documents::Document {
    fn from(value: api::documents::Document) -> Self {
        Self {
            path: value.path,
            language: value.language,
            version: value.version,
            indentation: value.indentation.into(),
        }
    }
}

// A variant of records: what the core gives to `document-handler.event`.
impl From<api::documents::DocumentEvent> for wit::documents::DocumentEvent {
    fn from(value: api::documents::DocumentEvent) -> Self {
        match value {
            api::documents::DocumentEvent::Opened(v) => Self::Opened(v.into()),
            api::documents::DocumentEvent::Changed(v) => Self::Changed(v.into()),
            api::documents::DocumentEvent::IndentationChanged(v) => Self::IndentationChanged(v.into()),
            api::documents::DocumentEvent::Saved(v) => Self::Saved(v.into()),
            api::documents::DocumentEvent::Closed(v) => Self::Closed(v),
            api::documents::DocumentEvent::Lost => Self::Lost,
        }
    }
}

/// `result<_, api-error>` of a handler: what the core gets from a call of the plugin.
pub fn handler_result(
    result: wasmtime::Result<Result<(), wit::errors::ApiError>>,
) -> Result<(), api::errors::ApiError> {
    match result {
        Ok(result) => result.map_err(Into::into),
        Err(trap) => Err(api::errors::ApiError {
            code: "plugin.trap".into(),
            place: String::new(),
            message: crate::d1::trap_text(&trap),
            expected: String::new(),
            fix: String::new(),
        }),
    }
}

pub fn run() {
    let event = api::documents::DocumentEvent::Changed(api::documents::DocumentChange {
        path: "src/a.ts".into(),
        previous_version: 1,
        version: 2,
        edits: Some(vec![api::text::TextEdit {
            range: api::text::Range {
                start: api::text::Position { line: 1, character: 2 },
                end: api::text::Position { line: 1, character: 4 },
            },
            new_text: "x".into(),
        }]),
    });
    let wit_event: wit::documents::DocumentEvent = event.into();
    println!("document-event → bindgen type: {wit_event:?}");
    let error = api::errors::ApiError {
        code: "sample.refused".into(),
        place: "plugin sample".into(),
        message: "no".into(),
        expected: "yes".into(),
        fix: "ask again".into(),
    };
    let there: wit::errors::ApiError = error.clone().into();
    let back: api::errors::ApiError = there.into();
    println!("api-error there and back is the same: {}", back == error);
    let value = api::values::Value::Texts(vec!["a".into()]);
    let back: api::values::Value = wit::values::Value::from(value.clone()).into();
    println!("value there and back is the same: {}", back == value);
    println!("result of a trap: {:?}", handler_result(Err(wasmtime::Trap::Interrupt.into())));
    println!(
        "the whole world of 0.3.0 is generated by bindgen! of wasmtime 51: Plugin has {} bytes",
        std::mem::size_of::<bindings::Plugin>()
    );
}
