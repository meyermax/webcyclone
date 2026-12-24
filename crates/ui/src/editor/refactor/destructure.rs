//! Introduce Destructuring (N48, NV-154, docs/decisions/0187): what the code takes from a variable or a parameter,
//! `user.name` or `pair[0]`, becomes a name of its own by `{ name }` or `[first]` where the variable is declared. What
//! needs the whole of it leaves the variable there, and the names are taken in a statement behind it.

use super::{
    code::{Code, Draft, Refused, free_of},
    placed::placed,
    removal::{is_exported, parts_of},
};
use crate::editor::syntax::{
    Id, Kind, Role,
    names::{Declaration, is_written},
};

/// The command.
pub const DESTRUCTURE: &str = "editor.introduce-destructuring";

/// An element behind this one is no part of a pattern that somebody would write.
const LAST_ELEMENT: usize = 9;
const ELEMENTS: [&str; 5] = ["first", "second", "third", "fourth", "fifth"];

/// How the code uses the variable at a place.
enum Usage<'a> {
    /// `a.b`: the node and the word.
    Property(Id, &'a str),
    /// `a[0]`.
    Element(Id, usize),
    Whole,
}

/// `Err`: the variable may have no value there, and a pattern would fail.
fn usage(code: &Code, name: Id) -> Result<Usage<'_>, Refused> {
    let syntax = &code.syntax;
    let around = syntax.parent(name).unwrap_or(syntax.root());
    let operator = syntax.operator(&code.text, around);
    let is_asked = match (syntax.kind(around), syntax.role(name)) {
        (_, Role::Test) => true,
        (Kind::Unary, _) => operator == "!" || operator == "typeof",
        (Kind::Binary, _) => matches!(
            operator,
            "==" | "===" | "!=" | "!==" | "&&" | "||" | "??" | "instanceof"
        ),
        (Kind::Member | Kind::Index | Kind::Call, Role::Object | Role::Callee) => {
            code.text[syntax.range(name).end..].starts_with("?.")
        }
        _ => false,
    };
    if is_asked {
        return Err(Refused::MayBeUndefined(code.of(name).to_owned()));
    }
    let of = syntax.parent(around);
    let is_changed = is_written(syntax, around)
        || of.is_some_and(|of| {
            syntax.kind(of) == Kind::Unary && syntax.operator(&code.text, of) == "delete"
        });
    // A method that is called needs its object.
    let is_called = syntax.role(around) == Role::Callee;
    if syntax.role(name) != Role::Object || is_changed || is_called {
        return Ok(Usage::Whole);
    }
    let child = |role| syntax.child(around, role);
    Ok(match syntax.kind(around) {
        Kind::Member => match child(Role::Name).map(|key| code.of(key)) {
            Some(key) if !key.starts_with('#') => Usage::Property(around, key),
            _ => Usage::Whole,
        },
        Kind::Index => {
            let index = child(Role::Index).and_then(|index| code.of(index).parse().ok());
            match index.filter(|index| *index <= LAST_ELEMENT) {
                Some(index) => Usage::Element(around, index),
                None => Usage::Whole,
            }
        }
        _ => Usage::Whole,
    })
}

/// A part of the variable: the text it is said by in the pattern, the name it gets, the places.
struct Part {
    key: Key,
    local: String,
    places: Vec<Id>,
    /// `const b = a.b;`, which the pattern does as well.
    declared_by: Option<Id>,
}

#[derive(Clone, PartialEq, Eq)]
enum Key {
    Property(String),
    Element(usize),
}

/// The variable whose name is at a place.
fn declared_at(code: &Code, caret: usize) -> Option<(usize, Id)> {
    let touching = code.syntax.touching(caret).into_iter();
    let mut names = touching.filter_map(|id| Some((code.names.declared(id)?, id)));
    names.next()
}

/// The names of the parts of the variable at a place, in its declaration or behind it.
pub fn destructured(code: &Code, caret: usize, unit: &str) -> Result<Draft, Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    let (of, here) = declared_at(code, caret).ok_or(Refused::NothingToDestructure)?;
    let declaration = names.declaration(of);
    let node = declaration.node;
    let is_the_name = syntax.child(node, Role::Name) == Some(declaration.name);
    let is_one = matches!(syntax.kind(node), Kind::Declarator | Kind::Parameter);
    if !is_the_name || !is_one || syntax.has_word(&code.text, node, "...") {
        return Err(Refused::NothingToDestructure);
    }
    let name = code.of(declaration.name).to_owned();
    if is_exported(code, of) {
        return Err(Refused::IsExported(name));
    }
    let usages = names.usages(of);
    if usages.iter().any(|usage| is_written(syntax, *usage)) {
        return Err(Refused::IsChanged(name));
    }
    let mut found = Vec::new();
    for id in usages {
        found.push((*id, usage(code, *id)?));
    }
    let is_an_element = |usage: &Usage| matches!(usage, Usage::Element(..));
    let is_a_property = |usage: &Usage| matches!(usage, Usage::Property(..));
    let at_the_caret = found.iter().find(|(id, _)| *id == here);
    let of_elements = match at_the_caret {
        Some((_, usage)) if !matches!(usage, Usage::Whole) => is_an_element(usage),
        _ => !found.iter().any(|(_, usage)| is_a_property(usage)),
    };
    let mut parts: Vec<Part> = Vec::new();
    let mut is_needed = false;
    for (_, usage) in found {
        let (id, key) = match usage {
            Usage::Property(id, word) if !of_elements => (id, Key::Property(word.to_owned())),
            Usage::Element(id, index) if of_elements => (id, Key::Element(index)),
            _ => {
                is_needed = true;
                continue;
            }
        };
        match parts.iter_mut().find(|part| part.key == key) {
            Some(part) => part.places.push(id),
            None => parts.push(Part {
                key,
                local: String::new(),
                places: vec![id],
                declared_by: None,
            }),
        }
    }
    if parts.is_empty() {
        return Err(Refused::NothingToDestructure);
    }
    let mut draft = Draft::default();
    let place = Place::of(code, declaration, is_needed)?;
    named(code, &mut parts, declaration.scope, place.scope);
    place.put(code, &mut draft, &pattern(&parts), &name, unit);
    for part in &parts {
        for id in &part.places {
            in_place_of(code, &mut draft, part, *id);
        }
    }
    Ok(draft)
}

/// Gives the parts their names.
fn named(code: &Code, parts: &mut [Part], scope: Id, of_the_pattern: Id) {
    let (syntax, names) = (&code.syntax, &code.names);
    let mut taken = names.taken(syntax, &code.text, scope);
    for part in parts {
        // `const b = a.b;` in the block of the pattern says the name already.
        let declared_by = part.places.iter().find_map(|id| {
            let declarator = syntax.parent(*id)?;
            let name = syntax.child(declarator, Role::Name)?;
            let statement = syntax.parent(declarator)?;
            let is_one = syntax.kind(declarator) == Kind::Declarator
                && syntax.kind(name) == Kind::Binding
                && syntax.child(declarator, Role::Type).is_none()
                && syntax.has_word(&code.text, statement, "const")
                && !syntax.has_word(&code.text, statement, "export")
                && syntax.all(statement, Role::Item).count() == 1
                && syntax.role(statement) == Role::Item
                && syntax.parent(statement) == Some(of_the_pattern);
            is_one.then_some(declarator)
        });
        let local = declared_by.and_then(|declarator| syntax.child(declarator, Role::Name));
        part.declared_by = declared_by;
        part.local = match (local, &part.key) {
            (Some(local), _) => code.of(local).to_owned(),
            (None, Key::Property(word)) => free_of(word, &taken),
            (None, Key::Element(index)) => match ELEMENTS.get(*index) {
                Some(word) => free_of(word, &taken),
                None => free_of(&format!("item{}", index + 1), &taken),
            },
        };
        taken.insert(part.local.clone());
    }
}

fn pattern(parts: &[Part]) -> String {
    let properties = parts.iter().filter_map(|part| match &part.key {
        Key::Property(word) if *word == part.local => Some(word.clone()),
        Key::Property(word) => Some(format!("{word}: {}", part.local)),
        Key::Element(_) => None,
    });
    let properties: Vec<String> = properties.collect();
    if !properties.is_empty() {
        return format!("{{ {} }}", properties.join(", "));
    }
    let mut elements: Vec<&str> = Vec::new();
    for part in parts {
        if let Key::Element(index) = part.key {
            elements.resize(elements.len().max(index + 1), "");
            elements[index] = &part.local;
        }
    }
    format!("[{}]", elements.join(", "))
}

fn in_place_of(code: &Code, draft: &mut Draft, part: &Part, id: Id) {
    let syntax = &code.syntax;
    let around = syntax.parent(id);
    if let Some(declarator) = part.declared_by
        && around == Some(declarator)
    {
        for part in parts_of(code, declarator) {
            draft.put(part, "");
        }
        return;
    }
    // `{ b: a.b }` is `{ b }`.
    if let Some(property) = around
        && syntax.kind(property) == Kind::Property
        && syntax.role(id) == Role::Value
        && let Some(key) = syntax.child(property, Role::Key)
        && code.of(key) == part.local
    {
        draft.put(syntax.range(property), part.local.as_str());
        return;
    }
    let text = placed(code, id, None, part.local.clone());
    draft.put(syntax.range(id), text);
}

/// Where the pattern goes.
struct Place {
    how: How,
    /// The block whose names it is beside.
    scope: Id,
}

enum How {
    /// In place of the name.
    Name(Id),
    /// The same for the only name of an arrow function, which has no parentheses.
    Bare(Id),
    /// Behind the statement that declares the variable.
    Behind(Id),
    /// At the start of a block.
    Into(Id),
}

impl Place {
    fn of(code: &Code, declaration: Declaration, is_needed: bool) -> Result<Self, Refused> {
        let syntax = &code.syntax;
        let (name, node) = (declaration.name, declaration.node);
        let around = syntax.parent(node).unwrap_or(syntax.root());
        let is_a_block = |id: &Id| syntax.kind(*id) == Kind::Block;
        let body_of = |id: Id| {
            let body = syntax.child(id, Role::Body);
            body.filter(is_a_block).ok_or(Refused::IsInAnExpression)
        };
        if syntax.kind(node) == Kind::Parameter {
            let function = syntax.function_of(node).ok_or(Refused::NotUnderstood)?;
            let body = syntax
                .child(function, Role::Body)
                .ok_or(Refused::NotUnderstood)?;
            let has_a_word = syntax.child(node, Role::Modifier).is_some();
            if is_needed || has_a_word {
                let body = body_of(function)?;
                return Ok(Self {
                    how: How::Into(body),
                    scope: body,
                });
            }
            if syntax.has_word(&code.text, node, "?") {
                return Err(Refused::MayBeUndefined(code.of(name).to_owned()));
            }
            let how = match code.of(around).starts_with('(') {
                true => How::Name(name),
                false => How::Bare(name),
            };
            return Ok(Self { how, scope: body });
        }
        let of = syntax.parent(around).unwrap_or(syntax.root());
        if syntax.kind(of) == Kind::ForEach && syntax.role(around) == Role::Left {
            let is_of = syntax.has_word(&code.text, of, "of");
            if !is_of {
                return Err(Refused::NothingToDestructure);
            }
            return Ok(match is_needed {
                true => {
                    let body = body_of(of)?;
                    Self {
                        how: How::Into(body),
                        scope: body,
                    }
                }
                false => Self {
                    how: How::Name(name),
                    scope: syntax.child(of, Role::Body).unwrap_or(of),
                },
            });
        }
        if syntax.child(node, Role::Value).is_none() {
            return Err(Refused::HasNoValue(code.of(name).to_owned()));
        }
        let how = match is_needed {
            false => How::Name(name),
            true if syntax.role(around) == Role::Item => How::Behind(around),
            true => return Err(Refused::IsInAnExpression),
        };
        Ok(Self { how, scope: of })
    }

    fn put(&self, code: &Code, draft: &mut Draft, pattern: &str, name: &str, unit: &str) {
        let syntax = &code.syntax;
        let end = if code.has_semicolons() { ";" } else { "" };
        let statement = format!("const {pattern} = {name}{end}");
        match self.how {
            How::Name(name) => draft.put(syntax.range(name), pattern),
            How::Bare(name) => draft.put(syntax.range(name), format!("({pattern})")),
            How::Behind(id) => {
                let indent = code.indentation_at(syntax.range(id).start);
                let at = code.behind(id);
                draft.put(at..at, format!("\n{indent}{statement}"));
            }
            How::Into(block) => {
                let at = syntax.range(block).start + 1;
                let indent = code.indentation_at(at);
                let rest = &code.text[at..];
                let is_in_a_line = !rest.trim_start_matches([' ', '\t', '\r']).starts_with('\n');
                let behind = match is_in_a_line {
                    true => format!("\n{indent}{unit}"),
                    false => String::new(),
                };
                let blanks = match is_in_a_line {
                    true => rest.len() - rest.trim_start().len(),
                    false => 0,
                };
                let text = format!("\n{indent}{unit}{statement}{behind}");
                draft.put(at..at + blanks, text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(marked: &str) -> Result<String, Refused> {
        let caret = marked.find('‸').expect("a caret");
        let text = marked.replace('‸', "");
        let code = Code::read("typescript", text.as_str().into()).unwrap();
        Ok(destructured(&code, caret, "  ")?.applied(&text))
    }

    #[test]
    fn n48_nv154_the_parts_of_an_object_have_names() {
        for (before, after) in [
            (
                "const ‸a = f();\ng(a.b, a.c, a.b);\n",
                "const { b, c } = f();\ng(b, c, b);\n",
            ),
            (
                "const ‸a: T = f();\nconst b = 1;\ng({ b: a.b, c: a.c });\n",
                "const { b: b1, c }: T = f();\nconst b = 1;\ng({ b: b1, c });\n",
            ),
            // The line that did it by hand goes.
            (
                "const ‸a = f();\nconst x = a.b;\ng(x, a.b);\n",
                "const { b: x } = f();\ng(x, x);\n",
            ),
            (
                "function f(‸a: T) {\n  return a.b;\n}\n",
                "function f({ b }: T) {\n  return b;\n}\n",
            ),
            (
                "const f = ‸a => a.b + 1;\n",
                "const f = ({ b }) => b + 1;\n",
            ),
            (
                "for (const ‸a of all) {\n  f(a.b);\n}\n",
                "for (const { b } of all) {\n  f(b);\n}\n",
            ),
        ] {
            assert_eq!(read(before).as_deref(), Ok(after), "{before}");
        }
    }

    #[test]
    fn n48_nv154_a_variable_that_is_needed_stays() {
        for (before, after) in [
            (
                "const ‸a = f();\ng(a);\ng(a.b);\n",
                "const a = f();\nconst { b } = a;\ng(a);\ng(b);\n",
            ),
            // A method needs its object, and so does what is changed.
            (
                "const ‸a = f();\na.b();\na.c = 1;\ng(a.d);\n",
                "const a = f();\nconst { d } = a;\na.b();\na.c = 1;\ng(d);\n",
            ),
            (
                "function f(‸a) {\n  g(a, a.b);\n}\n",
                "function f(a) {\n  const { b } = a;\n  g(a, b);\n}\n",
            ),
            (
                "function f(‸a) { g(a, a.b); }\n",
                "function f(a) {\n  const { b } = a;\n  g(a, b); }\n",
            ),
        ] {
            assert_eq!(read(before).as_deref(), Ok(after), "{before}");
        }
    }

    #[test]
    fn n48_nv154_the_elements_of_an_array_have_names() {
        for (before, after) in [
            (
                "const ‸a = f();\ng(a[1], a[0]);\n",
                "const [first, second] = f();\ng(second, first);\n",
            ),
            (
                "const ‸a = f();\ng(a[2]);\n",
                "const [, , third] = f();\ng(third);\n",
            ),
            (
                "const ‸a = f();\ng(a[0], a.length);\n",
                "const a = f();\nconst { length } = a;\ng(a[0], length);\n",
            ),
            (
                "const a = f();\ng(‸a[0], a.length);\n",
                "const a = f();\nconst [first] = a;\ng(first, a.length);\n",
            ),
        ] {
            assert_eq!(read(before).as_deref(), Ok(after), "{before}");
        }
    }

    #[test]
    fn n48_nv154_what_is_not_taken_apart() {
        let name = || "a".to_owned();
        for (before, expected) in [
            (
                "const ‸a = f();\nif (a) g(a.b);\n",
                Refused::MayBeUndefined(name()),
            ),
            (
                "const ‸a = f();\ng(a?.b);\n",
                Refused::MayBeUndefined(name()),
            ),
            (
                "function f(‸a?: T) { g(a.b); }\n",
                Refused::MayBeUndefined(name()),
            ),
            (
                "let ‸a = f();\na = 1;\ng(a.b);\n",
                Refused::IsChanged(name()),
            ),
            ("let ‸a;\ng(a.b);\n", Refused::HasNoValue(name())),
            (
                "export const ‸a = f();\ng(a.b);\n",
                Refused::IsExported(name()),
            ),
            ("const f = ‸a => g(a, a.b);\n", Refused::IsInAnExpression),
            ("const ‸a = f();\ng(a);\n", Refused::NothingToDestructure),
            (
                "for (const ‸a in b) f(a.b);\n",
                Refused::NothingToDestructure,
            ),
            ("f(‸1);\n", Refused::NothingToDestructure),
        ] {
            assert_eq!(read(before), Err(expected), "{before}");
        }
    }
}
