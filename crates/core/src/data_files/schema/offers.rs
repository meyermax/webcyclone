//! What may stand at a place of a file by its schema, and what a key or a value means.

use std::collections::HashSet;

use serde_json::Value as Json;

use super::{
    super::{Id, Step, Value},
    At, Described,
};

/// A key that an object may have.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub name: String,
    pub about: About,
    pub is_required: bool,
}

/// A value that may stand at a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggested {
    pub value: Json,
    pub words: Option<String>,
}

/// What the schema says of a value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub title: Option<String>,
    /// Markdown.
    pub words: Option<String>,
    pub types: Vec<String>,
    /// The values it may have, when they are few and known.
    pub values: Vec<Json>,
    pub default: Option<Json>,
    pub is_deprecated: bool,
}

impl About {
    /// The types or the values in a line: `string | null`, `"commonjs" | "module"`.
    pub fn kind(&self) -> Option<String> {
        const MOST: usize = 6;
        let values = self.values.iter().map(Json::to_string);
        let kinds: Vec<String> = match self.values.is_empty() {
            true => self.types.clone(),
            false => values.collect(),
        };
        let more = if kinds.len() > MOST { " | …" } else { "" };
        let shown = kinds.iter().take(MOST).cloned().collect::<Vec<String>>();
        (!kinds.is_empty()).then(|| format!("{}{more}", shown.join(" | ")))
    }

    fn add(&mut self, at: At<'_>) {
        let text = |word: &str| {
            let text = at.text(word).map(str::trim);
            text.filter(|text| !text.is_empty()).map(str::to_owned)
        };
        self.title = self.title.take().or_else(|| text("title"));
        let words = || text("markdownDescription").or_else(|| text("description"));
        self.words = self.words.take().or_else(words);
        for one in at.types() {
            if !self.types.iter().any(|known| known == one) {
                self.types.push(one.to_owned());
            }
        }
        let own = at.value.get("enum").and_then(Json::as_array);
        for value in own.into_iter().flatten().chain(at.value.get("const")) {
            if !self.values.contains(value) {
                self.values.push(value.clone());
            }
        }
        if self.default.is_none() {
            self.default = at.value.get("default").cloned();
        }
        let is_so = at.value.get("deprecated") == Some(&Json::Bool(true));
        self.is_deprecated |= is_so || text("deprecationMessage").is_some();
    }
}

impl<'a> Described<'a> {
    /// Every schema that a value has, by the way to it from the root: the more exact first.
    fn schemas_of(&self, id: Id) -> Vec<At<'a>> {
        let mut now = self.whole(self.root, self.tree.root());
        let mut value = self.tree.root();
        for step in self.tree.path(id) {
            value = value.and_then(|value| self.child(value, &step));
            let next = now.into_iter().flat_map(|at| self.of_step(at, &step));
            let next: Vec<At<'a>> = next.collect();
            now = next
                .into_iter()
                .flat_map(|at| self.whole(at, value))
                .collect();
        }
        now
    }

    /// The schemas of a value right in the one that `at` is for.
    fn of_step(&self, at: At<'a>, step: &Step) -> Vec<At<'a>> {
        match step {
            Step::Key(key) => self.of_key(at, key),
            Step::Item(number) => self.of_item(at, *number).into_iter().collect(),
        }
    }

    fn child(&self, id: Id, step: &Step) -> Option<Id> {
        match (&self.tree.nodes[id].value, step) {
            (Value::Object(_), Step::Key(key)) => self.tree.get(id, key),
            (Value::Array(items), Step::Item(number)) => items.get(*number).copied(),
            _ => None,
        }
    }

    /// A schema with everything it refers to for the value: `$ref`, `allOf`, the branches that fit.
    fn whole(&self, at: At<'a>, id: Option<Id>) -> Vec<At<'a>> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        let mut waiting = vec![at];
        while let Some(at) = waiting.pop() {
            if !at.value.is_object() || !seen.insert(std::ptr::from_ref(at.value)) {
                continue;
            }
            found.push(at);
            let mut next = self.beside(at);
            match id {
                Some(id) => {
                    next.extend(self.fitting(at, id));
                    next.extend(self.conditional(at, id));
                }
                None => {
                    next.extend(at.list("anyOf"));
                    next.extend(at.list("oneOf"));
                }
            }
            // The last one is taken first.
            next.reverse();
            waiting.extend(next);
        }
        found
    }

    /// The keys that an object may have and has not, but the one that is typed at `typed`: the ones it needs first.
    pub fn keys(&self, object: Id, typed: Option<usize>) -> Vec<Key> {
        let schemas = match self.tree.object(object) {
            Some(_) => self.schemas_of(object),
            // A value that becomes an object with its first key: what stands there now says nothing.
            None => self.schemas_around(object),
        };
        self.keys_of(schemas, object, typed)
    }

    /// The keys that the object of a file without a value may have.
    pub fn keys_of_a_new_file(&self) -> Vec<Key> {
        self.keys_of(self.whole(self.root, None), 0, None)
    }

    fn keys_of(&self, schemas: Vec<At<'a>>, object: Id, typed: Option<usize>) -> Vec<Key> {
        let is_an_object = object < self.tree.nodes.len();
        let properties = is_an_object.then(|| self.tree.object(object)).flatten();
        let properties = properties.unwrap_or_default();
        let is_there = |name: &str| {
            let mut others = properties.iter().enumerate();
            others.any(|(at, property)| Some(at) != typed && property.key == name)
        };
        let mut keys: Vec<Key> = Vec::new();
        let mut add = |name: &str, about: About| {
            if !is_there(name) && !keys.iter().any(|key| key.name == name) {
                keys.push(Key {
                    name: name.to_owned(),
                    about,
                    is_required: false,
                });
            }
        };
        for at in &schemas {
            let own = at.value.get("properties").and_then(Json::as_object);
            for (name, schema) in own.into_iter().flatten() {
                let is_hidden = schema.get("doNotSuggest") == Some(&Json::Bool(true));
                if !is_hidden && schema != &Json::Bool(false) {
                    add(name, self.about_schemas(&self.whole(at.of(schema), None)));
                }
            }
            let names = at.get("propertyNames").into_iter();
            let names = names.flat_map(|names| names.list("enum").collect::<Vec<_>>());
            for name in names.filter_map(|name| name.value.as_str()) {
                add(name, About::default());
            }
        }
        for at in &schemas {
            for name in at.list("required").filter_map(|key| key.value.as_str()) {
                if let Some(key) = keys.iter_mut().find(|key| key.name == name) {
                    key.is_required = true;
                }
            }
        }
        keys.sort_by(|one, other| {
            let rank = |key: &Key| (!key.is_required, key.about.is_deprecated);
            let by_rank = rank(one).cmp(&rank(other));
            by_rank.then_with(|| one.name.to_lowercase().cmp(&other.name.to_lowercase()))
        });
        keys
    }

    /// The schemas of the place of a value, whatever stands there.
    fn schemas_around(&self, id: Id) -> Vec<At<'a>> {
        let parent = self.tree.nodes[id].parent;
        let around = match parent.zip(self.tree.path(id).pop()) {
            Some((parent, step)) => {
                let schemas = self.schemas_of(parent).into_iter();
                schemas.flat_map(|at| self.of_step(at, &step)).collect()
            }
            None => vec![self.root],
        };
        let around = around.into_iter();
        around.flat_map(|at| self.whole(at, None)).collect()
    }

    /// The values that may stand in the place of a value.
    pub fn values(&self, id: Id) -> Vec<Suggested> {
        let parent = self.tree.nodes[id].parent;
        match parent.zip(self.tree.path(id).pop()) {
            Some((parent, step)) => self.values_in(parent, &step),
            None => self.values_of(vec![self.root]),
        }
    }

    /// The values that may stand in an object or in a list, also where nothing stands yet.
    pub fn values_in(&self, parent: Id, step: &Step) -> Vec<Suggested> {
        let around = self.schemas_of(parent).into_iter();
        let found = around.flat_map(|at| self.of_step(at, step));
        self.values_of(found.collect())
    }

    fn values_of(&self, around: Vec<At<'a>>) -> Vec<Suggested> {
        // Whatever is typed there now says nothing of the branches.
        let mut schemas = Vec::new();
        for at in around {
            schemas.extend(self.whole(at, None));
        }
        let mut found: Vec<Suggested> = Vec::new();
        let mut add = |value: &Json, words: Option<&str>| {
            if !found.iter().any(|known| known.value == *value) {
                let words = words.map(str::to_owned);
                let value = value.clone();
                found.push(Suggested { value, words });
            }
        };
        for at in &schemas {
            let words = ["markdownEnumDescriptions", "enumDescriptions"];
            let mut words = words.into_iter();
            let words = words.find_map(|word| at.value.get(word)?.as_array());
            for (number, value) in at.list("enum").enumerate() {
                let words = words.and_then(|words| words.get(number)?.as_str());
                add(value.value, words);
            }
            if let Some(value) = at.value.get("const") {
                add(value, at.text("description"));
            }
            let types = at.types();
            if types.contains(&"boolean") {
                add(&Json::Bool(true), None);
                add(&Json::Bool(false), None);
            }
            if types.contains(&"null") {
                add(&Json::Null, None);
            }
        }
        for at in &schemas {
            if let Some(value) = at.value.get("default") {
                add(value, None);
            }
            at.list("examples").for_each(|value| add(value.value, None));
        }
        found
    }

    /// What the schema says of a value; `None` when it says nothing in words.
    pub fn about(&self, id: Id) -> Option<About> {
        let about = self.about_schemas(&self.schemas_of(id));
        (about.title.is_some() || about.words.is_some()).then_some(about)
    }

    fn about_schemas(&self, schemas: &[At<'a>]) -> About {
        let mut about = About::default();
        for at in schemas {
            about.add(*at);
        }
        about
    }
}
