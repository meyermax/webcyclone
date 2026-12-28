//! The plugin of the instance: its runtime of QuickJS with the limits, the loader of its modules over the files
//! the host gave, the module of the services, `console`, and its bytecode.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use rquickjs::{
    CatchResultExt, Context, Ctx, Error, Function, Module, Object, Persistent, Runtime,
    WriteOptions,
    loader::{ImportAttributes, Loader, Resolver},
    module::{Declarations, Declared, Exports, ModuleDef},
};

use crate::{
    bindings::{
        exports::webcyclone::engine::engine::{Limits, Link, SourceFile},
        webcyclone::{
            engine::engine_host::{self, Level},
            plugin::errors::ApiError,
        },
    },
    calls, convert, encoding, errors, generated,
};

/// The module of the services: `import { documents, ApiError } from "webcyclone:plugin"`.
pub const SDK: &str = "webcyclone:plugin";

/// The first bytes of what `compile` gives, then the version of the format. Format 2 keeps the links of the modules
/// and their JavaScript after the modules (docs/decisions/0079).
const BYTECODE_MAGIC: &[u8; 4] = b"WCBC";
const BYTECODE_FORMAT: u32 = 2;
/// `BC_VERSION` of quickjs-ng 0.18.0: the first byte of the bytecode of a module.
const QUICKJS_BYTECODE: u8 = 29;
/// The checksum that quickjs-ng does not check (`quickjs.c`, `JS_ReadObjectAtoms`); refused here.
const UNCHECKED: u32 = u32::MAX;

/// The longest line of `console` that reaches the log of the host, in UTF-16 units.
const LOG_LINE: usize = 64 * 1024;

pub fn version() -> String {
    format!(
        "webcyclone-plugin-engine {}; rquickjs 0.15.0; quickjs-ng 0.18.0 bytecode {QUICKJS_BYTECODE}; \
         container {BYTECODE_FORMAT}; api {}",
        env!("CARGO_PKG_VERSION"),
        generated::API_VERSION
    )
}

struct Plugin {
    // Dropped in this order: the values before the context, the context before the runtime.
    handlers: Option<Persistent<Object<'static>>>,
    context: Context,
    _runtime: Runtime,
}

/// (the module that imports, the specifier as written) → the module it gets.
type Links = BTreeMap<(String, String), String>;

thread_local! {
    static PLUGIN: RefCell<Option<Plugin>> = const { RefCell::new(None) };
    /// What `links` gave for the next plugin.
    static LINKS: RefCell<Links> = const { RefCell::new(BTreeMap::new()) };
    static LIMITS: Cell<Limits> = const {
        Cell::new(Limits { heap_bytes: 0, stack_bytes: 512 * 1024, response_bytes: 16 * 1024 * 1024 })
    };
}

/// The links of the modules for the next plugin that is loaded or compiled from its source; bytecode has the ones
/// it was compiled with.
pub fn set_links(links: Vec<Link>) {
    let links = links
        .into_iter()
        .map(|link| ((link.module, link.specifier), link.target));
    LINKS.set(links.collect());
}

pub fn configure(limits: Limits) {
    convert::set_limit(u64::from(limits.response_bytes));
    LIMITS.set(limits);
}

pub fn limits() -> Limits {
    LIMITS.get()
}

/// Runs `work` in the context of the plugin.
pub fn with<R>(
    place: &str,
    work: impl for<'js> FnOnce(&Ctx<'js>) -> Result<R, ApiError>,
) -> Result<R, ApiError> {
    PLUGIN.with_borrow(|plugin| match plugin {
        Some(plugin) => plugin.context.with(|ctx| work(&ctx)),
        None => Err(errors::engine(place, "no plugin is loaded")),
    })
}

/// The handler object and its method; `Err(None)` when the plugin has neither.
pub fn handler<'js>(
    ctx: &Ctx<'js>,
    handler: &str,
    method: &str,
) -> Result<(Object<'js>, Function<'js>), Option<ApiError>> {
    let handlers =
        PLUGIN.with_borrow(|plugin| plugin.as_ref().and_then(|plugin| plugin.handlers.clone()));
    let handlers = handlers
        .ok_or(None)?
        .restore(ctx)
        .map_err(|error| Some(errors::engine(handler, error.to_string())))?;
    let object = handlers
        .get::<_, Option<Object>>(handler)
        .ok()
        .flatten()
        .ok_or(None)?;
    let function = object
        .get::<_, Option<Function>>(method)
        .ok()
        .flatten()
        .ok_or(None)?;
    Ok((object, function))
}

/// Whether the plugin exports the handler object.
pub fn has_handler(ctx: &Ctx<'_>, handler: &str) -> bool {
    let handlers =
        PLUGIN.with_borrow(|plugin| plugin.as_ref().and_then(|plugin| plugin.handlers.clone()));
    let Some(Ok(handlers)) = handlers.map(|handlers| handlers.restore(ctx)) else {
        return false;
    };
    handlers
        .get::<_, Option<Object>>(handler)
        .ok()
        .flatten()
        .is_some()
}

/// What the handlers of the plugin are: `commandHandler.run`, own and inherited methods of each object of the
/// default export.
const METHODS: &str = r#"
((handlers) => {
  const names = [];
  for (const name of Object.keys(handlers)) {
    const object = handlers[name];
    if (object === null || typeof object !== "object") continue;
    const seen = new Set();
    for (let level = object; level && level !== Object.prototype; level = Object.getPrototypeOf(level)) {
      for (const key of Object.getOwnPropertyNames(level)) {
        if (key === "constructor" || seen.has(key)) continue;
        seen.add(key);
        if (typeof object[key] === "function") names.push(`${name}.${key}`);
      }
    }
  }
  return names;
})
"#;

/// The methods of the handlers of the loaded plugin, see [`METHODS`].
pub fn methods(ctx: &Ctx<'_>) -> rquickjs::Result<Vec<String>> {
    let handlers =
        PLUGIN.with_borrow(|plugin| plugin.as_ref().and_then(|plugin| plugin.handlers.clone()));
    let Some(handlers) = handlers else {
        return Ok(Vec::new());
    };
    let handlers = handlers.restore(ctx)?;
    let list: Function = ctx.eval(METHODS)?;
    list.call((handlers,))
}

/// Outside of [`with`]: it changes the plugin.
pub fn keep_handlers(handlers: Persistent<Object<'static>>) {
    PLUGIN.with_borrow_mut(|plugin| {
        if let Some(plugin) = plugin {
            plugin.handlers = Some(handlers);
        }
    });
}

/// Drops the plugin and everything that holds its values.
fn unload() {
    REFUSED.take();
    calls::clear();
    convert::uninstall();
    errors::uninstall();
    PLUGIN.with_borrow_mut(|plugin| *plugin = None);
}

/// The files of a plugin: the source or the bytecode of each module.
enum Code {
    Source(BTreeMap<String, String>),
    Bytecode(BTreeMap<String, Vec<u8>>),
}

impl Code {
    fn paths(&self) -> Vec<String> {
        match self {
            Code::Source(files) => files.keys().cloned().collect(),
            Code::Bytecode(files) => files.keys().cloned().collect(),
        }
    }
}

/// Relative `import` inside the folder of the plugin and the module of the services; nothing else. The entry
/// module is the one the engine imports itself, with no module to import from. A link that the converter of
/// TypeScript resolved comes first (`./scan` is `src/scan.ts`); it is checked like any path.
struct PluginResolver {
    paths: Vec<String>,
    links: Links,
}

/// Why the last `import` was refused: the code of the error, the module that imports, what it imports, why.
pub struct Refused {
    pub code: &'static str,
    pub base: String,
    pub name: String,
    pub message: &'static str,
}

thread_local! {
    static REFUSED: RefCell<Option<Refused>> = const { RefCell::new(None) };
}

/// The `import` that was refused while the plugin loaded, if one was.
pub fn take_refused() -> Option<Refused> {
    REFUSED.take()
}

fn refuse(code: &'static str, base: &str, name: &str, message: &'static str) -> Error {
    REFUSED.set(Some(Refused {
        code,
        base: base.to_owned(),
        name: name.to_owned(),
        message,
    }));
    Error::new_resolving_message(base, name, message)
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
        if let Some(target) = self.links.get(&(base.to_owned(), name.to_owned())) {
            if target == SDK || self.paths.contains(target) {
                return Ok(target.clone());
            }
            return Err(refuse(
                "plugin.missing-file",
                base,
                name,
                "there is no such file in the plugin",
            ));
        }
        let path = if name.starts_with("./") || name.starts_with("../") {
            join(base, name).ok_or_else(|| {
                refuse(
                    "plugin.outside",
                    base,
                    name,
                    "it goes out of the folder of the plugin",
                )
            })?
        } else if self.paths.iter().any(|path| path == base) {
            let message = "a plugin imports its own files with `./` or `../` and the services from `webcyclone:plugin`; \
                           packages are not supported";
            return Err(refuse("plugin.npm-import", base, name, message));
        } else {
            name.to_owned()
        };
        if self.paths.contains(&path) {
            Ok(path)
        } else {
            Err(refuse(
                "plugin.missing-file",
                base,
                name,
                "there is no such file in the plugin",
            ))
        }
    }
}

/// `lib/a.js` + `../b.js` = `b.js`; `None` when it leaves the folder of the plugin.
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
            return Module::declare_def::<Sdk, _>(ctx.clone(), SDK);
        }
        match &self.code {
            Code::Source(files) => match files.get(name) {
                Some(text) => Module::declare(ctx.clone(), name, text.as_bytes()),
                None => Err(Error::new_loading(name)),
            },
            Code::Bytecode(files) => match files.get(name) {
                Some(bytes) => load_module_bytecode(ctx, bytes),
                None => Err(Error::new_loading(name)),
            },
        }
    }
}

/// One of the two places of `unsafe` in the engine (docs/decisions/0069): QuickJS trusts bytecode. The engine
/// refuses a container it did not write and a module whose checksum is not checked (`read_bytecode`); a forged
/// one can still break the memory of this instance, which is inside WASM: the host throws the instance away
/// after a trap, its process is not touched.
#[allow(unsafe_code)]
fn load_module_bytecode<'js>(
    ctx: &Ctx<'js>,
    bytes: &[u8],
) -> rquickjs::Result<Module<'js, Declared>> {
    // SAFETY: see above; the boundary is the sandbox of WASM, not this function.
    unsafe { Module::load(ctx.clone(), bytes) }
}

/// The module `webcyclone:plugin`.
struct Sdk;

impl ModuleDef for Sdk {
    fn declare<'js>(declarations: &Declarations<'js>) -> rquickjs::Result<()> {
        declarations.declare("ApiError")?;
        declarations.declare("apiVersion")?;
        for name in generated::SERVICES {
            declarations.declare(*name)?;
        }
        Ok(())
    }

    fn evaluate<'js>(ctx: &Ctx<'js>, exports: &Exports<'js>) -> rquickjs::Result<()> {
        exports.export("ApiError", errors::class(ctx)?)?;
        exports.export("apiVersion", generated::API_VERSION)?;
        generated::services(ctx, exports)
    }
}

/// `console.log` and the like: a line in the log of the host.
const CONSOLE: &str = r#"
((log, limit) => {
  const text = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    try {
      const json = JSON.stringify(value);
      return json === undefined ? String(value) : json;
    } catch {
      return String(value);
    }
  };
  const level = (number) => (...values) => {
    const line = values.map(text).join(" ");
    log(number, line.length > limit ? `${line.slice(0, limit)}…` : line);
  };
  return Object.freeze({ debug: level(0), log: level(1), info: level(1), warn: level(2), error: level(3) });
})
"#;

fn install_console(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    let make: Function = ctx.eval(CONSOLE)?;
    let log = Function::new(ctx.clone(), |level: i32, message: String| {
        let level = match level {
            0 => Level::Debug,
            1 => Level::Info,
            2 => Level::Warn,
            _ => Level::Error,
        };
        engine_host::log(level, &message);
    })?;
    let console: Object = make.call((log, LOG_LINE))?;
    ctx.globals().set("console", console)?;
    Ok(())
}

fn new_runtime(code: Code, links: Links) -> rquickjs::Result<(Runtime, Context)> {
    let runtime = Runtime::new()?;
    let limits = LIMITS.get();
    if limits.heap_bytes > 0 {
        runtime.set_memory_limit(limits.heap_bytes as usize);
    }
    runtime.set_max_stack_size(limits.stack_bytes as usize);
    runtime.set_interrupt_handler(Some(Box::new(calls::interrupted)));
    runtime.set_host_promise_rejection_tracker(Some(Box::new(calls::rejection)));
    runtime.set_loader(
        PluginResolver {
            paths: code.paths(),
            links,
        },
        PluginLoader { code },
    );
    let context = Context::full(&runtime)?;
    Ok((runtime, context))
}

/// A fresh runtime for the plugin, with `console`, the encoder and the decoder of UTF-8, `ApiError` and the helpers of the conversions.
fn start(place: &str, code: Code, links: Links) -> Result<(), ApiError> {
    unload();
    let (runtime, context) =
        new_runtime(code, links).map_err(|error| errors::engine(place, error.to_string()))?;
    context.with(|ctx| {
        let installed = install_console(&ctx)
            .and_then(|()| errors::install(&ctx))
            .and_then(|()| convert::install(&ctx))
            .and_then(|()| encoding::install(&ctx));
        installed.map_err(|error| errors::engine(place, error.to_string()))
    })?;
    PLUGIN.with_borrow_mut(|plugin| {
        *plugin = Some(Plugin {
            handlers: None,
            context,
            _runtime: runtime,
        })
    });
    Ok(())
}

pub async fn load_source(files: Vec<SourceFile>, main: String) -> Result<(), ApiError> {
    let call = engine_host::started();
    let place = "engine.load-source";
    let files: BTreeMap<_, _> = files
        .into_iter()
        .map(|file| (file.path, file.text))
        .collect();
    if !files.contains_key(&main) {
        return Err(missing_main(place, &main));
    }
    let sources = files.clone();
    let links = LINKS.with_borrow(Links::clone);
    let result = calls::load(call, place, &main, || {
        start(place, Code::Source(files), links)?;
        errors::keep_sources(sources);
        Ok(())
    })
    .await;
    if result.is_err() {
        unload();
    }
    result
}

fn missing_main(place: &str, main: &str) -> ApiError {
    errors::error(
        "plugin.missing-file",
        place,
        format!("there is no entry module {main}"),
        "the entry module among the files of the plugin",
        "check `main` in plugin.toml",
    )
}

pub async fn load_bytecode(bytecode: Vec<u8>) -> Result<(), ApiError> {
    let call = engine_host::started();
    let place = "engine.load-bytecode";
    let Container {
        main,
        modules,
        links,
        sources,
    } = read_bytecode(&bytecode).map_err(|message| {
        errors::error(
            "plugin.broken-bytecode",
            place,
            format!("the bytecode is broken: {message}"),
            "bytecode that this build of the engine compiled",
            "compile the plugin again from its source",
        )
    })?;
    // The links it was compiled with, and its JavaScript for the places of its exceptions (docs/decisions/0079).
    let result = calls::load(call, place, &main, || {
        start(place, Code::Bytecode(modules), links)?;
        errors::keep_sources(sources);
        Ok(())
    })
    .await;
    if result.is_err() {
        unload();
    }
    result
}

type Modules = BTreeMap<String, Vec<u8>>;

/// What the container of `compile` holds.
struct Container {
    main: String,
    modules: Modules,
    /// The links of the modules it was compiled with: bytecode resolves its `import`s again when it is loaded.
    links: Links,
    /// The JavaScript of the modules, for the places of exceptions; the stacks of their bytecode have the lines.
    sources: BTreeMap<String, String>,
}

/// Reads a container part by part; a length or a count that runs past its end is an error, not an allocation.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        if self.0.len() < count {
            return Err("it ends too early".into());
        }
        let (head, tail) = self.0.split_at(count);
        self.0 = tail;
        Ok(head)
    }

    fn number(&mut self) -> Result<u32, String> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap_or_default()))
    }

    fn bytes(&mut self) -> Result<&'a [u8], String> {
        let length = self.number()? as usize;
        self.take(length)
    }

    fn text(&mut self, what: &str) -> Result<String, String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| format!("{what} is not UTF-8"))
    }
}

/// Writes what [`Reader`] reads.
fn write_part(out: &mut Vec<u8>, part: &[u8]) {
    out.extend_from_slice(&(part.len() as u32).to_le_bytes());
    out.extend_from_slice(part);
}

/// The container of `compile`: `WCBC`, the format, the number of modules, then a path and its bytecode per
/// module, each with its length; the entry module first. Every module has the version of QuickJS and a checksum.
/// Then the number of links and the module, the specifier and the target of each; then the number of sources and
/// the path and the JavaScript of each. Every part has its length before it.
fn read_bytecode(bytes: &[u8]) -> Result<Container, String> {
    let mut reader = Reader(bytes);
    if reader.take(4)? != BYTECODE_MAGIC {
        return Err("it is not bytecode of the engine".into());
    }
    let format = reader.number()?;
    if format != BYTECODE_FORMAT {
        return Err(format!(
            "the format is {format}, the engine reads {BYTECODE_FORMAT}"
        ));
    }
    let count = reader.number()?;
    let mut modules = BTreeMap::new();
    let mut main = None;
    for _ in 0..count {
        let path = reader.text("a path")?;
        let code = reader.bytes()?;
        match code {
            [version, ..] if *version != QUICKJS_BYTECODE => {
                return Err(format!(
                    "{path}: the version of QuickJS is {version}, the engine has {QUICKJS_BYTECODE}"
                ));
            }
            [_, a, b, c, d, ..] if u32::from_le_bytes([*a, *b, *c, *d]) == UNCHECKED => {
                return Err(format!(
                    "{path}: the checksum is the one QuickJS does not check"
                ));
            }
            [_, _, _, _, _, ..] => {}
            _ => return Err(format!("{path}: too short")),
        }
        main.get_or_insert_with(|| path.clone());
        modules.insert(path, code.to_vec());
    }
    let mut links = BTreeMap::new();
    for _ in 0..reader.number()? {
        let module = reader.text("the module of a link")?;
        let specifier = reader.text("the specifier of a link")?;
        links.insert((module, specifier), reader.text("the target of a link")?);
    }
    let mut sources = BTreeMap::new();
    for _ in 0..reader.number()? {
        let path = reader.text("the path of a source")?;
        sources.insert(path, reader.text("a source")?);
    }
    if !reader.0.is_empty() {
        return Err("there are bytes after the sources".into());
    }
    let main = main.ok_or_else(|| "there are no modules".to_owned())?;
    Ok(Container {
        main,
        modules,
        links,
        sources,
    })
}

/// Bytecode of the entry module and of every module it imports, each with its lines for the stacks. QuickJS
/// loads the imports of a module while it compiles it, so the loader that compiles keeps their bytecode; the
/// module of the services is not kept: the engine that loads the plugin gives its own. The container keeps the
/// links the modules were compiled with and their JavaScript, for the places of exceptions.
pub async fn compile(files: Vec<SourceFile>, main: String) -> Result<Vec<u8>, ApiError> {
    let call = engine_host::started();
    let place = "engine.compile";
    let sources: BTreeMap<_, _> = files
        .into_iter()
        .map(|file| (file.path, file.text))
        .collect();
    let Some(main_text) = sources.get(&main).cloned() else {
        return Err(missing_main(place, &main));
    };
    let compiled: Rc<RefCell<Vec<(String, Vec<u8>)>>> = Rc::default();
    let engine_error = |error: Error| errors::engine(place, error.to_string());
    let runtime = Runtime::new().map_err(engine_error)?;
    let limits = LIMITS.get();
    if limits.heap_bytes > 0 {
        runtime.set_memory_limit(limits.heap_bytes as usize);
    }
    runtime.set_max_stack_size(limits.stack_bytes as usize);
    let paths = sources.keys().cloned().collect();
    let links = LINKS.with_borrow(Links::clone);
    // A syntax error has its place in the source too.
    errors::keep_sources(sources.clone());
    let texts = sources.clone();
    runtime.set_loader(
        PluginResolver {
            paths,
            links: links.clone(),
        },
        CompilingLoader {
            sources,
            compiled: compiled.clone(),
        },
    );
    let context = Context::full(&runtime).map_err(engine_error)?;
    context.with(|ctx| -> Result<(), ApiError> {
        let bytes = Module::declare(ctx.clone(), main.as_str(), main_text)
            .and_then(|module| module.write(WriteOptions::default()))
            .catch(&ctx)
            .map_err(|caught| errors::caught(&ctx, call, place, caught))?;
        compiled.borrow_mut().insert(0, (main.clone(), bytes));
        Ok(())
    })?;
    drop(context);
    drop(runtime);
    let compiled = compiled.take();
    let mut out = Vec::new();
    out.extend_from_slice(BYTECODE_MAGIC);
    out.extend_from_slice(&BYTECODE_FORMAT.to_le_bytes());
    out.extend_from_slice(&(compiled.len() as u32).to_le_bytes());
    for (path, bytes) in &compiled {
        write_part(&mut out, path.as_bytes());
        write_part(&mut out, bytes);
    }
    out.extend_from_slice(&(links.len() as u32).to_le_bytes());
    for ((module, specifier), target) in &links {
        for part in [module, specifier, target] {
            write_part(&mut out, part.as_bytes());
        }
    }
    let kept: Vec<_> = compiled
        .iter()
        .filter_map(|(path, _)| Some((path, texts.get(path)?)))
        .collect();
    out.extend_from_slice(&(kept.len() as u32).to_le_bytes());
    for (path, text) in kept {
        write_part(&mut out, path.as_bytes());
        write_part(&mut out, text.as_bytes());
    }
    Ok(out)
}

struct CompilingLoader {
    sources: BTreeMap<String, String>,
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
            return Module::declare_def::<Sdk, _>(ctx.clone(), SDK);
        }
        let Some(text) = self.sources.get(name) else {
            return Err(Error::new_loading(name));
        };
        let module = Module::declare(ctx.clone(), name, text.as_bytes())?;
        self.compiled
            .borrow_mut()
            .push((name.to_string(), module.write(WriteOptions::default())?));
        Ok(module)
    }
}
