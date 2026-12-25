//! Introduce Parameter (N47, NV-145, docs/decisions/0187): the expression becomes the value of a new last parameter, so
//! that the calls that there are stay as they are.

use std::ops::Range;

use super::{
    code::{Code, DECLARED, Draft, NAME, Refused},
    expressions::{put_the_name, text_at, without_parentheses},
};
use crate::editor::{
    syntax::{Id, Kind, Role, names::Declares},
    typing::jsdoc,
};

/// The function that gets the parameter: the first one around the value that is called by a name; without one the first
/// one around.
pub fn function_of(code: &Code, value: Id) -> Option<Id> {
    let syntax = &code.syntax;
    let functions = || {
        syntax
            .around(value)
            .filter(|id| syntax.kind(*id).is_a_function())
    };
    functions()
        .find(|function| has_a_name(code, *function))
        .or_else(|| functions().next())
}

/// Whether a function is called by a name.
fn has_a_name(code: &Code, function: Id) -> bool {
    let syntax = &code.syntax;
    match syntax.kind(function) {
        Kind::Method => true,
        Kind::Function if syntax.child(function, Role::Name).is_some() => true,
        _ => syntax.parent(function).is_some_and(|around| {
            matches!(
                syntax.kind(around),
                Kind::Declarator | Kind::Field | Kind::Property
            ) && syntax.role(function) == Role::Value
        }),
    }
}

/// What [`introduced`] made, with the parameter in the documentation of the function; `None`: it has no name that a
/// documentation is for.
pub fn documented(code: &Code, value: Id, made: &Draft, language: &str) -> Option<Draft> {
    let function = function_of(code, value).filter(|function| has_a_name(code, *function))?;
    let parameters = code.syntax.child(function, Role::Parameters)?;
    let at = code.syntax.range(parameters).start;
    let edits = jsdoc::with_a_parameter(&code.text, at, language, &NAME.to_string())?;
    let mut draft = made.clone();
    for (range, text) in edits {
        draft.put(range, text);
    }
    Some(draft)
}

/// The edits that make a parameter of `value` for all of `places`.
pub fn introduced(code: &Code, value: Id, places: &[Id]) -> Result<Draft, Refused> {
    let syntax = &code.syntax;
    let function = function_of(code, value).ok_or(Refused::NotInAFunction)?;
    let parameters = syntax
        .child(function, Role::Parameters)
        .filter(|_| {
            ["get", "set"]
                .iter()
                .all(|word| !syntax.has_word(&code.text, function, word))
        })
        .ok_or(Refused::NotInAFunction)?;
    let body = syntax
        .child(function, Role::Body)
        .ok_or(Refused::NotInAFunction)?;
    if !syntax.is_in(value, body) {
        return Err(Refused::NothingHere);
    }
    let last = syntax.all(parameters, Role::Item).last();
    if last.is_some_and(|last| syntax.has_word(&code.text, last, "...")) {
        return Err(Refused::TakesTheRest);
    }
    can_be_a_default(code, value, function)?;
    let bare = without_parentheses(code, value);
    let range = syntax.range(parameters);
    let indent = code.indentation_at(last.map_or(range.start, |last| syntax.range(last).start));
    let said = format!("{DECLARED} = {}", text_at(code, bare, indent));
    let mut draft = Draft::default();
    match code.of(parameters).starts_with('(') {
        true => {
            let items: Vec<Range<usize>> = syntax
                .all(parameters, Role::Item)
                .map(|item| syntax.range(item))
                .collect();
            put_the_last(code, &mut draft, &range, &items, &said);
        }
        // `a => …`: two parameters need the parentheses.
        false => {
            draft.put(range.start..range.start, "(");
            draft.put(range.end..range.end, format!(", {said})"));
        }
    }
    for place in places {
        put_the_name(&mut draft, code, *place, "", *place == value);
    }
    Ok(draft)
}

/// Puts one more behind the `items` of a list in brackets, whose `range` has the brackets.
pub fn put_the_last(
    code: &Code,
    draft: &mut Draft,
    range: &Range<usize>,
    items: &[Range<usize>],
    said: &str,
) {
    let Some(last) = items.last() else {
        let inside = range.start + 1;
        draft.put(inside..inside, said);
        return;
    };
    let rest = &code.text[last.end..range.end - 1];
    let comma = rest.find(',').map(|at| last.end + at + 1);
    let before = match code.begins_its_line(last.start) {
        true => format!("\n{}", code.indentation_at(last.start)),
        false => " ".to_owned(),
    };
    match comma {
        // The list ends with a comma, as the lists in many lines do.
        Some(at) => {
            let behind = if before == " " { "" } else { "," };
            draft.put(at..at, format!("{before}{said}{behind}"));
        }
        None => draft.put(last.end..last.end, format!(",{before}{said}")),
    }
}

/// Whether the value can stand among the parameters: nothing it says is made in the function itself.
fn can_be_a_default(code: &Code, value: Id, function: Id) -> Result<(), Refused> {
    let syntax = &code.syntax;
    let is_inside = |id: Id| syntax.is_in(id, function) && !syntax.is_in(id, value);
    for inside in syntax.inside(value) {
        let declared = match syntax.kind(inside) {
            Kind::Name | Kind::TypeReference => code.names.declared(inside),
            _ => None,
        };
        let declared = declared.map(|of| code.names.declaration(of));
        let is_made_there = declared.is_some_and(|of| {
            let is_a_parameter = of.scope == function
                && matches!(of.declares, Declares::Parameter | Declares::TypeParameter);
            is_inside(of.name) && !is_a_parameter && of.node != function
        });
        let is_of_another = match code.of_the_function(inside) {
            Some(true) => {
                let owner = code.owner(inside, true);
                owner != function && is_inside(owner)
            }
            // `await` and `yield` are not said among the parameters.
            Some(false) => is_inside(code.owner(inside, false)),
            None => false,
        };
        if is_made_there || is_of_another {
            let word = match syntax.kind(inside) {
                Kind::Await => "await",
                Kind::Yield => "yield",
                _ => code.of(inside),
            };
            return Err(Refused::UsesWhatIsInside(word.to_owned()));
        }
    }
    Ok(())
}
