//! Conditions: when a command is available and when a key binding works. The syntax is described
//! in `keymap.wit`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

use crate::syntax::SyntaxError;

mod overlap;
mod parse;
#[cfg(test)]
mod tests;

pub(crate) use overlap::can_hold;

/// The context keys that the interface sets (`keymap.wit`). A tool window that a plugin draws names a key
/// of its own, never one of these (`tool-windows.native-content.key-context`).
pub(crate) const CORE_CONTEXT_KEYS: [&str; 6] = [
    "main-window",
    "editor",
    "editor-language",
    "tool-window",
    "tool-window-content",
    "view",
];

/// The state of the interface that conditions ask about: what is focused and around it.
///
/// The interface sets the keys, the core does not know their names. A key has at most one value at
/// a place of the interface; when elements inside each other set the same key to different values,
/// all of them count.
///
/// Besides the keys it carries the node or the list item that is selected in the tool window where the
/// focus is: no condition sees it, a command with the parameter `element` gets it (`menus.wit`,
/// [`crate::ELEMENT`]). Where several are selected, a command with the parameter `elements` gets them all
/// ([`crate::ELEMENTS`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextKeys {
    keys: BTreeMap<String, BTreeSet<String>>,
    element: Option<String>,
    /// All that are selected, in their order, when there is more than one.
    elements: Vec<String>,
}

impl ContextKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// The id of the node or the list item that is selected where the focus is.
    pub fn set_element(&mut self, element: impl Into<String>) {
        self.element = Some(element.into());
    }

    pub fn element(&self) -> Option<&str> {
        self.element.as_deref()
    }

    /// The ids of all that are selected there, the one of [`Self::set_element`] among them, when they are several.
    pub fn set_elements(&mut self, elements: Vec<String>) {
        self.elements = elements;
    }

    pub fn elements(&self) -> &[String] {
        &self.elements
    }

    /// The values of a key, such as the id of the tool window that has the focus.
    pub fn values(&self, key: &str) -> impl Iterator<Item = &str> {
        self.keys.get(key).into_iter().flatten().map(String::as_str)
    }

    /// Adds a key without a value: the condition `key` holds.
    pub fn add(&mut self, key: impl Into<String>) {
        self.keys.entry(key.into()).or_default();
    }

    /// Adds a key with a value: the conditions `key` and `key == value` hold.
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.keys
            .entry(key.into())
            .or_default()
            .insert(value.into());
    }

    pub fn contains(&self, key: &str) -> bool {
        self.keys.contains_key(key)
    }

    /// Whether every condition says the same about both: they differ in the selected element at most.
    pub fn has_the_keys_of(&self, other: &Self) -> bool {
        self.keys == other.keys
    }

    pub fn has_value(&self, key: &str, value: &str) -> bool {
        self.keys
            .get(key)
            .is_some_and(|values| values.contains(value))
    }
}

/// A parsed condition.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    /// `key`
    Key(String),
    /// `key == value`. `key != value` is the negation of it, so it holds without the key too.
    Equal { key: String, value: String },
    /// `!a`
    Not(Box<Condition>),
    /// `a && b`. Always holds when it is empty.
    All(Vec<Condition>),
    /// `a || b`. Never holds when it is empty.
    Any(Vec<Condition>),
}

impl Condition {
    /// The longest text of a condition, in bytes.
    pub const MAX_LENGTH: usize = 1000;
    /// How deep parentheses and `!` may be nested.
    pub const MAX_DEPTH: usize = 32;

    pub fn parse(text: &str) -> Result<Self, SyntaxError> {
        parse::parse(text)
    }

    pub fn holds(&self, keys: &ContextKeys) -> bool {
        match self {
            Self::Key(key) => keys.contains(key),
            Self::Equal { key, value } => keys.has_value(key, value),
            Self::Not(condition) => !condition.holds(keys),
            Self::All(conditions) => conditions.iter().all(|condition| condition.holds(keys)),
            Self::Any(conditions) => conditions.iter().any(|condition| condition.holds(keys)),
        }
    }

    /// The condition that all these hold. `None` is a condition that always holds.
    pub(crate) fn all(conditions: impl IntoIterator<Item = Option<Self>>) -> Option<Self> {
        let mut conditions: Vec<_> = conditions.into_iter().flatten().collect();
        match conditions.len() {
            0 | 1 => conditions.pop(),
            _ => Some(Self::All(conditions)),
        }
    }
}

impl FromStr for Condition {
    type Err = SyntaxError;

    fn from_str(text: &str) -> Result<Self, SyntaxError> {
        Self::parse(text)
    }
}

/// A text with the same meaning.
impl fmt::Display for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(key) => f.write_str(key),
            Self::Equal { key, value } => write!(f, "{key} == {value}"),
            Self::Not(condition) => match condition.as_ref() {
                Self::Equal { key, value } => write!(f, "{key} != {value}"),
                Self::Key(key) => write!(f, "!{key}"),
                condition => write!(f, "!({condition})"),
            },
            Self::All(conditions) => join(f, conditions, " && "),
            Self::Any(conditions) => join(f, conditions, " || "),
        }
    }
}

fn join(f: &mut fmt::Formatter<'_>, conditions: &[Condition], operator: &str) -> fmt::Result {
    for (index, condition) in conditions.iter().enumerate() {
        if index > 0 {
            f.write_str(operator)?;
        }
        match condition {
            Condition::All(_) | Condition::Any(_) => write!(f, "({condition})")?,
            condition => write!(f, "{condition}")?,
        }
    }
    Ok(())
}
