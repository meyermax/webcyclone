//! What is offered at a place of a file of data, and what is said of a place, by its schema (LG-062, docs/decisions/0207).

use std::ops::Range;

use serde_json::Value as Json;

use super::{
    Id, Slot, Step, Tree, Value, Written, json, names,
    schema::{About, Described, Key},
    yaml::{self, Document},
};

/// A line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    /// What goes in for [`Choices::range`].
    pub text: String,
    pub is_a_key: bool,
    /// The type or the values.
    pub detail: Option<String>,
    /// Markdown.
    pub words: Option<String>,
    pub is_deprecated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    /// What an item takes the place of.
    pub range: Range<usize>,
    pub choices: Vec<Choice>,
}

/// The keys or the values that may be written at a byte of a text of JSON.
pub fn in_json(text: &str, tree: &Tree, at: usize, schema: &Described<'_>) -> Option<Choices> {
    match json::slot(text, tree, at)? {
        Slot::Key {
            object,
            typed,
            written,
        } => {
            let range = around(&written);
            let has_colon = text[range.end..].trim_start().starts_with(':');
            let end = if has_colon { "" } else { ": " };
            let keys = schema.keys(object, typed).into_iter();
            let choices = keys.map(|key| Choice {
                text: format!("{}{end}", Json::from(key.name.as_str())),
                is_a_key: true,
                detail: key.about.kind(),
                words: words_of(&key.about),
                is_deprecated: key.about.is_deprecated,
                label: key.name,
            });
            Some(Choices {
                range,
                choices: choices.collect(),
            })
        }
        Slot::Value {
            parent,
            step,
            written,
        } => {
            let values = match (parent, step) {
                (Some(parent), Some(step)) => schema.values_in(parent, &step),
                _ => Vec::new(),
            };
            let values = values.into_iter();
            // In quotes only a string can stand.
            let values = values.filter(|one| written.quoted.is_none() || one.value.is_string());
            let choices = values.map(|one| Choice {
                label: one
                    .value
                    .as_str()
                    .map_or_else(|| one.value.to_string(), str::to_owned),
                text: one.value.to_string(),
                is_a_key: false,
                detail: None,
                words: one.words,
                is_deprecated: false,
            });
            Some(Choices {
                range: around(&written),
                choices: choices.collect(),
            })
        }
    }
}

/// What a byte of a text of YAML names that may stand in a file which this one takes in.
pub fn asked_in_yaml(
    path: &str,
    text: &str,
    document: &Document,
    at: usize,
) -> Option<names::Asked> {
    let place = yaml::place(text, document, at)?;
    if let Some(list) = place.list {
        return names::asked_for_an_item(path, &document.tree, list);
    }
    let own = place.values.or(place.keys.map(|(id, _)| id))?;
    names::asked(path, &document.tree, own)
}

/// The parts of the file itself that may be named at a byte of a text of YAML, and the ones of the files that it takes in:
/// they need no schema.
pub fn names_in_yaml(
    path: &str,
    text: &str,
    document: &Document,
    at: usize,
    others: Vec<names::Part>,
) -> Option<Choices> {
    let place = yaml::place(text, document, at)?;
    let mut parts = match place.list {
        Some(list) => names::parts_for_an_item(path, &document.tree, list),
        None => {
            let own = place.values.or(place.keys.map(|(id, _)| id))?;
            names::parts_for(path, &document.tree, own)
        }
    };
    for other in others {
        if !parts.iter().any(|part| part.name == other.name) {
            parts.push(other);
        }
    }
    let choices = parts.into_iter().map(|part| Choice {
        text: match place.quote {
            Some(_) => part.name.clone(),
            None => written_in_yaml(&part.name),
        },
        label: part.name,
        is_a_key: false,
        detail: None,
        words: None,
        is_deprecated: false,
    });
    Some(Choices {
        choices: choices.collect(),
        range: place.written,
    })
}

/// The same for a text of YAML; a value and the first key of an object may stand at one place.
pub fn in_yaml(
    text: &str,
    document: &Document,
    at: usize,
    schema: &Described<'_>,
) -> Option<Choices> {
    let place = yaml::place(text, document, at)?;
    let tree = &document.tree;
    let rest = text[place.written.end..].lines().next().unwrap_or_default();
    let has_colon = rest.trim_start_matches(['"', '\'']).starts_with(':');
    let mut choices = Vec::new();
    let parent = match (place.values, place.list) {
        (Some(id), _) => tree.nodes[id].parent.zip(tree.path(id).pop()),
        (None, Some(list)) => {
            let Value::Array(items) = &tree.nodes[list].value else {
                return None;
            };
            Some((list, Step::Item(items.len())))
        }
        (None, None) => None,
    };
    if let Some((parent, step)) = parent {
        let values = schema.values_in(parent, &step);
        choices.extend(values.into_iter().map(|one| {
            let label = one
                .value
                .as_str()
                .map_or_else(|| one.value.to_string(), str::to_owned);
            Choice {
                text: match (&one.value, place.quote) {
                    (_, Some(_)) => label.clone(),
                    (Json::String(word), None) => written_in_yaml(word),
                    (other, None) => other.to_string(),
                },
                label,
                is_a_key: false,
                detail: None,
                words: one.words,
                is_deprecated: false,
            }
        }));
    }
    let keys = match place.keys {
        Some((object, typed)) => schema.keys(object, typed),
        // The first key of a file.
        None if place.values.is_none() && place.list.is_none() => schema.keys_of_a_new_file(),
        None => Vec::new(),
    };
    choices.extend(keys.into_iter().map(|key| {
        let end = match has_colon {
            true => String::new(),
            false => behind_a_key(&key, place.column),
        };
        let name = match place.quote {
            Some(_) => key.name.clone(),
            None => written_in_yaml(&key.name),
        };
        Choice {
            text: format!("{name}{end}"),
            is_a_key: true,
            detail: key.about.kind(),
            words: words_of(&key.about),
            is_deprecated: key.about.is_deprecated,
            label: key.name,
        }
    }));
    Some(Choices {
        range: place.written,
        choices,
    })
}

/// What stands behind a key: its value begins on the same line, or deeper on the next one.
fn behind_a_key(key: &Key, column: usize) -> String {
    let types = &key.about.types;
    let is_all = |name: &str| !types.is_empty() && types.iter().all(|one| one == name);
    let deeper = " ".repeat(column + 2);
    if is_all("object") {
        format!(":\n{deeper}")
    } else if is_all("array") {
        format!(":\n{deeper}- ")
    } else {
        ": ".to_owned()
    }
}

/// A text as YAML reads it back: with quotes when it would be something else without them.
pub fn written_in_yaml(word: &str) -> String {
    let is_the_same = {
        let file = yaml::parse(word);
        let tree = file.documents.first().map(|document| &document.tree);
        let root = tree.and_then(|tree| tree.text(tree.root()?));
        file.problems.is_empty() && root == Some(word)
    };
    let begins_well = !word.starts_with(['"', '\'', '|', '>', '%', '@', '`', '&', '*', '!']);
    match is_the_same && begins_well {
        true => word.to_owned(),
        false => Json::from(word).to_string(),
    }
}

/// A word with its quotes.
fn around(written: &Written) -> Range<usize> {
    let quotes = written
        .quoted
        .map_or((0, 0), |has_end| (1, usize::from(has_end)));
    written.range.start - quotes.0..written.range.end + quotes.1
}

/// What the schema says of the key or of the value under the pointer, in Markdown, and what of the text it is about.
pub fn said_at(tree: &Tree, at: usize, schema: &Described<'_>) -> Option<(String, Range<usize>)> {
    let (id, name, range) = match tree.key_at(at) {
        Some((_, property)) => (
            property.value,
            Some(property.key.as_str()),
            property.key_range.clone(),
        ),
        None => {
            let id = tree.at(at)?;
            if matches!(tree.nodes[id].value, Value::Object(_) | Value::Array(_)) {
                return None;
            }
            (id, None, tree.nodes[id].range.clone())
        }
    };
    let about = schema.about(id)?;
    let mut said = String::new();
    let name = name.map(str::to_owned).or_else(|| key_of(tree, id));
    if let Some(name) = name {
        said.push_str(&format!("**{name}**"));
    }
    if let Some(kind) = about.kind() {
        said.push_str(&format!(" `{kind}`"));
    }
    let words = words_of(&about);
    let title = about.title.filter(|title| words.as_ref() != Some(title));
    for part in [title, words].into_iter().flatten() {
        said.push_str("\n\n");
        said.push_str(&part);
    }
    if let Some(default) = &about.default {
        said.push_str(&format!("\n\nDefault: `{default}`"));
    }
    Some((said.trim_start().to_owned(), range))
}

fn key_of(tree: &Tree, id: Id) -> Option<String> {
    let parent = tree.nodes[id].parent?;
    let mut own = tree.object(parent)?.iter();
    own.find(|property| property.value == id)
        .map(|property| property.key.clone())
}

fn words_of(about: &About) -> Option<String> {
    about.words.clone().or_else(|| about.title.clone())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::{super::schema::Library, *};

    fn library() -> Library {
        let mut library = Library::default();
        let schema = json!({"properties": {
            "module": {"title": "Module", "description": "The modules", "enum": ["commonjs", 1], "default": 1},
            "a \"b\"": {"type": ["string", "null"], "deprecated": true},
            "list": {"items": {"type": "boolean"}},
        }});
        library.add("a", Arc::new(schema));
        library
    }

    /// The choices at `|`: what each makes of the text.
    fn after(marked: &str) -> Vec<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let tree = json::parse(&text, true).tree;
        let library = library();
        let schema = Described::new(&library, "a", &tree, |_, _| None).unwrap();
        let found = in_json(&text, &tree, at, &schema);
        let found = found.map(|found| {
            let choices = found.choices.into_iter();
            let made = choices.map(|one| {
                let (before, after) = (&text[..found.range.start], &text[found.range.end..]);
                format!("{before}{}{after}", one.text)
            });
            made.collect()
        });
        found.unwrap_or_default()
    }

    /// LG-062: a key takes its quotes and brings its colon, a value is written as JSON.
    #[test]
    fn l3_lg062_what_the_list_puts_in() {
        let keys = ["{\"list\": }", "{\"module\": }", "{\"a \\\"b\\\"\": }"];
        assert_eq!(after("{|}"), keys);
        assert_eq!(after("{\"mo|\"}"), keys);
        assert_eq!(after("{mo|}"), keys);
        assert_eq!(after("{\"mo|\": 2}")[1], "{\"module\": 2}");
        assert_eq!(
            after("{\"module\": |}"),
            ["{\"module\": \"commonjs\"}", "{\"module\": 1}"]
        );
        assert_eq!(
            after("{\"module\": \"c|\"}"),
            ["{\"module\": \"commonjs\"}"]
        );
        assert_eq!(
            after("{\"list\": [t|]}"),
            ["{\"list\": [true]}", "{\"list\": [false]}"]
        );
        assert_eq!(after("{\"module\": 1 |}"), [""; 0]);
    }

    fn after_in_yaml(marked: &str) -> Vec<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let file = yaml::parse(&text);
        let document = file.at(at).unwrap();
        let mut library = Library::default();
        let schema = json!({"properties": {
            "image": {"type": "string", "enum": ["node", "yes: no"]},
            "on": {"type": "object", "properties": {"push": {"type": "boolean"}}},
            "steps": {"type": "array", "items": {
                "anyOf": [{"enum": ["go"]}, {"properties": {"run": {}}}],
            }},
        }, "additionalProperties": {"properties": {"when": {"enum": ["always", "never"]}}}});
        library.add("a", Arc::new(schema));
        let schema = Described::new(&library, "a", &document.tree, |_, _| None).unwrap();
        let found = in_yaml(&text, document, at, &schema);
        let choices = found.map(|found| {
            let (before, after) = (&text[..found.range.start], &text[found.range.end..]);
            let choices = found.choices.iter();
            choices
                .map(|one| format!("{before}{}{after}", one.text))
                .collect()
        });
        choices.unwrap_or_default()
    }

    /// LG-064: a key goes on where its value stands, and a text has quotes only when it needs them.
    #[test]
    fn l4_lg064_what_the_list_puts_in_a_file_of_yaml() {
        assert_eq!(after_in_yaml("|"), ["image: ", "on:\n  ", "steps:\n  - "]);
        assert_eq!(after_in_yaml("im|: a\n")[0], "image: a\n");
        assert_eq!(
            after_in_yaml("image: |"),
            ["image: node", "image: \"yes: no\""]
        );
        assert_eq!(
            after_in_yaml("image: \"n|\""),
            ["image: \"node\"", "image: \"yes: no\""]
        );
        // A value between the keys of an object, as it is while it is typed.
        assert_eq!(
            after_in_yaml("one:\n  a: 1\n  when: |\n  b: 2\n"),
            [
                "one:\n  a: 1\n  when: always\n  b: 2\n",
                "one:\n  a: 1\n  when: never\n  b: 2\n"
            ]
        );
        assert_eq!(after_in_yaml("steps:\n  -|"), [""; 0]);
        for steps in ["steps: [|]", "steps: [go, |]", "steps: [g|]"] {
            let made = after_in_yaml(steps);
            assert!(
                made.iter().any(|made| made.ends_with("go]")),
                "{steps} {made:?}"
            );
        }
        assert_eq!(after_in_yaml("on:\n  |\n"), ["on:\n  push: \n"]);
        assert_eq!(after_in_yaml("on:\n  p|\n"), ["on:\n  push: \n"]);
        assert_eq!(
            after_in_yaml("steps:\n  - |"),
            ["steps:\n  - go", "steps:\n  - run: "]
        );
        assert_eq!(
            after_in_yaml("image: a\n|"),
            ["image: a\non:\n  ", "image: a\nsteps:\n  - "]
        );
        for (word, written) in [
            ("a b", "a b"),
            ("12", "\"12\""),
            ("true", "\"true\""),
            ("a: b", "\"a: b\""),
            ("", "\"\""),
            ("*a", "\"*a\""),
            ("- a", "\"- a\""),
            ("https://a.b", "https://a.b"),
        ] {
            assert_eq!(written_in_yaml(word), written);
        }
    }

    #[test]
    fn l3_lg062_what_is_said_of_a_place() {
        let text = "{\"module\": 1, \"list\": [true]}";
        let tree = json::parse(text, true).tree;
        let library = library();
        let schema = Described::new(&library, "a", &tree, |_, _| None).unwrap();
        let said = |what: &str| said_at(&tree, text.find(what).unwrap(), &schema);
        let (words, range) = said("odule").unwrap();
        assert_eq!(&text[range], "\"module\"");
        assert_eq!(
            words,
            "**module** `\"commonjs\" | 1`\n\nModule\n\nThe modules\n\nDefault: `1`"
        );
        let (words, range) = said("1,").unwrap();
        assert_eq!((&text[range], words.starts_with("**module**")), ("1", true));
        assert_eq!(said("list"), None, "the schema has no words for it");
    }
}
