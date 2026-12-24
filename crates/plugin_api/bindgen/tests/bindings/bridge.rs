//! WIT to the bridge of the host of plugins (`crates/plugin_host/src/generated.rs`, docs/decisions/0071).
//!
//! `wasmtime::component::bindgen!` makes types of its own for the world, and its `with` does not take the types
//! of `webcyclone-plugin-api` (they cannot derive `ComponentType`, `Lift`, `Lower`: the crate knows nothing of
//! wasmtime, AR-1). The bridge is what joins them:
//!
//! - a pair of `From` per record, variant and enum, field by field and case by case;
//! - the services of the world (`Host` and `HostWithStore` of `bindgen!`) given by the services of the core that
//!   the plugin got (`webcyclone_plugin_api::Host`), each call checked first by its method of [`Checks`]: the
//!   permissions of a third-party plugin (PL-14, docs/decisions/0078). A new function of the contract has a new
//!   method there, and the host does not build until `permissions.rs` decides it;
//! - the handlers of `webcyclone_plugin_api::Handlers` that call the exports of the instance;
//! - [`HANDLERS`]: every handler function, so that each has a limit;
//! - the recording of the calls of the plugin (AG-9, docs/decisions/0095), written by the same loop as the check of
//!   each function: a service records its arguments before its check and its answer after it, a refusal too; a
//!   handler records its arguments before the call and its answer, which is the plugin's. While nothing is
//!   recorded it is one check of an `Option` per call (`State::record`, `Bridge::record`);
//! - the replay of a recording (AG-11, docs/decisions/0098) at the same place: while an instance replays, the hook
//!   answers each call of a service from the recording, read into the type of the function, before its check and
//!   its service — neither runs.

use std::fmt::Write as _;

use wit_parser::{Function, InterfaceId, Type, TypeDefKind, TypeId};

use crate::{
    generator::{camel, format, snake},
    world::{World, lower_camel, original},
};

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/bridge.rs`. Do
//! not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The types of `bindgen!` and the types of `webcyclone-plugin-api`, the services of the core for the instance
//! with the check of each call, the handlers that call it.

use std::sync::Arc;

use wasmtime::component::{Accessor, HasSelf};
use webcyclone_plugin_api as api;

use crate::{
    bindings::webcyclone::plugin as wit,
    instance::{Bridge, State},
    recording::{self, ToJson as _},
};
";

/// The source of `generated.rs` of the host, formatted.
pub fn generate(world: &World) -> String {
    let mut source = HEADER.to_owned();
    for (interface, name, id) in world.types() {
        write_from(world, interface, name, id, &mut source);
        write_size(world, interface, name, id, &mut source);
    }
    for &interface in &world.imports {
        write_services(world, interface, &mut source);
    }
    write_checks(world, &mut source);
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

/// What a value of a type of the world counts against `limits.response-bytes` when a module in Rust answers it: what is
/// inside it (`crate::size`, docs/decisions/0126).
fn write_size(world: &World, interface: InterfaceId, name: &str, id: TypeId, source: &mut String) {
    let path = format!("wit::{}::{}", snake(world.name(interface)), camel(name));
    writeln!(
        source,
        "impl crate::size::Size for {path} {{\nfn size(&self) -> u64 {{"
    )
    .unwrap();
    match &world.resolve.types[id].kind {
        TypeDefKind::Record(record) => {
            let fields: Vec<String> = record
                .fields
                .iter()
                .map(|field| format!("self.{}.size()", snake(&field.name)))
                .collect();
            match fields.is_empty() {
                true => writeln!(source, "0").unwrap(),
                false => writeln!(
                    source,
                    "0u64{}",
                    fields
                        .iter()
                        .map(|field| format!(".saturating_add({field})"))
                        .collect::<String>()
                )
                .unwrap(),
            }
        }
        TypeDefKind::Variant(variant) => {
            writeln!(source, "match self {{").unwrap();
            for case in &variant.cases {
                let case_name = camel(&case.name);
                match &case.ty {
                    Some(_) => writeln!(source, "Self::{case_name}(value) => value.size(),"),
                    None => writeln!(source, "Self::{case_name} => 0,"),
                }
                .unwrap();
            }
            writeln!(source, "}}").unwrap();
        }
        TypeDefKind::Enum(_) => writeln!(source, "0").unwrap(),
        _ => unreachable!("World::types gives defined types"),
    }
    writeln!(source, "}}\n}}\n").unwrap();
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

/// The services of an interface: plain functions in `Host`, `async` ones in `HostWithStore`. The arguments are
/// converted first; the check of the call sees them, then the service gets them. A function that answers with
/// an error ends with the one of its check; the answer of one that cannot is given to its check.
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
        write_conversions(world, function, source);
        let check = check_name(world.name(interface), name);
        let check_arguments = check_arguments(function);
        let names = names(function, has_error(world, function));
        let call = format!("self.services.{module}.{}({names})", snake(name));
        let full = format!("{}.{name}", world.name(interface));
        // A replay answers from the recording before the check and the service (AG-11).
        writeln!(
            source,
            "let recorded = match self.record(\"{full}\", {}) {{ recording::Hook::Answer(given) => {{ {} }} \
             hook => hook.begun() }};",
            recorded_arguments(function),
            given_now(world, function)
        )
        .unwrap();
        if has_error(world, function) {
            writeln!(
                source,
                "if let Err(error) = self.checks.{check}({check_arguments}) {{ recording::refused(recorded, &error); \
                 return Ok(Err(error.into())); }}"
            )
            .unwrap();
            writeln!(source, "let answer = {call};").unwrap();
        } else {
            writeln!(source, "let answer = {call};").unwrap();
            writeln!(
                source,
                "let answer = self.checks.{check}({}answer);",
                with_comma(&check_arguments)
            )
            .unwrap();
        }
        writeln!(source, "recording::answered(recorded, &answer);").unwrap();
        writeln!(
            source,
            "Ok({})\n}}",
            result_value(world, function, "answer")
        )
        .unwrap();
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
        write_conversions(world, function, source);
        let check = check_name(world.name(interface), name);
        let check_arguments = check_arguments(function);
        let names = names(function, has_error(world, function));
        let call = format!("service.{}({names}).await", snake(name));
        // The arguments are recorded before the check, with the call of the plugin that runs now; a replay answers
        // from the recording instead, before the check and the service (AG-11).
        let hook = format!(
            "state.record(\"{}.{name}\", {})",
            world.name(interface),
            recorded_arguments(function)
        );
        let given = given_later(world, function);
        let answered = "recording::answered(recorded, &answer);";
        match (&function.result, has_error(world, function)) {
            (_, true) => {
                writeln!(
                    source,
                    "let begun = accessor.with(|mut access| {{ let state = access.get(); match {hook} {{ \
                     recording::Hook::Answer(given) => Err(given), hook => Ok((state.services.{module}.clone(), \
                     state.checks.{check}({check_arguments}), hook.begun())) }} }});"
                )
                .unwrap();
                writeln!(
                    source,
                    "async move {{ let (service, check, recorded) = match begun {{ Err(given) => {{ {given} }} \
                     Ok(begun) => begun }};\nif let Err(error) = check.await {{ recording::refused(recorded, &error); \
                     return Ok(Err(error.into())); }}\nlet answer = {call};\n{answered}\nOk({}) }}\n}}",
                    result_value(world, function, "answer")
                )
                .unwrap();
            }
            (Some(_), false) => {
                writeln!(
                    source,
                    "let begun = accessor.with(|mut access| {{ let state = access.get(); match {hook} {{ \
                     recording::Hook::Answer(given) => Err(given), hook => Ok((state.services.{module}.clone(), \
                     state.checks.clone(), hook.begun())) }} }});"
                )
                .unwrap();
                let checked = format!("checks.{check}({}answer)", with_comma(&check_arguments));
                writeln!(
                    source,
                    "async move {{ let (service, checks, recorded) = match begun {{ Err(given) => {{ {given} }} \
                     Ok(begun) => begun }};\nlet answer = {call};\nlet answer = {checked};\n{answered}\nOk({}) }}\n}}",
                    result_value(world, function, "answer")
                )
                .unwrap();
            }
            (None, false) => {
                writeln!(
                    source,
                    "let begun = accessor.with(|mut access| {{ let state = access.get(); match {hook} {{ \
                     recording::Hook::Answer(given) => Err(given), hook => {{ state.checks.{check}({check_arguments}); \
                     Ok((state.services.{module}.clone(), hook.begun())) }} }} }});"
                )
                .unwrap();
                writeln!(
                    source,
                    "async move {{ let (service, recorded) = match begun {{ Err(given) => {{ {given} }} \
                     Ok(begun) => begun }};\n{call};\nrecording::answered(recorded, &());\nOk(()) }}\n}}"
                )
                .unwrap();
            }
        }
    }
    writeln!(source, "}}\n").unwrap();
}

/// What a function of a service gives the plugin from a recording at a replay, at once (a function that does not
/// wait): `given` is the answer the recording has, or none when it has no such call.
fn given_now(world: &World, function: &Function) -> String {
    match (&function.result, has_error(world, function)) {
        (_, true) => format!(
            "let answer = given.result::<{}>(); return Ok({});",
            ok_type(world, function),
            result_value(world, function, "answer")
        ),
        (Some(result), false) => format!(
            "let answer: {} = given.value(); return Ok({});",
            rust_type(world, result, "api"),
            result_value(world, function, "answer")
        ),
        (None, false) => "given.value::<()>(); return Ok(());".to_owned(),
    }
}

/// The same for a function that waits: a call the recording has as cancelled never answers.
fn given_later(world: &World, function: &Function) -> String {
    match (&function.result, has_error(world, function)) {
        (_, true) => format!(
            "let answer = given.wait_result::<{}>().await; return Ok({});",
            ok_type(world, function),
            result_value(world, function, "answer")
        ),
        (Some(result), false) => format!(
            "let answer: {} = given.wait_value().await; return Ok({});",
            rust_type(world, result, "api"),
            result_value(world, function, "answer")
        ),
        (None, false) => "given.wait_value::<()>().await; return Ok(());".to_owned(),
    }
}

/// The type of the value of `result<T, api-error>` of the API: `T`, or `()`.
fn ok_type(world: &World, function: &Function) -> String {
    let Some(Type::Id(id)) = &function.result else {
        unreachable!("has_error")
    };
    let TypeDefKind::Result(result) = &world.resolve.types[original(world.resolve, *id)].kind
    else {
        unreachable!("has_error")
    };
    result
        .ok
        .as_ref()
        .map_or("()".to_owned(), |ty| rust_type(world, ty, "api"))
}

/// What makes the arguments of a call as a recording keeps them, by their names in the TypeScript of the SDK: called
/// only when the plugin is recorded.
fn recorded_arguments(function: &Function) -> String {
    let arguments: Vec<String> = function
        .params
        .iter()
        .map(|param| {
            format!(
                "(\"{}\", {}.to_json())",
                lower_camel(&param.name),
                snake(&param.name)
            )
        })
        .collect();
    match arguments.is_empty() {
        true => "Vec::new".to_owned(),
        false => format!("|| vec![{}]", arguments.join(", ")),
    }
}

/// `let name: <type of the API> = <conversion>;` for each parameter.
fn write_conversions(world: &World, function: &Function, source: &mut String) {
    for param in &function.params {
        let name = snake(&param.name);
        writeln!(
            source,
            "let {name}: {} = {};",
            rust_type(world, &param.ty, "api"),
            convert(world, &param.ty, &name)
        )
        .unwrap();
    }
}

/// The arguments for the service; cloned when its check needs them after the call.
fn names(function: &Function, checked_before: bool) -> String {
    let names = function
        .params
        .iter()
        .map(|param| match checked_before || is_copied(&param.ty) {
            true => snake(&param.name),
            false => format!("{}.clone()", snake(&param.name)),
        });
    names.collect::<Vec<_>>().join(", ")
}

fn with_comma(arguments: &str) -> String {
    match arguments {
        "" => String::new(),
        arguments => format!("{arguments}, "),
    }
}

/// `documents.read` → `documents_read`.
fn check_name(interface: &str, function: &str) -> String {
    format!("{}_{}", snake(interface), snake(function))
}

/// Whether the function answers with `result<_, api-error>`.
fn has_error(world: &World, function: &Function) -> bool {
    let Some(Type::Id(id)) = &function.result else {
        return false;
    };
    let TypeDefKind::Result(result) = &world.resolve.types[original(world.resolve, *id)].kind
    else {
        return false;
    };
    matches!(result.err, Some(Type::Id(err)) if world.owner(err).1 == "api-error")
}

/// Whether a value of the type is copied: numbers, `bool`, `char`.
fn is_copied(ty: &Type) -> bool {
    !matches!(ty, Type::String | Type::Id(_))
}

/// The parameters of a check: what it reads, by reference.
fn check_params(world: &World, function: &Function) -> String {
    let params = function.params.iter().map(|param| {
        let ty = match &param.ty {
            Type::String => "&str".to_owned(),
            ty if is_copied(ty) => rust_type(world, ty, "api"),
            Type::Id(id) => match &world.resolve.types[original(world.resolve, *id)].kind {
                TypeDefKind::List(inner) => format!("&[{}]", rust_type(world, inner, "api")),
                _ => format!("&{}", rust_type(world, &param.ty, "api")),
            },
            _ => unreachable!("is_copied"),
        };
        format!(", {}: {ty}", snake(&param.name))
    });
    params.collect()
}

fn check_arguments(function: &Function) -> String {
    let arguments = function
        .params
        .iter()
        .map(|param| match is_copied(&param.ty) {
            true => snake(&param.name),
            false => format!("&{}", snake(&param.name)),
        });
    arguments.collect::<Vec<_>>().join(", ")
}

/// The trait of the checks: a method for every function of every imported interface, and their names.
fn write_checks(world: &World, source: &mut String) {
    let mut names = Vec::new();
    writeln!(
        source,
        "/// The check of every function of the world that a third-party plugin calls (PL-14, docs/decisions/0078): \
         `permissions.rs` decides by `webcyclone_core::PERMISSION_RULES`. A function that answers with an error is \
         refused before its service is called; the answer of one that cannot is given to its check, which keeps what \
         the plugin may see."
    )
    .unwrap();
    writeln!(source, "pub(crate) trait Checks: Send + Sync + 'static {{").unwrap();
    for &interface in &world.imports {
        let interface_name = world.name(interface);
        for (name, function, is_async) in world.functions(interface) {
            names.push(format!("\"{interface_name}.{name}\""));
            let check = check_name(interface_name, name);
            let params = check_params(world, function);
            writeln!(source, "/// `{interface_name}.{name}`.").unwrap();
            match (has_error(world, function), is_async, &function.result) {
                (true, false, _) => writeln!(
                    source,
                    "fn {check}(&self{params}) -> Result<(), api::errors::ApiError>;"
                ),
                (true, true, _) => writeln!(
                    source,
                    "fn {check}(&self{params}) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;"
                ),
                (false, _, Some(result)) => {
                    let result = rust_type(world, result, "api");
                    writeln!(source, "fn {check}(&self{params}, answer: {result}) -> {result};")
                }
                (false, _, None) => writeln!(source, "fn {check}(&self{params});"),
            }
            .unwrap();
        }
    }
    writeln!(source, "}}\n").unwrap();
    writeln!(
        source,
        "/// Every function of the world that a plugin calls, `<interface>.<function>`: each has its check."
    )
    .unwrap();
    writeln!(source, "#[cfg_attr(not(test), allow(dead_code))]").unwrap();
    writeln!(
        source,
        "pub const SERVICES: &[&str] = &[{}];\n",
        names.join(", ")
    )
    .unwrap();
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
            writeln!(
                source,
                "let recorded = self.record(\"{interface_name}.{name}\", {});",
                recorded_arguments(function)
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
                "self.call(\"{interface_name}.{name}\", recorded, move |accessor, engine| Box::pin(async move {{ engine.webcyclone_plugin_{module}().call_{}(accessor{}).await }}), |value| {ok})",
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
    writeln!(
        source,
        "// What only built-in plugins answer is not in the world."
    )
    .unwrap();
    writeln!(source, "..api::Handlers::default()\n}}\n}}").unwrap();
}
