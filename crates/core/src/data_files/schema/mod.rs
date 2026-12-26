//! JSON Schema over the tree of a file (LG-062, docs/decisions/0207): what is wrong in it ([`check`]), what may stand at a
//! place of it and what a key means ([`offers`]). The drafts from 4 to 2020-12 are read as one: a word that a draft does not
//! have is not in its schemas.
//!
//! Nothing here reads the disk or the network: the documents of a schema are in a [`Library`], which says what it still
//! needs.

mod check;
mod offers;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use serde_json::Value as Json;

pub use check::{Flaw, What};
pub use offers::{About, Key, Suggested};

use super::{Id, Tree};

/// Whether a text is of a regular expression of JavaScript; `None`: nobody can read the expression.
pub type Matches = fn(pattern: &str, text: &str) -> Option<bool>;

/// How many schemas one question looks at: a schema may refer to itself in ways that never end.
const MOST_STEPS: usize = 400_000;

/// The documents of schemas by their addresses.
#[derive(Clone, Debug, Default)]
pub struct Library {
    documents: HashMap<String, Arc<Json>>,
}

impl Library {
    /// A document that was read from an address. What it calls itself is its address too, and so are the schemas in it that
    /// have a name of their own.
    pub fn add(&mut self, address: &str, document: Arc<Json>) {
        let address = without_fragment(address);
        let own = id_of(&document).map(|id| join(address, id));
        for definitions in ["$defs", "definitions"] {
            let Some(Json::Object(definitions)) = document.get(definitions) else {
                continue;
            };
            for definition in definitions.values() {
                if let Some(id) = id_of(definition) {
                    let id = join(own.as_deref().unwrap_or(address), id);
                    let id = without_fragment(&id).to_owned();
                    self.documents
                        .entry(id)
                        .or_insert_with(|| Arc::new(definition.clone()));
                }
            }
        }
        if let Some(own) = own {
            let own = without_fragment(&own).to_owned();
            self.documents.entry(own).or_insert(document.clone());
        }
        self.documents.insert(address.to_owned(), document);
    }

    pub fn has(&self, address: &str) -> bool {
        self.documents.contains_key(without_fragment(address))
    }

    /// The addresses its documents refer to that it does not have.
    pub fn needs(&self) -> BTreeSet<String> {
        let mut needed = BTreeSet::new();
        for (address, document) in &self.documents {
            let base = id_of(document).map_or(address.clone(), |id| join(address, id));
            references(document, &mut |reference| {
                let whole = join(&base, reference);
                let whole = without_fragment(&whole);
                if !self.documents.contains_key(whole) && !is_a_draft(whole) {
                    needed.insert(whole.to_owned());
                }
            });
        }
        needed
    }

    fn document(&self, address: &str) -> Option<At<'_>> {
        let (address, value) = self.documents.get_key_value(without_fragment(address))?;
        Some(At {
            document: address,
            value,
        })
    }

    /// Where a reference in a document leads.
    fn follow<'a>(&'a self, from: At<'a>, reference: &str) -> Option<At<'a>> {
        let root = self.document(from.document)?;
        let base = id_of(root.value).map_or(from.document.to_owned(), |id| join(from.document, id));
        let (address, fragment) = reference.split_once('#').unwrap_or((reference, ""));
        let document = match address.is_empty() {
            true => root,
            false => self.document(&join(&base, address))?,
        };
        let value = match fragment.strip_prefix('/') {
            _ if fragment.is_empty() => document.value,
            Some(_) => document.value.pointer(&unescaped(fragment))?,
            None => named(document.value, fragment)?,
        };
        Some(At { value, ..document })
    }
}

/// A schema with the document it is in.
#[derive(Clone, Copy, Debug)]
struct At<'a> {
    document: &'a str,
    value: &'a Json,
}

impl<'a> At<'a> {
    fn of(self, value: &'a Json) -> Self {
        Self { value, ..self }
    }

    fn get(self, word: &str) -> Option<Self> {
        self.value.get(word).map(|value| self.of(value))
    }

    fn list(self, word: &str) -> impl Iterator<Item = Self> {
        let list = self.value.get(word).and_then(Json::as_array);
        list.into_iter().flatten().map(move |value| self.of(value))
    }

    fn text(self, word: &str) -> Option<&'a str> {
        self.value.get(word)?.as_str()
    }

    /// The types it says, one or several.
    fn types(self) -> Vec<&'a str> {
        match self.value.get("type") {
            Some(Json::String(one)) => vec![one.as_str()],
            Some(Json::Array(several)) => several.iter().filter_map(Json::as_str).collect(),
            _ => Vec::new(),
        }
    }
}

fn id_of(schema: &Json) -> Option<&str> {
    let id = schema.get("$id").or_else(|| schema.get("id"))?.as_str()?;
    (!id.is_empty() && !id.starts_with('#')).then_some(id)
}

fn without_fragment(address: &str) -> &str {
    address.split('#').next().unwrap_or(address)
}

/// The schemas of the schemas themselves: nobody needs them to read a file.
fn is_a_draft(address: &str) -> bool {
    let host = address.split_once("://").map_or(address, |(_, rest)| rest);
    host.starts_with("json-schema.org/")
}

/// A reference from a document as a whole address.
pub fn join(base: &str, reference: &str) -> String {
    let base = without_fragment(base);
    if reference.contains("://") {
        return reference.to_owned();
    }
    if reference.starts_with('#') || reference.is_empty() {
        return format!("{base}{reference}");
    }
    let host = base.find("://").map_or(0, |at| at + 3);
    let path = base[host..].find('/').map_or(base.len(), |at| host + at);
    if reference.starts_with('/') {
        return format!("{}{reference}", &base[..path]);
    }
    let directory = base[path..]
        .rfind('/')
        .map_or("/", |at| &base[path..=path + at]);
    let mut names: Vec<&str> = directory.split('/').collect();
    // The empty one after the last slash.
    names.pop();
    for name in reference.split('/') {
        match name {
            "." => {}
            // Over the root there is nothing.
            ".." => names.truncate(names.len().saturating_sub(1).max(1)),
            name => names.push(name),
        }
    }
    format!("{}{}", &base[..path], names.join("/"))
}

/// `%25` and the like in a fragment.
fn unescaped(fragment: &str) -> String {
    let mut bytes = Vec::with_capacity(fragment.len());
    let mut rest = fragment.as_bytes();
    while let [first, others @ ..] = rest {
        let code = others
            .get(..2)
            .and_then(|digits| std::str::from_utf8(digits).ok());
        let code = code.and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match (*first, code) {
            (b'%', Some(code)) => {
                bytes.push(code);
                rest = &others[2..];
            }
            _ => {
                bytes.push(*first);
                rest = others;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The schema in a document that has a name: `$anchor`, or `$id` with a `#` in the older drafts.
fn named<'a>(schema: &'a Json, name: &str) -> Option<&'a Json> {
    let is_it = |word: &str| {
        let own = schema.get(word).and_then(Json::as_str);
        own.is_some_and(|own| own == name || own.strip_prefix('#') == Some(name))
    };
    if ["$anchor", "$dynamicAnchor", "$id", "id"]
        .into_iter()
        .any(is_it)
    {
        return Some(schema);
    }
    match schema {
        Json::Object(words) => words.values().find_map(|value| named(value, name)),
        Json::Array(items) => items.iter().find_map(|value| named(value, name)),
        _ => None,
    }
}

fn references(schema: &Json, say: &mut impl FnMut(&str)) {
    match schema {
        Json::Object(words) => {
            for (word, value) in words {
                match value {
                    Json::String(reference) if word == "$ref" => say(reference),
                    // Values, not schemas.
                    _ if matches!(word.as_str(), "enum" | "const" | "default" | "examples") => {}
                    _ => references(value, say),
                }
            }
        }
        Json::Array(items) => items.iter().for_each(|item| references(item, say)),
        _ => {}
    }
}

/// A file with its schema.
pub struct Described<'a> {
    library: &'a Library,
    tree: &'a Tree,
    root: At<'a>,
    matches: Matches,
}

impl<'a> Described<'a> {
    /// `None`: the library does not have the schema of the address.
    pub fn new(
        library: &'a Library,
        address: &str,
        tree: &'a Tree,
        matches: Matches,
    ) -> Option<Self> {
        let (document, fragment) = address.split_once('#').unwrap_or((address, ""));
        let root = library.document(document)?;
        let root = match fragment.is_empty() {
            true => root,
            false => library.follow(root, &format!("#{fragment}"))?,
        };
        Some(Self {
            library,
            tree,
            root,
            matches,
        })
    }

    /// The schemas right in a schema that hold for the same value whatever the value is.
    fn beside(&self, at: At<'a>) -> Vec<At<'a>> {
        let mut found = Vec::new();
        for word in ["$ref", "$recursiveRef", "$dynamicRef"] {
            let target = at.text(word).and_then(|to| self.library.follow(at, to));
            found.extend(target);
        }
        found.extend(at.list("allOf"));
        found
    }

    /// The schema for a value of a key of an object, by the object's own words: without the ones beside it.
    fn of_key(&self, at: At<'a>, key: &str) -> Vec<At<'a>> {
        let mut found: Vec<At<'a>> = Vec::new();
        found.extend(at.get("properties").and_then(|own| own.get(key)));
        if let Some(Json::Object(patterns)) = at.value.get("patternProperties") {
            let fitting = patterns
                .iter()
                .filter(|(pattern, _)| (self.matches)(pattern, key) == Some(true));
            found.extend(fitting.map(|(_, schema)| at.of(schema)));
        }
        if found.is_empty() {
            found.extend(at.get("additionalProperties"));
        }
        found
    }

    fn of_item(&self, at: At<'a>, number: usize) -> Option<At<'a>> {
        let first = ["prefixItems", "items"].into_iter();
        let mut first = first.filter_map(|word| Some((word, at.value.get(word)?.as_array()?)));
        let Some((word, first)) = first.next() else {
            return at.get("items");
        };
        match first.get(number) {
            Some(own) => Some(at.of(own)),
            None if word == "prefixItems" => at.get("items"),
            None => at.get("additionalItems"),
        }
    }

    fn is_known(&self, id: Id) -> bool {
        let is_there = !matches!(self.tree.nodes[id].value, super::Value::Nothing);
        is_there && !self.tree.loose.contains(&id)
    }
}
