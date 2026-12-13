//! What the generators of the engine, the bridge of the host and the SDK share: the world `plugin` as a list of
//! interfaces, its types and the names of its items in each language.

use std::collections::BTreeSet;

use wit_parser::{
    Function, FunctionKind, Interface, InterfaceId, PackageId, Resolve, Type, TypeDefKind, TypeId,
    TypeOwner, WorldItem,
};

use crate::generator::camel;

/// The world `plugin` of the contract.
pub struct World<'a> {
    pub resolve: &'a Resolve,
    pub package: PackageId,
    /// The interfaces of the services and of the types, in the order of the world.
    pub imports: Vec<InterfaceId>,
    /// The interfaces of the handlers, in the order of the world.
    pub exports: Vec<InterfaceId>,
}

impl<'a> World<'a> {
    pub fn new(resolve: &'a Resolve, package: PackageId) -> Self {
        let id = resolve.packages[package].worlds["plugin"];
        let world = &resolve.worlds[id];
        let interfaces = |items: &wit_parser::IndexMap<_, WorldItem>| {
            let ids = items.values().map(|item| match item {
                WorldItem::Interface { id, .. } => *id,
                _ => panic!("the world `plugin` has only interfaces"),
            });
            ids.collect::<Vec<_>>()
        };
        let exports = interfaces(&world.exports);
        for &id in &exports {
            let mut types = resolve.interfaces[id].types.values();
            assert!(
                !types.any(|&ty| is_defined(resolve, ty)),
                "{}: an interface of handlers has no types of its own",
                name(resolve, id)
            );
        }
        Self {
            resolve,
            package,
            imports: interfaces(&world.imports),
            exports,
        }
    }

    pub fn version(&self) -> String {
        let version = self.resolve.packages[self.package].name.version.as_ref();
        version.expect("the package has a version").to_string()
    }

    pub fn interface(&self, id: InterfaceId) -> &'a Interface {
        &self.resolve.interfaces[id]
    }

    pub fn name(&self, id: InterfaceId) -> &'a str {
        name(self.resolve, id)
    }

    /// The records, variants and enums of the imported interfaces, each once, where it is defined.
    pub fn types(&self) -> Vec<(InterfaceId, &'a str, TypeId)> {
        let mut types = Vec::new();
        for &interface in &self.imports {
            for (name, &id) in &self.interface(interface).types {
                if is_defined(self.resolve, id) {
                    types.push((interface, name.as_str(), id));
                }
            }
        }
        types
    }

    /// The interface where a type is defined, through `use`.
    pub fn owner(&self, id: TypeId) -> (InterfaceId, &'a str) {
        let id = original(self.resolve, id);
        let def = &self.resolve.types[id];
        let TypeOwner::Interface(owner) = def.owner else {
            panic!("a type of the contract belongs to an interface");
        };
        (owner, def.name.as_deref().expect("a named type"))
    }

    /// The functions of an interface, each with whether it is `async`.
    pub fn functions(&self, id: InterfaceId) -> Vec<(&'a str, &'a Function, bool)> {
        let interface = self.interface(id);
        let functions = interface.functions.iter().map(|(name, function)| {
            let is_async = match function.kind {
                FunctionKind::Freestanding => false,
                FunctionKind::AsyncFreestanding => true,
                _ => panic!("{name}: the contract has plain functions only"),
            };
            (name.as_str(), function, is_async)
        });
        functions.collect()
    }

    /// Adds the named types that a type reaches, with the types inside them.
    pub fn reach(&self, ty: &Type, reached: &mut BTreeSet<TypeId>) {
        let Type::Id(id) = ty else {
            return;
        };
        let def = &self.resolve.types[*id];
        let inner: Vec<&Type> = match &def.kind {
            TypeDefKind::Type(ty) | TypeDefKind::Option(ty) | TypeDefKind::List(ty) => vec![ty],
            TypeDefKind::Result(result) => result.ok.iter().chain(result.err.iter()).collect(),
            TypeDefKind::Record(record) if reached.insert(*id) => {
                record.fields.iter().map(|field| &field.ty).collect()
            }
            TypeDefKind::Variant(variant) if reached.insert(*id) => variant
                .cases
                .iter()
                .filter_map(|case| case.ty.as_ref())
                .collect(),
            TypeDefKind::Enum(_) => {
                reached.insert(*id);
                Vec::new()
            }
            TypeDefKind::Record(_) | TypeDefKind::Variant(_) => Vec::new(),
            other => panic!("a type that is {}", other.as_str()),
        };
        for ty in inner {
            self.reach(ty, reached);
        }
    }
}

fn name(resolve: &Resolve, id: InterfaceId) -> &str {
    resolve.interfaces[id]
        .name
        .as_deref()
        .expect("a named interface")
}

/// Whether a type is a record, a variant or an enum (not `use` of one, not a list or an option).
pub fn is_defined(resolve: &Resolve, id: TypeId) -> bool {
    let def = &resolve.types[id];
    def.name.is_some()
        && matches!(
            def.kind,
            TypeDefKind::Record(_) | TypeDefKind::Variant(_) | TypeDefKind::Enum(_)
        )
}

/// The type behind `use` and `type x = y`.
pub fn original(resolve: &Resolve, mut id: TypeId) -> TypeId {
    while let TypeDefKind::Type(Type::Id(next)) = &resolve.types[id].kind {
        id = *next;
    }
    id
}

/// Whether a handler is an event: what a plugin that does not have it answers is nothing to do — it does not listen —,
/// not `plugin.missing-handler`. The engine of JavaScript and the SDK in Rust answer so alike.
pub fn is_event(function_name: &str, ok: Option<&Type>) -> bool {
    ok.is_none() && matches!(function_name, "event" | "changed")
}

/// `tool-windows` to `toolWindows`: functions, fields and the namespaces of the services in JavaScript.
pub fn lower_camel(name: &str) -> String {
    let camel = camel(name);
    let mut chars = camel.chars();
    let first = chars.next().map(|first| first.to_ascii_lowercase());
    first.into_iter().chain(chars).collect()
}
