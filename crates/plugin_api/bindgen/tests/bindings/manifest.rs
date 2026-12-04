//! WIT to the reader of `plugin.toml` (`crates/plugin_host/src/manifest/generated.rs`, PL-2,
//! docs/decisions/0070, 0076).
//!
//! `plugin.toml` is the record `manifest` of the contract in TOML, by the rule of the guide ("Сторонний плагин:
//! папка и `plugin.toml`"):
//!
//! - a field of a record is a key with the name WIT gives it: `name-key`, `toggle-command`;
//! - a case of `contribution` is an array of tables with the name of the case: `[[command]]`;
//! - an `enum` and a case of a `variant` without a payload are a string: `location = "bottom"`;
//! - a case with a payload is a table with one key, the case: `icon = { action = "run" }`;
//! - an `option` is a key that may be absent; a `list` may be absent, then it is empty; a `bool` that is absent is
//!   `false`; a record whose fields may all be absent may be absent too, then it is what an empty table gives;
//! - `values.value` is the TOML value of its kind;
//! - `strings` are not in the file: the files `strings/<locale>.toml` are;
//! - a key the record does not have is an error.
//!
//! This writes a function per record, variant and enum that `manifest` reaches; the values of TOML and the
//! errors are `crates/plugin_host/src/manifest/read.rs`. A new contribution or field of the contract changes
//! the output, so the check of this file fails until the reader is generated again.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use wit_parser::{PackageId, Resolve, Type, TypeDefKind, TypeId};

use crate::{
    generator::{camel, format, snake},
    world::{World, original},
};

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/manifest.rs`. Do
//! not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The reader of `plugin.toml`: a function per record, variant and enum of the record `manifest` (PL-2).

use webcyclone_plugin_api as api;

use super::read::{self, Fields, Value, Wrong};
";

/// The record that is the file.
const MANIFEST: (&str, &str) = ("manifest", "manifest");
/// Its field whose cases are the arrays of tables of the file.
const CONTRIBUTIONS: &str = "contributions";
/// Its field that the files of the strings fill.
const STRINGS: &str = "strings";
/// The value of a setting: the TOML value of its kind.
const VALUE: (&str, &str) = ("values", "value");

/// The source of the reader, formatted.
pub fn generate(resolve: &Resolve, package: PackageId) -> String {
    let world = World::new(resolve, package);
    let interfaces = &resolve.packages[package].interfaces;
    let manifest_interface = interfaces[MANIFEST.0];
    let manifest = resolve.interfaces[manifest_interface].types[MANIFEST.1];
    let TypeDefKind::Record(record) = &resolve.types[manifest].kind else {
        panic!("`manifest` is a record");
    };

    // What the file reaches, but the strings: they are not in it.
    let mut reached = BTreeSet::new();
    let mut contribution = None;
    for field in &record.fields {
        match field.name.as_str() {
            STRINGS => {}
            CONTRIBUTIONS => {
                let Type::Id(list) = field.ty else {
                    panic!("`contributions` is a list");
                };
                let TypeDefKind::List(Type::Id(variant)) = resolve.types[list].kind else {
                    panic!("`contributions` is a list of a variant");
                };
                let variant = original(resolve, variant);
                contribution = Some(variant);
                world.reach(&Type::Id(variant), &mut reached);
            }
            _ => world.reach(&field.ty, &mut reached),
        }
    }
    let contribution = contribution.expect("`manifest` has contributions");
    reached.remove(&contribution);
    let value = original(
        resolve,
        resolve.interfaces[interfaces[VALUE.0]].types[VALUE.1],
    );

    let mut source = HEADER.to_owned();
    let generator = Reader {
        world: &world,
        value,
    };
    generator.write_manifest(manifest, contribution, &mut source);
    // In the order of the names, whatever the order of the files.
    let by_name: BTreeMap<String, TypeId> = reached
        .into_iter()
        .filter(|&id| id != value)
        .map(|id| (generator.function(id), id))
        .collect();
    for (function, id) in by_name {
        generator.write_type(&function, id, &mut source);
    }
    format(&source)
}

struct Reader<'a> {
    world: &'a World<'a>,
    value: TypeId,
}

impl Reader<'_> {
    fn resolve(&self) -> &Resolve {
        self.world.resolve
    }

    /// `tool_windows_tool_window`.
    fn function(&self, id: TypeId) -> String {
        let (interface, name) = self.world.owner(id);
        format!("{}_{}", snake(self.world.name(interface)), snake(name))
    }

    /// `api::tool_windows::ToolWindow`.
    fn rust_type(&self, id: TypeId) -> String {
        let (interface, name) = self.world.owner(id);
        format!(
            "api::{}::{}",
            snake(self.world.name(interface)),
            camel(name)
        )
    }

    /// An expression that is a function from a value of TOML to the value of the type.
    fn reader(&self, ty: &Type, place: &str) -> String {
        match ty {
            Type::Bool => "read::boolean".to_owned(),
            Type::String => "read::string".to_owned(),
            Type::U8 => "read::u8".to_owned(),
            Type::U16 => "read::u16".to_owned(),
            Type::U32 => "read::u32".to_owned(),
            Type::U64 => "read::u64".to_owned(),
            Type::S8 => "read::s8".to_owned(),
            Type::S16 => "read::s16".to_owned(),
            Type::S32 => "read::s32".to_owned(),
            Type::S64 => "read::s64".to_owned(),
            Type::F32 => "read::f32".to_owned(),
            Type::F64 => "read::f64".to_owned(),
            Type::Char | Type::ErrorContext => panic!("{place}: {ty:?} is not in plugin.toml"),
            Type::Id(id) => {
                let def = &self.resolve().types[*id];
                match &def.kind {
                    TypeDefKind::Type(ty) => self.reader(ty, place),
                    TypeDefKind::List(item) => {
                        format!("|value| read::list(value, {})", self.reader(item, place))
                    }
                    TypeDefKind::Record(_) | TypeDefKind::Variant(_) | TypeDefKind::Enum(_) => {
                        let id = original(self.resolve(), *id);
                        match id == self.value {
                            true => "read::value".to_owned(),
                            false => self.function(id),
                        }
                    }
                    other => panic!(
                        "{place}: a type that is {} is not in plugin.toml",
                        other.as_str()
                    ),
                }
            }
        }
    }

    /// The statement that takes a field from the fields of its table.
    fn field(&self, key: &str, ty: &Type, place: &str) -> String {
        let place = format!("{place}.{key}");
        if let Type::Bool = ty {
            return format!("fields.flag(\"{key}\")?");
        }
        if let Type::Id(id) = ty {
            let id = original(self.resolve(), *id);
            match &self.resolve().types[id].kind {
                TypeDefKind::Option(inner) => {
                    let reader = self.reader(inner, &place);
                    return format!("fields.optional(\"{key}\", {reader})?");
                }
                TypeDefKind::List(item) => {
                    let reader = self.reader(item, &place);
                    return format!("fields.list(\"{key}\", {reader})?");
                }
                TypeDefKind::Record(_) if self.may_be_absent(ty) => {
                    let reader = self.reader(ty, &place);
                    return format!("fields.table_or_empty(\"{key}\", {reader})?");
                }
                _ => {}
            }
        }
        format!("fields.required(\"{key}\", {})?", self.reader(ty, &place))
    }

    /// Whether a value of the type may be left out of the file.
    fn may_be_absent(&self, ty: &Type) -> bool {
        let Type::Id(id) = ty else {
            return matches!(ty, Type::Bool);
        };
        let id = original(self.resolve(), *id);
        match &self.resolve().types[id].kind {
            TypeDefKind::Option(_) | TypeDefKind::List(_) => true,
            TypeDefKind::Record(record) => record
                .fields
                .iter()
                .all(|field| self.may_be_absent(&field.ty)),
            _ => false,
        }
    }

    fn write_manifest(&self, manifest: TypeId, contribution: TypeId, source: &mut String) {
        let TypeDefKind::Record(record) = &self.resolve().types[manifest].kind else {
            unreachable!("checked by `generate`");
        };
        let TypeDefKind::Variant(variant) = &self.resolve().types[contribution].kind else {
            panic!("a contribution is a variant");
        };
        let rust_type = self.rust_type(manifest);
        let contribution_type = self.rust_type(contribution);
        let fields: BTreeSet<&str> = record
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();

        writeln!(
            source,
            "/// The case of each contribution, which is the name of its array of tables."
        )
        .unwrap();
        writeln!(source, "pub(super) const CONTRIBUTIONS: &[&str] = &[").unwrap();
        for case in &variant.cases {
            writeln!(source, "\"{}\",", case.name).unwrap();
        }
        writeln!(source, "];\n").unwrap();

        writeln!(
            source,
            "/// The whole file; `strings` are left empty: the files `strings/<locale>.toml` fill them. With the \
             contributions,\n/// in the order of the file, where the table of each one starts."
        )
        .unwrap();
        writeln!(
            source,
            "pub(super) fn manifest(value: &Value<'_>) -> Result<({rust_type}, Vec<usize>), Wrong> {{"
        )
        .unwrap();
        writeln!(source, "let mut fields = read::table(value)?;").unwrap();
        writeln!(source, "let mut manifest = {rust_type} {{").unwrap();
        for field in &record.fields {
            let name = snake(&field.name);
            match field.name.as_str() {
                CONTRIBUTIONS | STRINGS => writeln!(source, "{name}: Vec::new(),").unwrap(),
                key => writeln!(
                    source,
                    "{name}: {},",
                    self.field(key, &field.ty, "manifest")
                )
                .unwrap(),
            }
        }
        writeln!(source, "}};").unwrap();
        writeln!(source, "let mut contributions = Vec::new();").unwrap();
        for case in &variant.cases {
            assert!(
                !fields.contains(&case.name.as_str()),
                "the case `{}` of `contribution` is a field of `manifest` too",
                case.name
            );
            let ty = case
                .ty
                .as_ref()
                .unwrap_or_else(|| panic!("the contribution `{}` has a payload", case.name));
            let reader = self.reader(ty, &format!("contribution.{}", case.name));
            writeln!(
                source,
                "contributions.extend(fields.tables(\"{}\", |value| {reader}(value).map({contribution_type}::{}))?);",
                case.name,
                camel(&case.name)
            )
            .unwrap();
        }
        writeln!(source, "fields.end()?;").unwrap();
        writeln!(source, "contributions.sort_by_key(|(start, _)| *start);").unwrap();
        writeln!(
            source,
            "let (starts, contributions) = contributions.into_iter().unzip();"
        )
        .unwrap();
        writeln!(source, "manifest.{} = contributions;", snake(CONTRIBUTIONS)).unwrap();
        writeln!(source, "Ok((manifest, starts))").unwrap();
        writeln!(source, "}}\n").unwrap();
    }

    fn write_type(&self, function: &str, id: TypeId, source: &mut String) {
        let rust_type = self.rust_type(id);
        let (interface, name) = self.world.owner(id);
        let place = format!("{}.{name}", self.world.name(interface));
        writeln!(
            source,
            "pub(super) fn {function}(value: &Value<'_>) -> Result<{rust_type}, Wrong> {{"
        )
        .unwrap();
        match &self.resolve().types[id].kind {
            TypeDefKind::Record(record) => {
                writeln!(
                    source,
                    "let mut fields: Fields<'_, '_> = read::table(value)?;"
                )
                .unwrap();
                writeln!(source, "let made = {rust_type} {{").unwrap();
                for field in &record.fields {
                    writeln!(
                        source,
                        "{}: {},",
                        snake(&field.name),
                        self.field(&field.name, &field.ty, &place)
                    )
                    .unwrap();
                }
                writeln!(source, "}};").unwrap();
                writeln!(source, "fields.end()?;").unwrap();
                writeln!(source, "Ok(made)").unwrap();
            }
            TypeDefKind::Enum(cases) => {
                write!(
                    source,
                    "const CASES: [{rust_type}; {}] = [",
                    cases.cases.len()
                )
                .unwrap();
                for case in &cases.cases {
                    write!(source, "{rust_type}::{}, ", camel(&case.name)).unwrap();
                }
                writeln!(source, "];").unwrap();
                write!(source, "let case = read::enumeration(value, &[").unwrap();
                for case in &cases.cases {
                    write!(source, "\"{}\", ", case.name).unwrap();
                }
                writeln!(source, "])?;").unwrap();
                writeln!(source, "Ok(CASES[case])").unwrap();
            }
            TypeDefKind::Variant(variant) => {
                write!(source, "let (case, payload) = read::variant(value, &[").unwrap();
                for case in &variant.cases {
                    write!(source, "(\"{}\", {}), ", case.name, case.ty.is_some()).unwrap();
                }
                writeln!(source, "])?;").unwrap();
                writeln!(source, "match case {{").unwrap();
                for (index, case) in variant.cases.iter().enumerate() {
                    let case_name = camel(&case.name);
                    match &case.ty {
                        Some(ty) => {
                            let reader = self.reader(ty, &format!("{place}.{}", case.name));
                            writeln!(
                                source,
                                "{index} => Ok({rust_type}::{case_name}(read::within(read::payload(value, payload)?, \"{}\", {reader})?)),",
                                case.name
                            )
                            .unwrap();
                        }
                        None => {
                            writeln!(source, "{index} => Ok({rust_type}::{case_name}),").unwrap()
                        }
                    }
                }
                writeln!(source, "_ => Err(read::no_case(value)),").unwrap();
                writeln!(source, "}}").unwrap();
            }
            other => panic!(
                "{place}: a type that is {} is not in plugin.toml",
                other.as_str()
            ),
        }
        writeln!(source, "}}\n").unwrap();
    }
}
