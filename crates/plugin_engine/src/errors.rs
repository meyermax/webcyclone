//! What a call of a plugin ends with when it fails: an `api-error` the host can show, with the place in the
//! source of the plugin when JavaScript threw.

use std::cell::RefCell;

use rquickjs::{CaughtError, Constructor, Ctx, Error, Exception, Function, Object, Persistent, Value};

use crate::{
    bindings::webcyclone::{
        engine::engine_host::{self, JsException},
        plugin::errors::ApiError,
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
  }
})
"#;

thread_local! {
    static CLASS: RefCell<Option<Persistent<Constructor<'static>>>> = const { RefCell::new(None) };
}

/// Called once per runtime of a plugin, before its code runs.
pub fn install(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    let class: Constructor = ctx.eval(API_ERROR_CLASS)?;
    CLASS.with_borrow_mut(|cell| *cell = Some(Persistent::save(ctx, class)));
    Ok(())
}

pub fn uninstall() {
    CLASS.with_borrow_mut(|cell| *cell = None);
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
    class(ctx)?.construct((fields,))
}

pub fn error(code: &str, place: &str, message: impl Into<String>, expected: &str, fix: &str) -> ApiError {
    ApiError {
        code: code.to_owned(),
        place: place.to_owned(),
        message: message.into(),
        expected: expected.to_owned(),
        fix: fix.to_owned(),
    }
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
        "do long work in a command, in parts that wait for services in between",
    )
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
            report(call, place, JsException {
                message: format!("Uncaught {text}"),
                file: String::new(),
                line: 0,
                column: 0,
                stack: String::new(),
            })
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
    if name == "InternalError" && message == "interrupted" {
        return timeout(place);
    }
    if name == "InternalError" && message == "out of memory" {
        return out_of_memory(place);
    }
    let stack = exception.stack().unwrap_or_default();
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
    let error = error(
        "plugin.exception",
        &at,
        exception.message.clone(),
        "a handler that returns or throws an ApiError",
        "correct the plugin at the place; the stack is in the log of the plugin",
    );
    engine_host::exception(call, &exception);
    error
}

/// An `ApiError` of the SDK, or an object with the fields of one: `code` and `message` are strings.
pub fn api_error_of(value: &Value<'_>) -> Option<ApiError> {
    let object = value.as_object()?;
    let text = |name: &str| object.get::<_, Option<String>>(name).ok().flatten();
    let code = text("code")?;
    let message = text("message")?;
    Some(ApiError {
        code,
        place: text("place").unwrap_or_default(),
        message,
        expected: text("expected").unwrap_or_default(),
        fix: text("fix").unwrap_or_default(),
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
