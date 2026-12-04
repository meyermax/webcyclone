//! WIT to Rust for calls inside the process.
//!
//! A record becomes a struct, an enum and a variant become an enum. An interface with functions
//! becomes an object-safe trait: the host implements the traits of the imports, a plugin implements
//! the traits of the exports. An `async func` returns a boxed future, a `func` returns its value.
//! The world becomes two structs: the services a plugin gets and the handlers it may have.
//!
//! Constructs the API does not use are rejected, not approximated.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Write as _},
    io::Write as _,
    path::Path,
    process::{Command, Stdio},
};

use wit_parser::{
    Docs, Function, FunctionKind, Interface, InterfaceId, PackageId, Resolve, Type, TypeDef,
    TypeDefKind, TypeId, TypeOwner, WorldItem, WorldKey,
};

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` (AR-2). Do not edit: change the WIT files and run
//! `sh scripts/update-plugin-api.sh`.
//!
";

#[derive(Debug, PartialEq)]
pub struct Unsupported {
    place: String,
    what: String,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} is not supported", self.place, self.what)
    }
}

/// Reads the only WIT package in `dir`.
pub fn read_package(dir: &Path) -> (Resolve, PackageId) {
    let mut resolve = Resolve::default();
    let (package, _) = resolve
        .push_dir(dir)
        .unwrap_or_else(|error| panic!("{}: {error:#}", dir.display()));
    (resolve, package)
}

/// The Rust source for a package, formatted.
pub fn generate(resolve: &Resolve, package: PackageId) -> Result<String, Unsupported> {
    let mut source = HEADER.to_owned();
    let package = &resolve.packages[package];
    write_docs("//!", &package.docs, &mut source);
    let version = package
        .name
        .version
        .as_ref()
        .expect("the package has a version");
    writeln!(source, "\n/// Version of the API (PL-4).").unwrap();
    writeln!(source, "pub const VERSION: &str = \"{version}\";\n").unwrap();

    // By name: the order of the files does not matter.
    let interfaces: BTreeMap<_, _> = package.interfaces.iter().collect();
    for (name, &id) in interfaces {
        InterfaceSource { resolve, id }.write(name, &mut source)?;
    }
    for (name, &id) in &package.worlds {
        write_world(resolve, name, id, &mut source)?;
    }
    Ok(format(&source))
}

fn write_world(
    resolve: &Resolve,
    name: &str,
    id: wit_parser::WorldId,
    source: &mut String,
) -> Result<(), Unsupported> {
    let world = &resolve.worlds[id];
    let fields = |items: &wit_parser::IndexMap<WorldKey, WorldItem>| {
        let mut fields = Vec::new();
        for (key, item) in items {
            let WorldItem::Interface { id, .. } = item else {
                return Err(Unsupported {
                    place: format!("world {name}"),
                    what: format!(
                        "`{}`, which is not an interface,",
                        resolve.name_world_key(key)
                    ),
                });
            };
            let interface = &resolve.interfaces[*id];
            if interface.functions.is_empty() {
                continue; // types only
            }
            let interface_name = interface.name.as_deref().ok_or_else(|| Unsupported {
                place: format!("world {name}"),
                what: "an interface without a name".to_owned(),
            })?;
            fields.push((
                snake(interface_name),
                format!(
                    "Arc<dyn super::{}::{}>",
                    snake(interface_name),
                    camel(interface_name)
                ),
            ));
        }
        Ok(fields)
    };

    write_docs("///", &world.docs, source);
    writeln!(source, "pub mod {} {{", snake(name)).unwrap();
    writeln!(source, "use std::sync::Arc;\n").unwrap();
    writeln!(source, "/// The services of the host that a plugin calls.").unwrap();
    writeln!(source, "#[derive(Clone)]\npub struct Imports {{").unwrap();
    for (field, ty) in fields(&world.imports)? {
        writeln!(source, "pub {field}: {ty},").unwrap();
    }
    writeln!(source, "}}\n").unwrap();
    writeln!(
        source,
        "/// The handlers a plugin implements: only the ones its contributions need."
    )
    .unwrap();
    writeln!(source, "#[derive(Clone, Default)]\npub struct Exports {{").unwrap();
    for (field, ty) in fields(&world.exports)? {
        writeln!(source, "pub {field}: Option<{ty}>,").unwrap();
    }
    writeln!(source, "}}\n}}\n").unwrap();
    Ok(())
}

struct InterfaceSource<'a> {
    resolve: &'a Resolve,
    id: InterfaceId,
}

impl InterfaceSource<'_> {
    fn interface(&self) -> &Interface {
        &self.resolve.interfaces[self.id]
    }

    fn unsupported(&self, item: &str, what: impl Into<String>) -> Unsupported {
        let interface = self.interface().name.as_deref().unwrap_or_default();
        Unsupported {
            place: format!("{interface}.{item}"),
            what: what.into(),
        }
    }

    fn write(&self, name: &str, source: &mut String) -> Result<(), Unsupported> {
        let interface = self.interface();
        write_docs("///", &interface.docs, source);
        writeln!(source, "pub mod {} {{", snake(name)).unwrap();
        for (name, &id) in &interface.types {
            self.write_type(name, id, source)?;
        }
        if !interface.functions.is_empty() {
            writeln!(
                source,
                "pub trait {}: Send + Sync + 'static {{",
                camel(name)
            )
            .unwrap();
            for (name, function) in &interface.functions {
                self.write_function(name, function, source)?;
            }
            writeln!(source, "}}").unwrap();
        }
        writeln!(source, "}}\n").unwrap();
        Ok(())
    }

    fn write_type(&self, name: &str, id: TypeId, source: &mut String) -> Result<(), Unsupported> {
        let def = &self.resolve.types[id];
        match &def.kind {
            TypeDefKind::Record(record) => {
                write_docs("///", &def.docs, source);
                writeln!(source, "#[derive({})]", self.derives(id)).unwrap();
                writeln!(source, "pub struct {} {{", camel(name)).unwrap();
                for field in &record.fields {
                    write_docs("///", &field.docs, source);
                    let ty = self.rust_type(name, &field.ty)?;
                    writeln!(source, "pub {}: {ty},", snake(&field.name)).unwrap();
                }
                writeln!(source, "}}\n").unwrap();
            }
            TypeDefKind::Enum(cases) => {
                write_docs("///", &def.docs, source);
                writeln!(source, "#[derive({PLAIN})]").unwrap();
                writeln!(source, "pub enum {} {{", camel(name)).unwrap();
                for case in &cases.cases {
                    write_docs("///", &case.docs, source);
                    writeln!(source, "{},", camel(&case.name)).unwrap();
                }
                writeln!(source, "}}\n").unwrap();
            }
            TypeDefKind::Variant(variant) => {
                write_docs("///", &def.docs, source);
                writeln!(source, "#[derive({})]", self.derives(id)).unwrap();
                writeln!(source, "pub enum {} {{", camel(name)).unwrap();
                for case in &variant.cases {
                    write_docs("///", &case.docs, source);
                    write!(source, "{}", camel(&case.name)).unwrap();
                    if let Some(ty) = &case.ty {
                        write!(source, "({})", self.rust_type(name, ty)?).unwrap();
                    }
                    writeln!(source, ",").unwrap();
                }
                writeln!(source, "}}\n").unwrap();
            }
            // `use other.{name}`: references go to the original.
            TypeDefKind::Type(Type::Id(original))
                if self.resolve.types[*original].owner != def.owner
                    && self.resolve.types[*original].name.as_deref() == Some(name) => {}
            other => {
                return Err(self.unsupported(name, format!("a type that is {}", other.as_str())));
            }
        }
        Ok(())
    }

    fn write_function(
        &self,
        name: &str,
        function: &Function,
        source: &mut String,
    ) -> Result<(), Unsupported> {
        let is_async = match function.kind {
            FunctionKind::Freestanding => false,
            FunctionKind::AsyncFreestanding => true,
            _ => return Err(self.unsupported(name, "a function that is not a plain one")),
        };
        write_docs("///", &function.docs, source);
        write!(source, "fn {}(&self", snake(name)).unwrap();
        for param in &function.params {
            let ty = self.rust_type(name, &param.ty)?;
            write!(source, ", {}: {ty}", snake(&param.name)).unwrap();
        }
        write!(source, ")").unwrap();
        let result = match &function.result {
            Some(ty) => self.rust_type(name, ty)?,
            None => "()".to_owned(),
        };
        match (is_async, result.as_str()) {
            (true, result) => write!(source, " -> crate::BoxFuture<'_, {result}>").unwrap(),
            (false, "()") => {}
            (false, result) => write!(source, " -> {result}").unwrap(),
        }
        writeln!(source, ";").unwrap();
        Ok(())
    }

    fn rust_type(&self, item: &str, ty: &Type) -> Result<String, Unsupported> {
        let name = match ty {
            Type::Bool => "bool",
            Type::U8 => "u8",
            Type::U16 => "u16",
            Type::U32 => "u32",
            Type::U64 => "u64",
            Type::S8 => "i8",
            Type::S16 => "i16",
            Type::S32 => "i32",
            Type::S64 => "i64",
            Type::F32 => "f32",
            Type::F64 => "f64",
            Type::Char => "char",
            Type::String => "String",
            Type::Id(id) => return self.rust_type_by_id(item, *id),
            Type::ErrorContext => return Err(self.unsupported(item, "error-context")),
        };
        Ok(name.to_owned())
    }

    fn rust_type_by_id(&self, item: &str, id: TypeId) -> Result<String, Unsupported> {
        let def: &TypeDef = &self.resolve.types[id];
        if let Some(name) = &def.name {
            return match (&def.kind, def.owner) {
                (TypeDefKind::Type(original), _) => self.rust_type(item, original),
                (_, TypeOwner::Interface(owner)) if owner == self.id => Ok(camel(name)),
                (_, TypeOwner::Interface(owner)) => {
                    let module = self.resolve.interfaces[owner].name.as_deref();
                    let module = module.ok_or_else(|| {
                        self.unsupported(item, "a type of an interface without a name")
                    })?;
                    Ok(format!("super::{}::{}", snake(module), camel(name)))
                }
                _ => Err(self.unsupported(item, "a type that does not belong to an interface")),
            };
        }
        let optional = |ty: &Option<Type>| match ty {
            Some(ty) => self.rust_type(item, ty),
            None => Ok("()".to_owned()),
        };
        Ok(match &def.kind {
            TypeDefKind::Option(ty) => format!("Option<{}>", self.rust_type(item, ty)?),
            TypeDefKind::List(ty) => format!("Vec<{}>", self.rust_type(item, ty)?),
            TypeDefKind::Result(result) => {
                format!(
                    "Result<{}, {}>",
                    optional(&result.ok)?,
                    optional(&result.err)?
                )
            }
            other => {
                return Err(self.unsupported(item, format!("a type that is {}", other.as_str())));
            }
        })
    }

    fn derives(&self, id: TypeId) -> &'static str {
        if contains_float(self.resolve, &Type::Id(id), &mut BTreeSet::new()) {
            "Clone, Debug, PartialEq"
        } else if is_plain(self.resolve, &Type::Id(id)) {
            PLAIN
        } else {
            "Clone, Debug, PartialEq, Eq"
        }
    }
}

/// What a type of a few numbers derives, and an enum.
const PLAIN: &str = "Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash";

/// Numbers without floats, `bool`, `char`, enums and records of them.
fn is_plain(resolve: &Resolve, ty: &Type) -> bool {
    let Type::Id(id) = ty else {
        return !matches!(
            ty,
            Type::F32 | Type::F64 | Type::String | Type::ErrorContext
        );
    };
    match &resolve.types[*id].kind {
        TypeDefKind::Enum(_) => true,
        TypeDefKind::Record(record) => record
            .fields
            .iter()
            .all(|field| is_plain(resolve, &field.ty)),
        TypeDefKind::Type(ty) => is_plain(resolve, ty),
        _ => false,
    }
}

fn contains_float(resolve: &Resolve, ty: &Type, seen: &mut BTreeSet<usize>) -> bool {
    let Type::Id(id) = ty else {
        return matches!(ty, Type::F32 | Type::F64);
    };
    if !seen.insert(id.index()) {
        return false;
    }
    let mut any = |ty: &Type| contains_float(resolve, ty, seen);
    match &resolve.types[*id].kind {
        TypeDefKind::Record(record) => record.fields.iter().any(|field| any(&field.ty)),
        TypeDefKind::Variant(variant) => {
            let types = variant.cases.iter().filter_map(|case| case.ty.as_ref());
            types.into_iter().any(any)
        }
        TypeDefKind::Option(ty) | TypeDefKind::List(ty) | TypeDefKind::Type(ty) => any(ty),
        _ => false,
    }
}

pub(crate) fn write_docs(marker: &str, docs: &Docs, source: &mut String) {
    for line in docs
        .contents
        .iter()
        .flat_map(|text| text.trim_end().lines())
    {
        writeln!(source, "{marker} {line}").unwrap();
    }
}

/// `tool-window` to `ToolWindow`.
pub(crate) fn camel(name: &str) -> String {
    let mut camel = String::new();
    for word in name.split('-') {
        let mut chars = word.chars();
        camel.extend(chars.next().map(|first| first.to_ascii_uppercase()));
        camel.push_str(chars.as_str());
    }
    camel
}

/// `tool-window` to `tool_window`. A Rust keyword is an error of the API, not something to escape:
/// the name would look different in other languages.
pub(crate) fn snake(name: &str) -> String {
    const KEYWORDS: [&str; 16] = [
        "as", "async", "box", "const", "enum", "fn", "for", "impl", "in", "match", "mod", "move",
        "self", "trait", "type", "use",
    ];
    assert!(!KEYWORDS.contains(&name), "`{name}` is a Rust keyword");
    name.replace('-', "_")
}

pub(crate) fn format(source: &str) -> String {
    let mut rustfmt = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("rustfmt starts");
    let mut stdin = rustfmt.stdin.take().expect("stdin is piped");
    stdin
        .write_all(source.as_bytes())
        .expect("rustfmt reads the source");
    drop(stdin);
    let output = rustfmt.wait_with_output().expect("rustfmt ends");
    assert!(output.status.success(), "rustfmt failed on:\n{source}");
    String::from_utf8(output.stdout).expect("rustfmt prints UTF-8")
}
