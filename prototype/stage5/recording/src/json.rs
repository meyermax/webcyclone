//! The values of the contract as JSON, the way the TypeScript declarations of the SDK show them
//! (`plugin-sdk/webcyclone.d.ts`): a record is an object with its fields in lowerCamelCase, a field that is `none`
//! is left out, a variant is `{ "tag": "<case>", "val": … }`, an enum is the string of its case, `list<u8>` is
//! text when it is UTF-8 and `{ "base64": … }` when it is not, a `result` is `{ "ok": … }` or `{ "error": … }`.
//!
//! An agent reads and edits a recording with the types it already knows from the SDK. The conversions of the
//! records, variants and enums are generated from the WIT files (`codegen.rs`); here are the ones of the
//! built-in types.

use serde_json::{Map, Number, Value};

/// A value of the contract to JSON and back.
pub trait Json: Sized {
    fn to_json(&self) -> Value;
    /// `at`: where the value is in the recording, for the error: `calls[3].host[1].answer.ok.version`.
    fn from_json(value: &Value, at: &str) -> Result<Self, String>;
    /// What a replay answers when the recording has nothing to answer with: an empty value, or for a
    /// `result` an error that says so.
    fn zero() -> Self;
    /// A list of this type: an array, except bytes.
    fn list_to_json(items: &[Self]) -> Value {
        Value::Array(items.iter().map(Json::to_json).collect())
    }
    fn list_from_json(value: &Value, at: &str) -> Result<Vec<Self>, String> {
        let Value::Array(items) = value else {
            return Err(format!("{at}: expected an array"));
        };
        items
            .iter()
            .enumerate()
            .map(|(index, item)| Self::from_json(item, &format!("{at}[{index}]")))
            .collect()
    }
}

macro_rules! integer {
    ($($ty:ty),*) => {$(
        impl Json for $ty {
            fn to_json(&self) -> Value {
                Value::from(*self)
            }
            fn from_json(value: &Value, at: &str) -> Result<Self, String> {
                let number = match value {
                    Value::Number(number) => number,
                    _ => return Err(format!("{at}: expected an integer")),
                };
                let wide = number.as_i64().map(i128::from).or_else(|| number.as_u64().map(i128::from));
                wide.and_then(|wide| <$ty>::try_from(wide).ok())
                    .ok_or_else(|| format!("{at}: expected an integer of {}", stringify!($ty)))
            }
            fn zero() -> Self {
                0
            }
        }
    )*};
}

integer!(u16, u32, u64, i8, i16, i32, i64);

impl Json for u8 {
    fn to_json(&self) -> Value {
        Value::from(*self)
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        value
            .as_u64()
            .and_then(|wide| u8::try_from(wide).ok())
            .ok_or_else(|| format!("{at}: expected a byte"))
    }
    fn zero() -> Self {
        0
    }
    fn list_to_json(items: &[Self]) -> Value {
        match std::str::from_utf8(items) {
            Ok(text) => Value::String(text.to_owned()),
            Err(_) => {
                let mut map = Map::new();
                map.insert("base64".into(), Value::String(base64(items)));
                Value::Object(map)
            }
        }
    }
    fn list_from_json(value: &Value, at: &str) -> Result<Vec<Self>, String> {
        match value {
            Value::String(text) => Ok(text.as_bytes().to_vec()),
            Value::Object(map) => match map.get("base64") {
                Some(Value::String(encoded)) => unbase64(encoded).ok_or_else(|| format!("{at}.base64: not base64")),
                _ => Err(format!("{at}: expected text or {{ \"base64\": … }}")),
            },
            _ => Err(format!("{at}: expected text or {{ \"base64\": … }}")),
        }
    }
}

impl Json for f32 {
    fn to_json(&self) -> Value {
        Number::from_f64(f64::from(*self)).map_or(Value::Null, Value::Number)
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        // The contract has no f32 whose precision a recording could lose; a narrowing is what it is.
        #[allow(clippy::cast_possible_truncation)]
        value.as_f64().map(|wide| wide as f32).ok_or_else(|| format!("{at}: expected a number"))
    }
    fn zero() -> Self {
        0.0
    }
}

impl Json for f64 {
    fn to_json(&self) -> Value {
        Number::from_f64(*self).map_or(Value::Null, Value::Number)
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        value.as_f64().ok_or_else(|| format!("{at}: expected a number"))
    }
    fn zero() -> Self {
        0.0
    }
}

impl Json for bool {
    fn to_json(&self) -> Value {
        Value::Bool(*self)
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        value.as_bool().ok_or_else(|| format!("{at}: expected true or false"))
    }
    fn zero() -> Self {
        false
    }
}

impl Json for char {
    fn to_json(&self) -> Value {
        Value::String(self.to_string())
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        let mut chars = value.as_str().map(str::chars).ok_or_else(|| format!("{at}: expected a character"))?;
        match (chars.next(), chars.next()) {
            (Some(char), None) => Ok(char),
            _ => Err(format!("{at}: expected one character")),
        }
    }
    fn zero() -> Self {
        ' '
    }
}

impl Json for String {
    fn to_json(&self) -> Value {
        Value::String(self.clone())
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        value.as_str().map(str::to_owned).ok_or_else(|| format!("{at}: expected text"))
    }
    fn zero() -> Self {
        String::new()
    }
}

impl Json for () {
    fn to_json(&self) -> Value {
        Value::Null
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        match value {
            Value::Null => Ok(()),
            _ => Err(format!("{at}: expected null")),
        }
    }
    fn zero() -> Self {}
}

impl<T: Json> Json for Vec<T> {
    fn to_json(&self) -> Value {
        T::list_to_json(self)
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        T::list_from_json(value, at)
    }
    fn zero() -> Self {
        Vec::new()
    }
}

/// `none` is `null` here; a field of a record that is `none` is left out of its object.
impl<T: Json> Json for Option<T> {
    fn to_json(&self) -> Value {
        self.as_ref().map_or(Value::Null, Json::to_json)
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        match value {
            Value::Null => Ok(None),
            value => T::from_json(value, at).map(Some),
        }
    }
    fn zero() -> Self {
        None
    }
}

impl<T: Json, E: Json> Json for Result<T, E> {
    fn to_json(&self) -> Value {
        let mut map = Map::new();
        match self {
            Ok(value) => map.insert("ok".into(), value.to_json()),
            Err(error) => map.insert("error".into(), error.to_json()),
        };
        Value::Object(map)
    }
    fn from_json(value: &Value, at: &str) -> Result<Self, String> {
        let Value::Object(map) = value else {
            return Err(format!("{at}: expected {{ \"ok\": … }} or {{ \"error\": … }}"));
        };
        match (map.get("ok"), map.get("error")) {
            (Some(ok), None) => T::from_json(ok, &format!("{at}.ok")).map(Ok),
            (None, Some(error)) => E::from_json(error, &format!("{at}.error")).map(Err),
            // `{ "ok": null }` may be written `{}` by hand.
            (None, None) => T::from_json(&Value::Null, &format!("{at}.ok")).map(Ok),
            (Some(_), Some(_)) => Err(format!("{at}: both ok and error")),
        }
    }
    /// The error of `E::zero()`: for `api-error` it says the recording has no answer (`codegen.rs`).
    fn zero() -> Self {
        Err(E::zero())
    }
}

/// A field of a record: a missing key is `null`, which only an `option` takes.
pub fn field<T: Json>(map: &Map<String, Value>, key: &str, at: &str) -> Result<T, String> {
    let at = format!("{at}.{key}");
    match map.get(key) {
        Some(value) => T::from_json(value, &at),
        None => T::from_json(&Value::Null, &at).map_err(|_| format!("{at}: missing")),
    }
}

pub fn object<'a>(value: &'a Value, at: &str) -> Result<&'a Map<String, Value>, String> {
    value.as_object().ok_or_else(|| format!("{at}: expected an object"))
}

/// `{ "tag": …, "val": … }`: the case and its value.
pub fn variant<'a>(value: &'a Value, at: &str) -> Result<(&'a str, &'a Value), String> {
    let map = object(value, at)?;
    let tag = map.get("tag").and_then(Value::as_str).ok_or_else(|| format!("{at}.tag: expected the name of a case"))?;
    Ok((tag, map.get("val").unwrap_or(&Value::Null)))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (index, byte)| word | u32::from(*byte) << (16 - 8 * index));
        for index in 0..4 {
            if index <= chunk.len() {
                text.push(char::from(ALPHABET[(word >> (18 - 6 * index) & 63) as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let digits: Vec<u32> = text
        .bytes()
        .filter(|byte| *byte != b'=')
        .map(|byte| ALPHABET.iter().position(|letter| *letter == byte).map(|at| at as u32))
        .collect::<Option<_>>()?;
    for chunk in digits.chunks(4) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (index, digit)| word | digit << (18 - 6 * index));
        for index in 0..chunk.len().saturating_sub(1) {
            bytes.push((word >> (16 - 8 * index)) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag9_bytes_are_text_or_base64_and_come_back() {
        for bytes in [b"".to_vec(), b"a".to_vec(), b"ab".to_vec(), b"abc".to_vec(), vec![0xff, 0, 1, 2, 3]] {
            let json = bytes.to_json();
            assert_eq!(Vec::<u8>::from_json(&json, "x").unwrap(), bytes, "{json}");
        }
        assert_eq!(vec![0xffu8, 0xfe].to_json().to_string(), r#"{"base64":"//4="}"#);
    }
}
