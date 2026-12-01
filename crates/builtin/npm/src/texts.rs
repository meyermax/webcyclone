//! The texts of the plugin that the window shows inside a tree (QA-4): the empty project, a broken
//! `package.json`. A `tree-node` has data, not keys of the resources, as a `pick-label` of a list has: so the
//! plugin takes them from its own resources itself, the English ones of `locales/en.toml`, the language of
//! the first release. When the interface speaks another language, the contract gives the node a text of the
//! resources (`docs/backlog.md`, docs/decisions/0060).
//!
//! The file is the one the manifest gives the core; this reads the part of TOML it is written in: tables,
//! `key = "text"`, comments.

use std::{collections::BTreeMap, sync::OnceLock};

/// The resources of the plugin, the manifest has them too.
pub const RESOURCES: &str = include_str!("../locales/en.toml");

fn texts() -> &'static BTreeMap<String, String> {
    static TEXTS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    TEXTS.get_or_init(|| parse(RESOURCES))
}

/// The text of a key; the key itself when there is none, as the core shows it (a test checks every key).
pub fn text(key: &str) -> String {
    texts().get(key).cloned().unwrap_or_else(|| key.to_owned())
}

/// The text of a key with `%{name}` replaced by the values, which are data.
pub fn message(key: &str, arguments: &[(&str, &str)]) -> String {
    let mut text = text(key);
    for (name, value) in arguments {
        text = text.replace(&format!("%{{{name}}}"), value);
    }
    text
}

/// `[table]` and `key = "text"` lines, the keys joined with dots.
fn parse(source: &str) -> BTreeMap<String, String> {
    let mut texts = BTreeMap::new();
    let mut table = String::new();
    for line in source.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            table = name.trim().to_owned();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some(value) = unquote(value.trim()) else {
            continue;
        };
        let key = match table.as_str() {
            "" => key.trim().to_owned(),
            table => format!("{table}.{}", key.trim()),
        };
        texts.insert(key, value);
    }
    texts
}

/// A basic string of TOML: `"…"` with the escapes `\"`, `\\`, `\n` and `\t`.
fn unquote(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?;
    let mut text = String::new();
    let mut chars = inner.chars();
    while let Some(character) = chars.next() {
        match character {
            '"' => return Some(text),
            '\\' => text.push(match chars.next()? {
                'n' => '\n',
                't' => '\t',
                other => other,
            }),
            character => text.push(character),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa4_the_texts_are_the_ones_of_the_resources() {
        assert_eq!(text("tree.empty"), "No package.json in the project");
        assert_eq!(text("commands.run"), "Run Script");
        let more = message("tree.more", &[("limit", "5000")]);
        assert_eq!(more, "Only the first 5000 packages are shown");
        assert_eq!(text("tree.no-such-key"), "tree.no-such-key");
        let parsed =
            parse("top = \"a \\\"b\\\" \\\\ c\"\n# comment\n[x]\n  k = \"1\" # after\nbad line\n");
        let expected = [("top", "a \"b\" \\ c"), ("x.k", "1")];
        let expected = expected.map(|(key, text)| (key.to_owned(), text.to_owned()));
        assert_eq!(parsed, BTreeMap::from(expected));
    }
}
