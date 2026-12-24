//! Inline Variable (N48, NV-148, docs/decisions/0187): the value of a variable in the places of its name.

use super::Subject;
use crate::editor::{
    refactor::{
        code::{Code, Draft, Refused},
        expressions::{text_at, without_parentheses},
        placed::{placed, says_the_same_at},
    },
    syntax::{Id, Kind, Role, names::is_written},
};

/// The value of a variable that is given one, and only where it is declared.
pub fn value_of(code: &Code, subject: &Subject) -> Result<Id, Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    let declaration = names.declaration(subject.of.ok_or(Refused::NothingToInline)?);
    let is_whole = syntax.kind(declaration.node) == Kind::Declarator
        && syntax.child(declaration.node, Role::Name) == Some(declaration.name);
    if !is_whole {
        return Err(Refused::NothingToInline);
    }
    let name = || subject.name.clone();
    let value = syntax.child(declaration.node, Role::Value);
    let value = value.ok_or_else(|| Refused::HasNoValue(name()))?;
    let usages = names.usages(subject.of.unwrap_or_default());
    if usages.iter().any(|usage| is_written(syntax, *usage)) {
        return Err(Refused::IsChanged(name()));
    }
    match syntax.is_whole(value) {
        true => Ok(value),
        false => Err(Refused::NotUnderstood),
    }
}

/// Puts the value in the places.
pub fn put(code: &Code, draft: &mut Draft, value: Id, places: &[Id]) -> Result<(), Refused> {
    let syntax = &code.syntax;
    let value = without_parentheses(code, value);
    for place in places {
        let around = syntax.parent(*place).map(|around| syntax.kind(around));
        let is_a_tag = matches!(syntax.role(*place), Role::Tag | Role::ClosingTag);
        let is_a_name = matches!(syntax.kind(value), Kind::Name | Kind::Member);
        // `typeof a` in a type and `<a />` need a name.
        if (around.is_some_and(Kind::is_a_type) || is_a_tag) && !is_a_name {
            return Err(Refused::NeedsAName(code.of(*place).to_owned()));
        }
        says_the_same_at(code, value, *place)?;
        let range = syntax.range(*place);
        let text = text_at(code, value, code.indentation_at(range.start));
        draft.put(range, placed(code, *place, Some(value), text));
    }
    Ok(())
}
