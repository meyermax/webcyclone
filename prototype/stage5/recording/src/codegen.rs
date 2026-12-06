//! WIT to the recorder (AG-9, AR-2): what the product's generator (`crates/plugin_api/bindgen`) would add to the
//! bridge of the host, here as a wrapper of the services and of the handlers of a plugin, written by `build.rs`
//! into `OUT_DIR/recorder.rs`.
//!
//! - `Json` for every record, variant and enum of the world;
//! - a recording service for every service function and a recording handler for every handler function: a
//!   new function of the contract is recorded without a line of code by hand;
//! - a replaying service for every service function, which answers from the recording, and `dispatch`, which
//!   calls a handler with the arguments of the recording;
//! - `FUNCTIONS`: every function with its class of AG-10 from `classes.txt`. A function without a class, or a
//!   class without a function, is an error of the generator: the build stops and says which.
//!
//! The same file is included by the tests, which run it on changed WIT.

use std::{collections::BTreeMap, fmt::Write as _, path::Path};

use wit_parser::{
    Function, FunctionKind, InterfaceId, PackageId, Resolve, Type, TypeDefKind, TypeId, TypeOwner,
    WorldItem,
};

/// What a recording keeps of the values of a function (AG-10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Class {
    /// `whole`, `marked` (a mark with the length and a keyed fingerprint instead of the value) or `withheld`
    /// (nothing of the value: a placeholder).
    pub class: String,
    /// What is marked or withheld: `outside` (the content of a file outside the project, only when the call names
    /// a path outside it), `secret`, `clipboard`; `-` for `whole`.
    pub kind: String,
    /// Where in the recorded call: `answer.ok`, `args.value`, `args.edits.*.edits.*.newText`.
    pub parts: Vec<String>,
}

const CLASSES: [&str; 3] = ["whole", "marked", "withheld"];
const KINDS: [&str; 3] = ["outside", "secret", "clipboard"];

/// `classes.txt`: a line per function, `<interface>.<function> <class> <kind> <part>…`; `#` starts a comment.
pub fn read_classes(text: &str) -> Result<BTreeMap<String, Class>, String> {
    let mut classes = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = format!("classes.txt:{}", index + 1);
        let mut words = line.split_whitespace();
        let function = words.next().unwrap_or_default().to_owned();
        let class = words.next().ok_or_else(|| format!("{at}: {function} has no class"))?.to_owned();
        if !CLASSES.contains(&class.as_str()) {
            return Err(format!("{at}: {function}: the class is one of {CLASSES:?}, not {class}"));
        }
        let (kind, parts) = match class.as_str() {
            "whole" => ("-".to_owned(), Vec::new()),
            _ => {
                let kind = words.next().ok_or_else(|| format!("{at}: {function}: {class} needs a kind"))?;
                if !KINDS.contains(&kind) {
                    return Err(format!("{at}: {function}: the kind is one of {KINDS:?}, not {kind}"));
                }
                let parts: Vec<String> = words.by_ref().map(str::to_owned).collect();
                if parts.is_empty() {
                    return Err(format!("{at}: {function}: {class} names the parts it keeps out"));
                }
                (kind.to_owned(), parts)
            }
        };
        if words.next().is_some() {
            return Err(format!("{at}: {function}: a whole function names nothing more"));
        }
        if classes.insert(function.clone(), Class { class, kind, parts }).is_some() {
            return Err(format!("{at}: {function} twice"));
        }
    }
    Ok(classes)
}

/// The world `plugin` of the contract, as the generator of the product sees it.
struct World<'a> {
    resolve: &'a Resolve,
    imports: Vec<InterfaceId>,
    exports: Vec<InterfaceId>,
}

impl<'a> World<'a> {
    fn new(resolve: &'a Resolve, package: PackageId) -> Self {
        let id = resolve.packages[package].worlds["plugin"];
        let world = &resolve.worlds[id];
        let interfaces = |items: &wit_parser::IndexMap<_, WorldItem>| {
            let ids = items.values().filter_map(|item| match item {
                WorldItem::Interface { id, .. } => Some(*id),
                _ => None,
            });
            ids.collect::<Vec<_>>()
        };
        Self {
            resolve,
            imports: interfaces(&world.imports),
            exports: interfaces(&world.exports),
        }
    }

    fn name(&self, id: InterfaceId) -> &'a str {
        self.resolve.interfaces[id].name.as_deref().expect("a named interface")
    }

    fn functions(&self, id: InterfaceId) -> Vec<(&'a str, &'a Function, bool)> {
        let functions = self.resolve.interfaces[id].functions.iter().map(|(name, function)| {
            let is_async = match function.kind {
                FunctionKind::Freestanding => false,
                FunctionKind::AsyncFreestanding => true,
                _ => panic!("{name}: the contract has plain functions only"),
            };
            (name.as_str(), function, is_async)
        });
        functions.collect()
    }

    /// The records, variants and enums of the imported interfaces, each once, where it is defined.
    fn types(&self) -> Vec<(InterfaceId, &'a str, TypeId)> {
        let mut types = Vec::new();
        for &interface in &self.imports {
            for (name, &id) in &self.resolve.interfaces[interface].types {
                let def = &self.resolve.types[id];
                let defined = matches!(def.kind, TypeDefKind::Record(_) | TypeDefKind::Variant(_) | TypeDefKind::Enum(_));
                if def.name.is_some() && defined {
                    types.push((interface, name.as_str(), id));
                }
            }
        }
        types
    }

    fn original(&self, mut id: TypeId) -> TypeId {
        while let TypeDefKind::Type(Type::Id(next)) = &self.resolve.types[id].kind {
            id = *next;
        }
        id
    }

    fn owner(&self, id: TypeId) -> (InterfaceId, &'a str) {
        let id = self.original(id);
        let def = &self.resolve.types[id];
        let TypeOwner::Interface(owner) = def.owner else {
            panic!("a type of the contract belongs to an interface");
        };
        (owner, def.name.as_deref().expect("a named type"))
    }

    /// A Rust type of `webcyclone-plugin-api`.
    fn rust(&self, ty: &Type) -> String {
        match ty {
            Type::Bool => "bool".into(),
            Type::U8 => "u8".into(),
            Type::U16 => "u16".into(),
            Type::U32 => "u32".into(),
            Type::U64 => "u64".into(),
            Type::S8 => "i8".into(),
            Type::S16 => "i16".into(),
            Type::S32 => "i32".into(),
            Type::S64 => "i64".into(),
            Type::F32 => "f32".into(),
            Type::F64 => "f64".into(),
            Type::Char => "char".into(),
            Type::String => "String".into(),
            Type::ErrorContext => panic!("error-context is not in the contract"),
            Type::Id(id) => {
                let id = self.original(*id);
                match &self.resolve.types[id].kind {
                    TypeDefKind::Option(inner) => format!("Option<{}>", self.rust(inner)),
                    TypeDefKind::List(inner) => format!("Vec<{}>", self.rust(inner)),
                    TypeDefKind::Result(result) => {
                        let part = |ty: &Option<Type>| ty.as_ref().map_or("()".into(), |ty| self.rust(ty));
                        format!("Result<{}, {}>", part(&result.ok), part(&result.err))
                    }
                    _ => {
                        let (interface, name) = self.owner(id);
                        format!("api::{}::{}", snake(self.name(interface)), camel(name))
                    }
                }
            }
        }
    }

    fn result(&self, function: &Function) -> String {
        function.result.as_ref().map_or("()".to_owned(), |ty| self.rust(ty))
    }
}

/// `tool-windows` to `ToolWindows`.
fn camel(name: &str) -> String {
    let mut camel = String::new();
    for word in name.split('-') {
        let mut chars = word.chars();
        camel.extend(chars.next().map(|first| first.to_ascii_uppercase()));
        camel.push_str(chars.as_str());
    }
    camel
}

/// `tool-windows` to `toolWindows`: the names of the TypeScript of the SDK, which a recording keeps.
fn lower_camel(name: &str) -> String {
    let camel = camel(name);
    let mut chars = camel.chars();
    chars.next().map(|first| first.to_ascii_lowercase()).into_iter().chain(chars).collect()
}

fn snake(name: &str) -> String {
    name.replace('-', "_")
}

/// Every function of the world: `<interface>.<function>`, whether it is a handler, whether it is `async`.
fn all_functions<'a>(world: &World<'a>) -> Vec<(String, InterfaceId, &'a str, &'a Function, bool, bool)> {
    let mut all = Vec::new();
    for (interfaces, handler) in [(&world.imports, false), (&world.exports, true)] {
        for &interface in interfaces {
            for (name, function, is_async) in world.functions(interface) {
                all.push((format!("{}.{name}", world.name(interface)), interface, name, function, is_async, handler));
            }
        }
    }
    all
}

/// Every function of the WIT files has a class, and every class names a function: else the list of both.
pub fn check_classes(wit: &Path, classes: &str) -> Result<usize, String> {
    let (resolve, package) = read(wit)?;
    let world = World::new(&resolve, package);
    let classes = read_classes(classes)?;
    check(&world, &classes)
}

fn check(world: &World<'_>, classes: &BTreeMap<String, Class>) -> Result<usize, String> {
    let functions: Vec<String> = all_functions(world).into_iter().map(|(name, ..)| name).collect();
    let unclassified: Vec<&String> = functions.iter().filter(|name| !classes.contains_key(*name)).collect();
    let unknown: Vec<&String> = classes.keys().filter(|name| !functions.contains(name)).collect();
    if unclassified.is_empty() && unknown.is_empty() {
        return Ok(functions.len());
    }
    let mut problem = String::new();
    if !unclassified.is_empty() {
        let _ = write!(
            problem,
            "AG-10: functions of the contract without a class in classes.txt: {unclassified:?}; add a line \
             `<function> whole`, or `marked`/`withheld` with a kind and the parts it keeps out of a recording. "
        );
    }
    if !unknown.is_empty() {
        let _ = write!(problem, "classes.txt names functions the contract does not have: {unknown:?}");
    }
    Err(problem)
}

fn read(wit: &Path) -> Result<(Resolve, PackageId), String> {
    let mut resolve = Resolve::default();
    let (package, _) = resolve.push_dir(wit).map_err(|error| format!("{}: {error:#}", wit.display()))?;
    Ok((resolve, package))
}

/// The source of `recorder.rs`.
pub fn generate(wit: &Path, classes: &str) -> Result<String, String> {
    let (resolve, package) = read(wit)?;
    let world = World::new(&resolve, package);
    let classes = read_classes(classes)?;
    check(&world, &classes)?;
    let version = resolve.packages[package].name.version.as_ref().map(ToString::to_string).unwrap_or_default();
    let mut source = String::new();
    writeln!(source, "// Generated by build.rs from crates/plugin_api/wit and classes.txt. Do not edit.").unwrap();
    writeln!(source, "/// The version of the contract the recorder was generated from.").unwrap();
    writeln!(source, "pub const API_VERSION: &str = \"{version}\";").unwrap();
    for (interface, name, id) in world.types() {
        write_json(&world, interface, name, id, &mut source);
    }
    write_table(&world, &classes, &mut source);
    write_recording_services(&world, &mut source);
    write_recording_handlers(&world, &mut source);
    write_replaying_services(&world, &mut source);
    write_dispatch(&world, &mut source);
    write_exercise(&world, &mut source);
    Ok(source)
}

/// For the test of AG-9: a call of every service and of every handler with empty arguments, and handlers that
/// answer every call with an empty value.
fn write_exercise(world: &World<'_>, source: &mut String) {
    writeln!(source, "/// Calls every service of `host` once, with empty arguments.").unwrap();
    writeln!(source, "pub fn every_service(host: &api::Host) -> api::BoxFuture<'_, ()> {{ Box::pin(async move {{").unwrap();
    for interface in services(world) {
        let module = snake(world.name(interface));
        for (name, function, is_async) in world.functions(interface) {
            let zeros: Vec<&str> = function.params.iter().map(|_| "Json::zero()").collect();
            let wait = if is_async { ".await" } else { "" };
            writeln!(source, "let _ = host.{module}.{}({}){wait};", snake(name), zeros.join(", ")).unwrap();
        }
    }
    writeln!(source, "}}) }}\n").unwrap();
    writeln!(source, "/// Calls every handler of `handlers` once, with empty arguments.").unwrap();
    writeln!(source, "pub fn every_handler(handlers: &api::Handlers) -> api::BoxFuture<'_, ()> {{ Box::pin(async move {{").unwrap();
    for &interface in &world.exports {
        let module = snake(world.name(interface));
        writeln!(source, "if let Some(handler) = &handlers.{module} {{").unwrap();
        for (name, function, _) in world.functions(interface) {
            let zeros: Vec<&str> = function.params.iter().map(|_| "Json::zero()").collect();
            writeln!(source, "let _ = handler.{}({}).await;", snake(name), zeros.join(", ")).unwrap();
        }
        writeln!(source, "}}").unwrap();
    }
    writeln!(source, "}}) }}\n").unwrap();
    writeln!(source, "/// Handlers that answer every call with an empty value.").unwrap();
    writeln!(source, "pub struct ZeroHandlers;").unwrap();
    for &interface in &world.exports {
        let module = snake(world.name(interface));
        let trait_name = camel(world.name(interface));
        writeln!(source, "impl api::{module}::{trait_name} for ZeroHandlers {{").unwrap();
        for (name, function, _) in world.functions(interface) {
            let (params, _, _) = signature(world, function);
            let result = world.result(function);
            writeln!(source, "fn {}(&self{params}) -> api::BoxFuture<'_, {result}> {{ Box::pin(std::future::ready(Json::zero())) }}", snake(name)).unwrap();
        }
        writeln!(source, "}}").unwrap();
    }
    writeln!(source, "pub fn zero_handlers() -> api::Handlers {{ api::Handlers {{").unwrap();
    for &interface in &world.exports {
        writeln!(source, "{}: Some(Arc::new(ZeroHandlers)),", snake(world.name(interface))).unwrap();
    }
    writeln!(source, "}} }}").unwrap();
}

fn write_json(world: &World<'_>, interface: InterfaceId, name: &str, id: TypeId, source: &mut String) {
    let path = format!("api::{}::{}", snake(world.name(interface)), camel(name));
    let is_api_error = world.name(interface) == "errors" && name == "api-error";
    writeln!(source, "impl Json for {path} {{").unwrap();
    match &world.resolve.types[id].kind {
        TypeDefKind::Record(record) => {
            writeln!(source, "fn to_json(&self) -> Value {{ let mut map = Map::new();").unwrap();
            for field in &record.fields {
                writeln!(source, "put(&mut map, \"{}\", self.{}.to_json());", lower_camel(&field.name), snake(&field.name)).unwrap();
            }
            writeln!(source, "Value::Object(map) }}").unwrap();
            writeln!(source, "fn from_json(value: &Value, at: &str) -> Result<Self, String> {{ let map = object(value, at)?; Ok(Self {{").unwrap();
            for field in &record.fields {
                writeln!(source, "{}: field(map, \"{}\", at)?,", snake(&field.name), lower_camel(&field.name)).unwrap();
            }
            writeln!(source, "}}) }}").unwrap();
            if is_api_error {
                // The answer of a function that the recording does not have.
                writeln!(
                    source,
                    "fn zero() -> Self {{ api::errors::ApiError::new(\"replay.not-recorded\", \"the recording\", \
                     \"the recording has no answer to this call\", \"a call the recording has\", \
                     \"record the plugin again, or add the call with its answer to the recording\") }}"
                )
                .unwrap();
            } else {
                writeln!(source, "fn zero() -> Self {{ Self {{").unwrap();
                for field in &record.fields {
                    writeln!(source, "{}: Json::zero(),", snake(&field.name)).unwrap();
                }
                writeln!(source, "}} }}").unwrap();
            }
        }
        TypeDefKind::Variant(variant) => {
            writeln!(source, "fn to_json(&self) -> Value {{ match self {{").unwrap();
            for case in &variant.cases {
                match case.ty {
                    Some(_) => writeln!(source, "Self::{}(value) => tagged(\"{}\", Some(value.to_json())),", camel(&case.name), case.name),
                    None => writeln!(source, "Self::{} => tagged(\"{}\", None),", camel(&case.name), case.name),
                }
                .unwrap();
            }
            writeln!(source, "}} }}").unwrap();
            writeln!(source, "fn from_json(value: &Value, at: &str) -> Result<Self, String> {{ let (tag, val) = variant(value, at)?; match tag {{").unwrap();
            for case in &variant.cases {
                match case.ty {
                    Some(_) => writeln!(
                        source,
                        "\"{}\" => Ok(Self::{}(Json::from_json(val, &format!(\"{{at}}.val\"))?)),",
                        case.name,
                        camel(&case.name)
                    ),
                    None => writeln!(source, "\"{}\" => Ok(Self::{}),", case.name, camel(&case.name)),
                }
                .unwrap();
            }
            writeln!(source, "other => Err(format!(\"{{at}}.tag: {name} has no case {{other}}\")), }} }}").unwrap();
            let first = &variant.cases[0];
            match first.ty {
                Some(_) => writeln!(source, "fn zero() -> Self {{ Self::{}(Json::zero()) }}", camel(&first.name)),
                None => writeln!(source, "fn zero() -> Self {{ Self::{} }}", camel(&first.name)),
            }
            .unwrap();
        }
        TypeDefKind::Enum(cases) => {
            writeln!(source, "fn to_json(&self) -> Value {{ Value::String(match self {{").unwrap();
            for case in &cases.cases {
                writeln!(source, "Self::{} => \"{}\",", camel(&case.name), case.name).unwrap();
            }
            writeln!(source, "}}.to_owned()) }}").unwrap();
            writeln!(source, "fn from_json(value: &Value, at: &str) -> Result<Self, String> {{ match value.as_str() {{").unwrap();
            for case in &cases.cases {
                writeln!(source, "Some(\"{}\") => Ok(Self::{}),", case.name, camel(&case.name)).unwrap();
            }
            writeln!(source, "_ => Err(format!(\"{{at}}: expected a case of {name}\")), }} }}").unwrap();
            writeln!(source, "fn zero() -> Self {{ Self::{} }}", camel(&cases.cases[0].name)).unwrap();
        }
        _ => unreachable!("types() gives records, variants and enums"),
    }
    writeln!(source, "}}\n").unwrap();
}

fn write_table(world: &World<'_>, classes: &BTreeMap<String, Class>, source: &mut String) {
    writeln!(source, "/// Every function of the contract with its class of AG-10 (`classes.txt`).").unwrap();
    writeln!(source, "pub const FUNCTIONS: &[Function] = &[").unwrap();
    for (name, _, _, function, is_async, handler) in all_functions(world) {
        let class = &classes[&name];
        let parts: Vec<String> = class.parts.iter().map(|part| format!("{part:?}")).collect();
        let params: Vec<String> = function.params.iter().map(|param| format!("{:?}", lower_camel(&param.name))).collect();
        writeln!(
            source,
            "Function {{ name: {name:?}, handler: {handler}, is_async: {is_async}, params: &[{}], class: {:?}, kind: {:?}, parts: &[{}] }},",
            params.join(", "),
            class.class,
            class.kind,
            parts.join(", ")
        )
        .unwrap();
    }
    writeln!(source, "];\n").unwrap();
}

/// `name: Type` of each parameter, and `("name", name.to_json())` for the recording.
fn signature(world: &World<'_>, function: &Function) -> (String, String, String) {
    let params: String = function
        .params
        .iter()
        .map(|param| format!(", p_{}: {}", snake(&param.name), world.rust(&param.ty)))
        .collect();
    let args: Vec<String> = function
        .params
        .iter()
        .map(|param| format!("(\"{}\", p_{}.to_json())", lower_camel(&param.name), snake(&param.name)))
        .collect();
    let names: Vec<String> = function.params.iter().map(|param| format!("p_{}", snake(&param.name))).collect();
    (params, format!("vec![{}]", args.join(", ")), names.join(", "))
}

fn services(world: &World<'_>) -> Vec<InterfaceId> {
    world.imports.iter().copied().filter(|&interface| !world.functions(interface).is_empty()).collect()
}

fn write_recording_services(world: &World<'_>, source: &mut String) {
    for interface in services(world) {
        let iface = world.name(interface);
        let module = snake(iface);
        let trait_name = camel(iface);
        writeln!(source, "struct Recording{trait_name} {{ inner: Arc<dyn api::{module}::{trait_name}>, tap: Arc<dyn Tap> }}").unwrap();
        writeln!(source, "impl api::{module}::{trait_name} for Recording{trait_name} {{").unwrap();
        for (name, function, is_async) in world.functions(interface) {
            let (params, args, names) = signature(world, function);
            let result = world.result(function);
            let full = format!("{iface}.{name}");
            if is_async {
                writeln!(source, "fn {}(&self{params}) -> api::BoxFuture<'_, {result}> {{", snake(name)).unwrap();
                writeln!(source, "let host = self.tap.host_begin({full:?}, &|| {args});").unwrap();
                writeln!(source, "let future = self.inner.{}({names});", snake(name)).unwrap();
                writeln!(
                    source,
                    "Box::pin(async move {{ let answer = future.await; if let Some(host) = host {{ self.tap.host_end(host, answer.to_json()); }} answer }}) }}"
                )
                .unwrap();
            } else {
                writeln!(source, "fn {}(&self{params}) -> {result} {{", snake(name)).unwrap();
                writeln!(source, "let host = self.tap.host_begin({full:?}, &|| {args});").unwrap();
                writeln!(source, "let answer = self.inner.{}({names});", snake(name)).unwrap();
                writeln!(source, "if let Some(host) = host {{ self.tap.host_end(host, answer.to_json()); }} answer }}").unwrap();
            }
        }
        writeln!(source, "}}\n").unwrap();
    }
    writeln!(source, "/// The services of a plugin with every call recorded.").unwrap();
    writeln!(source, "pub fn recording_host(host: api::Host, tap: Arc<dyn Tap>) -> api::Host {{ api::Host {{").unwrap();
    for interface in services(world) {
        let module = snake(world.name(interface));
        writeln!(source, "{module}: Arc::new(Recording{} {{ inner: host.{module}, tap: tap.clone() }}),", camel(world.name(interface))).unwrap();
    }
    writeln!(source, "}} }}\n").unwrap();
}

fn write_recording_handlers(world: &World<'_>, source: &mut String) {
    for &interface in &world.exports {
        let iface = world.name(interface);
        let module = snake(iface);
        let trait_name = camel(iface);
        writeln!(source, "struct Recording{trait_name} {{ inner: Arc<dyn api::{module}::{trait_name}>, tap: Arc<dyn Tap> }}").unwrap();
        writeln!(source, "impl api::{module}::{trait_name} for Recording{trait_name} {{").unwrap();
        for (name, function, _) in world.functions(interface) {
            let (params, args, names) = signature(world, function);
            let result = world.result(function);
            let full = format!("{iface}.{name}");
            writeln!(source, "fn {}(&self{params}) -> api::BoxFuture<'_, {result}> {{", snake(name)).unwrap();
            writeln!(source, "let mut call = Calling::new(self.tap.clone(), {full:?}, {args});").unwrap();
            writeln!(source, "let future = self.inner.{}({names});", snake(name)).unwrap();
            writeln!(source, "Box::pin(async move {{ let answer = future.await; call.end(answer.to_json()); answer }}) }}").unwrap();
        }
        writeln!(source, "}}\n").unwrap();
    }
    writeln!(source, "/// The handlers of a plugin with every call recorded.").unwrap();
    writeln!(source, "pub fn recording_handlers(handlers: api::Handlers, tap: Arc<dyn Tap>) -> api::Handlers {{ api::Handlers {{").unwrap();
    for &interface in &world.exports {
        let module = snake(world.name(interface));
        let trait_name = camel(world.name(interface));
        writeln!(
            source,
            "{module}: handlers.{module}.map(|inner| Arc::new(Recording{trait_name} {{ inner, tap: tap.clone() }}) as Arc<dyn api::{module}::{trait_name}>),"
        )
        .unwrap();
    }
    writeln!(source, "}} }}\n").unwrap();
}

fn write_replaying_services(world: &World<'_>, source: &mut String) {
    for interface in services(world) {
        let iface = world.name(interface);
        let module = snake(iface);
        let trait_name = camel(iface);
        writeln!(source, "struct Replaying{trait_name}(Arc<dyn Answers>);").unwrap();
        writeln!(source, "impl api::{module}::{trait_name} for Replaying{trait_name} {{").unwrap();
        for (name, function, is_async) in world.functions(interface) {
            let (params, args, _) = signature(world, function);
            let result = world.result(function);
            let full = format!("{iface}.{name}");
            let answer = format!("answer::<{result}>(&*self.0, {full:?}, self.0.host({full:?}, &|| {args}))");
            if is_async {
                writeln!(
                    source,
                    "fn {}(&self{params}) -> api::BoxFuture<'_, {result}> {{ Box::pin(std::future::ready({answer})) }}",
                    snake(name)
                )
                .unwrap();
            } else {
                writeln!(source, "fn {}(&self{params}) -> {result} {{ {answer} }}", snake(name)).unwrap();
            }
        }
        writeln!(source, "}}\n").unwrap();
    }
    writeln!(source, "/// Services that answer from a recording: no service of the core is called (AG-11).").unwrap();
    writeln!(source, "pub fn replaying_host(answers: Arc<dyn Answers>) -> api::Host {{ api::Host {{").unwrap();
    for interface in services(world) {
        let module = snake(world.name(interface));
        writeln!(source, "{module}: Arc::new(Replaying{}(answers.clone())),", camel(world.name(interface))).unwrap();
    }
    writeln!(source, "}} }}\n").unwrap();
}

fn write_dispatch(world: &World<'_>, source: &mut String) {
    writeln!(source, "/// Calls the handler `function` with the arguments of a recording; the answer as JSON.").unwrap();
    writeln!(
        source,
        "pub fn dispatch<'a>(handlers: &'a api::Handlers, function: &str, args: &Value) -> Result<api::BoxFuture<'a, Value>, String> {{"
    )
    .unwrap();
    writeln!(source, "let at = \"args\"; let map = object(args, at)?; let _ = map; match function {{").unwrap();
    for &interface in &world.exports {
        let iface = world.name(interface);
        let module = snake(iface);
        for (name, function, _) in world.functions(interface) {
            writeln!(source, "\"{iface}.{name}\" => {{").unwrap();
            writeln!(source, "let handler = handlers.{module}.as_ref().ok_or(\"the plugin has no handler {iface}\")?;").unwrap();
            for param in &function.params {
                writeln!(
                    source,
                    "let p_{}: {} = field(map, \"{}\", at)?;",
                    snake(&param.name),
                    world.rust(&param.ty),
                    lower_camel(&param.name)
                )
                .unwrap();
            }
            let names: Vec<String> = function.params.iter().map(|param| format!("p_{}", snake(&param.name))).collect();
            writeln!(source, "let future = handler.{}({});", snake(name), names.join(", ")).unwrap();
            writeln!(source, "Ok(Box::pin(async move {{ future.await.to_json() }})) }}").unwrap();
        }
    }
    writeln!(source, "other => Err(format!(\"{{other}}: not a handler of the contract\")), }} }}").unwrap();
}
