//! Convert Parameters to Destructured Object (N48, NV-154, docs/decisions/0187): `f(a: A, b = 1)` becomes
//! `f({ a, b = 1 }: { a: A; b?: number })`, and its calls give `{ a: …, b: … }`.

use std::{ops::Range, sync::Arc};

use rust_i18n::t;
use webcyclone_core::{
    Calls,
    api::{
        commands::Argument, documents::Documents as _, errors::ApiError, positions::Lines,
        text::Range as TextRange,
    },
};

use super::{
    Function,
    calls::{Edited, Says, changed, says},
    function_at,
};
use crate::{
    editor::{
        refactor::{
            asked,
            code::{Code, Refused},
            conflicts::Conflict,
            exports::arguments_of_a_place,
            introduce::{code_in_front, refuse},
            moving::Services,
            plan::{Change, Plan},
            preview::Pending,
            symbol::Rename,
            typed::type_of,
        },
        syntax::{Id, Kind, Role},
        text,
    },
    window::State,
};

/// The command at the caret; it runs [`CHANGE_PARAMETERS`].
pub const CONVERT_PARAMETERS: &str = "editor.convert-parameters";
/// The same for a place of a document: `path`, `line`, `character`.
pub const CHANGE_PARAMETERS: &str = "editor.change-parameters";

/// A parameter that becomes a property.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Property {
    name: String,
    /// A call may leave it out.
    is_optional: bool,
}

/// What the parameters of a function become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    properties: Vec<Property>,
    /// The parentheses with the new parameter.
    pub edit: (Range<usize>, String),
}

pub fn object_of(code: &Code, function: &Function) -> Result<Object, Refused> {
    let syntax = &code.syntax;
    let parameters = syntax
        .child(function.node, Role::Parameters)
        .ok_or(Refused::NotAFunction)?;
    let has = |id: Id, word: &str| syntax.has_word(&code.text, id, word);
    let (mut properties, mut parts, mut types) = (Vec::new(), Vec::new(), Vec::new());
    let mut before = String::new();
    let mut says_a_type = false;
    for parameter in items_of(code, parameters) {
        if syntax.child(parameter, Role::Key).is_some() {
            // `this: T` is no parameter that a call gives.
            before = format!("{}, ", code.of(parameter));
            continue;
        }
        if has(parameter, "...") {
            return Err(Refused::TakesTheRest);
        }
        let is_plain = syntax.child(parameter, Role::Modifier).is_none()
            && syntax.child(parameter, Role::Decorator).is_none();
        let name = syntax
            .child(parameter, Role::Name)
            .filter(|name| syntax.kind(*name) == Kind::Binding && is_plain);
        let name = code.of(name.ok_or(Refused::NotPlainParameters)?).to_owned();
        let value = syntax.child(parameter, Role::Value);
        let own = syntax.child(parameter, Role::Type);
        says_a_type |= own.is_some();
        let kind = own.map(|own| code.of(own).to_owned());
        let kind = kind.or_else(|| type_of(code, value?));
        let is_optional = value.is_some() || has(parameter, "?");
        parts.push(match value {
            Some(value) => format!("{name} = {}", code.of(value)),
            None => name.clone(),
        });
        let mark = if is_optional { "?" } else { "" };
        let kind = kind.unwrap_or_else(|| "any".to_owned());
        types.push(format!("{name}{mark}: {kind}"));
        properties.push(Property { name, is_optional });
    }
    if properties.is_empty() {
        return Err(Refused::NoParameters);
    }
    let mut inside = syntax.inside(function.node);
    let arguments = inside.find(|id| {
        syntax.kind(*id) == Kind::Name
            && code.of(*id) == "arguments"
            && code.owner(*id, true) == function.node
    });
    if let Some(id) = arguments {
        let line = code.line_of(id);
        return Err(Refused::IsUsedAsAWhole("arguments".to_owned(), line));
    }
    let types = match code.is_typed && says_a_type {
        true => format!(": {{ {} }}", types.join("; ")),
        false => String::new(),
    };
    let default = match properties.iter().all(|property| property.is_optional) {
        true => " = {}",
        false => "",
    };
    let new = format!("({before}{{ {} }}{types}{default})", parts.join(", "));
    Ok(Object {
        properties,
        edit: (syntax.range(parameters), new),
    })
}

/// The parameters of a list; an arrow function with one name has it for its list.
fn items_of(code: &Code, parameters: Id) -> Vec<Id> {
    code.syntax.all(parameters, Role::Item).collect()
}

impl Object {
    /// The argument of a call that gave `given`.
    fn argument(&self, given: &[String]) -> Option<Vec<String>> {
        if given.len() > self.properties.len() {
            return None;
        }
        let mut rest = self.properties[given.len()..].iter();
        if !rest.all(|property| property.is_optional) {
            return None;
        }
        let pairs = self.properties.iter().zip(given);
        let pairs =
            pairs.filter(|(property, text)| !(property.is_optional && *text == "undefined"));
        let pairs = pairs.map(|(property, text)| match property.name == **text {
            true => text.clone(),
            false => format!("{}: {text}", property.name),
        });
        let pairs: Vec<String> = pairs.collect();
        Some(match pairs.is_empty() {
            true => Vec::new(),
            false => vec![format!("{{ {} }}", pairs.join(", "))],
        })
    }
}

/// The command at the caret.
pub fn convert(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((id, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let Some(tab) = editor.tab(id) else {
        return Ok(());
    };
    let (path, caret) = (tab.name.clone(), tab.edit.focus);
    let object = function_at(&code, caret).and_then(|function| object_of(&code, &function));
    if let Err(refused) = object {
        refuse(editor, &refused);
        return Ok(());
    }
    let position = text::position(&code.text, caret);
    let args = arguments_of_a_place(&path, position);
    asked::run(editor, CHANGE_PARAMETERS, args);
    Ok(())
}

/// The calls of a file that a plan about a function has, and what it does not change.
pub(super) struct InAFile<'a> {
    pub code: &'a Code,
    pub edited: Edited,
    pub left: Vec<Range<usize>>,
}

impl<'a> InAFile<'a> {
    pub fn of(
        code: &'a Code,
        ranges: &[Range<usize>],
        is_a_constructor: bool,
        make: impl Fn(&[String]) -> Option<Vec<String>>,
    ) -> Self {
        let (mut calls, mut left) = (Vec::new(), Vec::new());
        for range in ranges {
            match says(code, range, is_a_constructor) {
                Says::Calls(found) => calls.extend(found),
                Says::Nothing => {}
                Says::Declares | Says::Unsure => left.push(range.clone()),
            }
        }
        let mut edited = Edited::default();
        left.extend(changed(code, &calls, &mut edited, make));
        left.sort_by_key(|range| range.start);
        Self { code, edited, left }
    }
}

impl Services {
    /// The changes of [`CHANGE_PARAMETERS`] by its arguments; `None`: there is no such function any more.
    pub async fn changing_parameters(
        &self,
        calls: &Calls,
        args: &[Argument],
    ) -> Result<Option<Pending>, ApiError> {
        // The place is said as the one of a rename is.
        let Rename { path, position, .. } = Rename::of(args);
        let text: Arc<str> = self.documents.read(path.clone()).await?.into();
        let language = self.documents.language_of(path.clone());
        let Some(code) = Code::read(&language, text.clone()) else {
            return Ok(None);
        };
        let caret = Lines::new(&text).offset(&text, position);
        let Ok(function) = function_at(&code, caret) else {
            return Ok(None);
        };
        let Ok(object) = object_of(&code, &function) else {
            return Ok(None);
        };
        let name = code.of(function.declared.name).to_owned();
        let mut plan = Plan::default();
        let mut conflicts = Vec::new();
        for (file, (text, ranges)) in self.said(calls, &path, &code, &function.declared).await? {
            let language = self.documents.language_of(file.clone());
            let other = match file == path {
                true => Some(code.clone()),
                false => Code::read(&language, text.clone()),
            };
            let (mut edits, left) = match &other {
                Some(code) => {
                    let make = |given: &[String]| object.argument(given);
                    let found = InAFile::of(code, &ranges, function.is_a_constructor, make);
                    (found.edited.edits, found.left)
                }
                None => (Vec::new(), ranges),
            };
            if file == path {
                edits.push(object.edit.clone());
            }
            let lines = Lines::new(&text);
            conflicts.extend(left.into_iter().map(|range| Conflict {
                path: file.clone(),
                range: lines.range(&text, range),
                what: t!("editor.refactor.conflicts.not_changed", name = name).into_owned(),
            }));
            let changes = edits.into_iter();
            let changes = changes.map(|(range, new)| Change::code(range, new));
            plan.add(file, text, changes.collect());
        }
        conflicts.sort_by_key(|conflict| {
            let TextRange { start, .. } = conflict.range;
            (conflict.path.clone(), start.line, start.character)
        });
        Ok(Some(Pending {
            from: name,
            to: String::new(),
            change: None,
            plan,
            conflicts,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::refactor::code::Draft;

    /// The text after it, with every place that says the function, and the places that are left.
    fn converted(marked: &str) -> Result<(String, Vec<String>), Refused> {
        let caret = marked.find('‸').expect("a caret");
        let text = marked.replace('‸', "");
        let code = Code::read("typescript", text.as_str().into()).unwrap();
        let function = function_at(&code, caret)?;
        let object = object_of(&code, &function)?;
        let own = code.syntax.range(function.declared.name);
        let word = format!(r"\b{}\b", code.of(function.declared.name));
        let word = regex::Regex::new(&word).unwrap();
        let ranges = word.find_iter(&text).map(|found| found.range());
        let ranges: Vec<Range<usize>> = ranges.filter(|range| *range != own).collect();
        let make = |given: &[String]| object.argument(given);
        let found = InAFile::of(&code, &ranges, function.is_a_constructor, make);
        let mut draft = Draft::default();
        for (range, new) in found.edited.edits.into_iter().chain([object.edit]) {
            draft.put(range, new);
        }
        let left = found.left.into_iter().map(|range| text[range].to_owned());
        Ok((draft.applied(&text), left.collect()))
    }

    #[test]
    fn n48_nv154_the_parameters_become_an_object() {
        for (before, after) in [
            (
                "function ‸f(a: A, b = 1, c?: C) {}\nf(x, y);\nf(a);\nf(x, undefined, c);\n",
                "function f({ a, b = 1, c }: { a: A; b?: number; c?: C }) {}\nf({ a: x, b: y });\nf({ a });\nf({ a: x, c });\n",
            ),
            // Every one of them may be left out.
            (
                "const f = (‸a = 1) => a;\nf();\nf(2);\n",
                "const f = ({ a = 1 } = {}) => a;\nf();\nf({ a: 2 });\n",
            ),
            (
                "const f = ‸a => a;\nf(1);\n",
                "const f = ({ a }) => a;\nf({ a: 1 });\n",
            ),
            // A call in a call, a call in many lines.
            (
                "function ‸f(a: A) {}\nf(f(1));\nf(\n  b,\n);\n",
                "function f({ a }: { a: A }) {}\nf({ a: f({ a: 1 }) });\nf(\n  { a: b },\n);\n",
            ),
            (
                "class A {\n  constructor(‸a: B) {}\n}\nnew A(1);\nclass C extends A {\n  constructor() { super(2); }\n}\nlet d: A;\n",
                "class A {\n  constructor({ a }: { a: B }) {}\n}\nnew A({ a: 1 });\nclass C extends A {\n  constructor() { super({ a: 2 }); }\n}\nlet d: A;\n",
            ),
            (
                "class A {\n  f(this: A, ‸a: B) {}\n  g(b: A) { this.f(1); b.f?.(2); }\n}\n",
                "class A {\n  f(this: A, { a }: { a: B }) {}\n  g(b: A) { this.f({ a: 1 }); b.f?.({ a: 2 }); }\n}\n",
            ),
        ] {
            let expected = (after.to_owned(), Vec::new());
            assert_eq!(converted(before), Ok(expected), "{before}");
        }
    }

    #[test]
    fn n48_nv154_a_call_that_is_not_known_stays() {
        for (before, left) in [
            ("function ‸f(a) {}\ng(f);\n", "f"),
            ("function ‸f(a) {}\nf(...b);\n", "f(...b)"),
            ("function ‸f(a) {}\nf();\n", "f()"),
            ("function ‸f(a) {}\nf(1, 2);\n", "f(1, 2)"),
            ("function ‸f(a) {}\nf(/* a */ 1);\n", "f(/* a */ 1)"),
            (
                "class A { constructor(‸a) {} }\nclass B extends A {}\n",
                "A",
            ),
        ] {
            let (after, found) = converted(before).unwrap();
            assert_eq!(found, [left], "{before}");
            assert!(after.contains("({ a })"), "{after}");
        }
    }

    #[test]
    fn n48_nv154_parameters_that_stay() {
        for (before, expected) in [
            ("function ‸f(...a) {}\n", Refused::TakesTheRest),
            ("function ‸f() {}\n", Refused::NoParameters),
            ("function ‸f({ a }) {}\n", Refused::NotPlainParameters),
            (
                "class A { constructor(private ‸a: B) {} }\n",
                Refused::NotPlainParameters,
            ),
            (
                "function ‸f(a) { return arguments.length; }\n",
                Refused::IsUsedAsAWhole("arguments".into(), 1),
            ),
            (
                "function f(a: 1): 1;\nfunction ‸f(a) {}\n",
                Refused::HasSignatures("f".into()),
            ),
            ("function f(a) { ‸g(); }\n", Refused::NotAFunction),
            ("g((‸a) => a);\n", Refused::NotAFunction),
        ] {
            assert_eq!(converted(before), Err(expected), "{before}");
        }
    }
}
