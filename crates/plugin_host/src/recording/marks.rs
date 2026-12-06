//! What a recording keeps out (AG-10, docs/decisions/0095).
//!
//! The class of each function (`crates/plugin_api/recording-classes.txt`) names the parts of its call that are kept
//! out and when: a secret and the clipboard always, the content of a file when the call names a path outside of the
//! project, what a person typed into a window of the plugin when the command is the one of its text prompt or of
//! the button of its form. A withheld value becomes a placeholder, `⟨secret 1⟩`; a marked one its length and a
//! fingerprint keyed with a key of the installation, `⟨outside 1: 63 characters, hmac c589…⟩`, so that a fingerprint
//! of a short value cannot be found by trying every value. Each such value is replaced wherever else it is in the
//! recording when it ends — where the plugin sent it on — and so is every line of at least 8 characters of a marked
//! one. What the plugin made of a value by itself — a part of it, its length, another case — is not caught.
//!
//! A text longer than [`LONGEST_TEXT`] is a mark too, `⟨text 1: … characters, hmac …⟩`: a recording does not grow
//! with the files of the project.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use super::{
    functions::{Class, Function, Kind},
    places::{Places, strings},
};

/// A placeholder or a mark starts with this character and ends with [`MARK_END`]: `⟨secret 1⟩`.
pub(crate) const MARK: char = '\u{27e8}';
pub(crate) const MARK_END: char = '\u{27e9}';

/// The longest text a recording keeps, in bytes (question 5 of docs/decisions/0091).
pub const LONGEST_TEXT: usize = 256 * 1024;

/// A withheld value at least this long, in characters, is replaced wherever it is in the recording.
const SHORTEST_REDACTED: usize = 4;

/// A line of a marked value at least this long, in characters, is replaced wherever it is.
const SHORTEST_LINE: usize = 8;

/// The command of the prompts and of the buttons of forms, and the arguments a person typed.
const TYPED_ARGUMENT: &str = "*[typed]";

pub(crate) struct Marks {
    key: [u8; 32],
    /// A value replaced wherever it is when the recording ends, and what replaces it.
    redacted: Vec<(String, String)>,
    counts: BTreeMap<&'static str, usize>,
    /// The placeholders of the values seen: the same value is the same placeholder.
    known: BTreeMap<(&'static str, String), String>,
    /// The commands whose arguments a person typed, with the names of those arguments.
    typed: BTreeMap<String, BTreeSet<String>>,
}

/// Which side of a call a value is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Args,
    Answer,
}

impl Marks {
    /// `typed`: the commands of the text prompts of the plugin, each with its argument `text`.
    pub(crate) fn new(key: [u8; 32], typed: BTreeMap<String, BTreeSet<String>>) -> Self {
        Self {
            key,
            redacted: Vec::new(),
            counts: BTreeMap::new(),
            known: BTreeMap::new(),
            typed,
        }
    }

    /// Keeps out of `value`, the arguments or the answer of a call of `function`, what its class says, when it
    /// applies to this call; `args`: the arguments of the call, which say whether it does.
    pub(crate) fn keep_out(
        &mut self,
        function: &Function,
        places: &Places,
        args: &Json,
        side: Side,
        value: &mut Json,
    ) {
        let Some(kind) = function.kind else {
            return;
        };
        if function.class == Class::Whole {
            return;
        }
        let typed = match kind {
            Kind::Outside if !names_outside(places, args) => return,
            Kind::Typed => {
                let command = args
                    .get("command")
                    .and_then(Json::as_str)
                    .unwrap_or_default();
                match self.typed.get(command) {
                    Some(names) => names.clone(),
                    None => return,
                }
            }
            _ => BTreeSet::new(),
        };
        for part in function.parts {
            let keys: Vec<&str> = match (side, part.split_once('.')) {
                (Side::Args, Some(("args", rest))) => rest.split('.').collect(),
                (Side::Answer, Some(("answer", rest))) => rest.split('.').collect(),
                (Side::Answer, None) if *part == "answer" => Vec::new(),
                _ => continue,
            };
            let mut found = Vec::new();
            walk(value, &keys, &typed, &mut found);
            for text in found {
                if is_mark(text) {
                    continue;
                }
                *text = self.placeholder(function.class, kind, text);
            }
        }
    }

    /// The answer of `form` of a window of the plugin: the arguments of the command of its button that are typed —
    /// its text and number fields.
    pub(crate) fn learn_form(&mut self, answer: &Json) {
        let form = answer.get("ok").unwrap_or(answer);
        let Some(command) = form.pointer("/submit/command").and_then(Json::as_str) else {
            return;
        };
        let fields = form
            .get("fields")
            .and_then(Json::as_array)
            .into_iter()
            .flatten();
        let typed = fields.filter(|field| {
            let tag = field.pointer("/kind/tag").and_then(Json::as_str);
            matches!(tag, Some("text" | "number"))
        });
        let names = typed.filter_map(|field| field.get("id").and_then(Json::as_str));
        let known = self.typed.entry(command.to_owned()).or_default();
        known.extend(names.map(str::to_owned));
    }

    fn placeholder(&mut self, class: Class, kind: Kind, value: &str) -> String {
        let word = kind.word();
        let known = (word, value.to_owned());
        if let Some(placeholder) = self.known.get(&known) {
            return placeholder.clone();
        }
        let count = self.counts.entry(word).or_default();
        *count += 1;
        let number = *count;
        let placeholder = match class {
            Class::Marked => {
                // Every line of it too: a plugin that shows a line of the file shows a part of it.
                for (line, text) in value.lines().enumerate() {
                    let text = text.trim();
                    if text.chars().count() >= SHORTEST_LINE {
                        let mark = format!("{MARK}{word} {number}, line {}{MARK_END}", line + 1);
                        self.redacted.push((text.to_owned(), mark));
                    }
                }
                let fingerprint = hmac(&self.key, value.as_bytes());
                let characters = value.chars().count();
                format!(
                    "{MARK}{word} {number}: {characters} characters, hmac {}{MARK_END}",
                    &fingerprint[..16]
                )
            }
            _ => format!("{MARK}{word} {number}{MARK_END}"),
        };
        if value.chars().count() >= SHORTEST_REDACTED {
            self.redacted.push((value.to_owned(), placeholder.clone()));
        }
        self.known.insert(known, placeholder.clone());
        placeholder
    }

    /// A text longer than [`LONGEST_TEXT`] becomes a mark.
    pub(crate) fn shorten(&mut self, value: &mut Json) {
        strings(value, &mut |text| {
            if text.len() <= LONGEST_TEXT || is_mark(text) {
                return;
            }
            let count = self.counts.entry("text").or_default();
            *count += 1;
            let fingerprint = hmac(&self.key, text.as_bytes());
            let characters = text.chars().count();
            *text = format!(
                "{MARK}text {count}: {characters} characters, hmac {}{MARK_END}",
                &fingerprint[..16]
            );
        });
    }

    /// Every withheld and marked value, and every line of a marked one, wherever it is in `recording` — in a text,
    /// and in bytes that are not text, which become a mark as a whole.
    pub(crate) fn redact(&mut self, recording: &mut Json) {
        self.redacted
            .sort_by_key(|(value, _)| std::cmp::Reverse(value.len()));
        self.redacted.dedup_by(|a, b| a.0 == b.0);
        let redacted = &self.redacted;
        redact_bytes(recording, redacted);
        strings(recording, &mut |text| {
            if is_mark(text) {
                return;
            }
            for (value, placeholder) in redacted {
                if text.contains(value.as_str()) {
                    *text = text.replace(value.as_str(), placeholder);
                }
            }
        });
    }
}

/// Bytes that are not text (`{ "base64": … }`) with a withheld or marked value in them: the mark of the value, as a
/// text, in place of all of them.
fn redact_bytes(value: &mut Json, redacted: &[(String, String)]) {
    match value {
        Json::Object(map) if map.len() == 1 => {
            let Some(Json::String(encoded)) = map.get("base64") else {
                map.values_mut()
                    .for_each(|inner| redact_bytes(inner, redacted));
                return;
            };
            let Some(bytes) = super::json::unbase64(encoded) else {
                return;
            };
            let found = redacted.iter().find(|(text, _)| {
                let text = text.as_bytes();
                !text.is_empty() && bytes.windows(text.len()).any(|window| window == text)
            });
            if let Some((_, placeholder)) = found {
                let inside = placeholder
                    .trim_start_matches(MARK)
                    .trim_end_matches(MARK_END);
                *value = Json::String(format!("{MARK}bytes with {inside}{MARK_END}"));
            }
        }
        Json::Object(map) => map
            .values_mut()
            .for_each(|inner| redact_bytes(inner, redacted)),
        Json::Array(items) => items
            .iter_mut()
            .for_each(|inner| redact_bytes(inner, redacted)),
        _ => {}
    }
}

/// Whether a text is one placeholder or one mark.
fn is_mark(text: &str) -> bool {
    text.starts_with(MARK) && text.ends_with(MARK_END) && text.matches(MARK).count() == 1
}

/// Whether the arguments of a call name a path outside of the project: a `path`, or one of `paths`.
fn names_outside(places: &Places, args: &Json) -> bool {
    let mut outside = false;
    paths(args, &mut |path| outside |= places.is_outside(path));
    outside
}

/// The strings at the keys `path` and in the lists at `paths`.
fn paths(value: &Json, found: &mut dyn FnMut(&str)) {
    match value {
        Json::Object(map) => {
            for (key, inner) in map {
                match (key.as_str(), inner) {
                    ("path", Json::String(path)) => found(path),
                    ("paths", Json::Array(items)) => {
                        items.iter().filter_map(Json::as_str).for_each(&mut *found)
                    }
                    _ => paths(inner, found),
                }
            }
        }
        Json::Array(items) => items.iter().for_each(|item| paths(item, found)),
        _ => {}
    }
}

/// The strings of `value` at `keys`: `*` is every element of a list, `*[typed]` every argument in it named in
/// `typed`.
pub(crate) fn walk<'v>(
    value: &'v mut Json,
    keys: &[&str],
    typed: &BTreeSet<String>,
    found: &mut Vec<&'v mut String>,
) {
    let Some((first, rest)) = keys.split_first() else {
        if let Json::String(text) = value {
            found.push(text);
        }
        return;
    };
    match (*first, value) {
        ("*", Json::Array(items)) => {
            for item in items {
                walk(item, rest, typed, found);
            }
        }
        (TYPED_ARGUMENT, Json::Array(items)) => {
            let named = |item: &Json| {
                item.get("name")
                    .and_then(Json::as_str)
                    .is_some_and(|name| typed.contains(name))
            };
            for item in items.iter_mut().filter(|item| named(item)) {
                walk(item, rest, typed, found);
            }
        }
        (key, Json::Object(map)) => {
            if let Some(inner) = map.get_mut(key) {
                walk(inner, rest, typed, found);
            }
        }
        _ => {}
    }
}

/// HMAC-SHA-256 (RFC 2104) in hex.
pub(crate) fn hmac(key: &[u8; 32], message: &[u8]) -> String {
    let mut inner_key = [0x36u8; 64];
    let mut outer_key = [0x5cu8; 64];
    for (index, byte) in key.iter().enumerate() {
        inner_key[index] ^= byte;
        outer_key[index] ^= byte;
    }
    let inner = Sha256::new()
        .chain_update(inner_key)
        .chain_update(message)
        .finalize();
    let outer = Sha256::new()
        .chain_update(outer_key)
        .chain_update(inner)
        .finalize();
    outer.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::recording::functions::function;

    fn places() -> Places {
        Places::new(Path::new("/p/project"), Path::new("/p/plugin"), None, None)
    }

    /// RFC 4231, test case 2 (a key shorter than the block, padded with zeros).
    #[test]
    fn ag10_the_fingerprint_is_hmac_sha256() {
        let mut key = [0u8; 32];
        key[..4].copy_from_slice(b"Jefe");
        assert_eq!(
            hmac(&key, b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    /// AG-10: the class of a function says what of a call is kept out, and when.
    #[test]
    fn ag10_a_class_keeps_out_its_parts_when_it_applies() {
        let mut typed = BTreeMap::new();
        typed.insert(
            "acme.x.name".to_owned(),
            BTreeSet::from(["text".to_owned()]),
        );
        let mut marks = Marks::new([7; 32], typed);
        let places = places();
        let secret = function("secrets.get").expect("a function");
        let mut answer = json!({ "ok": "s3cr3t-token" });
        marks.keep_out(
            secret,
            &places,
            &json!({ "name": "token" }),
            Side::Answer,
            &mut answer,
        );
        assert_eq!(answer, json!({ "ok": "\u{27e8}secret 1\u{27e9}" }));
        // The same value is the same placeholder.
        let set = function("secrets.set").expect("a function");
        let mut args = json!({ "name": "token", "value": "s3cr3t-token" });
        let condition = args.clone();
        marks.keep_out(set, &places, &condition, Side::Args, &mut args);
        assert_eq!(args["value"], "\u{27e8}secret 1\u{27e9}");

        let read = function("documents.read").expect("a function");
        let mut inside = json!({ "ok": "a text of the project" });
        marks.keep_out(
            read,
            &places,
            &json!({ "path": "src/a.ts" }),
            Side::Answer,
            &mut inside,
        );
        assert_eq!(inside["ok"], "a text of the project");
        let mut outside = json!({ "ok": "a private note\nits second line" });
        marks.keep_out(
            read,
            &places,
            &json!({ "path": "/home/me/note.txt" }),
            Side::Answer,
            &mut outside,
        );
        let mark = outside["ok"].as_str().expect("a mark");
        assert!(
            mark.starts_with("\u{27e8}outside 1: 30 characters, hmac "),
            "{mark}"
        );

        let run = function("command-handler.run").expect("a function");
        let typed_args = |command: &str| {
            json!({ "command": command, "args": [
                { "name": "text", "value": { "tag": "text", "val": "hunter2hunter2" } },
                { "name": "branch", "value": { "tag": "text", "val": "main" } },
            ] })
        };
        let mut prompt = typed_args("acme.x.name");
        let condition = prompt.clone();
        marks.keep_out(run, &places, &condition, Side::Args, &mut prompt);
        assert_eq!(prompt["args"][0]["value"]["val"], "\u{27e8}typed 1\u{27e9}");
        assert_eq!(
            prompt["args"][1]["value"]["val"], "main",
            "an argument the plugin gave"
        );
        let mut other = typed_args("acme.x.other");
        let condition = other.clone();
        marks.keep_out(run, &places, &condition, Side::Args, &mut other);
        assert_eq!(
            other["args"][0]["value"]["val"], "hunter2hunter2",
            "not a command of a prompt"
        );

        // Wherever the values went.
        let mut recording =
            json!({ "said": "Bearer s3cr3t-token, and a private note: hunter2hunter2" });
        marks.redact(&mut recording);
        assert_eq!(
            recording["said"],
            "Bearer \u{27e8}secret 1\u{27e9}, and \u{27e8}outside 1, line 1\u{27e9}: \u{27e8}typed 1\u{27e9}"
        );
    }

    /// AG-10: the fields a person types into the form of a plugin are typed arguments of the command of its button.
    #[test]
    fn ag10_a_form_names_the_typed_arguments_of_its_button() {
        let mut marks = Marks::new([7; 32], BTreeMap::new());
        marks.learn_form(&json!({ "ok": {
            "fields": [
                { "id": "user", "kind": { "tag": "text", "val": { "value": "" } } },
                { "id": "pin", "kind": { "tag": "number", "val": { "integer": true } } },
                { "id": "remember", "kind": { "tag": "check", "val": false } },
            ],
            "submit": { "titleKey": "x", "command": "acme.x.login" },
        } }));
        let run = function("command-handler.run").expect("a function");
        let mut args = json!({ "command": "acme.x.login", "args": [
            { "name": "user", "value": { "tag": "text", "val": "me@example.com" } },
            { "name": "pin", "value": { "tag": "integer", "val": 1234 } },
            { "name": "remember", "value": { "tag": "boolean", "val": true } },
        ] });
        let condition = args.clone();
        marks.keep_out(run, &places(), &condition, Side::Args, &mut args);
        assert_eq!(args["args"][0]["value"]["val"], "\u{27e8}typed 1\u{27e9}");
        assert_eq!(args["args"][2]["value"]["val"], true);
    }

    /// AG-10: a text longer than the limit is a mark; a short one stays.
    #[test]
    fn ag10_a_long_text_is_a_mark() {
        let mut marks = Marks::new([7; 32], BTreeMap::new());
        let mut value = json!({ "short": "a", "long": "x".repeat(LONGEST_TEXT + 1) });
        marks.shorten(&mut value);
        assert_eq!(value["short"], "a");
        let mark = value["long"].as_str().expect("a mark");
        assert!(
            mark.starts_with(&format!(
                "\u{27e8}text 1: {} characters, hmac ",
                LONGEST_TEXT + 1
            )),
            "{mark}"
        );
    }
}
