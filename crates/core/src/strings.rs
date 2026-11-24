//! Texts of plugins (QA-4).

use std::collections::BTreeMap;

use crate::{
    api::{errors::ApiError, manifest::StringResource},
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
            flatten(table, "", &mut keys).map_err(|key| {
                invalid(
                    format!("`{key}` is not a string"),
                    "tables and strings only",
                    "make the value a string",
                )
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

    pub(crate) fn has_english(&self, key: &str) -> bool {
        self.text(key, FALLBACK).is_some()
    }
}

/// Nested tables joined with dots. The error is the key of a value that is not a text.
fn flatten(
    table: toml::Table,
    prefix: &str,
    texts: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    for (name, value) in table {
        let key = match prefix {
            "" => name,
            prefix => format!("{prefix}.{name}"),
        };
        match value {
            toml::Value::Table(table) => flatten(table, &key, texts)?,
            toml::Value::String(text) => {
                texts.insert(key, text);
            }
            _ => return Err(key),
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
    fn ag6_a_broken_resource_is_reported_with_its_language_and_place() {
        let error = Strings::parse(&[resource("en", "a = \"1\"\nb = [")], "p").unwrap_err();
        assert_eq!(error.code, "strings.invalid-resource");
        assert_eq!(error.place, "plugin p, strings `en`");
        assert!(error.message.contains("line 2"), "{}", error.message);

        let error = Strings::parse(&[resource("en", "[a]\nb = 1")], "p").unwrap_err();
        assert_eq!(error.message, "`a.b` is not a string");

        let twice = [resource("en", ""), resource("en", "")];
        let error = Strings::parse(&twice, "p").unwrap_err();
        assert_eq!(error.message, "the language is listed twice");
    }
}
