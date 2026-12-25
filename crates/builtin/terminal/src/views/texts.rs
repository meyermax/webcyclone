//! The texts the view shows, from the string resources of the plugin (`locales/en.toml`, QA-4). In `main` the host of
//! GPUI gave the view the texts of the registry; on Rune the view reads the resources of its own manifest — the same
//! file the core reads for the registry — and puts the arguments of a message in place of `%{name}`.

use std::{collections::BTreeMap, sync::OnceLock};

use webcyclone_plugin_api::texts::Message;

/// The English resources of the plugin, by the key with its table (`tab.local`).
fn resources() -> &'static BTreeMap<String, String> {
    static RESOURCES: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    RESOURCES.get_or_init(|| parse(include_str!("../../locales/en.toml")))
}

/// The text of a key; the key itself when there is none, as the registry shows a missing text.
pub fn text(key: &str) -> String {
    resources()
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// The text of a message with its arguments.
pub fn message(message: &Message) -> String {
    let mut text = text(&message.key);
    for argument in &message.arguments {
        text = text.replace(&format!("%{{{}}}", argument.name), &argument.value);
    }
    text
}

/// The tables and the strings of a resource file: `[table]` and `key = "text"`, with `\"` and `\\` in a text. The
/// file is ours and has nothing else (the test below reads it whole).
fn parse(toml: &str) -> BTreeMap<String, String> {
    let mut table = String::new();
    let mut texts = BTreeMap::new();
    for line in toml.lines().map(str::trim) {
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
        let value = value.trim();
        let Some(value) = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
        else {
            continue;
        };
        let value = value.replace("\\\"", "\"").replace("\\\\", "\\");
        let key = match table.as_str() {
            "" => key.trim().to_owned(),
            table => format!("{table}.{}", key.trim()),
        };
        texts.insert(key, value);
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// QA-4, RU-7: every text of the resources is read, with its table, and a message gets its arguments.
    #[test]
    fn qa4_ru7_the_texts_of_the_resources() {
        assert_eq!(text("tab.local"), "Local");
        assert_eq!(text("tool_windows.terminal"), "Terminal");
        assert_eq!(text("no.such"), "no.such");
        let numbered = Message::new("tab.local_numbered")
            .with("name", "Local")
            .with("number", "2");
        assert_eq!(message(&numbered), "Local (2)");
        let lines = include_str!("../../locales/en.toml")
            .lines()
            .filter(|line| line.contains(" = \""))
            .count();
        assert_eq!(resources().len(), lines, "every line with a text");
        let parsed = parse("[a]\nb = \"say \\\"hi\\\"\"\n# c = \"d\"\n");
        assert_eq!(parsed.get("a.b").map(String::as_str), Some("say \"hi\""));
        assert_eq!(parsed.len(), 1);
    }
}
