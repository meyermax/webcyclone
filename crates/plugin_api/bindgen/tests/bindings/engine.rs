//! WIT to the bindings of the engine module (`crates/plugin_engine/src/generated.rs`, docs/decisions/0071).
//!
//! The engine is QuickJS in WASM; its Rust types of the world come from `wit-bindgen`. This writes what joins
//! them to JavaScript, with the conventions of the SDK (`plugin-sdk/webcyclone.d.ts`):
//!
//! - a record is an object with the fields in lower camel case; an enum is the name of its case;
//! - a variant is `{ tag, val }`, without `val` for a case without a payload;
//! - `option<T>` is the value or `undefined`; `list<u8>` is a `Uint8Array`, other lists are arrays;
//! - `s64` and `u64` are numbers, refused beyond 2^53;
//! - a service is a function of the object of its interface in the module `webcyclone:plugin`; `async` gives
//!   a promise; `result<T, api-error>` returns `T` or throws `ApiError`;
//! - a handler calls the method of the object that the entry module exports by default, `commandHandler.run`;
//!   it may return the value or a promise, and throws `ApiError` to end with an error.
//!
//! The conversions themselves are in `crates/plugin_engine/src/convert.rs`, the calls in `calls.rs`.

use std::fmt::Write as _;

use wit_parser::{Function, InterfaceId, Type, TypeDefKind, TypeId};

use crate::{
    generator::{camel, format, snake, write_docs},
    world::{World, is_event, lower_camel, original},
};

const HEADER: &str = "\
//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/engine.rs`. Do
//! not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! Values of the world and values of JavaScript, the services of the module `webcyclone:plugin`, the handlers.

use rquickjs::{Ctx, Function, IntoJs, Object, Value, function::Rest};

use crate::{
    bindings::{exports::webcyclone::plugin as handlers, webcyclone::plugin as wit},
    convert::{self as cv, Conv, Pass as _},
};
";

/// The source of `generated.rs` of the engine, formatted.
pub fn generate(world: &World) -> String {
    let mut source = HEADER.to_owned();
    writeln!(source, "\n/// Version of the API (PL-4).").unwrap();
    writeln!(
        source,
        "pub const API_VERSION: &str = \"{}\";\n",
        world.version()
    )
    .unwrap();

    for (interface, name, id) in world.types() {
        Types { world, interface }.write_into_js(name, id, &mut source);
    }
    writeln!(source, "/// From values of JavaScript; errors name the place in the value. Every type has one, also the ones").unwrap();
    writeln!(source, "/// that only the host gives.").unwrap();
    writeln!(
        source,
        "#[allow(dead_code)]\npub mod from_js {{\nuse super::*;\n"
    )
    .unwrap();
    for (interface, name, id) in world.types() {
        Types { world, interface }.write_from_js(name, id, &mut source);
    }
    writeln!(source, "}}\n").unwrap();

    write_services(world, &mut source);
    for &interface in &world.exports {
        write_handler(world, interface, &mut source);
    }
    format(&source)
}

struct Types<'a> {
    world: &'a World<'a>,
    interface: InterfaceId,
}

impl Types<'_> {
    fn path(&self, name: &str) -> String {
        format!(
            "wit::{}::{}",
            snake(self.world.name(self.interface)),
            camel(name)
        )
    }

    fn write_into_js(&self, name: &str, id: TypeId, source: &mut String) {
        let resolve = self.world.resolve;
        let path = self.path(name);
        writeln!(source, "impl<'js> IntoJs<'js> for {path} {{").unwrap();
        writeln!(
            source,
            "fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {{"
        )
        .unwrap();
        match &resolve.types[id].kind {
            TypeDefKind::Record(record) => {
                writeln!(source, "let object = Object::new(ctx.clone())?;").unwrap();
                for field in &record.fields {
                    let value = into_js(
                        self.world,
                        &field.ty,
                        &format!("self.{}", snake(&field.name)),
                    );
                    if is_option(self.world, &field.ty) {
                        // An absent field is not there at all: `x?: T`.
                        let value = into_js(self.world, &field.ty, "value");
                        writeln!(
                            source,
                            "if let value @ Some(_) = self.{} {{ object.set(\"{}\", {value}?)?; }}",
                            snake(&field.name),
                            lower_camel(&field.name)
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            source,
                            "object.set(\"{}\", {value}?)?;",
                            lower_camel(&field.name)
                        )
                        .unwrap();
                    }
                }
                writeln!(source, "Ok(object.into_value())").unwrap();
            }
            TypeDefKind::Variant(variant) => {
                writeln!(source, "match self {{").unwrap();
                for case in &variant.cases {
                    let pattern = format!("Self::{}", camel(&case.name));
                    match &case.ty {
                        Some(ty) => writeln!(
                            source,
                            "{pattern}(value) => cv::case(ctx, \"{}\", Some({}?)),",
                            case.name,
                            into_js(self.world, ty, "value")
                        ),
                        None => writeln!(
                            source,
                            "{pattern} => cv::case(ctx, \"{}\", None),",
                            case.name
                        ),
                    }
                    .unwrap();
                }
                writeln!(source, "}}").unwrap();
            }
            TypeDefKind::Enum(cases) => {
                writeln!(source, "let case = match self {{").unwrap();
                for case in &cases.cases {
                    writeln!(source, "Self::{} => \"{}\",", camel(&case.name), case.name).unwrap();
                }
                writeln!(source, "}};\ncase.into_js(ctx)").unwrap();
            }
            _ => unreachable!("World::types gives defined types"),
        }
        writeln!(source, "}}\n}}\n").unwrap();
    }

    fn write_from_js(&self, name: &str, id: TypeId, source: &mut String) {
        let resolve = self.world.resolve;
        let path = self.path(name);
        let function = from_js_name(self.world, id);
        write_docs("///", &resolve.types[id].docs, source);
        writeln!(
            source,
            "pub fn {function}<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<{path}> {{"
        )
        .unwrap();
        match &resolve.types[id].kind {
            TypeDefKind::Record(record) => {
                writeln!(source, "let object = cv::object(ctx, value)?;").unwrap();
                writeln!(source, "Ok({path} {{").unwrap();
                for field in &record.fields {
                    writeln!(
                        source,
                        "{}: cv::field(ctx, &object, \"{}\", |ctx, value| {})?,",
                        snake(&field.name),
                        lower_camel(&field.name),
                        from_js(self.world, &field.ty)
                    )
                    .unwrap();
                }
                writeln!(source, "}})").unwrap();
            }
            TypeDefKind::Variant(variant) => {
                writeln!(source, "let (tag, value) = cv::variant(ctx, value)?;").unwrap();
                writeln!(source, "match tag.as_str() {{").unwrap();
                for case in &variant.cases {
                    let constructor = format!("{path}::{}", camel(&case.name));
                    match &case.ty {
                        Some(ty) => writeln!(
                            source,
                            "\"{}\" => Ok({constructor}(cv::payload(ctx, value, |ctx, value| {})?)),",
                            case.name,
                            from_js(self.world, ty)
                        ),
                        None => writeln!(source, "\"{}\" => Ok({constructor}),", case.name),
                    }
                    .unwrap();
                }
                let tags: Vec<_> = variant
                    .cases
                    .iter()
                    .map(|case| format!("\"{}\"", case.name))
                    .collect();
                writeln!(
                    source,
                    "other => Err(cv::unknown_case(\"tag\", other, &[{}])),",
                    tags.join(", ")
                )
                .unwrap();
                writeln!(source, "}}").unwrap();
            }
            TypeDefKind::Enum(cases) => {
                writeln!(source, "let case = cv::enum_case(ctx, value)?;").unwrap();
                writeln!(source, "match case.as_str() {{").unwrap();
                for case in &cases.cases {
                    writeln!(
                        source,
                        "\"{}\" => Ok({path}::{}),",
                        case.name,
                        camel(&case.name)
                    )
                    .unwrap();
                }
                let names: Vec<_> = cases
                    .cases
                    .iter()
                    .map(|case| format!("\"{}\"", case.name))
                    .collect();
                writeln!(
                    source,
                    "other => Err(cv::unknown_case(\"\", other, &[{}])),",
                    names.join(", ")
                )
                .unwrap();
                writeln!(source, "}}").unwrap();
            }
            _ => unreachable!("World::types gives defined types"),
        }
        writeln!(source, "}}\n").unwrap();
    }
}

/// `from_js::text_position`.
fn from_js_name(world: &World, id: TypeId) -> String {
    let (interface, name) = world.owner(id);
    format!("{}_{}", snake(world.name(interface)), snake(name))
}

fn is_option(world: &World, ty: &Type) -> bool {
    let Type::Id(id) = ty else {
        return false;
    };
    matches!(
        world.resolve.types[original(world.resolve, *id)].kind,
        TypeDefKind::Option(_)
    )
}

/// An expression of `rquickjs::Result<Value<'js>>` for the Rust value `value` of the type, with `ctx` in scope.
fn into_js(world: &World, ty: &Type, value: &str) -> String {
    match ty {
        Type::U64 => format!("cv::from_u64(ctx, {value})"),
        Type::S64 => format!("cv::from_s64(ctx, {value})"),
        Type::Char => format!("cv::from_char(ctx, {value})"),
        Type::ErrorContext => panic!("error-context is not in the contract"),
        Type::Id(id) => {
            let id = original(world.resolve, *id);
            match &world.resolve.types[id].kind {
                TypeDefKind::Option(inner) => format!(
                    "cv::from_option(ctx, {value}, |ctx, value| {})",
                    into_js(world, inner, "value")
                ),
                TypeDefKind::List(Type::U8) => format!("cv::from_bytes(ctx, {value})"),
                TypeDefKind::List(inner) => format!(
                    "cv::from_list(ctx, {value}, |ctx, value| {})",
                    into_js(world, inner, "value")
                ),
                TypeDefKind::Record(_) | TypeDefKind::Variant(_) | TypeDefKind::Enum(_) => {
                    format!("{value}.into_js(ctx)")
                }
                other => panic!("a value that is {}", other.as_str()),
            }
        }
        _ => format!("{value}.into_js(ctx)"),
    }
}

/// An expression of `Conv<T>` for the value of JavaScript `value`, with `ctx` in scope.
fn from_js(world: &World, ty: &Type) -> String {
    let number = |rust: &str| format!("cv::to_int::<{rust}>(ctx, value)");
    match ty {
        Type::Bool => "cv::to_bool(ctx, value)".to_owned(),
        Type::U8 => number("u8"),
        Type::U16 => number("u16"),
        Type::U32 => number("u32"),
        Type::S8 => number("i8"),
        Type::S16 => number("i16"),
        Type::S32 => number("i32"),
        Type::U64 => "cv::to_u64(ctx, value)".to_owned(),
        Type::S64 => "cv::to_s64(ctx, value)".to_owned(),
        Type::F32 => "cv::to_f32(ctx, value)".to_owned(),
        Type::F64 => "cv::to_f64(ctx, value)".to_owned(),
        Type::Char => "cv::to_char(ctx, value)".to_owned(),
        Type::String => "cv::to_string(ctx, value)".to_owned(),
        Type::ErrorContext => panic!("error-context is not in the contract"),
        Type::Id(id) => {
            let id = original(world.resolve, *id);
            match &world.resolve.types[id].kind {
                TypeDefKind::Option(inner) => {
                    format!(
                        "cv::to_option(ctx, value, |ctx, value| {})",
                        from_js(world, inner)
                    )
                }
                TypeDefKind::List(Type::U8) => "cv::to_bytes(ctx, value)".to_owned(),
                TypeDefKind::List(inner) => {
                    format!(
                        "cv::to_list(ctx, value, |ctx, value| {})",
                        from_js(world, inner)
                    )
                }
                TypeDefKind::Record(_) | TypeDefKind::Variant(_) | TypeDefKind::Enum(_) => {
                    format!("from_js::{}(ctx, value)", from_js_name(world, id))
                }
                other => panic!("a value that is {}", other.as_str()),
            }
        }
    }
}

/// The Rust type of `wit-bindgen` for an owned value.
fn rust_type(world: &World, ty: &Type) -> String {
    rust_type_in(world, ty, "wit")
}

/// The same with the types of the contract in `module`: `wit::text::Range`, `api::text::Range`.
pub(crate) fn rust_type_in(world: &World, ty: &Type, module: &str) -> String {
    let rust_type = |world: &World, ty: &Type| rust_type_in(world, ty, module);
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
                    let side = |ty: &Option<Type>| {
                        ty.as_ref().map_or("()".into(), |ty| rust_type(world, ty))
                    };
                    format!("Result<{}, {}>", side(&result.ok), side(&result.err))
                }
                _ => {
                    let (interface, name) = world.owner(id);
                    format!(
                        "{module}::{}::{}",
                        snake(world.name(interface)),
                        camel(name)
                    )
                }
            }
        }
    }
}

/// What a function returns: `result<T, api-error>` gives `(Some(T or None), true)`.
pub(crate) fn split_result<'a>(
    world: &'a World,
    function: &'a Function,
) -> (Option<&'a Type>, bool) {
    let Some(ty) = &function.result else {
        return (None, false);
    };
    if let Type::Id(id) = ty
        && let TypeDefKind::Result(result) = &world.resolve.types[original(world.resolve, *id)].kind
    {
        let err = result
            .err
            .as_ref()
            .expect("the error of a result is api-error");
        let Type::Id(err) = err else {
            panic!("the error of a result is api-error")
        };
        assert_eq!(
            world.owner(*err).1,
            "api-error",
            "the error of a result is api-error"
        );
        return (result.ok.as_ref(), true);
    }
    (Some(ty), false)
}

fn write_services(world: &World, source: &mut String) {
    let services: Vec<_> = world
        .imports
        .iter()
        .copied()
        .filter(|&id| !world.interface(id).functions.is_empty())
        .collect();
    writeln!(
        source,
        "/// What the module `webcyclone:plugin` exports besides `ApiError` and `apiVersion`."
    )
    .unwrap();
    let names: Vec<_> = services
        .iter()
        .map(|&id| format!("\"{}\"", lower_camel(world.name(id))))
        .collect();
    writeln!(
        source,
        "pub const SERVICES: &[&str] = &[{}];\n",
        names.join(", ")
    )
    .unwrap();
    writeln!(
        source,
        "/// The objects of the services, one per interface of the world that has functions."
    )
    .unwrap();
    writeln!(
        source,
        "pub fn services<'js>(ctx: &Ctx<'js>, exports: &rquickjs::module::Exports<'js>) -> rquickjs::Result<()> {{"
    )
    .unwrap();
    for &interface in &services {
        let name = world.name(interface);
        writeln!(source, "{{\nlet object = Object::new(ctx.clone())?;").unwrap();
        for (function_name, function, is_async) in world.functions(interface) {
            write_service(world, name, function_name, function, is_async, source);
        }
        writeln!(
            source,
            "exports.export(\"{}\", object)?;\n}}",
            lower_camel(name)
        )
        .unwrap();
    }
    writeln!(source, "Ok(())\n}}\n").unwrap();
}

fn write_service(
    world: &World,
    interface: &str,
    name: &str,
    function: &Function,
    is_async: bool,
    source: &mut String,
) {
    let place = format!("{}.{}", lower_camel(interface), lower_camel(name));
    let js_name = lower_camel(name);
    let args = if function.params.is_empty() {
        "_args"
    } else {
        "args"
    };
    writeln!(source, "object.set(\"{js_name}\", Function::new(ctx.clone(), |ctx: Ctx<'js>, {args}: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {{").unwrap();
    writeln!(source, "let ctx = &ctx;").unwrap();
    if !function.params.is_empty() {
        writeln!(source, "let budget = cv::Budget::start();").unwrap();
    }
    let mut arguments = Vec::new();
    for (index, param) in function.params.iter().enumerate() {
        let variable = format!("a_{}", snake(&param.name));
        writeln!(
            source,
            "let {variable} = cv::arg(ctx, &args, \"{place}\", {index}, \"{}\", |ctx, value| {})?;",
            lower_camel(&param.name),
            from_js(world, &param.ty)
        )
        .unwrap();
        arguments.push(variable);
    }
    if !function.params.is_empty() {
        writeln!(source, "drop(budget);").unwrap();
    }
    let module = snake(interface);
    let function_name = snake(name);
    let (ok, is_result) = split_result(world, function);
    if is_async {
        let call = format!(
            "wit::{module}::{function_name}({}).await",
            arguments.join(", ")
        );
        let settle = match (ok, is_result) {
            (Some(ty), true) => format!(
                "match result {{ Ok(value) => Ok(Ok({}?)), Err(error) => Ok(Err(cv::api_error(ctx, error)?)) }}",
                into_js(world, ty, "value")
            ),
            (None, true) => {
                "match result { Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))), Err(error) => Ok(Err(cv::api_error(ctx, error)?)) }".to_owned()
            }
            (Some(ty), false) => format!("Ok(Ok({}?))", into_js(world, ty, "result")),
            (None, false) => "{ let () = result; Ok(Ok(Value::new_undefined(ctx.clone()))) }".to_owned(),
        };
        writeln!(
            source,
            "crate::calls::import(ctx, async move {{\nlet result = {call};\ncrate::calls::Settle::new(move |ctx| {settle})\n}})"
        )
        .unwrap();
    } else {
        let passed: Vec<_> = arguments
            .iter()
            .map(|argument| format!("{argument}.pass()"))
            .collect();
        let call = format!("wit::{module}::{function_name}({})", passed.join(", "));
        match (ok, is_result) {
            (Some(ty), true) => writeln!(
                source,
                "match {call} {{ Ok(value) => {}, Err(error) => Err(cv::throw_api_error(ctx, error)) }}",
                into_js(world, ty, "value")
            ),
            (None, true) => writeln!(
                source,
                "match {call} {{ Ok(()) => Ok(Value::new_undefined(ctx.clone())), Err(error) => Err(cv::throw_api_error(ctx, error)) }}"
            ),
            (Some(ty), false) => writeln!(source, "let result = {call};\n{}", into_js(world, ty, "result")),
            (None, false) => writeln!(source, "{call};\nOk(Value::new_undefined(ctx.clone()))"),
        }
        .unwrap();
    }
    writeln!(source, "}})?.with_name(\"{js_name}\")?)?;").unwrap();
}

fn write_handler(world: &World, interface: InterfaceId, source: &mut String) {
    let name = world.name(interface);
    writeln!(
        source,
        "impl handlers::{}::Guest for crate::Engine {{",
        snake(name)
    )
    .unwrap();
    for (function_name, function, is_async) in world.functions(interface) {
        assert!(
            is_async,
            "{name}.{function_name}: a handler is an async func"
        );
        let (ok, is_result) = split_result(world, function);
        assert!(
            is_result,
            "{name}.{function_name}: a handler returns result<…, api-error>"
        );
        let params: Vec<_> = function
            .params
            .iter()
            .map(|param| format!("{}: {}", snake(&param.name), rust_type(world, &param.ty)))
            .collect();
        let ok_type = ok.map_or("()".to_owned(), |ty| rust_type(world, ty));
        writeln!(
            source,
            "async fn {}({}) -> Result<{ok_type}, wit::errors::ApiError> {{",
            snake(function_name),
            params.join(", ")
        )
        .unwrap();
        let values: Vec<_> = function
            .params
            .iter()
            .map(|param| format!("{}?", into_js(world, &param.ty, &snake(&param.name))))
            .collect();
        let result = match ok {
            Some(ty) => from_js(world, ty),
            None => "{ let _ = (ctx, value); Ok(()) }".to_owned(),
        };
        // An event of a handler object the plugin does not export is nothing to do: the plugin does not listen.
        let function = match is_event(function_name, ok) {
            true => "event",
            false => "handle",
        };
        writeln!(
            source,
            "crate::calls::{function}(\"{}\", \"{}\", move |ctx| Ok(vec![{}]), |ctx, value| {result}).await",
            lower_camel(name),
            lower_camel(function_name),
            values.join(", ")
        )
        .unwrap();
        writeln!(source, "}}").unwrap();
    }
    writeln!(source, "}}\n").unwrap();
}
