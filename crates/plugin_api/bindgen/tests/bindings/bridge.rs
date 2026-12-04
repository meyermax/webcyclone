//! WIT to the bridge of the host of plugins (`crates/plugin_host/src/generated.rs`, docs/decisions/0071).
//!
//! `wasmtime::component::bindgen!` makes types of its own for the world, and its `with` does not take the types
//! of `webcyclone-plugin-api` (they cannot derive `ComponentType`, `Lift`, `Lower`: the crate knows nothing of
//! wasmtime, AR-1). The bridge is what joins them:
//!
//! - a pair of `From` per record, variant and enum, field by field and case by case;
//! - the services of the world (`Host` and `HostWithStore` of `bindgen!`) given by the services of the core that
//!   the plugin got (`webcyclone_plugin_api::Host`);
//! - the handlers of `webcyclone_plugin_api::Handlers` that call the exports of the instance;
//! - [`HANDLERS`]: every handler function, so that each has a limit.

use std::fmt::Write as _;

use wit_parser::{Function, InterfaceId, Type, TypeDefKind, TypeId};

use crate::{
    generator::{camel, format, snake},
    world::{World, original},
};

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/bridge.rs`. Do
//! not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The types of `bindgen!` and the types of `webcyclone-plugin-api`, the services of the core for the instance,
//! the handlers that call it.

use std::sync::Arc;

use wasmtime::component::{Accessor, HasSelf};
use webcyclone_plugin_api as api;

use crate::{
    bindings::webcyclone::plugin as wit,
    instance::{Bridge, State},
};
";

/// The source of `generated.rs` of the host, formatted.
pub fn generate(world: &World) -> String {
    let mut source = HEADER.to_owned();
    for (interface, name, id) in world.types() {
        write_from(world, interface, name, id, &mut source);
    }
    for &interface in &world.imports {
        write_services(world, interface, &mut source);
    }
    write_handlers(world, &mut source);
    format(&source)
}

fn write_from(world: &World, interface: InterfaceId, name: &str, id: TypeId, source: &mut String) {
    let path = |side: &str| format!("{side}::{}::{}", snake(world.name(interface)), camel(name));
    for (from, to) in [(path("wit"), path("api")), (path("api"), path("wit"))] {
        writeln!(source, "impl From<{from}> for {to} {{").unwrap();
        writeln!(source, "fn from(value: {from}) -> Self {{").unwrap();
        match &world.resolve.types[id].kind {
            TypeDefKind::Record(record) => {
                writeln!(source, "Self {{").unwrap();
                for field in &record.fields {
                    let field_name = snake(&field.name);
                    let value = convert(world, &field.ty, &format!("value.{field_name}"));
                    writeln!(source, "{field_name}: {value},").unwrap();
                }
                writeln!(source, "}}").unwrap();
            }
            TypeDefKind::Variant(variant) => {
                writeln!(source, "match value {{").unwrap();
                for case in &variant.cases {
                    let case_name = camel(&case.name);
                    match &case.ty {
                        Some(ty) => writeln!(
                            source,
                            "{from}::{case_name}(value) => Self::{case_name}({}),",
                            convert(world, ty, "value")
                        ),
                        None => writeln!(source, "{from}::{case_name} => Self::{case_name},"),
                    }
                    .unwrap();
                }
                writeln!(source, "}}").unwrap();
            }
            TypeDefKind::Enum(cases) => {
                writeln!(source, "match value {{").unwrap();
                for case in &cases.cases {
                    let case_name = camel(&case.name);
                    writeln!(source, "{from}::{case_name} => Self::{case_name},").unwrap();
                }
                writeln!(source, "}}").unwrap();
            }
            _ => unreachable!("World::types gives defined types"),
        }
        writeln!(source, "}}\n}}\n").unwrap();
    }
}

/// Whether a value of the type is the same in both crates: numbers, strings and lists or options of them.
fn is_same(world: &World, ty: &Type) -> bool {
    match ty {
        Type::Id(id) => match &world.resolve.types[original(world.resolve, *id)].kind {
            TypeDefKind::Option(inner) | TypeDefKind::List(inner) => is_same(world, inner),
            TypeDefKind::Result(result) => result
                .ok
                .iter()
                .chain(result.err.iter())
                .all(|ty| is_same(world, ty)),
            _ => false,
        },
        _ => true,
    }
}

/// The expression that turns `value` of the type into the same type of the other crate.
fn convert(world: &World, ty: &Type, value: &str) -> String {
    if is_same(world, ty) {
        return value.to_owned();
    }
    let Type::Id(id) = ty else {
        unreachable!("is_same")
    };
    match &world.resolve.types[original(world.resolve, *id)].kind {
        TypeDefKind::Option(inner) => {
            format!("{value}.map(|value| {})", convert(world, inner, "value"))
        }
        TypeDefKind::List(inner) => format!(
            "{value}.into_iter().map(|value| {}).collect()",
            convert(world, inner, "value")
        ),
        TypeDefKind::Result(result) => {
            let same = |ty: &Option<Type>| ty.as_ref().is_none_or(|ty| is_same(world, ty));
            let side = |ty: &Option<Type>| match ty {
                Some(ty) => convert(world, ty, "value"),
                None => "value".to_owned(),
            };
            let mut converted = value.to_owned();
            if !same(&result.ok) {
                converted = format!("{converted}.map(|value| {})", side(&result.ok));
            }
            if !same(&result.err) {
                converted = format!("{converted}.map_err(|value| {})", side(&result.err));
            }
            converted
        }
        _ => format!("{value}.into()"),
    }
}

/// The services of an interface: plain functions in `Host`, `async` ones in `HostWithStore`.
fn write_services(world: &World, interface: InterfaceId, source: &mut String) {
    let module = snake(world.name(interface));
    let functions = world.functions(interface);
    writeln!(source, "impl wit::{module}::Host for State {{").unwrap();
    for (name, function, _) in functions.iter().filter(|(_, _, is_async)| !is_async) {
        let params = params(world, function, "wit");
        let result = result_type(world, function, "wit");
        writeln!(
            source,
            "fn {}(&mut self{params}) -> wasmtime::Result<{result}> {{",
            snake(name)
        )
        .unwrap();
        let call = format!(
            "self.services.{module}.{}({})",
            snake(name),
            arguments(world, function)
        );
        writeln!(source, "Ok({})\n}}", result_value(world, function, &call)).unwrap();
    }
    writeln!(source, "}}\n").unwrap();
    if !functions.iter().any(|(_, _, is_async)| *is_async) {
        return;
    }
    writeln!(
        source,
        "impl wit::{module}::HostWithStore<State> for HasSelf<State> {{"
    )
    .unwrap();
    for (name, function, _) in functions.iter().filter(|(_, _, is_async)| *is_async) {
        let params = params(world, function, "wit");
        let result = result_type(world, function, "wit");
        writeln!(
            source,
            "fn {}(accessor: &Accessor<State, Self>{params}) -> impl Future<Output = wasmtime::Result<{result}>> + Send {{",
            snake(name)
        )
        .unwrap();
        writeln!(
            source,
            "let service = accessor.with(|mut access| access.get().services.{module}.clone());"
        )
        .unwrap();
        let call = format!(
            "service.{}({}).await",
            snake(name),
            arguments(world, function)
        );
        match &function.result {
            Some(_) => writeln!(
                source,
                "async move {{ Ok({}) }}\n}}",
                result_value(world, function, &call)
            ),
            None => writeln!(source, "async move {{ {call};\nOk(()) }}\n}}"),
        }
        .unwrap();
    }
    writeln!(source, "}}\n").unwrap();
}

fn params(world: &World, function: &Function, side: &str) -> String {
    let params = function.params.iter().map(|param| {
        format!(
            ", {}: {}",
            snake(&param.name),
            rust_type(world, &param.ty, side)
        )
    });
    params.collect()
}

/// The arguments of the bindings of wasmtime given to a service of the core.
fn arguments(world: &World, function: &Function) -> String {
    let arguments = function
        .params
        .iter()
        .map(|param| convert(world, &param.ty, &snake(&param.name)));
    arguments.collect::<Vec<_>>().join(", ")
}

fn result_type(world: &World, function: &Function, side: &str) -> String {
    function
        .result
        .as_ref()
        .map_or("()".to_owned(), |ty| rust_type(world, ty, side))
}

fn result_value(world: &World, function: &Function, call: &str) -> String {
    match &function.result {
        Some(ty) => convert(world, ty, call),
        None => call.to_owned(),
    }
}

/// A Rust type of one of the two crates: `wit` (`bindgen!`) or `api`.
fn rust_type(world: &World, ty: &Type, side: &str) -> String {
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
                TypeDefKind::Option(inner) => format!("Option<{}>", rust_type(world, inner, side)),
                TypeDefKind::List(inner) => format!("Vec<{}>", rust_type(world, inner, side)),
                TypeDefKind::Result(result) => {
                    let part = |ty: &Option<Type>| {
                        ty.as_ref()
                            .map_or("()".into(), |ty| rust_type(world, ty, side))
                    };
                    format!("Result<{}, {}>", part(&result.ok), part(&result.err))
                }
                _ => {
                    let (interface, name) = world.owner(id);
                    format!("{side}::{}::{}", snake(world.name(interface)), camel(name))
                }
            }
        }
    }
}

/// The handlers of the core that call the exports of the instance, and the list of the handler functions.
fn write_handlers(world: &World, source: &mut String) {
    let mut names = Vec::new();
    for &interface in &world.exports {
        let interface_name = world.name(interface);
        let module = snake(interface_name);
        writeln!(
            source,
            "impl api::{module}::{} for Bridge {{",
            camel(interface_name)
        )
        .unwrap();
        for (name, function, _) in world.functions(interface) {
            names.push(format!("\"{interface_name}.{name}\""));
            let params = params(world, function, "api");
            let result = result_type(world, function, "api");
            writeln!(
                source,
                "fn {}(&self{params}) -> api::BoxFuture<'_, {result}> {{",
                snake(name)
            )
            .unwrap();
            let mut arguments = Vec::new();
            for param in &function.params {
                let param_name = snake(&param.name);
                writeln!(
                    source,
                    "let {param_name}: {} = {};",
                    rust_type(world, &param.ty, "wit"),
                    convert(world, &param.ty, &param_name)
                )
                .unwrap();
                arguments.push(param_name);
            }
            let Some(Type::Id(result_id)) = &function.result else {
                panic!("{interface_name}.{name}: a handler returns a result");
            };
            let TypeDefKind::Result(result) =
                &world.resolve.types[original(world.resolve, *result_id)].kind
            else {
                panic!("{interface_name}.{name}: a handler returns a result");
            };
            let ok = match &result.ok {
                Some(ty) => convert(world, ty, "value"),
                None => "value".to_owned(),
            };
            writeln!(
                source,
                "self.call(\"{interface_name}.{name}\", move |accessor, engine| Box::pin(async move {{ engine.webcyclone_plugin_{module}().call_{}(accessor{}).await }}), |value| {ok})",
                snake(name),
                arguments.iter().map(|argument| format!(", {argument}")).collect::<String>()
            )
            .unwrap();
            writeln!(source, "}}").unwrap();
        }
        writeln!(source, "}}\n").unwrap();
    }
    writeln!(source, "/// Every handler function of the world, `<interface>.<function>`: each has a limit (`limits.rs`).").unwrap();
    writeln!(source, "#[cfg_attr(not(test), allow(dead_code))]").unwrap();
    writeln!(
        source,
        "pub const HANDLERS: &[&str] = &[{}];\n",
        names.join(", ")
    )
    .unwrap();
    writeln!(source, "/// The handlers of the plugin: all of them; the ones its code lacks answer `plugin.no-handler`.").unwrap();
    writeln!(
        source,
        "pub fn handlers(bridge: &Bridge) -> api::Handlers {{"
    )
    .unwrap();
    writeln!(source, "api::Handlers {{").unwrap();
    for &interface in &world.exports {
        writeln!(
            source,
            "{}: Some(Arc::new(bridge.clone())),",
            snake(world.name(interface))
        )
        .unwrap();
    }
    writeln!(source, "}}\n}}").unwrap();
}
