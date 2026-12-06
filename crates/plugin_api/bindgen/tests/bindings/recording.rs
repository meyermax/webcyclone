//! WIT to the recording of the calls of a plugin (AG-9, AG-10, docs/decisions/0095):
//! `crates/plugin_host/src/recording/generated.rs`.
//!
//! - every value of the contract as JSON, both ways, the way `webcyclone.d.ts` shows it: a record is an object with
//!   its fields in lowerCamelCase and without the ones that are `none`, a variant is `{ "tag", "val" }`, an enum is
//!   the name of its case;
//! - [`FUNCTIONS`]: every function of the world with what a recording keeps of it, from
//!   `crates/plugin_api/recording-classes.txt`. A function without a class, or a class of a function the world does
//!   not have, stops the generation with the names: a new function of the contract is never recorded without a
//!   decision about what of it may be kept;
//! - for a replay (AG-11, docs/decisions/0098): the check that the arguments and the answers of a recording are values
//!   of the types of their functions, every handler called with the arguments of a recording, and an empty value of
//!   every type — what a call the recording does not have gets;
//! - for the tests of the host, which call every function: every handler called with empty values, and the
//!   JavaScript of a plugin that calls every service.
//!
//! The recording itself is written into each function of the bridge by the loop that writes its check
//! (`bridge.rs`).

use std::{collections::BTreeMap, fmt::Write as _, path::Path};

use wit_parser::{Function, InterfaceId, Type, TypeDefKind, TypeId};

use crate::{
    generator::{camel, format, snake},
    world::{World, lower_camel, original},
};

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` and `crates/plugin_api/recording-classes.txt` (AR-2) by
//! `crates/plugin_api/bindgen/tests/bindings/recording.rs`. Do not edit: change them and run
//! `sh scripts/update-plugin-api.sh`.
//!
//! The values of the contract as a recording keeps them, both ways, and every function with what a recording keeps
//! of it (AG-9, AG-10).

use serde_json::{Map, Value as Json};
use webcyclone_plugin_api as api;

use super::{
    functions::{Class, Function, Kind},
    json::{FromJson, ToJson, field, object, put, tagged, variant},
};
";

/// What a recording keeps of a function (AG-10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Class {
    /// `whole`, `marked` or `withheld`.
    pub class: String,
    /// `outside`, `secret`, `clipboard`, `typed`; none for `whole`.
    pub kind: Option<String>,
    /// Where in the recorded call: `answer.ok`, `args.value`.
    pub parts: Vec<String>,
}

const CLASSES: [&str; 3] = ["whole", "marked", "withheld"];
const KINDS: [&str; 4] = ["outside", "secret", "clipboard", "typed"];

/// The file of the classes, next to the WIT files.
pub fn classes_file(plugin_api: &Path) -> String {
    let path = plugin_api.join("recording-classes.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// `recording-classes.txt`: a line per function, `<interface>.<function> <class> [<kind> <part>…]`; `#` starts a
/// comment.
pub fn read_classes(text: &str) -> Result<BTreeMap<String, Class>, String> {
    let mut classes = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = format!("recording-classes.txt:{}", index + 1);
        let mut words = line.split_whitespace();
        let function = words.next().unwrap_or_default().to_owned();
        let class = words
            .next()
            .ok_or_else(|| format!("{at}: {function} has no class"))?
            .to_owned();
        if !CLASSES.contains(&class.as_str()) {
            return Err(format!(
                "{at}: {function}: the class is one of {CLASSES:?}, not {class}"
            ));
        }
        let (kind, parts) = match class.as_str() {
            "whole" => (None, Vec::new()),
            _ => {
                let kind = words
                    .next()
                    .ok_or_else(|| format!("{at}: {function}: {class} needs a kind"))?;
                if !KINDS.contains(&kind) {
                    return Err(format!(
                        "{at}: {function}: the kind is one of {KINDS:?}, not {kind}"
                    ));
                }
                let parts: Vec<String> = words.by_ref().map(str::to_owned).collect();
                if parts.is_empty() {
                    return Err(format!(
                        "{at}: {function}: {class} names the parts it keeps out"
                    ));
                }
                if let Some(part) = parts
                    .iter()
                    .find(|part| !part.starts_with("args.") && !part.starts_with("answer"))
                {
                    return Err(format!(
                        "{at}: {function}: a part starts with args. or answer, not {part}"
                    ));
                }
                (Some(kind.to_owned()), parts)
            }
        };
        if words.next().is_some() {
            return Err(format!(
                "{at}: {function}: a whole function names nothing more"
            ));
        }
        if classes
            .insert(function.clone(), Class { class, kind, parts })
            .is_some()
        {
            return Err(format!("{at}: {function} twice"));
        }
    }
    Ok(classes)
}

/// Every function of the world: `<interface>.<function>`, its interface, the function, whether it is `async` and
/// whether it is a handler.
fn all_functions<'a>(world: &World<'a>) -> Vec<(String, InterfaceId, &'a Function, bool, bool)> {
    let mut all = Vec::new();
    for (interfaces, handler) in [(&world.imports, false), (&world.exports, true)] {
        for &interface in interfaces {
            for (name, function, is_async) in world.functions(interface) {
                let full = format!("{}.{name}", world.name(interface));
                all.push((full, interface, function, is_async, handler));
            }
        }
    }
    all
}

/// Every function has a class and every class names a function; else the names of both, and what to do.
pub fn check(world: &World, classes: &BTreeMap<String, Class>) -> Result<usize, String> {
    let functions: Vec<String> = all_functions(world)
        .into_iter()
        .map(|(name, ..)| name)
        .collect();
    let unclassified: Vec<&String> = functions
        .iter()
        .filter(|name| !classes.contains_key(*name))
        .collect();
    let unknown: Vec<&String> = classes
        .keys()
        .filter(|name| !functions.contains(name))
        .collect();
    if unclassified.is_empty() && unknown.is_empty() {
        return Ok(functions.len());
    }
    let mut problem = String::new();
    if !unclassified.is_empty() {
        let _ = write!(
            problem,
            "AG-10: functions of the contract without a class in crates/plugin_api/recording-classes.txt: \
             {unclassified:?}; add a line `<function> whole`, or `marked`/`withheld` with a kind and the parts a \
             recording must not keep. "
        );
    }
    if !unknown.is_empty() {
        let _ = write!(
            problem,
            "crates/plugin_api/recording-classes.txt names functions the contract does not have: {unknown:?}"
        );
    }
    Err(problem)
}

/// The source of `generated.rs` of the recording, formatted.
pub fn generate(world: &World, classes: &str) -> Result<String, String> {
    let classes = read_classes(classes)?;
    check(world, &classes)?;
    let mut source = HEADER.to_owned();
    for (interface, name, id) in world.types() {
        write_to_json(world, interface, name, id, &mut source);
        write_from_json(world, interface, name, id, &mut source);
        write_zero(world, interface, id, &mut source);
    }
    write_functions(world, &classes, &mut source);
    write_read_back(world, &mut source);
    write_check(world, &mut source);
    write_dispatch(world, &mut source);
    write_every_handler(world, &mut source);
    write_every_service(world, &mut source);
    Ok(format(&source))
}

fn path(world: &World, interface: InterfaceId, name: &str) -> String {
    format!("api::{}::{}", snake(world.name(interface)), camel(name))
}

fn write_to_json(
    world: &World,
    interface: InterfaceId,
    name: &str,
    id: TypeId,
    source: &mut String,
) {
    let path = path(world, interface, name);
    writeln!(
        source,
        "impl ToJson for {path} {{\nfn to_json(&self) -> Json {{"
    )
    .unwrap();
    match &world.resolve.types[id].kind {
        TypeDefKind::Record(record) => {
            writeln!(source, "let mut map = Map::new();").unwrap();
            for field in &record.fields {
                writeln!(
                    source,
                    "put(&mut map, \"{}\", self.{}.to_json());",
                    lower_camel(&field.name),
                    snake(&field.name)
                )
                .unwrap();
            }
            writeln!(source, "Json::Object(map)").unwrap();
        }
        TypeDefKind::Variant(variant) => {
            writeln!(source, "match self {{").unwrap();
            for case in &variant.cases {
                match case.ty {
                    Some(_) => writeln!(
                        source,
                        "Self::{}(value) => tagged(\"{}\", Some(value.to_json())),",
                        camel(&case.name),
                        case.name
                    ),
                    None => writeln!(
                        source,
                        "Self::{} => tagged(\"{}\", None),",
                        camel(&case.name),
                        case.name
                    ),
                }
                .unwrap();
            }
            writeln!(source, "}}").unwrap();
        }
        TypeDefKind::Enum(cases) => {
            writeln!(source, "Json::String(match self {{").unwrap();
            for case in &cases.cases {
                writeln!(source, "Self::{} => \"{}\",", camel(&case.name), case.name).unwrap();
            }
            writeln!(source, "}}.to_owned())").unwrap();
        }
        _ => unreachable!("World::types gives records, variants and enums"),
    }
    writeln!(source, "}}\n}}\n").unwrap();
}

fn write_from_json(
    world: &World,
    interface: InterfaceId,
    name: &str,
    id: TypeId,
    source: &mut String,
) {
    let path = path(world, interface, name);
    writeln!(
        source,
        "impl FromJson for {path} {{\nfn from_json(value: &Json, at: &str) -> Result<Self, String> {{"
    )
    .unwrap();
    match &world.resolve.types[id].kind {
        TypeDefKind::Record(record) => {
            writeln!(source, "let map = object(value, at)?;\nOk(Self {{").unwrap();
            for field in &record.fields {
                writeln!(
                    source,
                    "{}: field(map, \"{}\", at)?,",
                    snake(&field.name),
                    lower_camel(&field.name)
                )
                .unwrap();
            }
            writeln!(source, "}})").unwrap();
        }
        TypeDefKind::Variant(variant) => {
            writeln!(
                source,
                "let (tag, val) = variant(value, at)?;\nmatch tag {{"
            )
            .unwrap();
            for case in &variant.cases {
                match case.ty {
                    Some(_) => writeln!(
                        source,
                        "\"{}\" => Ok(Self::{}(FromJson::from_json(val, &format!(\"{{at}}.val\"))?)),",
                        case.name,
                        camel(&case.name)
                    ),
                    None => writeln!(source, "\"{}\" => Ok(Self::{}),", case.name, camel(&case.name)),
                }
                .unwrap();
            }
            writeln!(
                source,
                "other => Err(format!(\"{{at}}.tag: {name} has no case `{{other}}`\")),\n}}"
            )
            .unwrap();
        }
        TypeDefKind::Enum(cases) => {
            writeln!(source, "match value.as_str() {{").unwrap();
            for case in &cases.cases {
                writeln!(
                    source,
                    "Some(\"{}\") => Ok(Self::{}),",
                    case.name,
                    camel(&case.name)
                )
                .unwrap();
            }
            let names: Vec<&str> = cases.cases.iter().map(|case| case.name.as_str()).collect();
            writeln!(
                source,
                "_ => Err(format!(\"{{at}}: expected one of {}\")),\n}}",
                names.join(", ")
            )
            .unwrap();
        }
        _ => unreachable!("World::types gives records, variants and enums"),
    }
    writeln!(source, "}}\n}}\n").unwrap();
}

/// An empty value of the type: what a replay gives the plugin for a call the recording does not have, and what the
/// tests that call every function give.
fn write_zero(world: &World, interface: InterfaceId, id: TypeId, source: &mut String) {
    let def = &world.resolve.types[id];
    let name = def.name.as_deref().expect("a named type");
    let path = path(world, interface, name);
    writeln!(
        source,
        "impl super::json::Zero for {path} {{\nfn zero() -> Self {{"
    )
    .unwrap();
    match &def.kind {
        TypeDefKind::Record(record) => {
            writeln!(source, "Self {{").unwrap();
            for field in &record.fields {
                writeln!(source, "{}: super::json::Zero::zero(),", snake(&field.name)).unwrap();
            }
            writeln!(source, "}}").unwrap();
        }
        TypeDefKind::Variant(variant) => {
            let first = &variant.cases[0];
            match first.ty {
                Some(_) => writeln!(
                    source,
                    "Self::{}(super::json::Zero::zero())",
                    camel(&first.name)
                ),
                None => writeln!(source, "Self::{}", camel(&first.name)),
            }
            .unwrap();
        }
        TypeDefKind::Enum(cases) => {
            writeln!(source, "Self::{}", camel(&cases.cases[0].name)).unwrap()
        }
        _ => unreachable!("World::types gives records, variants and enums"),
    }
    writeln!(source, "}}\n}}\n").unwrap();
}

fn write_functions(world: &World, classes: &BTreeMap<String, Class>, source: &mut String) {
    writeln!(
        source,
        "/// Every function of the world, the services first, with what a recording keeps of it \
         (`crates/plugin_api/recording-classes.txt`)."
    )
    .unwrap();
    writeln!(source, "pub(crate) const FUNCTIONS: &[Function] = &[").unwrap();
    for (name, _, function, is_async, handler) in all_functions(world) {
        let Some(class) = classes.get(&name) else {
            panic!("AG-10: {name} has no class in crates/plugin_api/recording-classes.txt");
        };
        let params: Vec<String> = function
            .params
            .iter()
            .map(|param| format!("{:?}", lower_camel(&param.name)))
            .collect();
        let parts: Vec<String> = class.parts.iter().map(|part| format!("{part:?}")).collect();
        let kind = class.kind.as_ref().map_or("None".to_owned(), |kind| {
            format!("Some(Kind::{})", camel(kind))
        });
        writeln!(
            source,
            "Function {{ name: {name:?}, handler: {handler}, is_async: {is_async}, params: &[{}], class: Class::{}, \
             kind: {kind}, parts: &[{}] }},",
            params.join(", "),
            camel(&class.class),
            parts.join(", ")
        )
        .unwrap();
    }
    writeln!(source, "];\n").unwrap();
}

/// A Rust type of `webcyclone-plugin-api`.
fn rust_type(world: &World, ty: &Type) -> String {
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
            let id = original(world.resolve, *id);
            match &world.resolve.types[id].kind {
                TypeDefKind::Option(inner) => format!("Option<{}>", rust_type(world, inner)),
                TypeDefKind::List(inner) => format!("Vec<{}>", rust_type(world, inner)),
                TypeDefKind::Result(result) => {
                    let part = |ty: &Option<Type>| {
                        ty.as_ref().map_or("()".into(), |ty| rust_type(world, ty))
                    };
                    format!("Result<{}, {}>", part(&result.ok), part(&result.err))
                }
                _ => {
                    let (interface, name) = world.owner(id);
                    path(world, interface, name)
                }
            }
        }
    }
}

fn result_type(world: &World, function: &Function) -> String {
    function
        .result
        .as_ref()
        .map_or("()".to_owned(), |ty| rust_type(world, ty))
}

/// Reads the arguments and the answer of a recorded call into the types of its function and writes them again: a
/// value that is not one of its type is an error with its place.
fn write_read_back(world: &World, source: &mut String) {
    writeln!(
        source,
        "/// The arguments and the answer of a recorded call of `function` read into the types of the contract and \
         written again; an error says where a value is not one of its type."
    )
    .unwrap();
    writeln!(source, "#[cfg_attr(not(test), allow(dead_code))]").unwrap();
    writeln!(
        source,
        "pub(crate) fn read_back(function: &str, args: &Json, answer: &Json) -> Result<(Json, Json), String> {{"
    )
    .unwrap();
    writeln!(
        source,
        "let map = object(args, \"args\")?;\nmatch function {{"
    )
    .unwrap();
    for (name, _, function, _, _) in all_functions(world) {
        let mutable = if function.params.is_empty() {
            ""
        } else {
            "mut "
        };
        writeln!(source, "{name:?} => {{\nlet {mutable}args = Map::new();").unwrap();
        for param in &function.params {
            let key = lower_camel(&param.name);
            writeln!(
                source,
                "let value: {} = field(map, \"{key}\", \"args\")?;\nput(&mut args, \"{key}\", value.to_json());",
                rust_type(world, &param.ty)
            )
            .unwrap();
        }
        writeln!(
            source,
            "let answer: {} = FromJson::from_json(answer, \"answer\")?;\nOk((Json::Object(args), answer.to_json()))\n}}",
            result_type(world, function)
        )
        .unwrap();
    }
    writeln!(
        source,
        "other => Err(format!(\"{{other}}: not a function of the contract\")),\n}}\n}}\n"
    )
    .unwrap();
}

/// Whether the arguments and the answer of a recorded call of `function` are values of its types, before anything of
/// the recording runs: an error says where one is not.
fn write_check(world: &World, source: &mut String) {
    writeln!(
        source,
        "/// Whether `args` and `answer` of a recorded call of `function` are values of the types of the contract; an \
         error says where one is not. Without `answer`: the call has none (cancelled, unanswered)."
    )
    .unwrap();
    writeln!(
        source,
        "pub(crate) fn check_values(function: &str, args: &Json, answer: Option<&Json>) -> Result<(), String> {{"
    )
    .unwrap();
    writeln!(
        source,
        "let map = object(args, \"args\")?;\nmatch function {{"
    )
    .unwrap();
    for (name, _, function, _, _) in all_functions(world) {
        writeln!(source, "{name:?} => {{").unwrap();
        for param in &function.params {
            writeln!(
                source,
                "let _: {} = field(map, \"{}\", \"args\")?;",
                rust_type(world, &param.ty),
                lower_camel(&param.name)
            )
            .unwrap();
        }
        writeln!(
            source,
            "if let Some(answer) = answer {{ let _: {} = FromJson::from_json(answer, \"answer\")?; }}\nOk(())\n}}",
            result_type(world, function)
        )
        .unwrap();
    }
    writeln!(
        source,
        "other => Err(format!(\"{{other}}: not a function of the contract\")),\n}}\n}}\n"
    )
    .unwrap();
}

/// Calls a handler with the arguments of a recording: what a replay gives the plugin (AG-11).
fn write_dispatch(world: &World, source: &mut String) {
    writeln!(
        source,
        "/// Calls the handler `function` of `handlers` with the arguments of a recording; its answer as a recording \
         keeps it. An error says why it cannot be called: no such handler, arguments that are not of its types."
    )
    .unwrap();
    writeln!(
        source,
        "pub(crate) fn dispatch(handlers: &api::Handlers, function: &str, args: &Json) -> \
         Result<api::BoxFuture<'static, Json>, String> {{"
    )
    .unwrap();
    writeln!(
        source,
        "let map = object(args, \"args\")?;\nmatch function {{"
    )
    .unwrap();
    for &interface in &world.exports {
        let interface_name = world.name(interface);
        let module = snake(interface_name);
        for (name, function, _) in world.functions(interface) {
            writeln!(
                source,
                "\"{interface_name}.{name}\" => {{\nlet handler = handlers.{module}.clone().ok_or(\"the plugin has no \
                 handler {interface_name}\")?;"
            )
            .unwrap();
            let mut names = Vec::new();
            for param in &function.params {
                let param_name = format!("p_{}", snake(&param.name));
                writeln!(
                    source,
                    "let {param_name}: {} = field(map, \"{}\", \"args\")?;",
                    rust_type(world, &param.ty),
                    lower_camel(&param.name)
                )
                .unwrap();
                names.push(param_name);
            }
            writeln!(
                source,
                "Ok(Box::pin(async move {{ handler.{}({}).await.to_json() }}))\n}}",
                snake(name),
                names.join(", ")
            )
            .unwrap();
        }
    }
    writeln!(
        source,
        "other => Err(format!(\"{{other}}: not a handler of the contract\")),\n}}\n}}\n"
    )
    .unwrap();
}

/// For the test that every handler is recorded: each one called once with empty arguments.
fn write_every_handler(world: &World, source: &mut String) {
    writeln!(
        source,
        "/// Calls every handler of `handlers` once with empty arguments, in the order of [`FUNCTIONS`]."
    )
    .unwrap();
    writeln!(
        source,
        "#[cfg(test)]\npub(crate) async fn every_handler(handlers: &api::Handlers) {{\nuse super::json::Zero;"
    )
    .unwrap();
    for &interface in &world.exports {
        let module = snake(world.name(interface));
        writeln!(source, "if let Some(handler) = &handlers.{module} {{").unwrap();
        for (name, function, _) in world.functions(interface) {
            let zeros: Vec<&str> = function.params.iter().map(|_| "Zero::zero()").collect();
            writeln!(
                source,
                "let _ = handler.{}({}).await;",
                snake(name),
                zeros.join(", ")
            )
            .unwrap();
        }
        writeln!(source, "}}").unwrap();
    }
    writeln!(source, "}}\n").unwrap();
}

/// For the test that every service is recorded: a plugin whose command calls each one with empty arguments.
fn write_every_service(world: &World, source: &mut String) {
    let services: Vec<InterfaceId> = world
        .imports
        .iter()
        .copied()
        .filter(|&id| !world.interface(id).functions.is_empty())
        .collect();
    let mut js = String::new();
    let names: Vec<String> = services
        .iter()
        .map(|&id| lower_camel(world.name(id)))
        .collect();
    writeln!(
        js,
        "import {{ {} }} from \"webcyclone:plugin\";",
        names.join(", ")
    )
    .unwrap();
    writeln!(js, "const calls = [").unwrap();
    for &interface in &services {
        let object = lower_camel(world.name(interface));
        for (name, function, _) in world.functions(interface) {
            let zeros: Vec<String> = function
                .params
                .iter()
                .map(|param| js_zero(world, &param.ty))
                .collect();
            writeln!(
                js,
                "  () => {object}.{}({}),",
                lower_camel(name),
                zeros.join(", ")
            )
            .unwrap();
        }
    }
    writeln!(js, "];").unwrap();
    writeln!(
        js,
        "export default {{\n  commandHandler: {{\n    async run() {{\n      for (const call of calls) {{\n        \
         try {{ await call(); }} catch (error) {{}}\n      }}\n    }},\n  }},\n}};"
    )
    .unwrap();
    writeln!(
        source,
        "/// The JavaScript of a plugin whose command calls every service of the world once with empty arguments."
    )
    .unwrap();
    writeln!(
        source,
        "#[cfg(test)]\npub(crate) const EVERY_SERVICE: &str = r#\"{js}\"#;"
    )
    .unwrap();
}

/// An empty value of the type in JavaScript.
fn js_zero(world: &World, ty: &Type) -> String {
    match ty {
        Type::Bool => "false".into(),
        Type::String => "\"\"".into(),
        Type::Char => "\" \"".into(),
        Type::ErrorContext => panic!("error-context is not in the contract"),
        Type::Id(id) => {
            let id = original(world.resolve, *id);
            match &world.resolve.types[id].kind {
                TypeDefKind::Option(_) => "undefined".into(),
                TypeDefKind::List(Type::U8) => "new Uint8Array(0)".into(),
                TypeDefKind::List(_) => "[]".into(),
                TypeDefKind::Record(record) => {
                    let fields: Vec<String> = record
                        .fields
                        .iter()
                        .map(|field| {
                            format!(
                                "{}: {}",
                                lower_camel(&field.name),
                                js_zero(world, &field.ty)
                            )
                        })
                        .collect();
                    format!("{{ {} }}", fields.join(", "))
                }
                TypeDefKind::Variant(variant) => {
                    let first = &variant.cases[0];
                    match &first.ty {
                        Some(ty) => {
                            format!("{{ tag: \"{}\", val: {} }}", first.name, js_zero(world, ty))
                        }
                        None => format!("{{ tag: \"{}\" }}", first.name),
                    }
                }
                TypeDefKind::Enum(cases) => format!("\"{}\"", cases.cases[0].name),
                other => panic!("a parameter that is {}", other.as_str()),
            }
        }
        _ => "0".into(),
    }
}
