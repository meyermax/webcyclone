//! QuickJS on the machine (`rquickjs` 0.15.0, quickjs-ng 0.18.0), not in WASM: only to check what the
//! engine of stage 4 will accept and where it says an error is. The engine itself is the work of the
//! station "engine probe".

use std::collections::BTreeMap;

use rquickjs::{
    Context, Ctx, Error, Function, Module, Object, Promise, Runtime, Value,
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
};

/// Modules by the name the engine knows them by, and how each import of each module resolves:
/// what the host decided before it gave the engine anything.
#[derive(Clone, Default)]
pub struct Graph {
    pub modules: BTreeMap<String, String>,
    /// (importing module, specifier) → module.
    pub resolved: BTreeMap<(String, String), String>,
}

/// The SDK module as the host would give it: here a stub that records calls.
pub const SDK_NAME: &str = "webcyclone:plugin";
pub const SDK_STUB: &str = r#"
export const calls = [];
export const commands = { execute(command, args) { calls.push(["commands.execute", command, args]); } };
export const toolWindows = {
  refresh(window, parent) { calls.push(["toolWindows.refresh", window, parent]); },
  show(window, focus) { calls.push(["toolWindows.show", window, focus]); },
};
export const diagnostics = { publish(provider, path, version, list) { calls.push(["diagnostics.publish", provider, path, version, list.length]); } };
export const settings = { get(key) { return { kind: "boolean", value: true }; } };
export const documents = { text(path) { return { version: 1, text: "let x = 1;\nconsole.log(x)\n" }; } };
export class ApiError extends Error {
  constructor(code, message, expected, fix) { super(message); this.name = "ApiError"; this.code = code; this.expected = expected; this.fix = fix; }
}
"#;

/// What a script threw, as the engine reports it.
#[derive(Clone, Debug)]
pub struct Thrown {
    pub name: String,
    pub message: String,
    pub stack: String,
    pub frames: Vec<Frame>,
}

/// `at function (file:line:column)` of a stack of QuickJS; line and column from one, the column in
/// bytes of UTF-8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub function: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
}

struct TableResolver {
    resolved: BTreeMap<(String, String), String>,
    modules: Vec<String>,
}

impl Resolver for TableResolver {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if name == SDK_NAME || (base.is_empty() && self.modules.iter().any(|module| module == name)) {
            return Ok(name.to_owned());
        }
        self.resolved
            .get(&(base.to_owned(), name.to_owned()))
            .cloned()
            .ok_or_else(|| Error::new_resolving_message(base, name, "not resolved by the host"))
            .inspect_err(|_| {
                let _ = ctx;
            })
    }
}

struct TableLoader(BTreeMap<String, String>, BTreeMap<String, Vec<u8>>);

impl Loader for TableLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        if let Some(bytes) = self.1.get(name) {
            // SAFETY: the bytes were written by `freeze` with this QuickJS in this process; QuickJS
            // checks the version of the format (`BC_VERSION`) and refuses another one.
            #[allow(unsafe_code)]
            return unsafe { Module::load(ctx.clone(), bytes) };
        }
        let source = if name == SDK_NAME {
            SDK_STUB.to_owned()
        } else {
            self.0
                .get(name)
                .cloned()
                .ok_or_else(|| Error::new_loading_message(name, "no such module"))?
        };
        Module::declare(ctx.clone(), name, source)
    }
}

/// Loads `entry` with its imports and then calls its export `call` without arguments, or reads the
/// export `result` when `call` is `None`. Promises are awaited. The value comes back as text.
pub fn run(graph: &Graph, entry: &str, call: Option<&str>) -> Result<String, Thrown> {
    run_with(graph, &BTreeMap::new(), entry, call)
}

/// Bytecode of each module of the graph, as "Freeze" would make it (PL-21); `strip_debug` leaves out
/// the lines and columns.
pub fn freeze(graph: &Graph, strip_debug: bool) -> Result<BTreeMap<String, Vec<u8>>, Thrown> {
    let runtime = Runtime::new().expect("runtime");
    let context = Context::full(&runtime).expect("context");
    context.with(|ctx| {
        let mut frozen = BTreeMap::new();
        for (name, source) in &graph.modules {
            let module = Module::declare(ctx.clone(), name.as_str(), source.as_str()).map_err(|error| thrown(&ctx, error))?;
            let bytes = module
                .write(rquickjs::module::WriteOptions {
                    strip_debug,
                    ..Default::default()
                })
                .map_err(|error| thrown(&ctx, error))?;
            frozen.insert(name.clone(), bytes);
        }
        Ok(frozen)
    })
}

/// Like `run`, with the modules of `frozen` loaded from their bytecode, without their sources.
pub fn run_with(
    graph: &Graph,
    frozen: &BTreeMap<String, Vec<u8>>,
    entry: &str,
    call: Option<&str>,
) -> Result<String, Thrown> {
    let runtime = Runtime::new().expect("runtime");
    let context = Context::full(&runtime).expect("context");
    runtime.set_loader(
        TableResolver {
            resolved: graph.resolved.clone(),
            modules: graph.modules.keys().cloned().collect(),
        },
        TableLoader(
            graph
                .modules
                .iter()
                .filter(|(name, _)| !frozen.contains_key(*name))
                .map(|(name, source)| (name.clone(), source.clone()))
                .collect(),
            frozen.clone(),
        ),
    );
    context.with(|ctx| {
        let attempt = || -> rquickjs::Result<String> {
            let namespace: Object = Module::import(&ctx, entry)?.finish()?;
            let value: Value = match call {
                Some(name) => {
                    let function: Function = namespace.get(name)?;
                    let value: Value = function.call(())?;
                    match value.as_promise() {
                        Some(promise) => promise.finish()?,
                        None => value,
                    }
                }
                None => namespace.get("result")?,
            };
            let text: rquickjs::String = ctx.globals().get::<_, Function>("String")?.call((value,))?;
            text.to_string()
        };
        attempt().map_err(|error| thrown(&ctx, error))
    })
}

/// Evaluates a script (not a module) and returns its value as text: for the feature checks.
pub fn eval(script: &str) -> Result<String, Thrown> {
    let runtime = Runtime::new().expect("runtime");
    let context = Context::full(&runtime).expect("context");
    context.with(|ctx| {
        let attempt = || -> rquickjs::Result<String> {
            let value: Value = ctx.eval(script)?;
            let value = match value.as_promise() {
                Some(promise) => promise.finish::<Value>()?,
                None => value,
            };
            let text: rquickjs::String = ctx.globals().get::<_, Function>("String")?.call((value,))?;
            text.to_string()
        };
        attempt().map_err(|error| thrown(&ctx, error))
    })
}

fn thrown(ctx: &Ctx<'_>, error: Error) -> Thrown {
    if !matches!(error, Error::Exception) {
        return Thrown {
            name: "HostError".into(),
            message: error.to_string(),
            stack: String::new(),
            frames: Vec::new(),
        };
    }
    let value = ctx.catch();
    let get = |key: &str| -> String {
        value
            .as_object()
            .and_then(|object| object.get::<_, Option<String>>(key).ok().flatten())
            .unwrap_or_default()
    };
    let (name, message, stack) = if value.is_object() {
        (get("name"), get("message"), get("stack"))
    } else {
        ("value".into(), format!("{value:?}"), String::new())
    };
    let frames = stack.lines().filter_map(frame).collect();
    Thrown {
        name,
        message,
        stack,
        frames,
    }
}

/// `    at find (src/main.ts:11:31)` or `    at src/main.ts:3:1`.
fn frame(line: &str) -> Option<Frame> {
    let rest = line.trim().strip_prefix("at ")?;
    let (function, place) = match rest.rfind(" (") {
        Some(open) if rest.ends_with(')') => (&rest[..open], &rest[open + 2..rest.len() - 1]),
        _ => ("", rest),
    };
    let mut parts = place.rsplitn(3, ':');
    let column = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    let file = parts.next()?.to_owned();
    Some(Frame {
        function: function.to_owned(),
        file,
        line,
        column,
    })
}

#[allow(dead_code)]
fn _promise_type_check(_: Promise<'_>) {}
