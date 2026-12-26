//! Add Missing Properties (LG-064): the keys that a schema asks for and an object does not have go into it, each with a
//! value of its type.

use std::ops::Range;

use serde_json::Value as Json;

use super::{
    Id, Tree,
    complete::written_in_yaml,
    schema::{About, Described, What},
};

/// How a file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Json,
    Yaml,
}

/// Keys that go into a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub keys: Vec<String>,
    /// What the text takes the place of.
    pub range: Range<usize>,
    pub text: String,
}

/// The missing keys of the object at a byte, of the value of the key there, or of an object around.
pub fn missing(
    form: Form,
    text: &str,
    tree: &Tree,
    at: usize,
    schema: &Described<'_>,
) -> Option<Added> {
    let of_the_key = tree.key_at(at).map(|(_, property)| property.value);
    let mut around = tree.at(at);
    let mut objects: Vec<Id> = of_the_key.into_iter().collect();
    while let Some(id) = around {
        objects.push(id);
        around = tree.nodes[id].parent;
    }
    let flaws = schema.flaws();
    let (object, keys) = objects.into_iter().find_map(|id| {
        let own = flaws.iter().filter(|flaw| flaw.node == id);
        let keys = own.filter_map(|flaw| match &flaw.what {
            What::Missing(key) => Some(key.clone()),
            _ => None,
        });
        let keys: Vec<String> = keys.collect();
        (!keys.is_empty()).then_some((id, keys))
    })?;
    let known = schema.keys(object, None);
    let values = keys.iter().map(|key| {
        let about = known.iter().find(|known| known.name == *key);
        about.map_or_else(|| Json::from(""), |known| value_of(&known.about))
    });
    let values: Vec<Json> = values.collect();
    let (range, text) = match form {
        Form::Json => in_json(text, tree, object, keys.iter().zip(&values)),
        Form::Yaml => in_yaml(text, tree, object, keys.iter().zip(&values)),
    }?;
    Some(Added { keys, range, text })
}

/// The value a key begins with: the usual one, the first of the possible ones, or an empty one of its type.
fn value_of(about: &About) -> Json {
    let known = about.default.as_ref().or(about.values.first());
    known
        .cloned()
        .unwrap_or_else(|| match about.types.first().map(String::as_str) {
            Some("object") => Json::Object(serde_json::Map::new()),
            Some("array") => Json::Array(Vec::new()),
            Some("number" | "integer") => Json::from(0),
            Some("boolean") => Json::from(false),
            Some("null") => Json::Null,
            _ => Json::from(""),
        })
}

/// The blanks a line begins with, up to a byte of it.
fn indent_of(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let line = &text[start..at];
    &line[..line.len() - line.trim_start().len()]
}

fn in_json<'a>(
    text: &str,
    tree: &Tree,
    object: Id,
    pairs: impl Iterator<Item = (&'a String, &'a Json)>,
) -> Option<(Range<usize>, String)> {
    let range = tree.nodes[object].range.clone();
    let properties = tree.object(object)?;
    let pairs = pairs.map(|(key, value)| format!("{}: {value}", Json::from(key.as_str())));
    let pairs: Vec<String> = pairs.collect();
    let Some(last) = properties.last() else {
        let outer = indent_of(text, range.start);
        let inner = format!("{outer}  ");
        let inside = pairs.join(&format!(",\n{inner}"));
        return Some((range, format!("{{\n{inner}{inside}\n{outer}}}")));
    };
    let end = tree.nodes[last.value].range.end.max(last.key_range.end);
    let start = properties[0].key_range.start;
    let is_on_lines = text[range.start..start].contains('\n');
    let between = match is_on_lines {
        true => format!(",\n{}", indent_of(text, last.key_range.start)),
        false => ", ".to_owned(),
    };
    // A comma behind the last value is there already.
    let behind = &text[end..range.end];
    let comma = behind
        .find(',')
        .filter(|at| behind[..*at].trim().is_empty());
    Some(match comma {
        Some(comma) => {
            let at = end + comma + 1;
            (at..at, format!("{}{}", &between[1..], pairs.join(&between)))
        }
        None => (end..end, format!("{between}{}", pairs.join(&between))),
    })
}

fn in_yaml<'a>(
    text: &str,
    tree: &Tree,
    object: Id,
    pairs: impl Iterator<Item = (&'a String, &'a Json)>,
) -> Option<(Range<usize>, String)> {
    let node = &tree.nodes[object];
    // `{a: 1}` is written as JSON.
    if text[node.range.clone()].starts_with('{') {
        return in_json(text, tree, object, pairs);
    }
    tree.object(object)?;
    let line = text[..node.range.start]
        .rfind('\n')
        .map_or(0, |feed| feed + 1);
    let indent = " ".repeat(node.range.start - line);
    let mut added = String::new();
    for (key, value) in pairs {
        let value = match value.as_str() {
            Some(word) => written_in_yaml(word),
            None => value.to_string(),
        };
        added.push_str(&format!("\n{indent}{}: {value}", written_in_yaml(key)));
    }
    Some((node.range.end..node.range.end, added))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::{
        super::{json, schema::Library, yaml},
        *,
    };

    fn library() -> Library {
        let mut library = Library::default();
        let schema = json!({
            "properties": {
                "name": {"type": "string"},
                "mode": {"enum": ["a: b", "c"]},
                "size": {"type": "integer", "default": 3},
                "deep": {"required": ["on"], "properties": {"on": {"type": "boolean"}}},
            },
            "required": ["name", "mode", "size"],
        });
        library.add("a", Arc::new(schema));
        library
    }

    /// The text at `|` with the missing keys in it.
    fn fixed(form: Form, marked: &str) -> Option<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let tree = match form {
            Form::Json => json::parse(&text, true).tree,
            Form::Yaml => yaml::parse(&text).documents.remove(0).tree,
        };
        let library = library();
        let schema = Described::new(&library, "a", &tree, |_, _| None).unwrap();
        let added = missing(form, &text, &tree, at, &schema)?;
        let (before, after) = (&text[..added.range.start], &text[added.range.end..]);
        Some(format!("{before}{}{after}", added.text))
    }

    #[test]
    fn l4_lg064_the_missing_keys_go_into_the_object() {
        let json = |text: &str| fixed(Form::Json, text);
        assert_eq!(
            json("{|}").as_deref(),
            Some("{\n  \"name\": \"\",\n  \"mode\": \"a: b\",\n  \"size\": 3\n}")
        );
        assert_eq!(
            json("{\n  |\"name\": \"x\",\n  \"mode\": \"c\"\n}\n").as_deref(),
            Some("{\n  \"name\": \"x\",\n  \"mode\": \"c\",\n  \"size\": 3\n}\n")
        );
        assert_eq!(
            json("{\"name\": \"x\", \"mode\": \"c\",|}").as_deref(),
            Some("{\"name\": \"x\", \"mode\": \"c\", \"size\": 3}")
        );
        let whole = "\"name\": \"x\", \"mode\": \"c\", \"size\": 1";
        assert_eq!(
            json(&format!("{{{whole}, \"de|ep\": {{\"no\": 1}}}}")),
            Some(format!(
                "{{{whole}, \"deep\": {{\"no\": 1, \"on\": false}}}}"
            ))
        );
        assert_eq!(json(&format!("{{|{whole}}}")), None);
        let yaml = |text: &str| fixed(Form::Yaml, text);
        assert_eq!(
            yaml("na|me: x\ndeep:\n  no: 1\n# end\n").as_deref(),
            Some("name: x\ndeep:\n  no: 1\nmode: \"a: b\"\nsize: 3\n# end\n")
        );
        assert_eq!(
            yaml("name: x\nde|ep:\n  no: 1\n").as_deref(),
            Some("name: x\ndeep:\n  no: 1\n  on: false\n")
        );
    }
}
