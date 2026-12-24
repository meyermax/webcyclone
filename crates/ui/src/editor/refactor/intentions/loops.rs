//! `for`, `for…of` and `forEach` (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, offer};
use crate::editor::{
    refactor::{
        code::{Code, Draft, name_of},
        expressions::{text_at, without_parentheses},
        function::{goes_to, rewritten},
        placed::{Beside, beside},
    },
    syntax::{Id, Kind, Role, names::is_written},
};

/// The only name or pattern that the head of a loop declares.
fn declared(code: &Code, head: Id) -> Option<Id> {
    let syntax = &code.syntax;
    let mut items = syntax.all(head, Role::Item);
    let only = items.next().filter(|_| items.next().is_none())?;
    (syntax.kind(head) == Kind::Variables).then_some(only)
}

/// The iterators of a map, which have no `forEach` of an array; `Object.entries(a)` gives an array.
fn is_an_iterator(code: &Code, value: Id) -> bool {
    let syntax = &code.syntax;
    let callee = syntax.child(value, Role::Callee);
    let name = callee.and_then(|callee| syntax.child(callee, Role::Name));
    let object = callee.and_then(|callee| syntax.child(callee, Role::Object));
    name.is_some_and(|name| matches!(code.of(name), "entries" | "keys" | "values" | "matchAll"))
        && object.is_none_or(|object| code.of(object) != "Object")
}

/// `for (const a of b) { … }` becomes `b.forEach((a) => { … })`.
pub fn to_for_each(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let each = here.find(|id| syntax.kind(id) == Kind::ForEach)?;
    let child = |role| syntax.child(each, role);
    let (of, body) = (child(Role::Right)?, child(Role::Body)?);
    let item = declared(code, child(Role::Left)?)?;
    let name = syntax.child(item, Role::Name)?;
    let is_wanted = syntax.operator(&code.text, each) == "of"
        && !syntax.has_word(&code.text, each, "await")
        // The function of a map gets the value first.
        && syntax.kind(name) != Kind::ArrayPattern
        && !is_an_iterator(code, without_parentheses(code, of));
    if !is_wanted {
        return None;
    }
    let function = syntax.function_of(each);
    let mut edits = Vec::new();
    for id in syntax.inside(body) {
        let is_of_the_function = || syntax.function_of(id) == function;
        match syntax.kind(id) {
            Kind::Return | Kind::Await | Kind::Yield if is_of_the_function() => return None,
            Kind::ForEach if is_of_the_function() && syntax.has_word(&code.text, id, "await") => {
                return None;
            }
            Kind::Break | Kind::Continue if is_of_the_function() => {
                let to = goes_to(code, id)?;
                let is_inside = to != each && syntax.is_in(to, each);
                match syntax.kind(id) {
                    _ if is_inside => {}
                    Kind::Continue if to == each => {
                        let own = syntax.range(id);
                        let word = own.start..own.start + "continue".len();
                        edits.push((word, "return".to_owned()));
                    }
                    _ => return None,
                }
            }
            _ => {}
        }
    }
    let indent = here.indentation_of(each);
    let own = syntax.range(body);
    let block = match syntax.kind(body) {
        Kind::Block => rewritten(code, own, indent, edits),
        _ => {
            let lines = rewritten(code, own, &here.deeper(indent), edits);
            here.in_braces(&lines, indent)
        }
    };
    let mut draft = Draft::default();
    let text = format!(
        "{}.forEach(({}) => {block}){}",
        beside(code, of, Beside::Dot),
        code.of(name),
        here.end()
    );
    draft.put(syntax.range(each), text);
    offer(t!("editor.refactor.intentions.to_for_each"), draft)
}

/// `b.forEach((a) => { … })` and `for (let i = 0; i < b.length; i++) { … b[i] … }` become `for (const a of b) { … }`.
pub fn to_for_of(here: &Here) -> Option<Offer> {
    let syntax = &here.code.syntax;
    let mut draft = Draft::default();
    let is_wanted = |id: Id| {
        syntax.kind(id) == Kind::For
            || syntax.kind(id) == Kind::ExpressionStatement && for_each(here, id).is_some()
    };
    let found = here.find(is_wanted)?;
    let text = match syntax.kind(found) {
        Kind::For => of_an_index(here, found)?,
        _ => of_a_call(here, found)?,
    };
    draft.put(syntax.range(found), text);
    offer(t!("editor.refactor.intentions.to_for_of"), draft)
}

/// The function and what it is called for in `a.forEach(…)`.
fn for_each(here: &Here, statement: Id) -> Option<(Id, Id)> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let call = syntax.child(statement, Role::Value)?;
    let callee = syntax.child(call, Role::Callee)?;
    let mut arguments = syntax.all(call, Role::Argument);
    let only = arguments.next().filter(|_| arguments.next().is_none())?;
    let function = without_parentheses(code, only);
    let name = syntax.child(callee, Role::Name)?;
    let is_one = syntax.kind(call) == Kind::Call
        && syntax.kind(callee) == Kind::Member
        && code.of(name) == "forEach"
        && syntax.operator(&code.text, callee) != "?."
        && syntax.operator(&code.text, call) != "?."
        && matches!(syntax.kind(function), Kind::Arrow | Kind::Function);
    let head = syntax.range(syntax.child(function, Role::Body)?).start;
    (is_one && here.caret <= head).then_some((function, syntax.child(callee, Role::Object)?))
}

fn of_a_call(here: &Here, statement: Id) -> Option<String> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let (function, of) = for_each(here, statement)?;
    let has = |id: Id, word: &str| syntax.has_word(&code.text, id, word);
    let body = syntax.child(function, Role::Body)?;
    let parameters = syntax.child(function, Role::Parameters)?;
    let parameters: Vec<Id> = syntax.all(parameters, Role::Item).collect();
    let mut names = Vec::new();
    for parameter in &parameters {
        let is_plain = syntax.child(*parameter, Role::Value).is_none()
            && !has(*parameter, "...")
            && !has(*parameter, "?");
        names.push(syntax.child(*parameter, Role::Name).filter(|_| is_plain)?);
    }
    // `await` in it would wait now, `this` would be another one.
    let mut inside = syntax.inside(function);
    let says_this =
        inside.any(|id| code.of_the_function(id) == Some(true) && code.owner(id, true) == function);
    if has(function, "async") || has(function, "*") || says_this {
        return None;
    }
    let mut edits = Vec::new();
    for id in syntax.inside(body) {
        if syntax.kind(id) != Kind::Return || syntax.function_of(id) != Some(function) {
            continue;
        }
        let mut around = syntax.around(id).take_while(|id| *id != body);
        let is_in_a_loop = around.any(|id| {
            matches!(
                syntax.kind(id),
                Kind::For | Kind::ForEach | Kind::While | Kind::DoWhile
            )
        });
        if is_in_a_loop || syntax.child(id, Role::Value).is_some() {
            return None;
        }
        let own = syntax.range(id);
        edits.push((own.start..own.start + "return".len(), "continue".to_owned()));
    }
    // A name, or the ones of a pattern, that gets another value.
    let word = |name: Id| {
        let all = syntax.inside(name);
        let mut all = all.filter_map(|id| code.names.declared(id));
        let is_changed = |of: usize| {
            let mut usages = code.names.usages(of).iter();
            usages.any(|usage| is_written(syntax, *usage))
        };
        if all.any(is_changed) { "let" } else { "const" }
    };
    let indent = here.indentation_of(statement);
    let block = match syntax.kind(body) {
        Kind::Block => rewritten(code, syntax.range(body), indent, edits),
        _ => {
            let value = text_at(code, body, &here.deeper(indent));
            here.in_braces(&format!("{value}{}", here.end()), indent)
        }
    };
    let head = match names[..] {
        [one] => format!("{} {} of {}", word(one), code.of(one), code.of(of)),
        [one, index] => format!(
            "const [{}, {}] of {}.entries()",
            code.of(index),
            code.of(one),
            beside(code, of, Beside::Dot)
        ),
        _ => return None,
    };
    if names.len() == 2 && names.iter().any(|name| word(*name) == "let") {
        return None;
    }
    Some(format!("for ({head}) {block}"))
}

/// The loop over the indexes of an array that only takes its elements.
fn of_an_index(here: &Here, each: Id) -> Option<String> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let child = |role| syntax.child(each, role);
    let item = declared(code, child(Role::Start)?)?;
    let name = syntax.child(item, Role::Name)?;
    let index = code.names.declared(name)?;
    let is_the_index = |id: Id| code.names.declared(id) == Some(index);
    let (test, update, body) = (child(Role::Test)?, child(Role::Update)?, child(Role::Body)?);
    let side = |role| syntax.child(test, role);
    let (left, length) = (side(Role::Left)?, side(Role::Right)?);
    let array = syntax.child(length, Role::Object)?;
    let counts = match syntax.kind(update) {
        Kind::Update => {
            syntax.operator(&code.text, update) == "++"
                && is_the_index(syntax.child(update, Role::Value)?)
        }
        Kind::Assignment => {
            syntax.operator(&code.text, update) == "+="
                && is_the_index(syntax.child(update, Role::Left)?)
                && code.of(syntax.child(update, Role::Right)?) == "1"
        }
        _ => false,
    };
    let is_wanted = counts
        && code.of(syntax.child(item, Role::Value)?) == "0"
        && syntax.kind(test) == Kind::Binary
        && syntax.operator(&code.text, test) == "<"
        && is_the_index(left)
        && syntax.kind(length) == Kind::Member
        && code.of(syntax.child(length, Role::Name)?) == "length"
        && matches!(syntax.kind(array), Kind::Name | Kind::Member | Kind::This);
    if !is_wanted {
        return None;
    }
    // Each usage in the body is `b[i]`, which is read there.
    let mut places = Vec::new();
    for usage in code.names.usages(index) {
        if !syntax.is_in(*usage, body) {
            continue;
        }
        let place = syntax.parent(*usage)?;
        let is_an_element = syntax.kind(place) == Kind::Index
            && syntax.role(*usage) == Role::Index
            && syntax
                .child(place, Role::Object)
                .is_some_and(|of| code.is_same(of, array));
        if !is_an_element || is_written(syntax, place) || syntax.role(place) == Role::Callee {
            return None;
        }
        places.push(place);
    }
    places.sort_by_key(|id| syntax.range(*id).start);
    // The array itself stays the same.
    let mut inside = syntax.inside(body);
    let is_changed = inside.any(|id| {
        syntax.kind(id) == syntax.kind(array) && is_written(syntax, id) && code.is_same(id, array)
    });
    let first = *places.first().filter(|_| !is_changed)?;
    // `const a = b[i];` at the beginning gives the name, and is not needed any more.
    let begins = syntax.all(body, Role::Item).next();
    let begins = begins.filter(|_| syntax.kind(body) == Kind::Block);
    let given = begins.and_then(|statement| {
        let own = declared(code, statement)?;
        let value = syntax.child(own, Role::Value)?;
        let is_it = value == first && syntax.child(own, Role::Type).is_none();
        is_it.then_some((statement, syntax.child(own, Role::Name)?))
    });
    let (word, element) = match given {
        Some((statement, name)) => {
            let is_a_let = syntax.has_word(&code.text, statement, "let");
            (
                if is_a_let { "let" } else { "const" },
                code.of(name).to_owned(),
            )
        }
        None => ("const", code.free_name(&name_of(code, first), each)),
    };
    let is_a_name = given.is_none_or(|(_, name)| syntax.kind(name) == Kind::Binding);
    let mut edits = Vec::new();
    for place in places {
        match given {
            Some((statement, _)) if syntax.is_in(place, statement) => {}
            _ if !is_a_name || word == "let" => return None,
            _ => edits.push((syntax.range(place), element.clone())),
        }
    }
    if let Some((statement, _)) = given {
        let own = syntax.range(statement);
        let rest = &code.text[own.end..syntax.range(body).end];
        let blanks = rest.len() - rest.trim_start().len();
        // The last one leaves the braces as they are.
        let is_last = rest.trim_start().starts_with('}');
        let start = match is_last {
            true => code.text[..own.start].trim_end().len(),
            false => own.start,
        };
        let end = if is_last { own.end } else { own.end + blanks };
        edits.push((start..end, String::new()));
    }
    let indent = here.indentation_of(each);
    let block = rewritten(code, syntax.range(body), indent, edits);
    Some(format!(
        "for ({word} {element} of {}) {block}",
        code.of(array)
    ))
}
