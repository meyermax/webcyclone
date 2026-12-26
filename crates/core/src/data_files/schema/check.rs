//! What is wrong in a file by its schema.

use std::{cell::Cell, collections::BTreeSet, ops::Range};

use serde_json::Value as Json;

use super::{
    super::{Id, Tree, Value},
    At, Described, MOST_STEPS,
};

const MOST_FLAWS: usize = 1_000;

/// Something that the schema does not let be.
#[derive(Clone, Debug, PartialEq)]
pub struct Flaw {
    /// The value it is about.
    pub node: Id,
    /// The key of the object `node` it is about, by its number.
    pub key: Option<usize>,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The value has to be of one of these types.
    Type(Vec<String>),
    /// The value has to be one of these, written as JSON.
    OneOf(Vec<String>),
    /// The object has no such key.
    Unknown(String),
    /// The object has to have the key.
    Missing(String),
    Pattern(String),
    TooShort(u64),
    TooLong(u64),
    TooSmall(f64),
    TooBig(f64),
    NotMultiple(f64),
    TooFew(u64),
    TooMany(u64),
    NotUnique,
    /// Nothing may stand here, or not this.
    Forbidden,
    /// It works and is not to be used any more; the words of the schema about it.
    Deprecated(Option<String>),
}

impl Flaw {
    /// Where the text is marked: a key, a value, or the first sign of a value that has others in it.
    pub fn range(&self, tree: &Tree) -> Range<usize> {
        let node = &tree.nodes[self.node];
        if let (Some(key), Value::Object(properties)) = (self.key, &node.value) {
            return properties[key].key_range.clone();
        }
        let has_others = matches!(node.value, Value::Object(_) | Value::Array(_));
        if !has_others && !self.is_a_warning() {
            return node.range.clone();
        }
        let of_parent = node.parent.and_then(|parent| tree.object(parent));
        let mut of_parent = of_parent.into_iter().flatten();
        match of_parent.find(|property| property.value == self.node) {
            Some(property) => property.key_range.clone(),
            None => node.range.start..node.range.end.min(node.range.start + 1),
        }
    }

    /// The value itself is another one than the schema has: another branch of it may fit.
    fn is_of_another(&self) -> bool {
        matches!(self.what, What::Type(_) | What::OneOf(_) | What::Forbidden)
    }

    pub fn is_a_warning(&self) -> bool {
        matches!(self.what, What::Deprecated(_))
    }
}

/// What a schema says of a value.
#[derive(Default)]
struct Found {
    flaws: Vec<Flaw>,
    /// The keys of the object that the schema knows, by their numbers.
    keys: BTreeSet<usize>,
}

impl Found {
    fn flaw(node: Id, what: What) -> Self {
        let key = None;
        Self {
            flaws: vec![Flaw { node, key, what }],
            keys: BTreeSet::new(),
        }
    }

    fn add(&mut self, other: Self) {
        self.flaws.extend(other.flaws);
        self.keys.extend(other.keys);
    }

    fn is_right(&self) -> bool {
        self.flaws.iter().all(Flaw::is_a_warning)
    }

    /// Why the whole value is another one than the schema has.
    fn about_the_value(&self, id: Id) -> Option<&Flaw> {
        let mut flaws = self.flaws.iter();
        flaws.find(|flaw| flaw.node == id && flaw.key.is_none() && flaw.is_of_another())
    }
}

struct Checker<'a, 'b> {
    described: &'b Described<'a>,
    steps: Cell<usize>,
}

impl<'a> Described<'a> {
    /// What is wrong in the file, in the order of the text.
    pub fn flaws(&self) -> Vec<Flaw> {
        let Some(root) = self.tree.root() else {
            return Vec::new();
        };
        let mut flaws = self.checker().check(self.root, root, &mut Vec::new()).flaws;
        flaws.sort_by_key(|flaw| flaw.range(self.tree).start);
        // Nobody reads more of them.
        flaws.truncate(MOST_FLAWS);
        let mut seen: Vec<Flaw> = Vec::new();
        // Two parts of a schema may say the same.
        flaws.retain(|flaw| {
            let is_new = !seen.contains(flaw);
            if is_new {
                seen.push(flaw.clone());
            }
            is_new
        });
        flaws
    }

    fn checker(&self) -> Checker<'a, '_> {
        Checker {
            described: self,
            steps: Cell::new(0),
        }
    }

    /// The branches of `anyOf` and `oneOf` that a value may still become: a value that is typed has not all of its keys.
    pub(super) fn fitting(&self, at: At<'a>, id: Id) -> Vec<At<'a>> {
        let mut found = Vec::new();
        for word in ["anyOf", "oneOf"] {
            let branches: Vec<At<'a>> = at.list(word).collect();
            let fits = |branch: &At<'a>| {
                let checker = self.checker();
                let found = checker.check(*branch, id, &mut Vec::new());
                !found
                    .flaws
                    .iter()
                    .any(|flaw| checker.is_of_another_kind(flaw, id))
            };
            let fitting: Vec<At<'a>> = branches.iter().copied().filter(fits).collect();
            found.extend(match fitting.is_empty() {
                true => branches,
                false => fitting,
            });
        }
        found
    }

    /// The schema of `then` or of `else`, by whether the value is of `if`.
    pub(super) fn conditional(&self, at: At<'a>, id: Id) -> Option<At<'a>> {
        let condition = at.get("if")?;
        let is_so = self.checker().check(condition, id, &mut Vec::new());
        at.get(if is_so.is_right() { "then" } else { "else" })
    }
}

/// The schemas and the values that are looked at now: a schema that comes to itself with the same value says nothing new.
type Open = Vec<(*const Json, Id)>;

impl<'a> Checker<'a, '_> {
    fn tree(&self) -> &'a Tree {
        self.described.tree
    }

    /// Whether a flaw says that the value or one right in it is of another branch.
    fn is_of_another_kind(&self, flaw: &Flaw, id: Id) -> bool {
        let is_near = flaw.node == id || self.tree().nodes[flaw.node].parent == Some(id);
        is_near && flaw.key.is_none() && flaw.is_of_another()
    }

    fn check(&self, at: At<'a>, id: Id, open: &mut Open) -> Found {
        let mut found = Found::default();
        let here = (std::ptr::from_ref(at.value), id);
        self.steps.set(self.steps.get() + 1);
        if !self.described.is_known(id) || self.steps.get() > MOST_STEPS || open.contains(&here) {
            return found;
        }
        if at.value == &Json::Bool(false) {
            return Found::flaw(id, What::Forbidden);
        }
        if !at.value.is_object() {
            return found;
        }
        open.push(here);
        self.of_the_value(at, id, &mut found);
        for beside in self.described.beside(at) {
            found.add(self.check(beside, id, open));
        }
        for word in ["anyOf", "oneOf"] {
            let branches: Vec<At<'a>> = at.list(word).collect();
            if !branches.is_empty() {
                found.add(self.best_of(&branches, id, open));
            }
        }
        if let Some(condition) = at.get("if") {
            let condition = self.check(condition, id, open);
            let next = match condition.is_right() {
                true => "then",
                false => "else",
            };
            if condition.is_right() {
                found.keys.extend(condition.keys);
            }
            if let Some(next) = at.get(next) {
                found.add(self.check(next, id, open));
            }
        }
        if let Some(not) = at.get("not")
            && self.check(not, id, open).is_right()
        {
            found.add(Found::flaw(id, What::Forbidden));
        }
        match &self.tree().nodes[id].value {
            Value::Object(_) => self.of_an_object(at, id, &mut found, open),
            Value::Array(items) => self.of_an_array(at, id, items, &mut found, open),
            _ => {}
        }
        open.pop();
        found
    }

    /// The branch that fits, or the one that the value is the most like.
    fn best_of(&self, branches: &[At<'a>], id: Id, open: &mut Open) -> Found {
        let mut checked: Vec<Found> = Vec::with_capacity(branches.len());
        for branch in branches {
            checked.push(self.check(*branch, id, open));
        }
        if checked.iter().any(Found::is_right) {
            let mut fitting = Found::default();
            // What is not to be used in one branch may be right in another.
            let is_clean = checked.iter().any(|found| found.flaws.is_empty());
            for mut found in checked.into_iter().filter(Found::is_right) {
                if is_clean {
                    found.flaws.clear();
                }
                fitting.add(found);
            }
            return fitting;
        }
        // None of them is about such a value: they say together what it may be.
        let wholes = checked.iter().filter_map(|found| found.about_the_value(id));
        let wholes: Vec<&Flaw> = wholes.collect();
        if wholes.len() == checked.len() {
            let mut types = Vec::new();
            let mut values = Vec::new();
            for flaw in wholes {
                match &flaw.what {
                    What::Type(own) => types.extend(own.iter().cloned()),
                    What::OneOf(own) => values.extend(own.iter().cloned()),
                    _ => {}
                }
            }
            for list in [&mut types, &mut values] {
                let mut seen = BTreeSet::new();
                list.retain(|one: &String| seen.insert(one.clone()));
            }
            // With the values it says the types that have none of them.
            return match (values.is_empty(), types.is_empty()) {
                (true, true) => Found::flaw(id, What::Forbidden),
                (true, false) => Found::flaw(id, What::Type(types)),
                (false, _) => {
                    values.extend(types);
                    Found::flaw(id, What::OneOf(values))
                }
            };
        }
        let rank = |found: &Found| {
            let others = found.flaws.iter();
            let others = others
                .filter(|flaw| self.is_of_another_kind(flaw, id))
                .count();
            let known = usize::MAX - found.keys.len();
            let is_of_another = found.about_the_value(id).is_some();
            (is_of_another, others, known, found.flaws.len())
        };
        let best = checked.iter().enumerate();
        let best = best.min_by_key(|(_, found)| rank(found)).map(|(at, _)| at);
        best.map_or(Found::default(), |best| checked.swap_remove(best))
    }

    /// The type, the values and the measures of a value.
    fn of_the_value(&self, at: At<'a>, id: Id, found: &mut Found) {
        let node = &self.tree().nodes[id];
        let mut say = |what: What| found.add(Found::flaw(id, what));
        let is_deprecated = at.value.get("deprecated") == Some(&Json::Bool(true));
        let words = at
            .text("deprecationMessage")
            .filter(|words| !words.is_empty());
        if is_deprecated || words.is_some() {
            say(What::Deprecated(words.map(str::to_owned)));
        }
        let types = at.types();
        if !types.is_empty() && !types.iter().any(|one| is_of_type(&node.value, one)) {
            return say(What::Type(types.into_iter().map(str::to_owned).collect()));
        }
        let values: Option<Vec<&Json>> = match at.value.get("enum") {
            Some(Json::Array(values)) => Some(values.iter().collect()),
            _ => at.value.get("const").map(|value| vec![value]),
        };
        if let Some(values) = values
            && !values.iter().any(|value| self.is_the_same(id, value))
        {
            return say(What::OneOf(
                values.into_iter().map(Json::to_string).collect(),
            ));
        }
        let number = |word: &str| at.value.get(word).and_then(Json::as_f64);
        let count = |word: &str| at.value.get(word).and_then(Json::as_u64);
        match &node.value {
            Value::Text(text) => {
                let length = text.chars().count() as u64;
                if let Some(least) = count("minLength").filter(|least| length < *least) {
                    say(What::TooShort(least));
                }
                if let Some(most) = count("maxLength").filter(|most| length > *most) {
                    say(What::TooLong(most));
                }
                if let Some(pattern) = at.text("pattern")
                    && (self.described.matches)(pattern, text) == Some(false)
                {
                    say(What::Pattern(pattern.to_owned()));
                }
            }
            Value::Number(value) => {
                let is_strict = |word: &str| at.value.get(word) == Some(&Json::Bool(true));
                let least = number("minimum");
                let is_too_small = least.is_some_and(|least| {
                    *value < least || is_strict("exclusiveMinimum") && *value <= least
                });
                let above = number("exclusiveMinimum").filter(|above| value <= above);
                if let Some(least) = above.or(least.filter(|_| is_too_small)) {
                    say(What::TooSmall(least));
                }
                let most = number("maximum");
                let is_too_big = most.is_some_and(|most| {
                    *value > most || is_strict("exclusiveMaximum") && *value >= most
                });
                let below = number("exclusiveMaximum").filter(|below| value >= below);
                if let Some(most) = below.or(most.filter(|_| is_too_big)) {
                    say(What::TooBig(most));
                }
                if let Some(of) = number("multipleOf").filter(|of| *of > 0.) {
                    let times = value / of;
                    if (times - times.round()).abs() > 1e-9 * times.abs().max(1.) {
                        say(What::NotMultiple(of));
                    }
                }
            }
            Value::Array(items) => {
                self.of_a_length(at, items.len(), ["minItems", "maxItems"], &mut say);
                let is_unique = at.value.get("uniqueItems") == Some(&Json::Bool(true));
                if is_unique && self.has_twins(items) {
                    say(What::NotUnique);
                }
            }
            Value::Object(properties) => {
                let words = ["minProperties", "maxProperties"];
                self.of_a_length(at, properties.len(), words, &mut say);
                let needed = at.list("required").filter_map(|key| key.value.as_str());
                let mut needed: Vec<&str> = needed.collect();
                for word in ["dependentRequired", "dependencies"] {
                    let Some(Json::Object(others)) = at.value.get(word) else {
                        continue;
                    };
                    let here = others.iter().filter(|(key, _)| has(properties, key));
                    let also = here.filter_map(|(_, also)| also.as_array()).flatten();
                    needed.extend(also.filter_map(Json::as_str));
                }
                for key in needed {
                    if !has(properties, key) {
                        say(What::Missing(key.to_owned()));
                    }
                }
            }
            _ => {}
        }
    }

    fn of_a_length(
        &self,
        at: At<'a>,
        length: usize,
        [least, most]: [&str; 2],
        say: &mut impl FnMut(What),
    ) {
        let count = |word: &str| at.value.get(word).and_then(Json::as_u64);
        let length = length as u64;
        if let Some(least) = count(least).filter(|least| length < *least) {
            say(What::TooFew(least));
        }
        if let Some(most) = count(most).filter(|most| length > *most) {
            say(What::TooMany(most));
        }
    }

    fn of_an_object(&self, at: At<'a>, id: Id, found: &mut Found, open: &mut Open) {
        let Some(properties) = self.tree().object(id) else {
            return;
        };
        let names = at.get("propertyNames");
        for (number, property) in properties.iter().enumerate() {
            let key = property.key.as_str();
            let unknown = || Flaw {
                node: id,
                key: Some(number),
                what: What::Unknown(key.to_owned()),
            };
            if let Some(names) = names {
                let allowed = names.value.get("enum").and_then(Json::as_array);
                let is_out = allowed
                    .is_some_and(|allowed| !allowed.iter().any(|one| one.as_str() == Some(key)));
                let pattern = names.text("pattern");
                let is_out = is_out
                    || pattern.is_some_and(|own| (self.described.matches)(own, key) == Some(false));
                if is_out {
                    found.flaws.push(unknown());
                    continue;
                }
            }
            for schema in self.described.of_key(at, key) {
                match schema.value {
                    Json::Bool(false) => found.flaws.push(unknown()),
                    _ => {
                        found.keys.insert(number);
                        let of_it = self.check(schema, property.value, open);
                        found.flaws.extend(of_it.flaws);
                    }
                }
            }
        }
        for word in ["dependentSchemas", "dependencies"] {
            let Some(Json::Object(others)) = at.value.get(word) else {
                continue;
            };
            for (key, schema) in others {
                if has(properties, key) && !schema.is_array() {
                    found.add(self.check(at.of(schema), id, open));
                }
            }
        }
        // What none of the schemas of this value knows, the ones beside this one and its branches included.
        if at.value.get("unevaluatedProperties") == Some(&Json::Bool(false)) {
            for (number, property) in properties.iter().enumerate() {
                if !found.keys.contains(&number) {
                    found.flaws.push(Flaw {
                        node: id,
                        key: Some(number),
                        what: What::Unknown(property.key.clone()),
                    });
                }
            }
        }
    }

    fn of_an_array(&self, at: At<'a>, id: Id, items: &[Id], found: &mut Found, open: &mut Open) {
        for (number, item) in items.iter().enumerate() {
            match self.described.of_item(at, number) {
                Some(schema) if schema.value == &Json::Bool(false) => {
                    let most = number as u64;
                    return found.add(Found::flaw(id, What::TooMany(most)));
                }
                Some(schema) => {
                    let of_it = self.check(schema, *item, open);
                    found.flaws.extend(of_it.flaws);
                }
                None => return,
            }
        }
    }

    fn has_twins(&self, items: &[Id]) -> bool {
        // A long list is one of names, and comparing each with each is long.
        let few = &items[..items.len().min(200)];
        let is_known = |id: Id| self.described.is_known(id);
        few.iter().enumerate().any(|(at, one)| {
            let mut others = few[at + 1..].iter();
            is_known(*one) && others.any(|other| self.are_the_same(*one, *other))
        })
    }

    fn are_the_same(&self, one: Id, other: Id) -> bool {
        let nodes = &self.tree().nodes;
        match (&nodes[one].value, &nodes[other].value) {
            (Value::Object(own), Value::Object(others)) => {
                own.len() == others.len()
                    && own.iter().all(|property| {
                        let same = others.iter().find(|other| other.key == property.key);
                        same.is_some_and(|same| self.are_the_same(property.value, same.value))
                    })
            }
            (Value::Array(own), Value::Array(others)) => {
                let mut pairs = own.iter().zip(others);
                own.len() == others.len()
                    && pairs.all(|(one, other)| self.are_the_same(*one, *other))
            }
            (one, other) => one == other,
        }
    }

    /// Whether a value of the file is a value of the schema.
    fn is_the_same(&self, id: Id, value: &Json) -> bool {
        match (&self.tree().nodes[id].value, value) {
            (Value::Text(own), Json::String(value)) => own == value,
            (Value::Number(own), Json::Number(value)) => value.as_f64() == Some(*own),
            (Value::Boolean(own), Json::Bool(value)) => own == value,
            (Value::Null, Json::Null) => true,
            (Value::Array(own), Json::Array(values)) => {
                let mut pairs = own.iter().zip(values);
                own.len() == values.len() && pairs.all(|(own, value)| self.is_the_same(*own, value))
            }
            (Value::Object(own), Json::Object(values)) => {
                own.len() == values.len()
                    && own.iter().all(|property| {
                        let value = values.get(&property.key);
                        value.is_some_and(|value| self.is_the_same(property.value, value))
                    })
            }
            _ => false,
        }
    }
}

fn has(properties: &[super::super::Property], key: &str) -> bool {
    properties.iter().any(|property| property.key == key)
}

fn is_of_type(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(_) => name == "object",
        Value::Array(_) => name == "array",
        Value::Text(_) => name == "string",
        Value::Number(number) => name == "number" || name == "integer" && number.fract() == 0.,
        Value::Boolean(_) => name == "boolean",
        Value::Null => name == "null",
        Value::Nothing => true,
    }
}
