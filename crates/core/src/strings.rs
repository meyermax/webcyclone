//! Texts of plugins (QA-4).

use std::collections::BTreeMap;

use crate::{
    api::{errors::ApiError, manifest::StringResource, texts::MessageArgument},
    error::ErrorCode,
};

/// The language that always exists (docs/decisions/0001).
const FALLBACK: &str = "en";

/// The string resources of one plugin.
#[derive(Debug, Default)]
pub(crate) struct Strings {
    /// Locale, key, text.
    texts: BTreeMap<String, BTreeMap<String, String>>,
}

impl Strings {
    pub(crate) fn parse(resources: &[StringResource], plugin: &str) -> Result<Self, ApiError> {
        let mut texts = BTreeMap::new();
        for resource in resources {
            let StringResource { locale, toml } = resource;
            let invalid = |message: String, expected: &str, fix: &str| {
                let place = format!("plugin {plugin}, strings `{locale}`");
                ErrorCode::StringsInvalidResource.error(place, message, expected, fix)
            };
            let table = toml.parse::<toml::Table>().map_err(|error| {
                invalid(
                    error.to_string().trim_end().to_owned(),
                    "a TOML document",
                    "correct the syntax",
                )
            })?;
            let mut keys = BTreeMap::new();
            flatten(table, "", &mut keys).map_err(|problem| match problem {
                KeyProblem::NotText(key) => invalid(
                    format!("`{key}` is not a string"),
                    "tables and strings only",
                    "make the value a string",
                ),
                KeyProblem::Repeated(key) => invalid(
                    format!("the text `{key}` is given twice"),
                    "one text per key",
                    "remove one of them; a quoted key with dots is the same as a table",
                ),
            })?;
            if texts.insert(locale.clone(), keys).is_some() {
                return Err(invalid(
                    "the language is listed twice".to_owned(),
                    "one resource per language",
                    "join the resources",
                ));
            }
        }
        Ok(Self { texts })
    }

    /// The text in this language; without it, in English.
    pub(crate) fn text(&self, key: &str, locale: &str) -> Option<&str> {
        [locale, FALLBACK]
            .into_iter()
            .find_map(|locale| self.texts.get(locale)?.get(key))
            .map(String::as_str)
    }

    /// A language whose text is nothing but spaces.
    pub(crate) fn blank_in(&self, key: &str) -> Option<&str> {
        let mut languages = self.texts.iter();
        let (locale, _) = languages.find(|(_, texts)| {
            let text = texts.get(key);
            text.is_some_and(|text| text.trim().is_empty())
        })?;
        Some(locale)
    }

    /// The text of a key in every language that has it.
    pub(crate) fn in_every_language(&self, key: &str) -> impl Iterator<Item = (&str, &str)> {
        self.texts
            .iter()
            .filter_map(move |(locale, texts)| Some((locale.as_str(), texts.get(key)?.as_str())))
    }

    pub(crate) fn has_english(&self, key: &str) -> bool {
        self.text(key, FALLBACK).is_some()
    }
}

/// The text with the values of the arguments in the place of `%{name}`. A name without an argument stays
/// as it is written. Values are not looked into.
pub(crate) fn substitute(text: &str, arguments: &[MessageArgument]) -> String {
    substitute_at_most(text, arguments, usize::MAX)
}

/// The same with a text of at most `most` characters: the values are not copied past that.
pub(crate) fn substitute_at_most<'a>(
    text: &str,
    arguments: &'a [MessageArgument],
    most: usize,
) -> String {
    // One character more than is shown, so that the ellipsis says that there was more.
    let short = |value: &'a str| match value.len() > most {
        true => value
            .char_indices()
            .nth(most + 1)
            .map_or(value, |(end, _)| &value[..end]),
        false => value,
    };
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("%{") {
        // A name of a value may stand in the text many times; a character has at most four bytes.
        if result.len() > most.saturating_mul(4) {
            break;
        }
        result.push_str(before);
        let argument = after.split_once('}').and_then(|(name, after)| {
            let argument = arguments.iter().find(|argument| argument.name == name)?;
            Some((argument, after))
        });
        match argument {
            Some((argument, after)) => {
                result.push_str(short(&argument.value));
                rest = after;
            }
            None => {
                result.push_str("%{");
                rest = after;
            }
        }
    }
    result.push_str(rest);
    crate::shown::cut(&mut result, most);
    result
}

/// What is wrong with a key.
enum KeyProblem {
    NotText(String),
    Repeated(String),
}

/// Nested tables joined with dots.
fn flatten(
    table: toml::Table,
    prefix: &str,
    texts: &mut BTreeMap<String, String>,
) -> Result<(), KeyProblem> {
    for (name, value) in table {
        let key = match prefix {
            "" => name,
            prefix => format!("{prefix}.{name}"),
        };
        match value {
            toml::Value::Table(table) => flatten(table, &key, texts)?,
            // `"a.b" = …` and `[a]` with `b = …` are different keys of TOML and the same text.
            toml::Value::String(_) if texts.contains_key(&key) => {
                return Err(KeyProblem::Repeated(key));
            }
            toml::Value::String(text) => {
                texts.insert(key, text);
            }
            _ => return Err(KeyProblem::NotText(key)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource(locale: &str, toml: &str) -> StringResource {
        StringResource {
            locale: locale.into(),
            toml: toml.into(),
        }
    }

    #[test]
    fn qa4_a_text_is_found_by_its_path_and_english_replaces_a_missing_one() {
        let english = "top = \"Top\"\n[commands]\ngreet = \"Greet\"\n[commands.more]\nx = \"X\"";
        let russian = "[commands]\ngreet = \"Привет\"";
        let strings =
            Strings::parse(&[resource("en", english), resource("ru", russian)], "a").unwrap();

        assert_eq!(strings.text("commands.greet", "ru"), Some("Привет"));
        assert_eq!(strings.text("commands.greet", "en"), Some("Greet"));
        assert_eq!(strings.text("commands.more.x", "ru"), Some("X"));
        assert_eq!(strings.text("top", "de"), Some("Top"));
        assert_eq!(strings.text("commands", "en"), None);
        assert!(strings.has_english("top"));
        assert!(!strings.has_english("bottom"));
    }

    #[test]
    fn qa4_the_arguments_of_a_message_get_into_its_text() {
        let arguments = [("name", "a.ts"), ("count", "3"), ("trick", "%{name}")];
        let arguments = arguments.map(|(name, value)| MessageArgument {
            name: name.into(),
            value: value.into(),
        });
        for (text, expected) in [
            ("", ""),
            ("no arguments, 100%", "no arguments, 100%"),
            ("%{name}: %{count}", "a.ts: 3"),
            ("%{count}%{count}", "33"),
            ("%{unknown} in %{name}", "%{unknown} in a.ts"),
            ("%{trick}", "%{name}"),
            ("%{name", "%{name"),
            ("%{%{name}", "%{a.ts"),
        ] {
            assert_eq!(substitute(text, &arguments), expected, "{text}");
        }
    }

    #[test]
    fn ag6_a_broken_resource_is_reported_with_its_language_and_place() {
        let error = Strings::parse(&[resource("en", "a = \"1\"\nb = [")], "p").unwrap_err();
        assert_eq!(error.code, "strings.invalid-resource");
        assert_eq!(error.place, "plugin p, strings `en`");
        assert!(error.message.contains("line 2"), "{}", error.message);

        let error = Strings::parse(&[resource("en", "[a]\nb = 1")], "p").unwrap_err();
        assert_eq!(error.message, "`a.b` is not a string");

        for (toml, key) in [
            ("\"x.y\" = \"1\"\n[x]\ny = \"2\"", "x.y"),
            ("[a]\n\"b.c\" = \"1\"\n[a.b]\nc = \"2\"", "a.b.c"),
            ("x = \"1\"\n[\"\"]\nx = \"2\"", "x"),
        ] {
            let error = Strings::parse(&[resource("ru", toml)], "p").unwrap_err();
            assert_eq!(error.code, "strings.invalid-resource");
            assert_eq!(error.place, "plugin p, strings `ru`");
            assert_eq!(error.message, format!("the text `{key}` is given twice"));
        }
        Strings::parse(&[resource("en", "x.y = \"1\"\n[a]\ny = \"2\"")], "p").unwrap();

        let twice = [resource("en", ""), resource("en", "")];
        let error = Strings::parse(&twice, "p").unwrap_err();
        assert_eq!(error.message, "the language is listed twice");
    }

    /// PL-16, AR-4: a message with a long value is as long as what is shown, however often the value stands in it.
    #[test]
    fn s7_pl16_a_message_with_a_long_value_is_cut() {
        let long = [MessageArgument {
            name: "what".into(),
            value: "ж".repeat(1 << 20),
        }];
        let message = substitute_at_most("said: %{what}", &long, 10);
        assert_eq!(message, "said: жжжж…");
        let often = "%{what}".repeat(10_000);
        assert_eq!(substitute_at_most(&often, &long, 10).chars().count(), 11);
        assert_eq!(substitute_at_most("%{what}", &long[..0], 10), "%{what}");
        assert_eq!(substitute("%{what}", &long).chars().count(), 1 << 20);
    }
}
