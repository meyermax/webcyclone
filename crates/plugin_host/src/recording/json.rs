//! The values of the contract as JSON, the way the TypeScript declarations of the SDK show them
//! (`plugin-sdk/webcyclone.d.ts`): a record is an object with its fields in lowerCamelCase and without a field that
//! is `none`, a variant is `{ "tag": "<case>", "val": … }`, an enum is the name of its case, `list<u8>` is text when
//! it is UTF-8 and `{ "base64": … }` when it is not, a `result` is `{ "ok": … }` or `{ "error": … }`.
//!
//! An agent reads and edits a recording with the types it knows from the SDK; nothing of it is of QuickJS (stage 6
//! checks a plugin in Rust against it). The records, variants and enums are generated from the WIT files
//! (`generated.rs`); here are the built-in types.

use serde_json::{Map, Number, Value as Json};

/// A value of the contract to JSON.
pub(crate) trait ToJson {
    fn to_json(&self) -> Json;
    /// A list of this type: an array, except bytes.
    fn list_to_json(items: &[Self]) -> Json
    where
        Self: Sized,
    {
        Json::Array(items.iter().map(ToJson::to_json).collect())
    }
}

/// JSON of a recording back to a value of the contract: what a replay gives a plugin (step 8 of stage 5).
pub(crate) trait FromJson: Sized {
    /// `at`: where the value is in the recording, for the error: `answer.ok.version`.
    fn from_json(value: &Json, at: &str) -> Result<Self, String>;
    fn list_from_json(value: &Json, at: &str) -> Result<Vec<Self>, String> {
        let Json::Array(items) = value else {
            return Err(format!("{at}: expected an array"));
        };
        let items = items.iter().enumerate();
        items
            .map(|(index, item)| Self::from_json(item, &format!("{at}[{index}]")))
            .collect()
    }
}

/// An empty value: what a replay gives the plugin for a call of a function without an error that the recording does
/// not have (AG-11), and what the tests that call every function of the contract give.
pub(crate) trait Zero {
    fn zero() -> Self;
}

macro_rules! integer {
    ($($ty:ty),*) => {$(
        impl ToJson for $ty {
            fn to_json(&self) -> Json {
                Json::from(*self)
            }
        }
        impl FromJson for $ty {
            fn from_json(value: &Json, at: &str) -> Result<Self, String> {
                let Json::Number(number) = value else {
                    return Err(format!("{at}: expected an integer"));
                };
                let wide = number
                    .as_i64()
                    .map(i128::from)
                    .or_else(|| number.as_u64().map(i128::from));
                wide.and_then(|wide| <$ty>::try_from(wide).ok())
                    .ok_or_else(|| format!("{at}: expected an integer of {}", stringify!($ty)))
            }
        }
        impl Zero for $ty {
            fn zero() -> Self {
                0
            }
        }
    )*};
}

integer!(u16, u32, u64, i8, i16, i32, i64);

impl ToJson for u8 {
    fn to_json(&self) -> Json {
        Json::from(*self)
    }
    fn list_to_json(items: &[Self]) -> Json {
        match std::str::from_utf8(items) {
            Ok(text) => Json::String(text.to_owned()),
            Err(_) => {
                let mut map = Map::new();
                map.insert("base64".into(), Json::String(base64(items)));
                Json::Object(map)
            }
        }
    }
}

impl FromJson for u8 {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let wide = value.as_u64().and_then(|wide| u8::try_from(wide).ok());
        wide.ok_or_else(|| format!("{at}: expected a byte"))
    }
    fn list_from_json(value: &Json, at: &str) -> Result<Vec<Self>, String> {
        let expected = || format!("{at}: expected text or {{ \"base64\": … }}");
        match value {
            Json::String(text) => Ok(text.as_bytes().to_vec()),
            Json::Object(map) => match map.get("base64") {
                Some(Json::String(encoded)) => {
                    unbase64(encoded).ok_or_else(|| format!("{at}.base64: not base64"))
                }
                _ => Err(expected()),
            },
            _ => Err(expected()),
        }
    }
}

impl Zero for u8 {
    fn zero() -> Self {
        0
    }
}

impl ToJson for f32 {
    fn to_json(&self) -> Json {
        Number::from_f64(f64::from(*self)).map_or(Json::Null, Json::Number)
    }
}

impl FromJson for f32 {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        // The narrowing of a value that was an f32 when it was recorded.
        #[allow(clippy::cast_possible_truncation)]
        value
            .as_f64()
            .map(|wide| wide as f32)
            .ok_or_else(|| format!("{at}: expected a number"))
    }
}

impl ToJson for f64 {
    fn to_json(&self) -> Json {
        Number::from_f64(*self).map_or(Json::Null, Json::Number)
    }
}

impl FromJson for f64 {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        value
            .as_f64()
            .ok_or_else(|| format!("{at}: expected a number"))
    }
}

impl Zero for f32 {
    fn zero() -> Self {
        0.0
    }
}

impl Zero for f64 {
    fn zero() -> Self {
        0.0
    }
}

impl ToJson for bool {
    fn to_json(&self) -> Json {
        Json::Bool(*self)
    }
}

impl FromJson for bool {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        value
            .as_bool()
            .ok_or_else(|| format!("{at}: expected true or false"))
    }
}

impl Zero for bool {
    fn zero() -> Self {
        false
    }
}

impl ToJson for char {
    fn to_json(&self) -> Json {
        Json::String(self.to_string())
    }
}

impl FromJson for char {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let mut chars = value
            .as_str()
            .map(str::chars)
            .ok_or_else(|| format!("{at}: expected a character"))?;
        match (chars.next(), chars.next()) {
            (Some(char), None) => Ok(char),
            _ => Err(format!("{at}: expected one character")),
        }
    }
}

impl ToJson for String {
    fn to_json(&self) -> Json {
        Json::String(self.clone())
    }
}

impl FromJson for String {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("{at}: expected text"))
    }
}

impl Zero for String {
    fn zero() -> Self {
        String::new()
    }
}

impl Zero for () {
    fn zero() -> Self {}
}

impl Zero for char {
    fn zero() -> Self {
        ' '
    }
}

impl ToJson for () {
    fn to_json(&self) -> Json {
        Json::Null
    }
}

impl FromJson for () {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value {
            Json::Null => Ok(()),
            _ => Err(format!("{at}: expected null")),
        }
    }
}

impl<T: ToJson> ToJson for Vec<T> {
    fn to_json(&self) -> Json {
        T::list_to_json(self)
    }
}

impl<T: FromJson> FromJson for Vec<T> {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        T::list_from_json(value, at)
    }
}

impl<T> Zero for Vec<T> {
    fn zero() -> Self {
        Vec::new()
    }
}

/// `none` is `null` here; a field of a record that is `none` is left out of its object.
impl<T: ToJson> ToJson for Option<T> {
    fn to_json(&self) -> Json {
        self.as_ref().map_or(Json::Null, ToJson::to_json)
    }
}

impl<T: FromJson> FromJson for Option<T> {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value {
            Json::Null => Ok(None),
            value => T::from_json(value, at).map(Some),
        }
    }
}

impl<T> Zero for Option<T> {
    fn zero() -> Self {
        None
    }
}

impl<T: ToJson, E: ToJson> ToJson for Result<T, E> {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        match self {
            Ok(value) => map.insert("ok".into(), value.to_json()),
            Err(error) => map.insert("error".into(), error.to_json()),
        };
        Json::Object(map)
    }
}

impl<T: FromJson, E: FromJson> FromJson for Result<T, E> {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let Json::Object(map) = value else {
            return Err(format!(
                "{at}: expected {{ \"ok\": … }} or {{ \"error\": … }}"
            ));
        };
        match (map.get("ok"), map.get("error")) {
            (Some(ok), None) => T::from_json(ok, &format!("{at}.ok")).map(Ok),
            (None, Some(error)) => E::from_json(error, &format!("{at}.error")).map(Err),
            // `{ "ok": null }` may be written `{}` by hand.
            (None, None) => T::from_json(&Json::Null, &format!("{at}.ok")).map(Ok),
            (Some(_), Some(_)) => Err(format!("{at}: both ok and error")),
        }
    }
}

/// A field of a record: `none` is left out, as TypeScript leaves out `undefined`.
pub(crate) fn put(map: &mut Map<String, Json>, key: &str, value: Json) {
    if !value.is_null() {
        map.insert(key.to_owned(), value);
    }
}

/// A case of a variant.
pub(crate) fn tagged(tag: &str, value: Option<Json>) -> Json {
    let mut map = Map::new();
    map.insert("tag".into(), Json::String(tag.to_owned()));
    if let Some(value) = value.filter(|value| !value.is_null()) {
        map.insert("val".into(), value);
    }
    Json::Object(map)
}

/// A field of a record: a missing key is `null`, which only an `option` takes.
pub(crate) fn field<T: FromJson>(
    map: &Map<String, Json>,
    key: &str,
    at: &str,
) -> Result<T, String> {
    let at = format!("{at}.{key}");
    match map.get(key) {
        Some(value) => T::from_json(value, &at),
        None => T::from_json(&Json::Null, &at).map_err(|_| format!("{at}: missing")),
    }
}

pub(crate) fn object<'a>(value: &'a Json, at: &str) -> Result<&'a Map<String, Json>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{at}: expected an object"))
}

/// `{ "tag": …, "val": … }`: the case and its value.
pub(crate) fn variant<'a>(value: &'a Json, at: &str) -> Result<(&'a str, &'a Json), String> {
    let map = object(value, at)?;
    let tag = map.get("tag").and_then(Json::as_str);
    let tag = tag.ok_or_else(|| format!("{at}.tag: expected the name of a case"))?;
    Ok((tag, map.get("val").unwrap_or(&Json::Null)))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (index, byte)| {
            word | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            match index <= chunk.len() {
                true => text.push(char::from(
                    ALPHABET[(word >> (18 - 6 * index) & 63) as usize],
                )),
                false => text.push('='),
            }
        }
    }
    text
}

pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u32> = text
        .bytes()
        .filter(|byte| *byte != b'=')
        .map(|byte| {
            let at = ALPHABET.iter().position(|letter| *letter == byte)?;
            u32::try_from(at).ok()
        })
        .collect::<Option<_>>()?;
    let mut bytes = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (index, digit)| {
            word | digit << (18 - 6 * index)
        });
        for index in 0..chunk.len().saturating_sub(1) {
            bytes.push(((word >> (16 - 8 * index)) & 0xff) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-9: bytes that are UTF-8 are text, others base64, and both come back.
    #[test]
    fn ag9_bytes_are_text_or_base64_and_come_back() {
        let lists: [Vec<u8>; 6] = [
            b"".to_vec(),
            b"a".to_vec(),
            b"ab".to_vec(),
            b"abc".to_vec(),
            vec![0xff, 0, 1, 2, 3],
            (0..=255).collect(),
        ];
        for bytes in lists {
            let json = bytes.to_json();
            let back = Vec::<u8>::from_json(&json, "x").expect("bytes come back");
            assert_eq!(back, bytes, "{json}");
        }
        assert_eq!(
            vec![0xffu8, 0xfe].to_json().to_string(),
            r#"{"base64":"//4="}"#
        );
        assert_eq!(b"hi".to_vec().to_json(), Json::String("hi".into()));
    }

    /// AG-9: a value of the wrong kind says where it is.
    #[test]
    fn ag9_a_wrong_value_says_where_it_is() {
        let problem = u32::from_json(&Json::from(-1), "answer.ok").expect_err("not a u32");
        assert_eq!(problem, "answer.ok: expected an integer of u32");
        let problem =
            Result::<(), String>::from_json(&Json::from(1), "answer").expect_err("not a result");
        assert!(problem.starts_with("answer: expected"), "{problem}");
    }
}
