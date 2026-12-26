//! The files of data — JSON and YAML — as a tree of keys and values (L3, L4, docs/decisions/0207). A reader of each of the
//! two makes the tree, also of a text that is being typed, and says what is wrong in it; everything else — the structure,
//! the path of a key, the schemas — is about the tree and does not know which of the two it is.

pub mod complete;
pub mod dotenv;
pub mod fixes;
pub mod json;
pub mod known;
pub mod names;
pub mod pipelines;
pub mod schema;
pub mod store;
pub mod typing;
pub mod yaml;

use std::ops::Range;

/// The number of a node in its tree.
pub type Id = usize;

/// The longest text that is read while a person types.
pub const LONGEST: usize = 4 * 1024 * 1024;

/// How deep a value may be in others; what is deeper is not read.
const DEEPEST: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    /// A node comes before what is in it.
    pub nodes: Vec<Node>,
    /// The values that a program makes something else of, by a tag of YAML of its own: no schema says anything of them.
    pub loose: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub range: Range<usize>,
    pub parent: Option<Id>,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Object(Vec<Property>),
    Array(Vec<Id>),
    /// Without its quotes, with its escapes read.
    Text(String),
    Number(f64),
    Boolean(bool),
    Null,
    /// A place where a value has to be and is not written yet.
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub key: String,
    /// With its quotes.
    pub key_range: Range<usize>,
    pub value: Id,
}

impl Property {
    /// Whether a byte is on the key or right behind it.
    pub fn has_key_at(&self, at: usize) -> bool {
        self.key_range.start <= at && at <= self.key_range.end
    }
}

/// A step from a value to one in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Key(String),
    Item(usize),
}

/// A place of a file where something may be written, with the text that stands there already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A key of an object: `typed` is the number of the one that is there.
    Key {
        object: Id,
        typed: Option<usize>,
        written: Written,
    },
    /// A value of a key or an item of a list.
    Value {
        parent: Option<Id>,
        step: Option<Step>,
        written: Written,
    },
}

/// The text of a slot without its quotes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub range: Range<usize>,
    /// It is in quotes, and whether it has the second one.
    pub quoted: Option<bool>,
}

/// Something wrong at a place of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub range: Range<usize>,
    pub wrong: Wrong,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    NoValue,
    NoKey,
    NoColon,
    NoComma,
    /// The bracket or the brace that is never closed.
    NotClosed(char),
    /// A bracket, a brace or a comma that nothing here waits for.
    Unexpected(char),
    /// A quote without the second one.
    NoQuote,
    /// A string in single quotes, or a name of a key without quotes.
    WrongQuotes,
    BadEscape,
    BadNumber,
    /// Letters that are no value: `True`, `undefined`.
    UnknownWord(String),
    LastComma,
    Comment,
    /// The same key stands in the object before.
    SameKey(String),
    /// Something stands after the only value of the file, or behind a value on its line.
    AfterTheEnd,
    /// A line of YAML stands neither in the column of the ones before it nor deeper than its key.
    Indent,
    /// A tab before the first word of a line of YAML.
    Tab,
    /// `*name` without an anchor `&name` before it.
    UnknownAlias(String),
}

/// A text that was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub tree: Tree,
    pub problems: Vec<Problem>,
}

impl Tree {
    /// The value of the whole file; `None` when it has none.
    pub fn root(&self) -> Option<Id> {
        (!self.nodes.is_empty()).then_some(0)
    }

    pub fn object(&self, id: Id) -> Option<&[Property]> {
        match &self.nodes[id].value {
            Value::Object(properties) => Some(properties),
            _ => None,
        }
    }

    pub fn text(&self, id: Id) -> Option<&str> {
        match &self.nodes[id].value {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The value of a key of an object.
    pub fn get(&self, id: Id, key: &str) -> Option<Id> {
        let property = self.object(id)?.iter().find(|property| property.key == key);
        property.map(|property| property.value)
    }

    /// The innermost value that a byte is in or stands behind; on a key it is the object of the key.
    pub fn at(&self, at: usize) -> Option<Id> {
        let mut id = self.root()?;
        let is_in = |id: Id| {
            let range = &self.nodes[id].range;
            range.start <= at && at <= range.end
        };
        if !is_in(id) {
            return None;
        }
        loop {
            let inside = match &self.nodes[id].value {
                Value::Object(properties) => {
                    // A value that is not there yet stands right behind its key.
                    if properties.iter().any(|property| property.has_key_at(at)) {
                        return Some(id);
                    }
                    let mut values = properties.iter().map(|property| property.value);
                    values.find(|value| is_in(*value))
                }
                Value::Array(items) => items.iter().copied().find(|item| is_in(*item)),
                _ => None,
            };
            match inside {
                Some(inside) => id = inside,
                None => return Some(id),
            }
        }
    }

    /// The property whose key a byte is on.
    pub fn key_at(&self, at: usize) -> Option<(Id, &Property)> {
        let id = self.at(at)?;
        let mut properties = self.object(id)?.iter();
        Some((id, properties.find(|property| property.has_key_at(at))?))
    }

    /// The way from the root to a value.
    pub fn path(&self, id: Id) -> Vec<Step> {
        let mut path = Vec::new();
        let mut at = id;
        while let Some(parent) = self.nodes[at].parent {
            let step = match &self.nodes[parent].value {
                Value::Object(properties) => {
                    let own = properties.iter().find(|property| property.value == at);
                    own.map(|property| Step::Key(property.key.clone()))
                }
                Value::Array(items) => items.iter().position(|item| *item == at).map(Step::Item),
                _ => None,
            };
            path.extend(step);
            at = parent;
        }
        path.reverse();
        path
    }

    fn add(&mut self, parent: Option<Id>, range: Range<usize>, value: Value) -> Id {
        self.nodes.push(Node {
            range,
            parent,
            value,
        });
        self.nodes.len() - 1
    }
}

/// The keys that stand in an object a second time, each at its second place.
fn same_keys(properties: &[Property], problems: &mut Vec<Problem>) {
    let mut seen = std::collections::HashSet::new();
    for property in properties {
        if !seen.insert(property.key.as_str()) {
            problems.push(Problem {
                range: property.key_range.clone(),
                wrong: Wrong::SameKey(property.key.clone()),
            });
        }
    }
}
