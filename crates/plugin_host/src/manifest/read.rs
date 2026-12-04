//! The values of TOML for the generated reader (`generated.rs`): what a key, a table, a list, a case and a number
//! are, and what is wrong when they are not. Every error knows where in the text it is.

use std::ops::Range;

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};
use webcyclone_core::{ErrorCode, api::values::Value as SettingValue};

/// A value of the file with where it is.
pub(crate) type Value<'i> = Spanned<DeValue<'i>>;

/// What is wrong with a value, before it is an error of the API: [`super::parse`] makes the place of it.
#[derive(Debug)]
pub(crate) struct Wrong {
    pub(crate) code: ErrorCode,
    /// Where in the text, in bytes.
    pub(crate) span: Range<usize>,
    /// The keys from the top of the file: `tool-window`, `[1]`, `icon`.
    pub(crate) path: Vec<String>,
    pub(crate) message: String,
    pub(crate) expected: String,
    pub(crate) fix: String,
}

impl Wrong {
    fn new(
        code: ErrorCode,
        span: Range<usize>,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code,
            span,
            path: Vec::new(),
            message: message.into(),
            expected: expected.into(),
            fix: fix.into(),
        }
    }

    /// The same inside `key`.
    fn at(mut self, key: impl Into<String>) -> Self {
        self.path.insert(0, key.into());
        self
    }

    /// `tool-window[1].icon`.
    pub(crate) fn path(&self) -> String {
        let mut path = String::new();
        for key in &self.path {
            if !path.is_empty() && !key.starts_with('[') {
                path.push('.');
            }
            path.push_str(key);
        }
        path
    }
}

/// What a value is, for the messages.
fn kind(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "a string",
        DeValue::Integer(_) => "an integer",
        DeValue::Float(_) => "a number with a fraction",
        DeValue::Boolean(_) => "a boolean",
        DeValue::Datetime(_) => "a date",
        DeValue::Array(_) => "an array",
        DeValue::Table(_) => "a table",
    }
}

fn wrong_type(value: &Value<'_>, expected: &str) -> Wrong {
    Wrong::new(
        ErrorCode::ManifestWrongType,
        value.span(),
        format!("{} where {expected} is expected", kind(value.get_ref())),
        expected,
        format!("write {expected} here"),
    )
}

/// The keys of a table, each taken at most once; the ones nobody took are unknown.
pub(crate) struct Fields<'v, 'i> {
    span: Range<usize>,
    entries: Vec<Entry<'v, 'i>>,
    /// The keys that were asked for, for the message about an unknown one.
    asked: Vec<&'static str>,
}

struct Entry<'v, 'i> {
    key: &'v str,
    span: Range<usize>,
    value: &'v Value<'i>,
    taken: bool,
}

pub(crate) fn table<'v, 'i>(value: &'v Value<'i>) -> Result<Fields<'v, 'i>, Wrong> {
    let DeValue::Table(table) = value.get_ref() else {
        return Err(wrong_type(value, "a table"));
    };
    let mut entries: Vec<Entry<'v, 'i>> = table
        .iter()
        .map(|(key, value)| Entry {
            key: key.get_ref().as_ref(),
            span: key.span(),
            value,
            taken: false,
        })
        .collect();
    entries.sort_by_key(|entry| entry.span.start);
    Ok(Fields {
        span: value.span(),
        entries,
        asked: Vec::new(),
    })
}

impl<'v, 'i> Fields<'v, 'i> {
    fn take(&mut self, key: &'static str) -> Option<&'v Value<'i>> {
        self.asked.push(key);
        let entry = self.entries.iter_mut().find(|entry| entry.key == key)?;
        entry.taken = true;
        Some(entry.value)
    }

    pub(crate) fn required<T>(
        &mut self,
        key: &'static str,
        read: impl Fn(&Value<'i>) -> Result<T, Wrong>,
    ) -> Result<T, Wrong> {
        match self.take(key) {
            Some(value) => read(value).map_err(|wrong| wrong.at(key)),
            None => Err(Wrong::new(
                ErrorCode::ManifestMissingKey,
                self.span.start..self.span.start,
                format!("the key `{key}` is missing"),
                format!("`{key}` in this table"),
                format!("add `{key} = …`"),
            )),
        }
    }

    pub(crate) fn optional<T>(
        &mut self,
        key: &'static str,
        read: impl Fn(&Value<'i>) -> Result<T, Wrong>,
    ) -> Result<Option<T>, Wrong> {
        match self.take(key) {
            Some(value) => read(value).map(Some).map_err(|wrong| wrong.at(key)),
            None => Ok(None),
        }
    }

    /// Absent: empty.
    pub(crate) fn list<T>(
        &mut self,
        key: &'static str,
        item: impl Fn(&Value<'i>) -> Result<T, Wrong>,
    ) -> Result<Vec<T>, Wrong> {
        match self.take(key) {
            Some(value) => list(value, item).map_err(|wrong| wrong.at(key)),
            None => Ok(Vec::new()),
        }
    }

    /// Absent: `false`.
    pub(crate) fn flag(&mut self, key: &'static str) -> Result<bool, Wrong> {
        Ok(self.optional(key, boolean)?.unwrap_or(false))
    }

    /// A record whose fields may all be absent: absent, it is what an empty table gives.
    pub(crate) fn table_or_empty<T>(
        &mut self,
        key: &'static str,
        read: impl Fn(&Value<'i>) -> Result<T, Wrong>,
    ) -> Result<T, Wrong> {
        match self.take(key) {
            Some(value) => read(value).map_err(|wrong| wrong.at(key)),
            None => read(&Spanned::new(
                self.span.start..self.span.start,
                DeValue::Table(DeTable::new()),
            )),
        }
    }

    /// The array of tables `[[key]]`: each value with where it starts.
    pub(crate) fn tables<T>(
        &mut self,
        key: &'static str,
        read: impl Fn(&Value<'i>) -> Result<T, Wrong>,
    ) -> Result<Vec<(usize, T)>, Wrong> {
        let Some(value) = self.take(key) else {
            return Ok(Vec::new());
        };
        let DeValue::Array(array) = value.get_ref() else {
            let wrong = wrong_type(value, &format!("an array of tables `[[{key}]]`"));
            return Err(wrong.at(key));
        };
        let items = array.as_ref().iter().enumerate();
        let read = items.map(|(index, item)| {
            let read = read(item).map_err(|wrong| wrong.at(format!("[{index}]")).at(key))?;
            Ok((item.span().start, read))
        });
        read.collect()
    }

    /// A key nobody asked for is an error: a typo must not drop a permission or a contribution silently.
    pub(crate) fn end(self) -> Result<(), Wrong> {
        let Some(unknown) = self.entries.iter().find(|entry| !entry.taken) else {
            return Ok(());
        };
        let known: Vec<String> = self.asked.iter().map(|key| format!("`{key}`")).collect();
        Err(Wrong::new(
            ErrorCode::ManifestUnknownKey,
            unknown.span.clone(),
            format!("unknown key `{}`", unknown.key),
            match known.is_empty() {
                true => "no keys in this table".to_owned(),
                false => format!("one of {}", known.join(", ")),
            },
            "correct the name of the key or remove it",
        ))
    }
}

pub(crate) fn list<'i, T>(
    value: &Value<'i>,
    item: impl Fn(&Value<'i>) -> Result<T, Wrong>,
) -> Result<Vec<T>, Wrong> {
    let DeValue::Array(array) = value.get_ref() else {
        return Err(wrong_type(value, "an array"));
    };
    let items = array.as_ref().iter().enumerate();
    let read =
        items.map(|(index, value)| item(value).map_err(|wrong| wrong.at(format!("[{index}]"))));
    read.collect()
}

pub(crate) fn string(value: &Value<'_>) -> Result<String, Wrong> {
    match value.get_ref() {
        DeValue::String(text) => Ok(text.to_string()),
        _ => Err(wrong_type(value, "a string")),
    }
}

pub(crate) fn boolean(value: &Value<'_>) -> Result<bool, Wrong> {
    match value.get_ref() {
        DeValue::Boolean(boolean) => Ok(*boolean),
        _ => Err(wrong_type(value, "`true` or `false`")),
    }
}

fn integer(value: &Value<'_>) -> Result<i128, Wrong> {
    match value.get_ref() {
        DeValue::Integer(integer) => i128::from_str_radix(integer.as_str(), integer.radix())
            .map_err(|_| wrong_type(value, "an integer")),
        _ => Err(wrong_type(value, "an integer")),
    }
}

/// Every number of WIT has a reader; the generated code calls the ones the contract has.
macro_rules! integers {
    ($($name:ident: $type:ty),* $(,)?) => {
        $(
            #[allow(dead_code)]
            pub(crate) fn $name(value: &Value<'_>) -> Result<$type, Wrong> {
                let integer = integer(value)?;
                <$type>::try_from(integer).map_err(|_| {
                    Wrong::new(
                        ErrorCode::ManifestWrongType,
                        value.span(),
                        format!("{integer} is out of range"),
                        format!("an integer from {} to {}", <$type>::MIN, <$type>::MAX),
                        "write a smaller number",
                    )
                })
            }
        )*
    };
}

integers!(u8: u8, u16: u16, u32: u32, u64: u64, s8: i8, s16: i16, s32: i32, s64: i64);

pub(crate) fn f64(value: &Value<'_>) -> Result<f64, Wrong> {
    match value.get_ref() {
        DeValue::Float(float) => float
            .as_str()
            .replace('_', "")
            .parse()
            .map_err(|_| wrong_type(value, "a number")),
        DeValue::Integer(_) => Ok(integer(value)? as f64),
        _ => Err(wrong_type(value, "a number")),
    }
}

#[allow(dead_code)]
pub(crate) fn f32(value: &Value<'_>) -> Result<f32, Wrong> {
    f64(value).map(|number| number as f32)
}

/// The case of an enum: its name as a string.
pub(crate) fn enumeration(value: &Value<'_>, cases: &[&str]) -> Result<usize, Wrong> {
    let DeValue::String(name) = value.get_ref() else {
        return Err(wrong_type(value, &format!("one of {}", listed(cases))));
    };
    cases
        .iter()
        .position(|case| case == name)
        .ok_or_else(|| unknown_value(value, name, cases))
}

fn listed(cases: &[&str]) -> String {
    let cases: Vec<String> = cases.iter().map(|case| format!("\"{case}\"")).collect();
    cases.join(", ")
}

fn unknown_value(value: &Value<'_>, name: &str, cases: &[&str]) -> Wrong {
    Wrong::new(
        ErrorCode::ManifestUnknownValue,
        value.span(),
        format!("unknown value `{name}`"),
        format!("one of {}", listed(cases)),
        "correct the value",
    )
}

/// The case of a variant: a string for a case without a payload, a table of one key for one with it. The
/// number of the case and its payload.
pub(crate) fn variant<'v, 'i>(
    value: &'v Value<'i>,
    cases: &[(&str, bool)],
) -> Result<(usize, Option<&'v Value<'i>>), Wrong> {
    let names: Vec<&str> = cases.iter().map(|(name, _)| *name).collect();
    let expected = || {
        let forms = cases.iter().map(|(name, payload)| match payload {
            true => format!("{{ {name} = … }}"),
            false => format!("\"{name}\""),
        });
        format!("one of {}", forms.collect::<Vec<_>>().join(", "))
    };
    let (name, payload) = match value.get_ref() {
        DeValue::String(name) => (name.as_ref(), None),
        DeValue::Table(table) if table.len() == 1 => {
            let Some((name, payload)) = table.iter().next() else {
                return Err(wrong_type(value, &expected()));
            };
            (name.get_ref().as_ref(), Some(payload))
        }
        _ => return Err(wrong_type(value, &expected())),
    };
    let Some(case) = names.iter().position(|case| *case == name) else {
        return Err(unknown_value(value, name, &names));
    };
    match (cases[case].1, payload) {
        (true, None) => Err(Wrong::new(
            ErrorCode::ManifestWrongType,
            value.span(),
            format!("`{name}` needs a value"),
            format!("{{ {name} = … }}"),
            format!("write `{{ {name} = … }}`"),
        )),
        (false, Some(_)) => Err(Wrong::new(
            ErrorCode::ManifestWrongType,
            value.span(),
            format!("`{name}` has no value"),
            format!("\"{name}\""),
            format!("write `\"{name}\"`"),
        )),
        (_, payload) => Ok((case, payload)),
    }
}

/// The payload that [`variant`] found for a case with one.
pub(crate) fn payload<'v, 'i>(
    value: &'v Value<'i>,
    payload: Option<&'v Value<'i>>,
) -> Result<&'v Value<'i>, Wrong> {
    payload.ok_or_else(|| no_case(value))
}

/// Reads the payload of the case `case`.
pub(crate) fn within<'i, T>(
    payload: &Value<'i>,
    case: &str,
    read: impl Fn(&Value<'i>) -> Result<T, Wrong>,
) -> Result<T, Wrong> {
    read(payload).map_err(|wrong| wrong.at(case))
}

/// What [`variant`] cannot give.
pub(crate) fn no_case(value: &Value<'_>) -> Wrong {
    Wrong::new(
        ErrorCode::ManifestWrongType,
        value.span(),
        "the case of this value is not known",
        "a case of the variant",
        "correct the value",
    )
}

/// The value of a setting: the TOML value of its kind.
pub(crate) fn value(value: &Value<'_>) -> Result<SettingValue, Wrong> {
    Ok(match value.get_ref() {
        DeValue::Boolean(boolean) => SettingValue::Boolean(*boolean),
        DeValue::Integer(_) => SettingValue::Integer(s64(value)?),
        DeValue::Float(_) => SettingValue::Number(f64(value)?),
        DeValue::String(text) => SettingValue::Text(text.to_string()),
        DeValue::Array(_) => SettingValue::Texts(list(value, string)?),
        DeValue::Datetime(_) | DeValue::Table(_) => {
            return Err(wrong_type(
                value,
                "a boolean, an integer, a number, a string or an array of strings",
            ));
        }
    })
}
