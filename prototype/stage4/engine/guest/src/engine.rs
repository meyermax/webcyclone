//! One plugin in one instance: its QuickJS runtime, the module loader over the files that the host
//! gave, and the calls of the functions that the main module exports.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use rquickjs::{
    CatchResultExt, CaughtError, Context, Ctx, Error, Exception, FromJs, Function, Module,
    Object, Persistent, Promise, Runtime, Value, WriteOptions,
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
};

use crate::{
    bindings::exports::webcyclone::probe::engine::{CallError, JsException, Limits, SourceFile},
    wit::{
        engine_host::{self, Level},
        errors::ApiError,
    },
};
#[cfg(not(feature = "async-world"))]
use crate::wit::{commands::Argument, documents::DocumentEvent};
#[cfg(not(feature = "async-world"))]
use rquickjs::IntoJs;

/// The module that gives the services of the host to a plugin: `import { answer } from "webcyclone"`.
const SDK: &str = "webcyclone";

/// What a plugin may import from `webcyclone`. The functions behind it are set on `__webcyclone` before
/// the plugin runs and removed from the global object after.
const SDK_SOURCE: &str = r#"
const host = globalThis.__webcyclone;
export const answer = host.answer;
export const slowRead = host.slowRead;
"#;

/// `console` writes lines to the log of the host.
const PRELUDE: &str = r#"
(() => {
  const log = globalThis.__webcyclone.log;
  const text = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    try { const json = JSON.stringify(value); return json === undefined ? String(value) : json; }
    catch { return String(value); }
  };
  const level = (number) => (...values) => log(number, values.map(text).join(" "));
  globalThis.console = { debug: level(0), log: level(1), info: level(1), warn: level(2), error: level(3) };
  globalThis.__webcyclone.length = (value) => value.length;
})();
"#;

/// The first bytes of what `compile` gives, then the version of the format.
const BYTECODE_MAGIC: &[u8; 4] = b"WCBC";
const BYTECODE_FORMAT: u32 = 1;

pub fn version() -> String {
    // The bytecode of QuickJS is bound to the build of QuickJS (`BC_VERSION` 29 in quickjs-ng 0.18.0 checks
    // only the format); the host binds it to the hash of the engine module as well.
    format!(
        "webcyclone-engine {}; rquickjs 0.15.0; quickjs-ng 0.18.0; bytecode format {BYTECODE_FORMAT}",
        env!("CARGO_PKG_VERSION")
    )
}

struct Plugin {
    // Dropped in this order: the values before the context, the context before the runtime.
    exports: Persistent<Object<'static>>,
    context: Context,
    _runtime: Runtime,
}

thread_local! {
    static PLUGIN: RefCell<Option<Plugin>> = const { RefCell::new(None) };
    static LIMITS: Cell<Limits> = const {
        Cell::new(Limits { heap_bytes: 0, stack_bytes: 256 * 1024, response_bytes: 16 * 1024 * 1024 })
    };
}

pub fn configure(limits: Limits) {
    LIMITS.set(limits);
}

/// The files of a plugin: source or bytecode of each module.
enum Code {
    Source(BTreeMap<String, Vec<u8>>),
    Bytecode(BTreeMap<String, Vec<u8>>),
}

impl Code {
    fn has(&self, path: &str) -> bool {
        match self {
            Code::Source(files) | Code::Bytecode(files) => files.contains_key(path),
        }
    }
}

struct PluginResolver {
    paths: Vec<String>,
}

impl Resolver for PluginResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if name == SDK {
            return Ok(SDK.into());
        }
        let path = if name.starts_with("./") || name.starts_with("../") {
            join(base, name).ok_or_else(|| {
                Error::new_resolving_message(base, name, "goes out of the plugin")
            })?
        } else {
            // Only the host names a module without `./`: the main one. npm packages are not on stage 4.
            name.to_string()
        };
        if self.paths.iter().any(|known| *known == path) {
            Ok(path)
        } else {
            Err(Error::new_resolving_message(base, name, "no such file in the plugin"))
        }
    }
}

/// `lib/a.js` + `../b.js` = `b.js`; `None` when it leaves the root of the plugin.
fn join(base: &str, name: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in name.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

struct PluginLoader {
    code: Code,
}

impl Loader for PluginLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        if name == SDK {
            return Module::declare(ctx.clone(), SDK, SDK_SOURCE);
        }
        match &self.code {
            Code::Source(files) => match files.get(name) {
                Some(text) => Module::declare(ctx.clone(), name, text.clone()),
                None => Err(Error::new_loading(name)),
            },
            Code::Bytecode(files) => match files.get(name) {
                Some(bytes) => load_module_bytecode(ctx, bytes),
                None => Err(Error::new_loading(name)),
            },
        }
    }
}

/// The only `unsafe` of the engine: QuickJS does not check bytecode. Whatever the bytes are, they can
/// break only the memory of this instance, which is inside WASM; the host checks that the bytecode was
/// made by the same build of the engine (its hash) before it gives it.
#[allow(unsafe_code)]
fn load_module_bytecode<'js>(ctx: &Ctx<'js>, bytes: &[u8]) -> rquickjs::Result<Module<'js, Declared>> {
    // SAFETY: see above; the sandbox is the boundary, not this function.
    unsafe { Module::load(ctx.clone(), bytes) }
}

fn new_runtime(code: Code) -> rquickjs::Result<(Runtime, Context)> {
    let runtime = Runtime::new()?;
    let limits = LIMITS.get();
    if limits.heap_bytes > 0 {
        runtime.set_memory_limit(limits.heap_bytes as usize);
    }
    runtime.set_max_stack_size(limits.stack_bytes as usize);
    runtime.set_interrupt_handler(Some(Box::new(engine_host::interrupted)));
    let paths = match &code {
        Code::Source(files) | Code::Bytecode(files) => files.keys().cloned().collect(),
    };
    runtime.set_loader(PluginResolver { paths }, PluginLoader { code });
    let context = Context::full(&runtime)?;
    Ok((runtime, context))
}

fn install_host<'js>(ctx: &Ctx<'js>) -> rquickjs::Result<()> {
    let host = Object::new(ctx.clone())?;
    host.set(
        "log",
        Function::new(ctx.clone(), |level: i32, message: String| {
            let level = match level {
                0 => Level::Debug,
                1 => Level::Info,
                2 => Level::Warn,
                _ => Level::Error,
            };
            engine_host::log(level, &message);
        })?,
    )?;
    services::install(ctx, &host)?;
    ctx.globals().set("__webcyclone", host)?;
    ctx.eval::<(), _>(PRELUDE)?;
    Ok(())
}

#[cfg(not(feature = "async-world"))]
mod services {
    use rquickjs::{Ctx, Exception, Function, Object};

    use crate::wit::services;

    pub fn install<'js>(ctx: &Ctx<'js>, host: &Object<'js>) -> rquickjs::Result<()> {
        host.set("answer", Function::new(ctx.clone(), |question: String| services::answer(&question))?)?;
        // A plain import: the fiber of the host waits, the plugin sees a value. `await` on it works too.
        host.set(
            "slowRead",
            Function::new(ctx.clone(), |ctx: Ctx<'js>, path: String| {
                services::slow_read(&path).map_err(|error| {
                    Exception::throw_message(&ctx, &format!("{}: {}", error.code, error.message))
                })
            })?,
        )?;
        Ok(())
    }
}

#[cfg(feature = "async-world")]
pub(crate) use crate::engine_async::services;

/// Evaluates the main module and keeps what it exports.
fn evaluate(code: Code, main: &str) -> Result<(), CallError> {
    if !code.has(main) {
        return Err(CallError::Engine(format!("no file {main} in the plugin")));
    }
    PLUGIN.with_borrow_mut(|plugin| *plugin = None);
    let (runtime, context) = new_runtime(code).map_err(|error| CallError::Engine(error.to_string()))?;
    let exports = context.with(|ctx| -> Result<_, CallError> {
        install_host(&ctx).catch(&ctx).map_err(|error| caught(&ctx, error))?;
        let namespace = Module::import(&ctx, main)
            .and_then(|promise| promise.finish::<Object>())
            .catch(&ctx)
            .map_err(|error| caught(&ctx, error))?;
        Ok(Persistent::save(&ctx, namespace))
    })?;
    PLUGIN.with_borrow_mut(|plugin| {
        *plugin = Some(Plugin { exports, context, _runtime: runtime });
    });
    Ok(())
}

pub fn load_source(files: Vec<SourceFile>, main: String) -> Result<(), CallError> {
    let files = files.into_iter().map(|file| (file.path, file.text.into_bytes())).collect();
    evaluate(Code::Source(files), &main)
}

/// Bytecode of the main module and of every module it imports, each written on its own. quickjs-ng loads
/// the imports while it compiles a module, so the loader that compiles them keeps their bytecode; the SDK
/// module is not kept: the engine that loads the plugin gives its own.
pub fn compile(files: Vec<SourceFile>, main: String) -> Result<Vec<u8>, CallError> {
    let Some(main_text) = files.iter().find(|file| file.path == main).map(|file| file.text.clone()) else {
        return Err(CallError::Engine(format!("no file {main} in the plugin")));
    };
    let compiled: Rc<RefCell<Vec<(String, Vec<u8>)>>> = Rc::default();
    let runtime = Runtime::new().map_err(|error| CallError::Engine(error.to_string()))?;
    let paths = files.iter().map(|file| file.path.clone()).collect();
    let sources = files.into_iter().map(|file| (file.path, file.text.into_bytes())).collect();
    runtime.set_loader(
        PluginResolver { paths },
        CompilingLoader { sources, compiled: compiled.clone() },
    );
    let context = Context::full(&runtime).map_err(|error| CallError::Engine(error.to_string()))?;
    context.with(|ctx| -> Result<(), CallError> {
        let bytes = Module::declare(ctx.clone(), main.as_str(), main_text)
            .and_then(|module| module.write(WriteOptions::default()))
            .catch(&ctx)
            .map_err(|error| caught(&ctx, error))?;
        compiled.borrow_mut().insert(0, (main.clone(), bytes));
        Ok(())
    })?;
    let compiled = compiled.take();
    let mut out = Vec::new();
    out.extend_from_slice(BYTECODE_MAGIC);
    out.extend_from_slice(&BYTECODE_FORMAT.to_le_bytes());
    out.extend_from_slice(&(compiled.len() as u32).to_le_bytes());
    for (path, bytes) in &compiled {
        for part in [path.as_bytes(), bytes] {
            out.extend_from_slice(&(part.len() as u32).to_le_bytes());
            out.extend_from_slice(part);
        }
    }
    Ok(out)
}

struct CompilingLoader {
    sources: BTreeMap<String, Vec<u8>>,
    compiled: Rc<RefCell<Vec<(String, Vec<u8>)>>>,
}

impl Loader for CompilingLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        if name == SDK {
            return Module::declare(ctx.clone(), SDK, SDK_SOURCE);
        }
        let Some(text) = self.sources.get(name) else {
            return Err(Error::new_loading(name));
        };
        let module = Module::declare(ctx.clone(), name, text.clone())?;
        self.compiled.borrow_mut().push((name.to_string(), module.write(WriteOptions::default())?));
        Ok(module)
    }
}

pub fn load_bytecode(bytes: &[u8]) -> Result<(), CallError> {
    let broken = |what: &str| CallError::Engine(format!("the bytecode is broken: {what}"));
    let mut rest = bytes;
    let mut take = |count: usize| -> Result<&[u8], CallError> {
        if rest.len() < count {
            return Err(broken("it ends too early"));
        }
        let (head, tail) = rest.split_at(count);
        rest = tail;
        Ok(head)
    };
    if take(4)? != BYTECODE_MAGIC {
        return Err(broken("not bytecode of the engine"));
    }
    let number = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().unwrap_or_default()) as usize;
    if number(take(4)?) != BYTECODE_FORMAT as usize {
        return Err(broken("another format"));
    }
    let count = number(take(4)?);
    let mut files = BTreeMap::new();
    let mut main = None;
    for _ in 0..count {
        let length = number(take(4)?);
        let path = String::from_utf8(take(length)?.to_vec()).map_err(|_| broken("a path"))?;
        let length = number(take(4)?);
        let code = take(length)?.to_vec();
        main.get_or_insert_with(|| path.clone());
        files.insert(path, code);
    }
    let main = main.ok_or_else(|| broken("no modules"))?;
    evaluate(Code::Bytecode(files), &main)
}

pub fn eval(script: &str) -> Result<String, CallError> {
    with_plugin(|ctx, _| {
        let value: Value = ctx.eval(script).catch(ctx).map_err(|error| caught(ctx, error))?;
        Ok(text_of(ctx, value))
    })
}

fn text_of<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> String {
    let string = ctx
        .globals()
        .get::<_, Function>("String")
        .and_then(|function| function.call::<_, String>((value,)));
    string.unwrap_or_default()
}

pub(crate) fn with_plugin<R>(
    work: impl for<'js> FnOnce(&Ctx<'js>, Object<'js>) -> Result<R, CallError>,
) -> Result<R, CallError> {
    PLUGIN.with_borrow(|plugin| {
        let Some(plugin) = plugin else {
            return Err(CallError::Engine("no plugin is loaded".into()));
        };
        plugin.context.with(|ctx| {
            let exports = plugin
                .exports
                .clone()
                .restore(&ctx)
                .map_err(|error| CallError::Engine(error.to_string()))?;
            work(&ctx, exports)
        })
    })
}

pub(crate) fn exported<'js>(exports: &Object<'js>, name: &str) -> Result<Function<'js>, CallError> {
    exports
        .get::<_, Option<Function>>(name)
        .ok()
        .flatten()
        .ok_or_else(|| CallError::Engine(format!("the main module does not export a function `{name}`")))
}

#[cfg(not(feature = "async-world"))]
/// Calls an exported function and runs the jobs of QuickJS until its promise is settled. In the sync world
/// every service answers at once, so a promise that is still pending when no job is left never settles.
fn call_sync<'js, T: FromJs<'js>>(
    ctx: &Ctx<'js>,
    function: Function<'js>,
    args: impl rquickjs::function::IntoArgs<'js>,
) -> Result<T, CallError> {
    let value: Value = function.call(args).catch(ctx).map_err(|error| caught(ctx, error))?;
    let value = match Promise::from_value(value.clone()) {
        Ok(promise) => match promise.finish::<Value>() {
            Err(Error::WouldBlock) => {
                return Err(CallError::Engine("the handler waits for something that never comes".into()));
            }
            other => other.catch(ctx).map_err(|error| caught(ctx, error))?,
        },
        Err(_) => value,
    };
    T::from_js(ctx, value).map_err(|error| CallError::Engine(format!("the handler returned {error}")))
}

/// The answer of a handler as a string, refused when it is longer than the limit (question 4). The length
/// is checked on the value of JavaScript first, in UTF-16 units: a string that is too long is not copied.
pub(crate) fn response<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Result<String, CallError> {
    let limit = u64::from(LIMITS.get().response_bytes);
    if let Some(string) = value.as_string() {
        let length: u64 = ctx
            .globals()
            .get::<_, Object>("__webcyclone")
            .and_then(|host| host.get::<_, Function>("length"))
            .and_then(|length| length.call((string.clone(),)))
            .map_err(|error| CallError::Engine(error.to_string()))?;
        if length > limit {
            return Err(CallError::TooBig(length));
        }
    }
    let text: Option<String> =
        FromJs::from_js(ctx, value).map_err(|error| CallError::Engine(format!("the handler returned {error}")))?;
    let text = text.unwrap_or_default();
    if text.len() as u64 > limit {
        return Err(CallError::TooBig(text.len() as u64));
    }
    Ok(text)
}

#[cfg(not(feature = "async-world"))]
pub fn call_run(command: String, args: Vec<Argument>) -> Result<String, CallError> {
    with_plugin(|ctx, exports| {
        let run = exported(&exports, "run")?;
        let args = args.into_js(ctx).map_err(|error| CallError::Engine(error.to_string()))?;
        let value: Value = call_sync(ctx, run, (command, args))?;
        response(ctx, value)
    })
}

#[cfg(not(feature = "async-world"))]
pub fn call_event(event: DocumentEvent) -> Result<(), CallError> {
    with_plugin(|ctx, exports| {
        let handler = exported(&exports, "event")?;
        let event = event.into_js(ctx).map_err(|error| CallError::Engine(error.to_string()))?;
        call_sync::<Value>(ctx, handler, (event,)).map(|_| ())
    })
}

/// What the plugin threw, as a structure: an `api-error` if it threw one, otherwise the exception with
/// the place where it was thrown.
pub(crate) fn caught<'js>(ctx: &Ctx<'js>, error: CaughtError<'js>) -> CallError {
    match error {
        CaughtError::Error(Error::Allocation) => CallError::OutOfMemory,
        CaughtError::Error(error) => CallError::Engine(error.to_string()),
        CaughtError::Exception(exception) => exception_error(exception),
        CaughtError::Value(value) => {
            if let Ok(api) = ApiError::from_js(ctx, value.clone()) {
                return CallError::Api(api);
            }
            CallError::Exception(JsException {
                message: format!("Uncaught {}", text_of(ctx, value)),
                file: String::new(),
                line: 0,
                column: 0,
                stack: String::new(),
            })
        }
    }
}

fn exception_error(exception: Exception<'_>) -> CallError {
    let message = exception.message().unwrap_or_default();
    let name: String = exception.as_object().get("name").unwrap_or_default();
    let stack = exception.stack().unwrap_or_default();
    // QuickJS throws `InternalError: interrupted` from the interrupt handler and `InternalError: out of
    // memory` when the allocator says no. Neither can be caught by the plugin.
    if name == "InternalError" && message == "interrupted" {
        return CallError::Interrupted;
    }
    if name == "InternalError" && message == "out of memory" {
        return CallError::OutOfMemory;
    }
    let (file, line, column) = top_frame(&stack).unwrap_or_default();
    CallError::Exception(JsException {
        message: if name.is_empty() { message } else { format!("{name}: {message}") },
        file,
        line,
        column,
        stack,
    })
}

/// `    at run (main.js:12:11)` or `    at main.js:3:1`: the first frame with a file.
fn top_frame(stack: &str) -> Option<(String, u32, u32)> {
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
