//! What a call of a plugin ends with when it fails: an `api-error` the host can show, with the place in the
//! source of the plugin when JavaScript threw.

use std::{cell::RefCell, collections::BTreeMap};

use rquickjs::{CaughtError, Constructor, Ctx, Error, Exception, Function, Object, Persistent, Value};

use crate::{
    bindings::webcyclone::{
        engine::engine_host::{self, JsException},
        plugin::{
            errors::{ApiError, SourcePlace},
            text::Position,
        },
    },
    convert::Wrong,
};

/// The class `ApiError` of the module `webcyclone:plugin`. Not a global: a plugin gets it by `import`.
const API_ERROR_CLASS: &str = r#"
(class ApiError extends Error {
  constructor(error) {
    const fields = error ?? {};
    super(String(fields.message ?? ""));
    this.name = "ApiError";
    this.code = String(fields.code ?? "");
    this.place = String(fields.place ?? "");
    this.expected = String(fields.expected ?? "");
    this.fix = String(fields.fix ?? "");
    if (fields.source !== undefined) this.source = fields.source;
  }
})
"#;

thread_local! {
    static CLASS: RefCell<Option<Persistent<Constructor<'static>>>> = const { RefCell::new(None) };
    /// The JavaScript of the plugin by path, for the places of exceptions; empty for bytecode.
    static SOURCES: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
}

/// The texts the places of exceptions are found in.
pub fn keep_sources(sources: BTreeMap<String, String>) {
    SOURCES.set(sources);
}

/// Called once per runtime of a plugin, before its code runs.
pub fn install(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    let class: Constructor = ctx.eval(API_ERROR_CLASS)?;
    CLASS.with_borrow_mut(|cell| *cell = Some(Persistent::save(ctx, class)));
    Ok(())
}

pub fn uninstall() {
    CLASS.with_borrow_mut(|cell| *cell = None);
    SOURCES.with_borrow_mut(BTreeMap::clear);
}

/// The place of QuickJS — a line from 1, a column from 1 in bytes of UTF-8 of the line — as a place of the
/// contract: from zero, the column in UTF-16 units of the text of the module. `None` without the text (bytecode).
pub fn source_place(file: &str, line: u32, column: u32) -> Option<SourcePlace> {
    if file.is_empty() || line == 0 {
        return None;
    }
    SOURCES.with_borrow(|sources| {
        let text = sources.get(file)?;
        let row = text.split('\n').nth(line as usize - 1)?;
        let mut bytes = (column.saturating_sub(1) as usize).min(row.len());
        while !row.is_char_boundary(bytes) {
            bytes -= 1;
        }
        let character = row[..bytes].encode_utf16().count() as u32;
        Some(SourcePlace { path: file.to_owned(), position: Position { line: line - 1, character } })
    })
}

pub fn class<'js>(ctx: &Ctx<'js>) -> rquickjs::Result<Constructor<'js>> {
    CLASS.with_borrow(|class| match class {
        Some(class) => class.clone().restore(ctx),
        None => Err(Error::Unknown),
    })
}

pub fn api_error_object<'js>(ctx: &Ctx<'js>, error: ApiError) -> rquickjs::Result<Value<'js>> {
    let fields = Object::new(ctx.clone())?;
    fields.set("code", error.code)?;
    fields.set("place", error.place)?;
    fields.set("message", error.message)?;
    fields.set("expected", error.expected)?;
    fields.set("fix", error.fix)?;
    if let Some(source) = error.source {
        fields.set("source", rquickjs::IntoJs::into_js(source, ctx)?)?;
    }
    class(ctx)?.construct((fields,))
}

pub fn error(code: &str, place: &str, message: impl Into<String>, expected: &str, fix: &str) -> ApiError {
    ApiError {
        code: code.to_owned(),
        place: place.to_owned(),
        message: message.into(),
        expected: expected.to_owned(),
        fix: fix.to_owned(),
        source: None,
    }
}

/// An `import` of the plugin that the loader refused, at the place of its specifier in the importing module.
pub fn refused_import(place: &str, refused: crate::plugin::Refused) -> ApiError {
    let crate::plugin::Refused { code, base, name, message } = refused;
    let fix = match code {
        "plugin.npm-import" => "copy the code you need into the folder of the plugin and import it with `./`",
        "plugin.outside" => "keep every file of the plugin in its folder",
        _ => "check the path: it is relative to the module that imports",
    };
    let mut error = error(
        code,
        &format!("{place}, {base}"),
        format!("`{name}`: {message}"),
        "an `import` of a file of the plugin or of `webcyclone:plugin`",
        fix,
    );
    error.source = SOURCES.with_borrow(|sources| {
        let text = sources.get(&base)?;
        let found = [format!("\"{name}\""), format!("'{name}'")].iter().find_map(|quoted| text.find(quoted.as_str()))?;
        let before = &text[..found];
        let line = before.matches('\n').count() as u32;
        let start = before.rfind('\n').map_or(0, |newline| newline + 1);
        let character = before[start..].encode_utf16().count() as u32;
        Some(SourcePlace { path: base.clone(), position: Position { line, character } })
    });
    error
}

/// The engine itself failed: nothing is loaded, a value of QuickJS could not be made.
pub fn engine(place: &str, message: impl Into<String>) -> ApiError {
    error(
        "plugin.engine",
        place,
        message,
        "an engine that runs the plugin",
        "reload the plugin; if it stays, it is a defect of the engine",
    )
}

/// The time of the call is over.
pub fn timeout(place: &str) -> ApiError {
    error(
        "call.timeout",
        place,
        "the code of the plugin ran past the limit of the call and was stopped",
        "a handler that ends within its limit",
        timeout_fix(place),
    )
}

/// What to do about the time, by the kind of the handler that ran out of it (AG-6, review B, finding 14).
fn timeout_fix(place: &str) -> &'static str {
    let event = ["documentHandler", "projectHandler", "settingsHandler", "toolWindowHandler.event"];
    if event.iter().any(|handler| place.starts_with(handler)) {
        "an event has 50 ms: do only what the change needs — the lines of its edits — and leave the rest to a \
         command the event starts (`commands.execute`)"
    } else if place.starts_with("commandHandler") {
        "a command has 5 s: do the work in parts that each await a service, or run a long job as a process \
         (`processes.start`)"
    } else if place.starts_with("engine.") {
        "do less at the top level of the modules: compute when a handler is called"
    } else {
        "answer a question from what is ready: compute it beforehand, in an event or a command, and keep it"
    }
}

/// The same at the place where the code ran when it was stopped, which the stack of QuickJS says.
fn timeout_at(place: &str, stack: &str) -> ApiError {
    let Some((file, line, column)) = top_frame(stack) else {
        return timeout(place);
    };
    let mut error = timeout(&format!("{place}, {file}:{line}:{column}"));
    error.message = format!("{}; it ran at {file}:{line}:{column}", error.message);
    error.source = source_place(&file, line, column);
    error
}

/// A promise the plugin rejected and nothing waited for (AG-6, review B, finding 13).
pub fn unhandled_rejection(place: &str, message: &str, stack: &str) -> ApiError {
    let top = top_frame(stack);
    let at = match &top {
        Some((file, line, column)) => format!("{place}, {file}:{line}:{column}"),
        None => place.to_owned(),
    };
    let mut error = error(
        "plugin.unhandled-rejection",
        &at,
        format!("{message}: a promise was rejected and nothing waited for it"),
        "every promise awaited or given a `catch`",
        "`await` the promise or handle its error with `catch`; the stack is in the log of the plugin",
    );
    error.source = top.and_then(|(file, line, column)| source_place(&file, line, column));
    error
}

pub fn out_of_memory(place: &str) -> ApiError {
    error(
        "plugin.out-of-memory",
        place,
        "the plugin took all the memory it may have",
        "a plugin that keeps less in memory",
        "keep less data in the plugin; read it from the services when it is needed",
    )
}

fn too_big(place: &str, bytes: u64) -> ApiError {
    error(
        "call.too-big",
        place,
        format!("the value is {bytes} bytes or more"),
        &format!("at most {} bytes", crate::plugin::limits().response_bytes),
        "give the host less at once: fewer items, shorter texts",
    )
}

/// A value the handler returned that is not a value of the world.
pub fn wrong(place: &str, wrong: Wrong, call: u64, ctx: &Ctx<'_>) -> ApiError {
    match wrong {
        Wrong::Js(error) => caught(ctx, call, place, CaughtError::from_error(ctx, error)),
        Wrong::Value { place: inner, message } => {
            let what = if inner.is_empty() { "the value".to_owned() } else { format!("the value, {inner}") };
            error(
                "plugin.wrong-value",
                place,
                format!("{what}: {message}"),
                "the type that the SDK declares for the handler",
                "return what `webcyclone.d.ts` says",
            )
        }
        Wrong::TooBig(bytes) => too_big(place, bytes),
    }
}

/// What the plugin threw, or why QuickJS stopped it, as an `api-error`. An exception with a place is told to the
/// host first (`engine-host.exception`).
pub fn caught<'js>(ctx: &Ctx<'js>, call: u64, place: &str, error: CaughtError<'js>) -> ApiError {
    match error {
        CaughtError::Error(Error::Allocation) => out_of_memory(place),
        CaughtError::Error(error) => engine(place, error.to_string()),
        CaughtError::Exception(exception) => thrown(ctx, call, place, exception),
        CaughtError::Value(value) => {
            if let Some(error) = api_error_of(&value) {
                return error;
            }
            let text = text_of(ctx, value);
            let mut error = report(call, place, JsException {
                message: format!("Uncaught {text}"),
                file: String::new(),
                line: 0,
                column: 0,
                stack: String::new(),
            });
            // A text or a number has no stack, so no place (AG-6, review B, finding 14).
            error.fix = "throw `new Error(…)` or an `ApiError` of the SDK: they say where they were thrown; a thrown \
                         text or number does not"
                .to_owned();
            error
        }
    }
}

fn thrown<'js>(ctx: &Ctx<'js>, call: u64, place: &str, exception: Exception<'js>) -> ApiError {
    if let Some(error) = api_error_of(exception.as_value()) {
        return error;
    }
    let message = exception.message().unwrap_or_default();
    let name: String = exception.as_object().get("name").unwrap_or_default();
    // QuickJS throws `InternalError: interrupted` from the interrupt handler and `InternalError: out of memory`
    // when the allocator says no; the plugin catches neither.
    let stack = exception.stack().unwrap_or_default();
    if name == "InternalError" && message == "interrupted" {
        return timeout_at(place, &stack);
    }
    if name == "InternalError" && message == "out of memory" {
        let mut error = out_of_memory(place);
        if let Some((file, line, column)) = top_frame(&stack) {
            error.place = format!("{place}, {file}:{line}:{column}");
            error.source = source_place(&file, line, column);
        }
        return error;
    }
    let (file, line, column) = top_frame(&stack).unwrap_or_default();
    let message = if name.is_empty() { message } else { format!("{name}: {message}") };
    let _ = ctx;
    report(call, place, JsException { message, file, line, column, stack })
}

fn report(call: u64, place: &str, exception: JsException) -> ApiError {
    let at = match exception.file.is_empty() {
        true => place.to_owned(),
        false => format!("{place}, {}:{}:{}", exception.file, exception.line, exception.column),
    };
    let mut error = error(
        "plugin.exception",
        &at,
        exception.message.clone(),
        "a handler that returns or throws an ApiError",
        "correct the plugin at the place; the stack is in the log of the plugin",
    );
    error.source = source_place(&exception.file, exception.line, exception.column);
    engine_host::exception(call, &exception);
    error
}

/// An `ApiError` of the SDK, or an object with the fields of one: `code` and `message` are strings.
pub fn api_error_of(value: &Value<'_>) -> Option<ApiError> {
    let object = value.as_object()?;
    let text = |name: &str| object.get::<_, Option<String>>(name).ok().flatten();
    let code = text("code")?;
    let message = text("message")?;
    let source: Option<Value> = object.get("source").ok();
    let source = source.filter(|source| !source.is_undefined() && !source.is_null());
    let source = source.and_then(|source| crate::generated::from_js::errors_source_place(value.ctx(), source).ok());
    Some(ApiError {
        code,
        place: text("place").unwrap_or_default(),
        message,
        expected: text("expected").unwrap_or_default(),
        fix: text("fix").unwrap_or_default(),
        source,
    })
}

pub fn text_of<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> String {
    let string = ctx.globals().get::<_, Function>("String").and_then(|function| function.call::<_, String>((value,)));
    let text = string.unwrap_or_default();
    text.chars().take(1000).collect()
}

/// `    at run (main.js:12:11)` or `    at main.js:3:1`: the first frame with a file.
pub fn top_frame(stack: &str) -> Option<(String, u32, u32)> {
    stack.lines().find_map(|line| {
        let line = line.trim().strip_prefix("at ")?;
        let place = match (line.rfind('('), line.ends_with(')')) {
            (Some(open), true) => &line[open + 1..line.len() - 1],
            _ => line,
        };
        let mut parts = place.rsplitn(3, ':');
        let column = parts.next()?.parse().ok()?;
        let row = parts.next()?.parse().ok()?;
        let file = parts.next()?;
        (!file.is_empty() && file != "native").then(|| (file.to_string(), row, column))
    })
}
