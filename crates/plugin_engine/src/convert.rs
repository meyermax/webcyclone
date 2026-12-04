//! What the generated bindings (`generated.rs`) are made of: values of JavaScript to values of the world and
//! back, strictly, with the place of a wrong value in the message, and the limit of the size of what the plugin
//! gives the host (`limits.response-bytes`), counted before anything is copied out of JavaScript (PL-16).

use std::cell::Cell;

use rquickjs::{
    Array, Ctx, Exception, Function, IntoJs, Object, Persistent, TypedArray, Value,
    function::Rest,
};

use crate::bindings::webcyclone::plugin::errors::ApiError;

/// Why a value of JavaScript is not a value of the world.
#[derive(Debug)]
pub enum Wrong {
    /// JavaScript threw while it was read: a getter, a proxy.
    Js(rquickjs::Error),
    /// The value has another shape; `place` is where in it: `edits[0].range.start`.
    Value { place: String, message: String },
    /// More than the limit: the bytes counted so far.
    TooBig(u64),
}

impl From<rquickjs::Error> for Wrong {
    fn from(error: rquickjs::Error) -> Self {
        Wrong::Js(error)
    }
}

pub type Conv<T> = Result<T, Wrong>;

fn wrong<T>(message: impl Into<String>) -> Conv<T> {
    Err(Wrong::Value { place: String::new(), message: message.into() })
}

/// The same error one level deeper: `name` goes in front of its place.
fn within(wrong: Wrong, name: &str) -> Wrong {
    match wrong {
        Wrong::Value { place, message } => {
            let place = match (place.is_empty(), place.starts_with('[')) {
                (true, _) => name.to_owned(),
                (false, true) => format!("{name}{place}"),
                (false, false) => format!("{name}.{place}"),
            };
            Wrong::Value { place, message }
        }
        other => other,
    }
}

thread_local! {
    /// What may still be copied out of JavaScript for the current value; `u64::MAX`: no limit.
    static BUDGET: Cell<u64> = const { Cell::new(u64::MAX) };
    /// `limits.response-bytes`.
    static LIMIT: Cell<u64> = const { Cell::new(16 << 20) };
    /// `(string) => string.length`: the length of a string without copying it.
    static LENGTH: std::cell::RefCell<Option<Persistent<Function<'static>>>> = const { std::cell::RefCell::new(None) };
}

pub fn set_limit(bytes: u64) {
    LIMIT.set(bytes);
}

/// The limit of one value given to the host: what a service is given, what a handler returns. Nested ones (a
/// getter that calls a service while a value is read) have their own; the outer one goes on after them.
pub struct Budget(u64);

impl Budget {
    pub fn start() -> Budget {
        Budget(BUDGET.replace(LIMIT.get()))
    }
}

impl Drop for Budget {
    fn drop(&mut self) {
        BUDGET.set(self.0);
    }
}

fn spend(bytes: u64) -> Conv<()> {
    let left = BUDGET.get();
    if bytes > left {
        let limit = LIMIT.get();
        return Err(Wrong::TooBig(limit.saturating_sub(left).saturating_add(bytes)));
    }
    BUDGET.set(left - bytes);
    Ok(())
}

/// Called once per runtime of a plugin, before its code runs.
pub fn install(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    let length: Function = ctx.eval("(string) => string.length")?;
    LENGTH.with_borrow_mut(|cell| *cell = Some(Persistent::save(ctx, length)));
    Ok(())
}

pub fn uninstall() {
    LENGTH.with_borrow_mut(|cell| *cell = None);
}

fn type_name(value: &Value<'_>) -> &'static str {
    if value.is_undefined() {
        "undefined"
    } else if value.is_null() {
        "null"
    } else if value.is_bool() {
        "a boolean"
    } else if value.is_number() {
        "a number"
    } else if value.is_string() {
        "a string"
    } else if value.is_array() {
        "an array"
    } else if value.is_function() {
        "a function"
    } else if value.is_object() {
        "an object"
    } else {
        "another value"
    }
}

// From JavaScript.

pub fn to_bool<'js>(_ctx: &Ctx<'js>, value: Value<'js>) -> Conv<bool> {
    match value.as_bool() {
        Some(value) => Ok(value),
        None => wrong(format!("expected a boolean, got {}", type_name(&value))),
    }
}

fn number(value: &Value<'_>) -> Conv<f64> {
    match value.as_number() {
        Some(number) => Ok(number),
        None => wrong(format!("expected a number, got {}", type_name(value))),
    }
}

/// The largest integer a number holds exactly: 2^53 - 1.
const SAFE: f64 = 9_007_199_254_740_991.0;

fn integer(value: &Value<'_>) -> Conv<i64> {
    let number = number(value)?;
    if number.fract() != 0.0 || !number.is_finite() {
        return wrong(format!("expected an integer, got {number}"));
    }
    if number.abs() > SAFE {
        return wrong(format!("{number} is beyond 2^53, a number does not hold it exactly"));
    }
    Ok(number as i64)
}

pub fn to_int<'js, T: TryFrom<i64>>(_ctx: &Ctx<'js>, value: Value<'js>) -> Conv<T> {
    let integer = integer(&value)?;
    match T::try_from(integer) {
        Ok(value) => Ok(value),
        Err(_) => wrong(format!("{integer} is out of the range of {}", std::any::type_name::<T>())),
    }
}

#[allow(dead_code, reason = "for a type of WIT that the contract has no value of yet")]
pub fn to_u64<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<u64> {
    to_int(ctx, value)
}

pub fn to_s64<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<i64> {
    to_int(ctx, value)
}

pub fn to_f64<'js>(_ctx: &Ctx<'js>, value: Value<'js>) -> Conv<f64> {
    number(&value)
}

#[allow(dead_code, reason = "for a type of WIT that the contract has no value of yet")]
pub fn to_f32<'js>(_ctx: &Ctx<'js>, value: Value<'js>) -> Conv<f32> {
    Ok(number(&value)? as f32)
}

pub fn to_string<'js>(_ctx: &Ctx<'js>, value: Value<'js>) -> Conv<String> {
    let Some(string) = value.as_string() else {
        return wrong(format!("expected a string, got {}", type_name(&value)));
    };
    // UTF-16 units first: a string that is too long is not copied. One unit is one byte of UTF-8 or more.
    let length = LENGTH.with_borrow(|length| -> Conv<u64> {
        let Some(length) = length else {
            return Ok(0);
        };
        let function = length.clone().restore(string.ctx())?;
        Ok(function.call::<_, f64>((string.clone(),))? as u64)
    })?;
    spend(length)?;
    let text = string.to_string()?;
    spend((text.len() as u64).saturating_sub(length))?;
    Ok(text)
}

#[allow(dead_code, reason = "for a type of WIT that the contract has no value of yet")]
pub fn to_char<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<char> {
    let text = to_string(ctx, value)?;
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(char), None) => Ok(char),
        _ => wrong(format!("expected one character, got {text:?}")),
    }
}

pub fn to_bytes<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<Vec<u8>> {
    if let Ok(array) = TypedArray::<u8>::from_value(value.clone()) {
        // Reading the memory of the array directly is `unsafe` in rquickjs: byte by byte instead.
        let length = array.len();
        spend(length as u64)?;
        let object = array.as_object();
        let mut bytes = Vec::with_capacity(length);
        for index in 0..length {
            bytes.push(object.get::<_, u8>(index as u32)?);
        }
        return Ok(bytes);
    }
    if value.is_array() {
        return to_list(ctx, value, |ctx, value| to_int::<u8>(ctx, value));
    }
    wrong(format!("expected a Uint8Array, got {}", type_name(&value)))
}

pub fn to_list<'js, T>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    mut item: impl FnMut(&Ctx<'js>, Value<'js>) -> Conv<T>,
) -> Conv<Vec<T>> {
    let Some(array) = value.as_array() else {
        return wrong(format!("expected an array, got {}", type_name(&value)));
    };
    let length = array.len();
    // A few bytes per item whatever it is, so an array of empty items is counted too.
    spend(length as u64 * 8)?;
    let mut items = Vec::with_capacity(length.min(1024));
    for index in 0..length {
        let value: Value = array.get(index)?;
        items.push(item(ctx, value).map_err(|wrong| within(wrong, &format!("[{index}]")))?);
    }
    Ok(items)
}

pub fn to_option<'js, T>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    item: impl FnOnce(&Ctx<'js>, Value<'js>) -> Conv<T>,
) -> Conv<Option<T>> {
    if value.is_undefined() || value.is_null() {
        return Ok(None);
    }
    item(ctx, value).map(Some)
}

pub fn object<'js>(_ctx: &Ctx<'js>, value: Value<'js>) -> Conv<Object<'js>> {
    match value.into_object() {
        Some(object) if !object.is_array() && !object.is_function() => Ok(object),
        Some(object) => wrong(format!("expected an object, got {}", type_name(&object.into_value()))),
        None => wrong("expected an object"),
    }
}

pub fn field<'js, T>(
    ctx: &Ctx<'js>,
    object: &Object<'js>,
    name: &str,
    read: impl FnOnce(&Ctx<'js>, Value<'js>) -> Conv<T>,
) -> Conv<T> {
    let value: Value = object.get(name)?;
    read(ctx, value).map_err(|wrong| within(wrong, name))
}

/// `{ tag, val }`.
pub fn variant<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<(String, Value<'js>)> {
    let object = object(ctx, value)?;
    let tag = field(ctx, &object, "tag", |ctx, value| to_string(ctx, value))?;
    Ok((tag, object.get("val")?))
}

pub fn payload<'js, T>(
    ctx: &Ctx<'js>,
    value: Value<'js>,
    read: impl FnOnce(&Ctx<'js>, Value<'js>) -> Conv<T>,
) -> Conv<T> {
    read(ctx, value).map_err(|wrong| within(wrong, "val"))
}

pub fn enum_case<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<String> {
    to_string(ctx, value)
}

pub fn unknown_case(what: &str, got: &str, expected: &[&str]) -> Wrong {
    let got: String = got.chars().take(80).collect();
    let message = format!("{got:?} is none of {}", expected.join(", "));
    Wrong::Value { place: what.to_owned(), message }
}

/// An argument of a service; a wrong one throws `TypeError` with the place.
pub fn arg<'js, T>(
    ctx: &Ctx<'js>,
    args: &Rest<Value<'js>>,
    function: &str,
    index: usize,
    name: &str,
    read: impl FnOnce(&Ctx<'js>, Value<'js>) -> Conv<T>,
) -> rquickjs::Result<T> {
    let value = args.0.get(index).cloned().unwrap_or_else(|| Value::new_undefined(ctx.clone()));
    read(ctx, value).map_err(|wrong| throw(ctx, &format!("{function}: argument {name}"), wrong))
}

/// A wrong value as an exception of JavaScript.
pub fn throw(ctx: &Ctx<'_>, place: &str, wrong: Wrong) -> rquickjs::Error {
    match wrong {
        Wrong::Js(error) => error,
        Wrong::Value { place: inner, message } => {
            let place = if inner.is_empty() {
                place.to_owned()
            } else if inner.starts_with('[') {
                format!("{place}{inner}")
            } else {
                format!("{place}, {inner}")
            };
            Exception::throw_type(ctx, &format!("{place}: {message}"))
        }
        Wrong::TooBig(bytes) => Exception::throw_range(
            ctx,
            &format!("{place}: {bytes} bytes or more, the limit is {}", LIMIT.get()),
        ),
    }
}

// To JavaScript.

#[allow(dead_code, reason = "for a type of WIT that the contract has no value of yet")]
pub fn from_u64<'js>(ctx: &Ctx<'js>, value: u64) -> rquickjs::Result<Value<'js>> {
    if value as f64 > SAFE {
        return Err(Exception::throw_range(ctx, &format!("{value} is beyond 2^53")));
    }
    (value as f64).into_js(ctx)
}

pub fn from_s64<'js>(ctx: &Ctx<'js>, value: i64) -> rquickjs::Result<Value<'js>> {
    if (value as f64).abs() > SAFE {
        return Err(Exception::throw_range(ctx, &format!("{value} is beyond 2^53")));
    }
    (value as f64).into_js(ctx)
}

#[allow(dead_code, reason = "for a type of WIT that the contract has no value of yet")]
pub fn from_char<'js>(ctx: &Ctx<'js>, value: char) -> rquickjs::Result<Value<'js>> {
    value.to_string().into_js(ctx)
}

pub fn from_bytes<'js>(ctx: &Ctx<'js>, value: Vec<u8>) -> rquickjs::Result<Value<'js>> {
    Ok(TypedArray::<u8>::new(ctx.clone(), value)?.into_value())
}

pub fn from_list<'js, T>(
    ctx: &Ctx<'js>,
    value: Vec<T>,
    mut item: impl FnMut(&Ctx<'js>, T) -> rquickjs::Result<Value<'js>>,
) -> rquickjs::Result<Value<'js>> {
    let array = Array::new(ctx.clone())?;
    for (index, value) in value.into_iter().enumerate() {
        array.set(index, item(ctx, value)?)?;
    }
    Ok(array.into_value())
}

pub fn from_option<'js, T>(
    ctx: &Ctx<'js>,
    value: Option<T>,
    item: impl FnOnce(&Ctx<'js>, T) -> rquickjs::Result<Value<'js>>,
) -> rquickjs::Result<Value<'js>> {
    match value {
        Some(value) => item(ctx, value),
        None => Ok(Value::new_undefined(ctx.clone())),
    }
}

/// A case of a variant: `{ tag, val }`.
pub fn case<'js>(ctx: &Ctx<'js>, tag: &str, val: Option<Value<'js>>) -> rquickjs::Result<Value<'js>> {
    let object = Object::new(ctx.clone())?;
    object.set("tag", tag)?;
    if let Some(val) = val {
        object.set("val", val)?;
    }
    Ok(object.into_value())
}

/// An `ApiError` of the SDK, the class.
pub fn api_error<'js>(ctx: &Ctx<'js>, error: ApiError) -> rquickjs::Result<Value<'js>> {
    crate::errors::api_error_object(ctx, error)
}

/// Throws an `ApiError` of the SDK.
pub fn throw_api_error(ctx: &Ctx<'_>, error: ApiError) -> rquickjs::Error {
    match api_error(ctx, error) {
        Ok(value) => ctx.throw(value),
        Err(error) => error,
    }
}

/// A value of the bindings given to a function of `wit-bindgen` the way it takes it: a borrowed `&str`, `&[T]`,
/// `Option<&T>` or the owned value itself. The type comes from the parameter.
pub trait Pass<'a, T> {
    fn pass(&'a self) -> T;
}

impl<'a, T: Clone> Pass<'a, T> for T {
    fn pass(&'a self) -> T {
        self.clone()
    }
}

impl<'a, T> Pass<'a, &'a T> for T {
    fn pass(&'a self) -> &'a T {
        self
    }
}

impl<'a> Pass<'a, &'a str> for String {
    fn pass(&'a self) -> &'a str {
        self
    }
}

impl<'a, T> Pass<'a, &'a [T]> for Vec<T> {
    fn pass(&'a self) -> &'a [T] {
        self
    }
}

impl<'a> Pass<'a, Option<&'a str>> for Option<String> {
    fn pass(&'a self) -> Option<&'a str> {
        self.as_deref()
    }
}

impl<'a, T> Pass<'a, Option<&'a [T]>> for Option<Vec<T>> {
    fn pass(&'a self) -> Option<&'a [T]> {
        self.as_deref()
    }
}

impl<'a, T> Pass<'a, Option<&'a T>> for Option<T> {
    fn pass(&'a self) -> Option<&'a T> {
        self.as_ref()
    }
}
