//! WIT to the extension points as data (`crates/plugin_api/src/points.rs`, AG-2, AG-7): what the methods
//! `contract.list` and `contract.get` of the control API answer and what the pages of `docs/agent/points` are made
//! of, for an agent that writes a third-party plugin and has not seen the WIT files.
//!
//! A point is one of three kinds:
//!
//! - a contribution: a case of `manifest.contribution`, an array of tables of `plugin.toml` (`[[command]]`); its
//!   text is the documentation of its record, or of the interface that defines the record when the record has
//!   none, and its table has a JSON Schema of one entry by the rule of the reader of `plugin.toml` (`manifest.rs`);
//! - a handler: an interface the world exports, which the plugin implements (`command-handler`);
//! - a service: an interface the world imports that has functions, which the plugin calls (`documents`).
//!
//! Only what a third-party plugin may use is a point: the handlers and the services that the SDK declares
//! (`typescript::THIRD_PARTY`), their open functions, and the contributions but [`BUILT_IN_CONTRIBUTIONS`]. What is closed is
//! listed by name (`BUILT_IN_ONLY`), so that an agent who asks for it learns why it is not there. The permission a
//! function needs is not here: it is data of the core, which the control API adds when it answers.
//!
//! The texts are the WIT documentation made into paragraphs: the lines of a paragraph are joined, a line that
//! starts with `- ` is an item of a list, and the identifiers of the requirements of the specification — `(PL-14)`,
//! `SEC-2` — are left out: the reader does not have the specification. A text that names what the reader cannot
//! see — the code of the core, a record of a decision, a stage of the plan — stops the generation with its place:
//! say it in words in the WIT file.

use std::{collections::BTreeSet, fmt::Write as _};

use wit_parser::{Docs, InterfaceId, Type, TypeDefKind, TypeId};

use crate::{
    generator::format,
    typescript::{self, Declared, Ts},
    world::{World, lower_camel, original},
};

/// The contributions that only a built-in plugin makes, in 0.4. The core decides it
/// (`ExtensionPoint::required_trust`); the test of the examples of the points in the host
/// (`crates/plugin_host/tests/points`) fails when this list and the core disagree.
pub const BUILT_IN_CONTRIBUTIONS: [&str; 5] = [
    "background-task",
    "download",
    "editor-view",
    "vcs-provider",
    "terminal-provider",
];

/// What a text of a point must not name: the reader sees none of it. A stage or a step of the plan followed by its
/// number is found too.
const UNSEEN: [&str; 9] = [
    "::",
    "docs/",
    "decisions",
    "GUIDE",
    "the guide",
    ".rs`",
    "crates/",
    "webcyclone-",
    "Rust",
];

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/points.rs`. Do not
//! edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The extension points that a third-party plugin uses (AG-2, AG-7): the data of the methods `contract.list` and
//! `contract.get` of the control API and of the pages `docs/agent/points`. The permission a function needs is data
//! of the core (`core::PERMISSION_RULES`), not of this file.

/// How a plugin uses an extension point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// An array of tables of `plugin.toml` that declares something: `[[command]]`.
    Contribution,
    /// An interface the plugin implements and the core calls: a key of the default export of its code.
    Handler,
    /// An interface the plugin calls: an object of the module `webcyclone:plugin`.
    Service,
}

/// An extension point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// `command`, `command-handler`, `commands`.
    pub name: &'static str,
    pub kind: Kind,
    /// The first sentence of `text`.
    pub summary: &'static str,
    /// The documentation of the point: paragraphs apart by an empty line, an item of a list on a line of its own.
    pub text: &'static str,
    /// What the code of a plugin names: the key of a handler in the default export (`commandHandler`), the object
    /// of a service in `webcyclone:plugin` (`toolWindows`); empty for a contribution.
    pub script: &'static str,
    /// For a contribution: its array of tables in `plugin.toml`.
    pub table: Option<Table>,
    /// For a handler or a service: the functions a third-party plugin has, in the order of the WIT file.
    pub functions: &'static [Function],
    /// The TypeScript declarations of the types that the functions take and give, by their names.
    pub types: &'static [Declaration],
}

/// An array of tables of `plugin.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    /// `command` is `[[command]]`.
    pub name: &'static str,
    /// The JSON Schema (2020-12) of one entry, with the keys as `plugin.toml` writes them.
    pub schema: &'static str,
}

/// A function of a handler or of a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function {
    /// `interface.function` as the WIT files and the permissions of the core name it: `tool-windows.refresh`.
    pub qualified: &'static str,
    /// As the code of a plugin names it: `refresh`.
    pub script: &'static str,
    pub text: &'static str,
    /// Its declaration in `webcyclone.d.ts` of the SDK.
    pub declaration: &'static str,
    /// Whether it is `async`: a service then gives a promise.
    pub is_async: bool,
    /// Whether it throws `ApiError`: a service that may fail.
    pub throws: bool,
}

/// A type of the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub name: &'static str,
    pub declaration: &'static str,
}
";

/// A point as the generator collects it.
struct Collected {
    name: String,
    kind: &'static str,
    text: String,
    script: String,
    table: Option<(String, String)>,
    functions: Vec<CollectedFunction>,
    types: Vec<(String, String)>,
}

struct CollectedFunction {
    qualified: String,
    script: String,
    text: String,
    declaration: String,
    is_async: bool,
    throws: bool,
}

/// The source of `points.rs`, formatted; an error names every text that has to change.
pub fn generate(world: &World) -> Result<String, String> {
    let declared = typescript::declared(world);
    let ts = Ts {
        world,
        names: &declared.names,
    };
    let mut points = Vec::new();
    let mut closed = Vec::new();
    let mut problems = Vec::new();

    for (case, record, defined_in) in contributions(world) {
        if BUILT_IN_CONTRIBUTIONS.contains(&case.as_str()) {
            closed.push(case);
            continue;
        }
        let docs = &world.resolve.types[record].docs;
        let docs = match docs.contents.is_some() {
            true => docs,
            false => &world.interface(defined_in).docs,
        };
        let schema = Schema { world }.of(&Type::Id(record), &mut Vec::new());
        points.push(Collected {
            name: case,
            kind: "Contribution",
            text: prose(docs),
            script: String::new(),
            table: None,
            functions: Vec::new(),
            types: Vec::new(),
        });
        let point = points.last_mut().expect("just pushed");
        point.table = Some((point.name.clone(), schema.write()));
    }
    for &interface in &world.exports {
        let name = world.name(interface);
        if !declared.open.contains(&interface) {
            closed.push(name.to_owned());
            continue;
        }
        points.push(interface_point(&ts, &declared, interface, "Handler"));
    }
    for &interface in &world.imports {
        let name = world.name(interface);
        if world.interface(interface).functions.is_empty() {
            continue;
        }
        if !declared.open.contains(&interface) {
            closed.push(name.to_owned());
            continue;
        }
        points.push(interface_point(&ts, &declared, interface, "Service"));
    }
    for (index, case) in BUILT_IN_CONTRIBUTIONS.iter().enumerate() {
        if !closed.iter().any(|name| name == case) {
            problems.push(format!(
                "BUILT_IN_CONTRIBUTIONS[{index}]: `{case}` is no contribution of the contract"
            ));
        }
    }

    for point in &points {
        problems.extend(unseen(&point.name, &point.text));
        if point.text.is_empty() {
            problems.push(format!("{}: no documentation in the WIT files", point.name));
        }
        for function in &point.functions {
            problems.extend(unseen(&function.qualified, &function.text));
            if function.text.is_empty() {
                problems.push(format!(
                    "{}: no documentation in the WIT files",
                    function.qualified
                ));
            }
        }
        if let Some((_, schema)) = &point.table {
            problems.extend(unseen(&point.name, schema));
        }
    }
    let names: BTreeSet<&str> = points.iter().map(|point| point.name.as_str()).collect();
    if names.len() != points.len() {
        problems.push("two points have one name".to_owned());
    }
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let api_error = ts.api_error_declaration(declared.api_error);
    Ok(write(&points, &closed, &api_error))
}

/// The handler or the service of an interface, with its open functions.
fn interface_point(
    ts: &Ts,
    declared: &Declared,
    interface: InterfaceId,
    kind: &'static str,
) -> Collected {
    let world = ts.world;
    let name = world.name(interface);
    let mut functions = world.functions(interface);
    functions.retain(|(function, _, _)| typescript::is_open(name, function));
    let optional = functions.len() > 1;
    let mut reached = BTreeSet::new();
    let collected = functions
        .iter()
        .map(|&(function, wit, is_async)| {
            for ty in wit.params.iter().map(|param| &param.ty).chain(&wit.result) {
                world.reach(ty, &mut reached);
            }
            CollectedFunction {
                qualified: format!("{name}.{function}"),
                script: lower_camel(function),
                text: prose(&wit.docs),
                declaration: match kind {
                    "Handler" => ts.handler_function(function, wit, optional),
                    _ => ts.service_function(function, wit, is_async),
                },
                is_async,
                throws: kind == "Service" && ts.throws(wit),
            }
        })
        .collect();
    let types = reached
        .into_iter()
        .filter(|id| Some(*id) != declared.api_error)
        .filter_map(|id| {
            let name = declared.names.names.get(&id)?;
            Some((name.clone(), ts.type_declaration(id)))
        });
    let mut types: Vec<(String, String)> = types.collect();
    types.sort();
    Collected {
        name: name.to_owned(),
        kind,
        text: prose(&world.interface(interface).docs),
        script: lower_camel(name),
        table: None,
        functions: collected,
        types,
    }
}

/// The cases of `manifest.contribution`: the name of the case, its record, the interface that defines the record.
fn contributions(world: &World) -> Vec<(String, TypeId, InterfaceId)> {
    let resolve = world.resolve;
    let manifest = resolve.packages[world.package].interfaces["manifest"];
    let contribution = resolve.interfaces[manifest].types["contribution"];
    let TypeDefKind::Variant(variant) = &resolve.types[contribution].kind else {
        panic!("`contribution` is a variant");
    };
    let cases = variant.cases.iter().map(|case| {
        let Some(Type::Id(id)) = case.ty else {
            panic!("the contribution `{}` has a record", case.name);
        };
        let id = original(resolve, id);
        let (interface, _) = world.owner(id);
        (case.name.clone(), id, interface)
    });
    cases.collect()
}

/// The places of a text that name what the reader cannot see.
fn unseen(place: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in UNSEEN {
        if text.contains(word) {
            found.push(format!(
                "{place}: the text names `{word}`, which the reader does not see"
            ));
        }
    }
    for word in ["stage ", "step "] {
        let numbered = text.match_indices(word).any(|(at, _)| {
            let after = &text[at + word.len()..];
            after.starts_with(|c: char| c.is_ascii_digit())
        });
        if numbered {
            found.push(format!(
                "{place}: the text names a {word}of the plan, which the reader does not see"
            ));
        }
    }
    if text.chars().any(|c| ('\u{0400}'..='\u{04ff}').contains(&c)) {
        found.push(format!("{place}: the text is not English"));
    }
    found
}

/// The WIT documentation as paragraphs, without the identifiers of the requirements.
pub fn prose(docs: &Docs) -> String {
    let Some(contents) = &docs.contents else {
        return String::new();
    };
    let mut blocks: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let flush = |lines: &mut Vec<String>, blocks: &mut Vec<String>| {
        if !lines.is_empty() {
            blocks.push(std::mem::take(lines).join("\n"));
        }
    };
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut lines, &mut blocks);
            continue;
        }
        match (trimmed.starts_with("- "), lines.last_mut()) {
            (false, Some(last)) => {
                last.push(' ');
                last.push_str(trimmed);
            }
            _ => lines.push(trimmed.to_owned()),
        }
    }
    flush(&mut lines, &mut blocks);
    let text = blocks.join("\n\n");
    without_requirements(&text)
}

/// `(PL-14)` and `, SEC-2)` and `PL-14: a` are left out; what is left of a sentence stays as it was.
fn without_requirements(text: &str) -> String {
    let is_requirement = |word: &str| {
        let Some((area, number)) = word.split_once('-') else {
            return false;
        };
        (2..=3).contains(&area.len())
            && area.chars().all(|c| c.is_ascii_uppercase())
            && !number.is_empty()
            && number.chars().all(|c| c.is_ascii_digit())
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').map(|close| open + close) else {
            break;
        };
        let inside = &rest[open + 1..close];
        let parts: Vec<&str> = inside.split(", ").collect();
        let kept: Vec<&str> = parts
            .iter()
            .copied()
            .filter(|part| !is_requirement(part))
            .collect();
        out.push_str(&rest[..open]);
        match (kept.is_empty(), kept.len() == parts.len()) {
            (true, _) => {
                // ` (PL-14).` loses the space before it too.
                if out.ends_with(' ') {
                    out.pop();
                }
            }
            (false, true) => out.push_str(&rest[open..=close]),
            (false, false) => {
                out.push('(');
                out.push_str(&kept.join(", "));
                out.push(')');
            }
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    // `PL-14: a third-party plugin` at the start of a paragraph.
    let paragraphs = out.split("\n\n").map(|paragraph| {
        let Some((first, rest)) = paragraph.split_once(": ") else {
            return paragraph.to_owned();
        };
        if !is_requirement(first) {
            return paragraph.to_owned();
        }
        let mut chars = rest.chars();
        let first = chars.next().map(|c| c.to_ascii_uppercase());
        first.into_iter().chain(chars).collect()
    });
    paragraphs.collect::<Vec<_>>().join("\n\n")
}

/// The first sentence of a text: up to the first `. ` of its first paragraph, outside of code.
pub fn summary(text: &str) -> String {
    let first = text.split("\n\n").next().unwrap_or_default();
    let first = first.lines().next().unwrap_or_default();
    let mut in_code = false;
    for (index, c) in first.char_indices() {
        match c {
            '`' => in_code = !in_code,
            '.' if !in_code && first[index + 1..].starts_with(' ') => {
                return first[..=index].to_owned();
            }
            _ => {}
        }
    }
    first.to_owned()
}

/// A value of JSON whose keys keep the order they were given in, so that the file does not depend on the features
/// of a crate of JSON.
enum Json {
    String(String),
    Number(i128),
    Bool(bool),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn string(text: &str) -> Self {
        Self::String(text.to_owned())
    }

    fn object(entries: Vec<(&str, Json)>) -> Self {
        Self::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        )
    }

    fn write(&self) -> String {
        let mut out = String::new();
        self.write_into(&mut out, 0);
        out
    }

    fn write_into(&self, out: &mut String, depth: usize) {
        let indent = "  ".repeat(depth + 1);
        let end = "  ".repeat(depth);
        match self {
            Self::String(text) => {
                out.push('"');
                for c in text.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        c if (c as u32) < 0x20 => {
                            let _ = write!(out, "\\u{:04x}", c as u32);
                        }
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Self::Number(number) => {
                let _ = write!(out, "{number}");
            }
            Self::Bool(value) => {
                let _ = write!(out, "{value}");
            }
            Self::Array(items) if items.is_empty() => out.push_str("[]"),
            Self::Array(items) => {
                out.push_str("[\n");
                for (index, item) in items.iter().enumerate() {
                    out.push_str(&indent);
                    item.write_into(out, depth + 1);
                    out.push_str(if index + 1 < items.len() { ",\n" } else { "\n" });
                }
                out.push_str(&end);
                out.push(']');
            }
            Self::Object(entries) if entries.is_empty() => out.push_str("{}"),
            Self::Object(entries) => {
                out.push_str("{\n");
                for (index, (key, value)) in entries.iter().enumerate() {
                    out.push_str(&indent);
                    Self::String(key.clone()).write_into(out, depth + 1);
                    out.push_str(": ");
                    value.write_into(out, depth + 1);
                    out.push_str(if index + 1 < entries.len() {
                        ",\n"
                    } else {
                        "\n"
                    });
                }
                out.push_str(&end);
                out.push('}');
            }
        }
    }
}

/// The JSON Schema of a value of `plugin.toml`, by the rule of its reader (`manifest.rs`): a record is a table whose
/// keys are its fields, an `enum` and a case without a payload are a string, a case with a payload is a table with
/// one key, an `option`, a `list`, a `bool` and a record that may be empty may be absent, `values.value` is the TOML
/// value of its kind.
struct Schema<'a> {
    world: &'a World<'a>,
}

impl Schema<'_> {
    /// `within` are the records around, so that a record that contains itself is not followed forever.
    fn of(&self, ty: &Type, within: &mut Vec<TypeId>) -> Json {
        let integer = |minimum: i128, maximum: i128| {
            Json::object(vec![
                ("type", Json::string("integer")),
                ("minimum", Json::Number(minimum)),
                ("maximum", Json::Number(maximum)),
            ])
        };
        match ty {
            Type::Bool => Json::object(vec![("type", Json::string("boolean"))]),
            Type::String => Json::object(vec![("type", Json::string("string"))]),
            Type::U8 => integer(0, u8::MAX.into()),
            Type::U16 => integer(0, u16::MAX.into()),
            Type::U32 => integer(0, u32::MAX.into()),
            Type::U64 => integer(0, u64::MAX.into()),
            Type::S8 => integer(i8::MIN.into(), i8::MAX.into()),
            Type::S16 => integer(i16::MIN.into(), i16::MAX.into()),
            Type::S32 => integer(i32::MIN.into(), i32::MAX.into()),
            Type::S64 => integer(i64::MIN.into(), i64::MAX.into()),
            Type::F32 | Type::F64 => Json::object(vec![("type", Json::string("number"))]),
            Type::Char | Type::ErrorContext => panic!("{ty:?} is not in plugin.toml"),
            Type::Id(id) => self.of_id(*id, within),
        }
    }

    fn of_id(&self, id: TypeId, within: &mut Vec<TypeId>) -> Json {
        let resolve = self.world.resolve;
        let id = original(resolve, id);
        let def = &resolve.types[id];
        let described = |mut schema: Vec<(&str, Json)>| {
            let text = prose(&def.docs);
            if !text.is_empty() {
                schema.insert(0, ("description", Json::String(text)));
            }
            Json::object(schema)
        };
        match &def.kind {
            TypeDefKind::Type(ty) => self.of(ty, within),
            TypeDefKind::Option(inner) => self.of(inner, within),
            TypeDefKind::List(item) => Json::object(vec![
                ("type", Json::string("array")),
                ("items", self.of(item, within)),
            ]),
            TypeDefKind::Enum(cases) => {
                let values = cases.cases.iter().map(|case| Json::string(&case.name));
                let mut schema = vec![
                    ("type", Json::string("string")),
                    ("enum", Json::Array(values.collect())),
                ];
                let documented: Vec<String> = cases
                    .cases
                    .iter()
                    .filter_map(|case| {
                        let text = prose(&case.docs);
                        (!text.is_empty()).then(|| format!("`{}`: {text}", case.name))
                    })
                    .collect();
                let text = prose(&def.docs);
                let mut description: Vec<String> = Vec::new();
                if !text.is_empty() {
                    description.push(text);
                }
                description.extend(documented);
                if !description.is_empty() {
                    schema.insert(0, ("description", Json::String(description.join("\n\n"))));
                }
                Json::object(schema)
            }
            TypeDefKind::Variant(_) if self.is_value(id) => described(vec![
                (
                    "type",
                    Json::Array(
                        ["string", "integer", "number", "boolean", "array"]
                            .into_iter()
                            .map(Json::string)
                            .collect(),
                    ),
                ),
                (
                    "items",
                    Json::object(vec![("type", Json::string("string"))]),
                ),
            ]),
            TypeDefKind::Variant(variant) => {
                let cases = variant.cases.iter().map(|case| {
                    let mut schema = match &case.ty {
                        None => vec![("const", Json::string(&case.name))],
                        Some(ty) => vec![
                            ("type", Json::string("object")),
                            (
                                "properties",
                                Json::Object(vec![(case.name.clone(), self.of(ty, within))]),
                            ),
                            ("required", Json::Array(vec![Json::string(&case.name)])),
                            ("additionalProperties", Json::Bool(false)),
                        ],
                    };
                    let text = prose(&case.docs);
                    if !text.is_empty() {
                        schema.insert(0, ("description", Json::String(text)));
                    }
                    Json::object(schema)
                });
                described(vec![("oneOf", Json::Array(cases.collect()))])
            }
            TypeDefKind::Record(record) => {
                assert!(!within.contains(&id), "{:?} contains itself", def.name);
                within.push(id);
                let mut properties = Vec::new();
                let mut required = Vec::new();
                for field in &record.fields {
                    let mut schema = self.of(&field.ty, within);
                    let text = prose(&field.docs);
                    if !text.is_empty()
                        && let Json::Object(entries) = &mut schema
                    {
                        match entries.iter_mut().find(|(key, _)| key == "description") {
                            // The field says what it is in its record, the type what it is anywhere.
                            Some((_, Json::String(described))) => {
                                *described = format!("{text}\n\n{described}");
                            }
                            _ => entries.insert(0, ("description".to_owned(), Json::String(text))),
                        }
                    }
                    if !self.may_be_absent(&field.ty) {
                        required.push(Json::string(&field.name));
                    }
                    properties.push((field.name.clone(), schema));
                }
                within.pop();
                let mut schema = vec![
                    ("type", Json::string("object")),
                    ("properties", Json::Object(properties)),
                ];
                if !required.is_empty() {
                    schema.push(("required", Json::Array(required)));
                }
                schema.push(("additionalProperties", Json::Bool(false)));
                described(schema)
            }
            other => panic!("a type that is {} is not in plugin.toml", other.as_str()),
        }
    }

    /// `values.value`.
    fn is_value(&self, id: TypeId) -> bool {
        let (interface, name) = self.world.owner(id);
        self.world.name(interface) == "values" && name == "value"
    }

    /// Whether a key of this type may be left out of the file, as the reader of `plugin.toml` says.
    fn may_be_absent(&self, ty: &Type) -> bool {
        let Type::Id(id) = ty else {
            return matches!(ty, Type::Bool);
        };
        let id = original(self.world.resolve, *id);
        match &self.world.resolve.types[id].kind {
            TypeDefKind::Option(_) | TypeDefKind::List(_) => true,
            TypeDefKind::Record(record) => record
                .fields
                .iter()
                .all(|field| self.may_be_absent(&field.ty)),
            _ => false,
        }
    }
}

/// The source of the file.
fn write(points: &[Collected], closed: &[String], api_error: &str) -> String {
    let mut source = HEADER.to_owned();
    writeln!(
        source,
        "\n/// How the names and the values of the contract are in TypeScript.\npub const NAMES: &str = {:?};",
        typescript::NAMES
    )
    .unwrap();
    writeln!(
        source,
        "\n/// The class of the errors that a service throws and a handler may throw.\npub const API_ERROR: &str = {api_error:?};"
    )
    .unwrap();
    writeln!(
        source,
        "\n/// The points, the contributions first, then the handlers and the services, each in the order of the \
         contract."
    )
    .unwrap();
    writeln!(source, "pub const POINTS: [Point; {}] = [", points.len()).unwrap();
    for point in points {
        writeln!(source, "Point {{").unwrap();
        writeln!(source, "name: {:?},", point.name).unwrap();
        writeln!(source, "kind: Kind::{},", point.kind).unwrap();
        writeln!(source, "summary: {:?},", summary(&point.text)).unwrap();
        writeln!(source, "text: {:?},", point.text).unwrap();
        writeln!(source, "script: {:?},", point.script).unwrap();
        match &point.table {
            Some((name, schema)) => writeln!(
                source,
                "table: Some(Table {{ name: {name:?}, schema: {schema:?} }}),"
            )
            .unwrap(),
            None => writeln!(source, "table: None,").unwrap(),
        }
        writeln!(source, "functions: &[").unwrap();
        for function in &point.functions {
            writeln!(
                source,
                "Function {{ qualified: {:?}, script: {:?}, text: {:?}, declaration: {:?}, is_async: {}, throws: {} }},",
                function.qualified,
                function.script,
                function.text,
                function.declaration,
                function.is_async,
                function.throws
            )
            .unwrap();
        }
        writeln!(source, "],").unwrap();
        writeln!(source, "types: &[").unwrap();
        for (name, declaration) in &point.types {
            writeln!(
                source,
                "Declaration {{ name: {name:?}, declaration: {declaration:?} }},"
            )
            .unwrap();
        }
        writeln!(source, "],").unwrap();
        writeln!(source, "}},").unwrap();
    }
    writeln!(source, "];\n").unwrap();
    writeln!(
        source,
        "/// The points of the contract that only built-in plugins use: a third-party plugin that declares or calls \
         one is\n/// refused."
    )
    .unwrap();
    writeln!(
        source,
        "pub const BUILT_IN_ONLY: [&str; {}] = [",
        closed.len()
    )
    .unwrap();
    for name in closed {
        writeln!(source, "{name:?},").unwrap();
    }
    writeln!(source, "];").unwrap();
    format(&source)
}

/// What the generator checks itself.
#[cfg(test)]
mod tests {
    use super::*;

    fn docs(text: &str) -> Docs {
        Docs {
            contents: Some(text.to_owned()),
        }
    }

    #[test]
    fn ag7_prose_joins_the_lines_keeps_the_lists_and_leaves_the_requirements_out() {
        let text = prose(&docs(
            "Extension point \"x\": a thing (PL-9, UI-7).\nIt goes on.\n\nPL-14: a plugin needs it (`a.b`, SEC-2):\n\n- one\n  more\n- two",
        ));
        assert_eq!(
            text,
            "Extension point \"x\": a thing. It goes on.\n\nA plugin needs it (`a.b`):\n\n- one more\n- two"
        );
    }

    #[test]
    fn ag7_the_summary_is_the_first_sentence_outside_of_code() {
        assert_eq!(summary("Runs `a. b` now. Then more."), "Runs `a. b` now.");
        assert_eq!(summary("One line\n\nTwo"), "One line");
    }

    #[test]
    fn ag7_a_text_that_names_what_the_reader_does_not_see_is_found() {
        assert!(unseen("p", "see `core::RULES`").len() == 1);
        assert!(unseen("p", "docs/decisions/0070").len() >= 2);
        assert!(unseen("p", "Справочник").len() == 1);
        assert!(unseen("p", "a plain text, one step of undo").is_empty());
        assert!(unseen("p", "added by step 6 of stage 3").len() == 2);
    }
}
