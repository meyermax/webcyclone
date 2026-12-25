//! What stands for `{{name}}` in a request (RN-98): a variable of the file, one of the environment that a person chose, or a
//! value that is made up when the request is sent. The environments are in `http-client.env.json`, and the ones that nobody
//! else sees in `http-client.private.env.json` beside it, which is not for git.

use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{BuildHasher as _, Hasher as _, RandomState},
    ops::Range,
    path::Path,
    time::{Duration, SystemTime},
};

use serde_json::Value;

use super::{
    Field,
    sign_in::{Secure, sign_in_of, token_name},
};

/// The files with the environments, the one whose values count first at the end.
pub const FILES: [&str; 2] = ["http-client.env.json", "http-client.private.env.json"];
/// The values of every environment.
const SHARED: &str = "$shared";
/// How the connection is made and who signs in: nothing to put into a request.
const NO_VALUES: [&str; 2] = ["SSLConfiguration", "Security"];
/// A variable may stand in the value of another one, so deep.
const DEEPEST: usize = 10;
/// The longest word that is made up.
const LONGEST: u64 = 1_000;

/// The environments of a project, by their names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environments {
    values: BTreeMap<String, BTreeMap<String, String>>,
    /// How the connection is made and who signs in, by the environment (R28).
    secure: BTreeMap<String, Secure>,
}

impl Environments {
    /// Puts the environments of a file over the ones that are there; the paths in it are from its `directory`. An error is
    /// for the person: what is wrong and where.
    pub fn read(&mut self, text: &str, directory: &Path) -> Result<(), String> {
        let read: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let Value::Object(environments) = read else {
            return Err("an object with an object for each environment is expected".to_owned());
        };
        for (name, values) in environments {
            let Value::Object(values) = values else {
                return Err(format!("the environment {name} is no object"));
            };
            let secure = self.secure.entry(name.clone()).or_default();
            let known = self.values.entry(name).or_default();
            for (key, value) in values {
                match NO_VALUES.contains(&key.as_str()) {
                    true => secure.read(&key, &value, directory),
                    false => put(known, key, value),
                }
            }
        }
        Ok(())
    }

    /// The names that a person chooses from.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let names = self.values.keys().map(String::as_str);
        names.filter(|name| *name != SHARED)
    }

    /// The certificates and the sign-ins of an environment with the ones of all.
    pub fn secure(&self, name: Option<&str>) -> Secure {
        let shared = self.secure.get(SHARED).cloned().unwrap_or_default();
        let own = name.and_then(|name| self.secure.get(name));
        own.map_or_else(|| shared.clone(), |own| own.over(&shared))
    }

    /// The names of the values of every environment.
    pub fn variables(&self) -> BTreeSet<String> {
        let values = self.values.values();
        values.flat_map(BTreeMap::keys).cloned().collect()
    }

    /// The values of an environment with the ones of all; without one only the latter.
    pub fn of(&self, name: Option<&str>) -> BTreeMap<String, String> {
        let mut values = self.values.get(SHARED).cloned().unwrap_or_default();
        if let Some(own) = name.and_then(|name| self.values.get(name)) {
            values.extend(own.clone());
        }
        values
    }
}

/// A value inside of another one has the names of both with a dot between them.
fn put(values: &mut BTreeMap<String, String>, name: String, value: Value) {
    let text = match value {
        Value::Object(inside) => {
            for (key, value) in inside {
                put(values, format!("{name}.{key}"), value);
            }
            return;
        }
        Value::String(text) => text,
        Value::Null => String::new(),
        other => other.to_string(),
    };
    values.insert(name, text);
}

/// Where a value that is made up comes from: the clock and the chance of the system, or the ones of a test.
pub struct Chance {
    pub now: SystemTime,
    pub next: Box<dyn FnMut() -> u64 + Send>,
}

impl Default for Chance {
    /// The keys of a table of the standard library: seeded by the system, and no secret is made of them.
    fn default() -> Self {
        Self {
            now: SystemTime::now(),
            next: Box::new(|| RandomState::new().build_hasher().finish()),
        }
    }
}

/// A text with its variables, and the names that nobody knows with where they are in the text before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    pub text: String,
    pub unknown: Vec<(String, Range<usize>)>,
}

/// Puts the values into the texts of one request.
pub struct Fill<'a> {
    /// The ones of the file count before the ones of the environment; of two the last one.
    pub file: &'a [Field],
    pub environment: &'a BTreeMap<String, String>,
    pub chance: Chance,
}

impl Fill<'_> {
    pub fn fill(&mut self, text: &str) -> Filled {
        self.filled(text, &BTreeSet::new())
    }

    /// `inside`: the variables whose values the text is a part of, so that none stands in itself.
    fn filled(&mut self, text: &str, inside: &BTreeSet<String>) -> Filled {
        let mut filled = Filled::default();
        let mut from = 0;
        for place in places(text) {
            filled.text.push_str(&text[from..place.start]);
            let name = text[place.start + 2..place.end - 2].trim();
            match self.value(name, inside) {
                Some(value) => filled.text.push_str(&value),
                None => {
                    filled.text.push_str(&text[place.clone()]);
                    filled.unknown.push((name.to_owned(), place.clone()));
                }
            }
            from = place.end;
        }
        filled.text.push_str(&text[from..]);
        filled
    }

    fn value(&mut self, name: &str, inside: &BTreeSet<String>) -> Option<String> {
        // The token of a sign-in was asked for before the request is filled.
        if let Some(id) = sign_in_of(name) {
            return self.environment.get(&token_name(id)).cloned();
        }
        if let Some(name) = name.strip_prefix('$') {
            return self.made_up(name);
        }
        if inside.contains(name) || inside.len() == DEEPEST {
            return None;
        }
        let own = self.file.iter().rfind(|field| field.name.text == name);
        let value = match own {
            Some(field) => field.value.text.clone(),
            None => self.environment.get(name)?.clone(),
        };
        let mut inside = inside.clone();
        inside.insert(name.to_owned());
        let filled = self.filled(&value, &inside);
        filled.unknown.is_empty().then_some(filled.text)
    }

    /// `$uuid`, `$timestamp`, `$random.integer(1, 6)`…
    fn made_up(&mut self, name: &str) -> Option<String> {
        let (name, given) = match name.split_once('(') {
            Some((name, given)) => (name.trim(), given.strip_suffix(')')?),
            None => (name.trim(), ""),
        };
        let given = given.split(',').map(str::trim).filter(|it| !it.is_empty());
        let numbers = given.map(str::parse::<i64>).collect::<Result<Vec<_>, _>>();
        let numbers = numbers.ok()?;
        let since = self.chance.now.duration_since(SystemTime::UNIX_EPOCH);
        let since = since.unwrap_or_default();
        Some(match (name, &numbers[..]) {
            ("uuid" | "random.uuid", []) => self.uuid(),
            ("timestamp", []) => since.as_secs().to_string(),
            ("isoTimestamp", []) => iso(since),
            ("randomInt", []) => self.between(0, 1_000)?.to_string(),
            ("random.integer", []) => self.between(0, 1_000)?.to_string(),
            ("random.integer", [from, to]) => self.between(*from, *to)?.to_string(),
            ("random.alphabetic", [length]) => self.word(*length, 52)?,
            ("random.alphanumeric", [length]) => self.word(*length, 63)?,
            ("random.hexadecimal", [length]) => {
                let length = length_of(*length)?;
                let digits = (0..length).map(|_| (self.chance.next)() % 16);
                digits.map(|digit| format!("{digit:x}")).collect()
            }
            ("random.email", []) => format!("{}@example.com", self.word(10, 26)?),
            _ => return None,
        })
    }

    /// A number from the first one up to the second, which is none of them.
    fn between(&mut self, from: i64, to: i64) -> Option<i64> {
        let width = to.checked_sub(from).filter(|width| *width > 0)?;
        Some(from + ((self.chance.next)() % width as u64) as i64)
    }

    fn word(&mut self, length: i64, of: u64) -> Option<String> {
        const LETTERS: &[u8; 63] =
            b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_";
        let length = length_of(length)?;
        let letters = (0..length).map(|_| (self.chance.next)() % of);
        Some(letters.map(|at| char::from(LETTERS[at as usize])).collect())
    }

    /// The version 4 of RFC 9562.
    fn uuid(&mut self) -> String {
        let (high, low) = ((self.chance.next)(), (self.chance.next)());
        let high = high & 0xffff_ffff_ffff_0fff | 0x4000;
        let low = low & 0x3fff_ffff_ffff_ffff | 0x8000_0000_0000_0000;
        format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            high >> 32,
            high >> 16 & 0xffff,
            high & 0xffff,
            low >> 48,
            low & 0xffff_ffff_ffff,
        )
    }
}

fn length_of(length: i64) -> Option<u64> {
    let length = u64::try_from(length).ok()?;
    (1..=LONGEST).contains(&length).then_some(length)
}

/// Where the `{{…}}` of a text are, with their brackets. One goes to the end of its line at most.
pub fn places(text: &str) -> Vec<Range<usize>> {
    let mut places = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("{{").map(|at| from + at) {
        let rest = &text[start + 2..];
        let line = rest.find('\n').unwrap_or(rest.len());
        match rest[..line].find("}}") {
            Some(end) => {
                from = start + 2 + end + 2;
                places.push(start..from);
            }
            None => from = start + 2,
        }
    }
    places
}

/// `2026-12-25T07:49:00.123Z`.
fn iso(since: Duration) -> String {
    let seconds = since.as_secs();
    let (days, seconds) = (seconds / 86_400, seconds % 86_400);
    // The days from the first of March of the year 0: a leap day is the last one of its year then.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}.{:03}Z",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60,
        since.subsec_millis(),
    )
}

#[cfg(test)]
mod tests {
    use super::{super::parse, *};

    fn chance(seconds: u64) -> Chance {
        let mut next = 0;
        Chance {
            now: SystemTime::UNIX_EPOCH + Duration::from_millis(seconds * 1_000 + 45),
            next: Box::new(move || {
                next += 1;
                next
            }),
        }
    }

    fn filled(file: &str, environment: &BTreeMap<String, String>, text: &str) -> Filled {
        let file = parse(file);
        let mut fill = Fill {
            file: &file.variables,
            environment,
            chance: chance(1_766_648_940),
        };
        fill.fill(text)
    }

    /// R27, RN-98: the private file counts before the other one, an environment before what all of them share.
    #[test]
    fn r27_rn98_the_environments_of_two_files() {
        let mut environments = Environments::default();
        let open = r#"{"$shared": {"port": 80, "host": "all"},
            "dev": {"host": "localhost", "port": 3000, "user": {"name": "anna", "admin": true}},
            "prod": {"host": "example.com", "SSLConfiguration": {"verify": false}}}"#;
        environments.read(open, Path::new("")).unwrap();
        environments
            .read(
                r#"{"dev": {"token": "secret", "port": 3001}}"#,
                Path::new(""),
            )
            .unwrap();
        assert_eq!(environments.names().collect::<Vec<_>>(), ["dev", "prod"]);
        let values = |name| {
            let values = environments.of(name).into_iter();
            values
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
        };
        let dev = [
            "host=localhost",
            "port=3001",
            "token=secret",
            "user.admin=true",
            "user.name=anna",
        ];
        assert_eq!(values(Some("dev")), dev);
        assert_eq!(values(Some("prod")), ["host=example.com", "port=80"]);
        assert_eq!(values(None), ["host=all", "port=80"]);
        assert_eq!(values(Some("gone")), ["host=all", "port=80"]);
        for wrong in ["", "[]", r#"{"dev": 3}"#] {
            assert!(environments.read(wrong, Path::new("")).is_err(), "{wrong}");
        }
    }

    /// R27, RN-98: a variable of the file counts before the one of the environment, one may stand in another, and what
    /// nobody knows stays and is told.
    #[test]
    fn r27_rn98_the_variables_are_filled() {
        let environment = BTreeMap::from([("host", "dev"), ("port", "80"), ("own", "{{own}}")]);
        let environment = environment.into_iter();
        let environment = environment.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let environment = environment.collect();
        let file = "@host = old\n@host = local\n@base = http://{{host}}:{{ port }}\nGET a\n";
        let text = "{{base}}/{{gone}}?a={{port}}&b={{{\n{{own}} }}";
        let result = filled(file, &environment, text);
        assert_eq!(
            result.text,
            "http://local:80/{{gone}}?a=80&b={{{\n{{own}} }}"
        );
        let unknown: Vec<&str> = result
            .unknown
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(
            unknown,
            ["gone", "own"],
            "one that is in itself has no value"
        );
        assert_eq!(&text[result.unknown[0].1.clone()], "{{gone}}");
    }

    /// R27, RN-98: the values that are made up have their forms.
    #[test]
    fn r27_rn98_the_values_that_are_made_up() {
        let made = |text: &str| filled("", &BTreeMap::new(), text);
        assert_eq!(made("{{$timestamp}}").text, "1766648940");
        assert_eq!(made("{{$isoTimestamp}}").text, "2025-12-25T07:49:00.045Z");
        let uuid = "00000000-0000-4001-8000-000000000002";
        assert_eq!(made("{{$uuid}}").text, uuid);
        assert_eq!(made("{{$random.integer(5, 7)}}").text, "6");
        assert_eq!(made("{{$random.alphabetic(3)}}").text, "bcd");
        assert_eq!(made("{{$random.hexadecimal(2)}}").text, "12");
        for wrong in [
            "$random.integer(7, 5)",
            "$random.alphabetic(-1)",
            "$gone",
            "$uuid(3)",
            "$random.alphabetic(x)",
        ] {
            let wrong = format!("{{{{{wrong}}}}}");
            assert_eq!(made(&wrong).unknown.len(), 1, "{wrong}");
        }
        let leap = |days: u64| iso(Duration::from_secs(days * 86_400));
        assert_eq!(leap(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(leap(19_782), "2024-02-29T00:00:00.000Z");
        assert_eq!(leap(19_783), "2024-03-01T00:00:00.000Z");
        let mut chance = Chance::default();
        assert_ne!((chance.next)(), (chance.next)());
    }
}
