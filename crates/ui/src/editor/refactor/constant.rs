//! Introduce Constant (N47, NV-144, docs/decisions/0187): a `const` of the module, before the statement that uses it
//! first. What it is made of has to be known there.

use super::{
    code::{Code, DECLARED, Draft, Refused},
    expressions::{put_the_name, text_at, without_parentheses},
    variable::before_a_statement,
};
use crate::editor::syntax::{Id, Kind, Role};

/// The edits that make a constant of `value`, which is one of `places`; they are in the order of the text.
pub fn introduced(code: &Code, value: Id, places: &[Id]) -> Result<Draft, Refused> {
    let syntax = &code.syntax;
    let first = *places.first().ok_or(Refused::NothingHere)?;
    let statement = syntax
        .from(first)
        .find(|id| syntax.parent(*id) == Some(syntax.root()) && syntax.role(*id) == Role::Item)
        .ok_or(Refused::NothingHere)?;
    code.can_stand_before(value, statement)?;
    let end = if code.has_semicolons() { ";" } else { "" };
    let bare = without_parentheses(code, value);
    let mut draft = Draft::default();
    let mut places = places.to_vec();
    // A function with a body stands apart from what is above it.
    let is_apart = code.of(statement).contains('\n');
    before_a_statement(
        code,
        &mut draft,
        statement,
        &mut places,
        is_apart,
        |indent| format!("const {DECLARED} = {}{end}", text_at(code, bare, indent)),
    );
    for place in places {
        put_the_name(&mut draft, code, place, "", place == value);
    }
    Ok(draft)
}

/// Whether a value is one that is written out: a constant of it has a name in capitals.
pub fn is_written_out(code: &Code, value: Id) -> bool {
    let syntax = &code.syntax;
    match syntax.kind(value) {
        Kind::Number | Kind::String | Kind::RegularExpression => true,
        Kind::Template => syntax.children(value).is_empty(),
        Kind::Unary => syntax
            .child(value, Role::Value)
            .is_some_and(|of| syntax.kind(of) == Kind::Number),
        _ => false,
    }
}

/// `MAX_SIZE` of `maxSize`.
pub fn in_capitals(name: &str) -> String {
    let mut capitals = String::new();
    let mut before = '_';
    for letter in name.chars() {
        if letter.is_uppercase() && !before.is_uppercase() && before != '_' {
            capitals.push('_');
        }
        capitals.extend(letter.to_uppercase());
        before = letter;
    }
    capitals
}
