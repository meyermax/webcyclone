//! WIT to the declarations of the SDK, `plugin-sdk/webcyclone.d.ts` (PL-1, docs/decisions/0071).
//!
//! The mapping is the one of the engine (`engine.rs`) and of the probe of TypeScript
//! (`docs/plans/stage-4/report-step-1-typescript.md`, 2.2): one module `webcyclone:plugin`; a service interface
//! is an object in it, named in lower camel case; types are at its top level in upper camel case, fields and
//! functions in lower camel case, cases of enums and tags of variants as in WIT; a record is an interface, an
//! `option` field is optional; a variant is a union of `{ tag, val }`; `s64` is a number; `list<u8>` is a
//! `Uint8Array`; `result<T, api-error>` returns `T` and throws `ApiError`; `async` gives a `Promise`. A handler
//! interface is an interface whose methods may return the value or a promise of it; its methods are optional
//! when it has more than one, because the core calls only what the contributions of the plugin need.
//!
//! Only what a third-party plugin may use is declared: [`THIRD_PARTY`].

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use wit_parser::{Docs, Function, InterfaceId, Type, TypeDefKind, TypeId};

use crate::{
    generator::camel,
    world::{World, lower_camel, original},
};

/// What of the world a third-party plugin may use: an interface, or one function of it (`terminals.run`). The
/// handlers of the extension points that `ExtensionPoint::required_trust` of the core opens to it, the services of
/// those points, and the services that belong to no point. A test of the host
/// (`pl1_sec1_the_sdk_declares_what_the_core_opens_to_third_party_plugins`) checks the list against the core. It
/// changes with the contract; the WIT says the same in prose ("Built-in plugins only", "Open to third-party
/// plugins").
pub const THIRD_PARTY: [&str; 30] = [
    // Handlers. A language provider is open with the code actions only (`languages.wit`).
    "command-handler",
    "settings-handler",
    "tool-window-handler",
    "document-handler",
    "project-handler",
    "language-handler.code-actions",
    "language-handler.resolve-code-action",
    "search-handler",
    "pick-list-handler",
    // The services of the points that are open.
    "commands",
    "settings",
    "tool-windows",
    "search",
    "status-bar",
    "notifications",
    "diagnostics",
    "processes",
    "pick-lists",
    "dialogs",
    "decorations",
    // The terminal is a built-in provider; a third-party plugin runs programs in it (`terminals.wit`).
    "terminals.run",
    "terminals.wait",
    "terminals.stop",
    // Services of no point.
    "documents",
    "project",
    "system",
    "storage",
    "clipboard",
    "secrets",
    "leaving",
];

/// Whether a function of an interface is open to third-party plugins.
pub fn is_open(interface: &str, function: &str) -> bool {
    THIRD_PARTY
        .iter()
        .any(|entry| *entry == interface || *entry == format!("{interface}.{function}"))
}

/// Whether anything of an interface is open.
pub fn is_open_interface(interface: &str) -> bool {
    THIRD_PARTY.iter().any(|entry| {
        *entry == interface
            || entry
                .strip_prefix(interface)
                .is_some_and(|rest| rest.starts_with('.'))
    })
}

const HEADER: &str = "\
// The declarations of the contract of plugins of WebCyclone, generated from its description: do not edit, a new
// version of WebCyclone writes a new one.
//
// The module of the services that a plugin on TypeScript imports, and the handlers it exports by default:
//
//     import { documents, type Plugin } from \"webcyclone:plugin\";
//     export default { commandHandler: { async run(command, args) { … } } } satisfies Plugin;
//
";

/// How the names and the values of the contract are in TypeScript: the end of the header of `webcyclone.d.ts`, and
/// what the pages of the extension points say (`points.rs`).
pub const NAMES: &str = "Only what a third-party plugin may use is declared. Names: types in upper camel case, \
functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; \
`s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.";

/// `NAMES` as lines of a comment of at most 116 characters.
fn names_comment() -> String {
    let mut lines = vec![String::new()];
    for word in NAMES.split(' ') {
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() && line.len() + 1 + word.len() > 113 {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines.iter().map(|line| format!("// {line}\n")).collect()
}

/// What the engine gives a plugin besides the module: `console`, whose lines go to the log of the plugin, and the texts of
/// bytes, as a program reads and writes them.
const CONSOLE: &str = "
/** Lines in the log of the plugin. A value that is not a string is written as JSON. */
declare var console: {
  debug(...values: unknown[]): void;
  log(...values: unknown[]): void;
  info(...values: unknown[]): void;
  warn(...values: unknown[]): void;
  error(...values: unknown[]): void;
};

/** A text as bytes in UTF-8, such as for `processes.write`. */
declare class TextEncoder {
  readonly encoding: \"utf-8\";
  encode(text?: string): Uint8Array;
}

/**
 * Bytes in UTF-8 as a text, such as of `processes.read`. A letter may be cut between two parts: with `stream: true` its
 * beginning waits for the next part; the last call goes without it. Bytes that are no text become U+FFFD, with `fatal` a
 * `TypeError`. No other encoding is here (`RangeError`).
 */
declare class TextDecoder {
  constructor(label?: \"utf-8\" | \"utf8\", options?: { fatal?: boolean; ignoreBOM?: boolean });
  readonly encoding: \"utf-8\";
  readonly fatal: boolean;
  readonly ignoreBOM: boolean;
  decode(input?: Uint8Array | ArrayBuffer, options?: { stream?: boolean }): string;
}
";

/// What of the world the SDK declares: the open interfaces, the record `api-error` and the names of the types.
pub struct Declared {
    pub open: Vec<InterfaceId>,
    pub api_error: Option<TypeId>,
    pub names: Names,
}

/// What the SDK declares, checked against the world.
pub fn declared(world: &World) -> Declared {
    let open: Vec<InterfaceId> = world
        .imports
        .iter()
        .chain(&world.exports)
        .copied()
        .filter(|&id| is_open_interface(world.name(id)))
        .collect();
    for entry in THIRD_PARTY {
        let (interface, function) = entry
            .split_once('.')
            .map_or((entry, None), |(interface, function)| {
                (interface, Some(function))
            });
        let found = open.iter().find(|&&id| world.name(id) == interface);
        let found = found.is_some_and(|&id| {
            function.is_none_or(|function| world.interface(id).functions.contains_key(function))
        });
        assert!(
            found,
            "THIRD_PARTY names `{entry}`, which the world does not have"
        );
    }
    // `api-error` is the class `ApiError`: what a service throws and a handler may throw. Its fields are declared
    // on the class, so their types are.
    let mut reached = BTreeSet::new();
    for &interface in &open {
        for (name, function, _) in world.functions(interface) {
            if is_open(world.name(interface), name) {
                let types = function.params.iter().map(|param| &param.ty);
                for ty in types.chain(function.result.as_ref()) {
                    world.reach(ty, &mut reached);
                }
            }
        }
    }
    let api_error = reached
        .iter()
        .copied()
        .find(|&id| world.owner(id).1 == "api-error");
    if let Some(id) = api_error
        && let TypeDefKind::Record(record) = &world.resolve.types[id].kind
    {
        for field in &record.fields {
            world.reach(&field.ty, &mut reached);
        }
    }
    reached.retain(|&id| world.owner(id).1 != "api-error");
    Declared {
        open,
        api_error,
        names: Names::new(world, reached),
    }
}

/// The source of `webcyclone.d.ts`.
pub fn generate(world: &World) -> String {
    let Declared {
        open,
        api_error,
        names,
    } = declared(world);
    let mut source = HEADER.to_owned();
    source.push_str(&names_comment());
    source.push_str(CONSOLE);
    writeln!(source, "\ndeclare module \"webcyclone:plugin\" {{").unwrap();
    writeln!(
        source,
        "  /** Version of the API these declarations describe. */"
    )
    .unwrap();
    writeln!(
        source,
        "  export const apiVersion: \"{}\";\n",
        world.version()
    )
    .unwrap();
    let ts = Ts {
        world,
        names: &names,
    };
    ts.write_api_error(api_error, &mut source);
    for &interface in &world.imports {
        let types: Vec<_> = world
            .interface(interface)
            .types
            .values()
            .copied()
            .filter(|id| names.names.contains_key(id))
            .collect();
        let name = world.name(interface);
        let functions = world.interface(interface).functions.keys();
        let is_service = open.contains(&interface)
            && functions
                .into_iter()
                .any(|function| is_open(name, function));
        if types.is_empty() && !is_service {
            continue;
        }
        writeln!(source, "  // {}\n", world.name(interface)).unwrap();
        for id in types {
            ts.write_type(id, &mut source);
        }
        if is_service {
            ts.write_namespace(interface, &mut source);
        }
    }
    writeln!(source, "  // handlers\n").unwrap();
    let handlers: Vec<_> = world
        .exports
        .iter()
        .copied()
        .filter(|id| open.contains(id))
        .collect();
    for &interface in &handlers {
        ts.write_handler(interface, &mut source);
    }
    writeln!(
        source,
        "  /** What the entry module exports by default: the handlers its contributions need. */"
    )
    .unwrap();
    writeln!(source, "  export interface Plugin {{").unwrap();
    for &interface in &handlers {
        let name = world.name(interface);
        writeln!(source, "    {}?: {};", lower_camel(name), camel(name)).unwrap();
    }
    writeln!(source, "  }}\n}}").unwrap();
    source
}

/// The names of the declared types: upper camel case, and the name of the interface in front where two
/// interfaces have a type of the same name.
pub struct Names {
    pub names: BTreeMap<TypeId, String>,
}

impl Names {
    fn new(world: &World, reached: BTreeSet<TypeId>) -> Self {
        let mut by_name: BTreeMap<String, Vec<TypeId>> = BTreeMap::new();
        for &id in &reached {
            let (_, name) = world.owner(id);
            by_name.entry(camel(name)).or_default().push(id);
        }
        let mut names = BTreeMap::new();
        for (name, ids) in by_name {
            for &id in &ids {
                let name = match ids.len() {
                    1 => name.clone(),
                    _ => format!("{}{name}", camel(world.name(world.owner(id).0))),
                };
                names.insert(id, name);
            }
        }
        let unique: BTreeSet<_> = names.values().collect();
        assert_eq!(
            unique.len(),
            names.len(),
            "the names of the types of the SDK are unique"
        );
        Self { names }
    }
}

pub struct Ts<'a> {
    pub world: &'a World<'a>,
    pub names: &'a Names,
}

impl Ts<'_> {
    /// The declaration of a type with its documentation, as `webcyclone.d.ts` has it, without the indentation of
    /// the module.
    pub fn type_declaration(&self, id: TypeId) -> String {
        let mut source = String::new();
        self.write_type(id, &mut source);
        let lines = source.trim_end().lines();
        let lines = lines.map(|line| line.strip_prefix("  ").unwrap_or(line));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// A function of a service as its object declares it: `execute(command: string, …): void;`.
    pub fn service_function(&self, name: &str, function: &Function, is_async: bool) -> String {
        let (result, _) = self.result(function);
        let result = if is_async {
            format!("Promise<{result}>")
        } else {
            result
        };
        format!(
            "{}({}): {result};",
            lower_camel(name),
            self.params(function)
        )
    }

    /// A method of a handler as its interface declares it; `optional` when the interface has more than one.
    pub fn handler_function(&self, name: &str, function: &Function, optional: bool) -> String {
        let (result, _) = self.result(function);
        let optional = if optional { "?" } else { "" };
        format!(
            "{}{optional}({}): Promise<{result}> | {result};",
            lower_camel(name),
            self.params(function)
        )
    }

    /// Whether a function of a service throws `ApiError`.
    pub fn throws(&self, function: &Function) -> bool {
        self.result(function).1
    }

    fn write_type(&self, id: TypeId, source: &mut String) {
        let def = &self.world.resolve.types[id];
        let name = &self.names.names[&id];
        write_jsdoc("  ", &def.docs, &[], source);
        match &def.kind {
            TypeDefKind::Record(record) => {
                writeln!(source, "  export interface {name} {{").unwrap();
                for field in &record.fields {
                    write_jsdoc("    ", &field.docs, &[], source);
                    let (optional, ty) = match self.option_inner(&field.ty) {
                        Some(inner) => ("?", self.ts_type(inner, false)),
                        None => ("", self.ts_type(&field.ty, false)),
                    };
                    writeln!(source, "    {}{optional}: {ty};", lower_camel(&field.name)).unwrap();
                }
                writeln!(source, "  }}\n").unwrap();
            }
            TypeDefKind::Enum(cases) => {
                let cases: Vec<_> = cases
                    .cases
                    .iter()
                    .map(|case| format!("\"{}\"", case.name))
                    .collect();
                writeln!(source, "  export type {name} = {};\n", cases.join(" | ")).unwrap();
            }
            TypeDefKind::Variant(variant) => {
                writeln!(source, "  export type {name} =").unwrap();
                let count = variant.cases.len();
                for (index, case) in variant.cases.iter().enumerate() {
                    write_jsdoc("    ", &case.docs, &[], source);
                    let end = if index + 1 == count { ";" } else { "" };
                    match &case.ty {
                        Some(ty) => writeln!(
                            source,
                            "    | {{ tag: \"{}\"; val: {} }}{end}",
                            case.name,
                            self.ts_type(ty, false)
                        ),
                        None => writeln!(source, "    | {{ tag: \"{}\" }}{end}", case.name),
                    }
                    .unwrap();
                }
                writeln!(source).unwrap();
            }
            _ => unreachable!("reached types are records, enums and variants"),
        }
    }

    /// The class `ApiError`: the fields of the record `api-error` of the contract, read only; `message` is the one
    /// of `Error`.
    /// The declaration of the class `ApiError`, without the indentation of the module.
    pub fn api_error_declaration(&self, api_error: Option<TypeId>) -> String {
        let mut source = String::new();
        self.write_api_error(api_error, &mut source);
        let lines = source.trim_end().lines();
        let lines = lines.map(|line| line.strip_prefix("  ").unwrap_or(line));
        lines.collect::<Vec<_>>().join("\n")
    }

    fn write_api_error(&self, api_error: Option<TypeId>, source: &mut String) {
        let mut fields = Vec::new();
        let mut options = vec!["code: string".to_owned(), "message: string".to_owned()];
        if let Some(id) = api_error
            && let TypeDefKind::Record(record) = &self.world.resolve.types[id].kind
        {
            for field in &record.fields {
                if field.name == "message" {
                    continue;
                }
                let (optional, ty) = match self.option_inner(&field.ty) {
                    Some(inner) => ("?", self.ts_type(inner, false)),
                    None => ("", self.ts_type(&field.ty, false)),
                };
                if field.name != "code" {
                    options.push(format!("{}?: {ty}", lower_camel(&field.name)));
                }
                fields.push((field, optional, ty));
            }
        }
        source.push_str(
            "  /**
   * An error that a person or an agent can act on. A service throws it; a handler throws it to end
   * with an error. Anything else a handler throws ends it with the error `plugin.exception` and the place
   * in the source.
   */
  export class ApiError extends Error {
",
        );
        writeln!(
            source,
            "    constructor(error: {{ {} }});",
            options.join("; ")
        )
        .unwrap();
        for (field, optional, ty) in fields {
            write_jsdoc("    ", &field.docs, &[], source);
            writeln!(
                source,
                "    readonly {}{optional}: {ty};",
                lower_camel(&field.name)
            )
            .unwrap();
        }
        writeln!(source, "  }}\n").unwrap();
    }

    fn write_namespace(&self, interface: InterfaceId, source: &mut String) {
        let world = self.world;
        write_jsdoc("  ", &world.interface(interface).docs, &[], source);
        // An object, as the engine gives it: its methods may be named with reserved words (`secrets.delete`),
        // which the functions of a namespace may not.
        writeln!(
            source,
            "  export const {}: {{",
            lower_camel(world.name(interface))
        )
        .unwrap();
        for (name, function, is_async) in world.functions(interface) {
            if !is_open(world.name(interface), name) {
                continue;
            }
            let tags: &[&str] = if self.throws(function) {
                &["@throws {ApiError}"]
            } else {
                &[]
            };
            write_jsdoc("    ", &function.docs, tags, source);
            writeln!(
                source,
                "    {}",
                self.service_function(name, function, is_async)
            )
            .unwrap();
        }
        writeln!(source, "  }};\n").unwrap();
    }

    fn write_handler(&self, interface: InterfaceId, source: &mut String) {
        let world = self.world;
        let mut functions = world.functions(interface);
        functions.retain(|(name, _, _)| is_open(world.name(interface), name));
        let optional = functions.len() > 1;
        write_jsdoc("  ", &world.interface(interface).docs, &[], source);
        writeln!(
            source,
            "  export interface {} {{",
            camel(world.name(interface))
        )
        .unwrap();
        for (name, function, _) in functions {
            write_jsdoc(
                "    ",
                &function.docs,
                &["Throw `ApiError` to end with an error."],
                source,
            );
            writeln!(
                source,
                "    {}",
                self.handler_function(name, function, optional)
            )
            .unwrap();
        }
        writeln!(source, "  }}\n").unwrap();
    }

    fn params(&self, function: &Function) -> String {
        let params = function.params.iter().map(|param| {
            format!(
                "{}: {}",
                parameter_name(&param.name),
                self.ts_type(&param.ty, true)
            )
        });
        params.collect::<Vec<_>>().join(", ")
    }

    /// What the function gives in TypeScript and whether it throws `ApiError`.
    fn result(&self, function: &Function) -> (String, bool) {
        let Some(ty) = &function.result else {
            return ("void".to_owned(), false);
        };
        if let Type::Id(id) = ty
            && let TypeDefKind::Result(result) =
                &self.world.resolve.types[original(self.world.resolve, *id)].kind
        {
            let ok = result
                .ok
                .as_ref()
                .map_or("void".to_owned(), |ty| self.ts_type(ty, false));
            return (ok, true);
        }
        (self.ts_type(ty, false), false)
    }

    fn option_inner<'b>(&'b self, ty: &'b Type) -> Option<&'b Type> {
        let Type::Id(id) = ty else {
            return None;
        };
        match &self.world.resolve.types[original(self.world.resolve, *id)].kind {
            TypeDefKind::Option(inner) => Some(inner),
            _ => None,
        }
    }

    /// The TypeScript of a type; a list given to a function is `readonly`.
    fn ts_type(&self, ty: &Type, given: bool) -> String {
        match ty {
            Type::Bool => "boolean".into(),
            Type::U8 | Type::U16 | Type::U32 | Type::U64 => "number".into(),
            Type::S8 | Type::S16 | Type::S32 | Type::S64 => "number".into(),
            Type::F32 | Type::F64 => "number".into(),
            Type::Char | Type::String => "string".into(),
            Type::ErrorContext => panic!("error-context is not in the contract"),
            Type::Id(id) => {
                let id = original(self.world.resolve, *id);
                match &self.world.resolve.types[id].kind {
                    TypeDefKind::Option(inner) => {
                        format!("{} | undefined", self.ts_type(inner, given))
                    }
                    TypeDefKind::List(Type::U8) => "Uint8Array".into(),
                    TypeDefKind::List(inner) => {
                        let inner = self.ts_type(inner, given);
                        let inner = if inner.contains(' ') {
                            format!("({inner})")
                        } else {
                            inner
                        };
                        let readonly = if given { "readonly " } else { "" };
                        format!("{readonly}{inner}[]")
                    }
                    TypeDefKind::Record(_) | TypeDefKind::Variant(_) | TypeDefKind::Enum(_) => {
                        self.names.names[&id].clone()
                    }
                    other => panic!("a value that is {}", other.as_str()),
                }
            }
        }
    }
}

/// A parameter whose name is a reserved word of TypeScript gets `_` at the end.
fn parameter_name(name: &str) -> String {
    const RESERVED: [&str; 45] = [
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "function",
        "if",
        "implements",
        "import",
        "in",
        "instanceof",
        "interface",
        "let",
        "new",
        "null",
        "package",
        "private",
        "protected",
        "public",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "yield",
    ];
    let name = lower_camel(name);
    if RESERVED.contains(&name.as_str()) {
        format!("{name}_")
    } else {
        name
    }
}

fn write_jsdoc(indent: &str, docs: &Docs, tags: &[&str], source: &mut String) {
    let lines: Vec<&str> = docs
        .contents
        .iter()
        .flat_map(|text| text.trim_end().lines())
        .collect();
    if lines.is_empty() && tags.is_empty() {
        return;
    }
    if let ([line], []) = (lines.as_slice(), tags) {
        writeln!(source, "{indent}/** {} */", line.replace("*/", "*\\/")).unwrap();
        return;
    }
    writeln!(source, "{indent}/**").unwrap();
    for line in &lines {
        // `*/` would end the comment.
        let line = line.replace("*/", "*\\/");
        match line.trim_end() {
            "" => writeln!(source, "{indent} *").unwrap(),
            line => writeln!(source, "{indent} * {line}").unwrap(),
        }
    }
    if !lines.is_empty() && !tags.is_empty() {
        writeln!(source, "{indent} *").unwrap();
    }
    for tag in tags {
        writeln!(source, "{indent} * {tag}").unwrap();
    }
    writeln!(source, "{indent} */").unwrap();
}
