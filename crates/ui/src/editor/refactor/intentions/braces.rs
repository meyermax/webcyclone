//! Braces around the only statement of an `if`, a loop or an arrow function (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, offer};
use crate::editor::{
    refactor::{
        code::Draft,
        expressions::{text_at, without_parentheses},
    },
    syntax::{Id, Kind, Role},
};

/// The parts of a statement that may be blocks; the `if` of an `else if` is none.
fn parts_of(here: &Here, id: Id) -> Vec<Id> {
    let syntax = &here.code.syntax;
    match syntax.kind(id) {
        Kind::If => {
            let other = syntax.child(id, Role::Else);
            let other = other.filter(|other| syntax.kind(*other) != Kind::If);
            syntax
                .child(id, Role::Then)
                .into_iter()
                .chain(other)
                .collect()
        }
        Kind::For | Kind::ForEach | Kind::While | Kind::DoWhile => {
            syntax.child(id, Role::Body).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// Where the blanks before a place begin.
fn blanks_before(here: &Here, at: usize) -> usize {
    here.code.text[..at].trim_end().len()
}

/// The blanks between the first part of an `if` and its `else`, when nothing else is there.
fn before_the_else(here: &Here, id: Id) -> Option<std::ops::Range<usize>> {
    let syntax = &here.code.syntax;
    let then = syntax.range(syntax.child(id, Role::Then)?);
    let other = syntax.range(syntax.child(id, Role::Else)?);
    let gap = &here.code.text[then.end..other.start];
    let word = gap.find("else").filter(|_| gap.trim() == "else")?;
    Some(then.end..then.end + word)
}

pub fn add(here: &Here) -> Option<Offer> {
    let syntax = &here.code.syntax;
    let is_open = |id: &Id| !matches!(syntax.kind(*id), Kind::Block | Kind::Empty);
    let id = here.find(|id| parts_of(here, id).iter().any(is_open))?;
    let indent = here.indentation_of(id);
    let mut draft = Draft::default();
    for part in parts_of(here, id).into_iter().filter(is_open) {
        let own = syntax.range(part);
        let start = blanks_before(here, own.start);
        // A comment stays between them.
        draft.put(
            start..own.end,
            format!(" {}", here.as_a_block(part, indent)),
        );
        if syntax.role(part) == Role::Then
            && let Some(gap) = before_the_else(here, id)
        {
            draft.put(gap, " ");
        }
    }
    offer(t!("editor.refactor.intentions.add_braces"), draft)
}

pub fn remove(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    // Another `if` in the braces would take the `else`; a declaration cannot stand without them.
    let simple = |part: Id| {
        let only = here.only_statement(part)?;
        let is_simple = matches!(
            syntax.kind(only),
            Kind::ExpressionStatement | Kind::Return | Kind::Throw | Kind::Break | Kind::Continue
        );
        is_simple.then_some(only)
    };
    let is_closed = |id: &Id| syntax.kind(*id) == Kind::Block;
    let id = here.find(|id| parts_of(here, id).iter().any(is_closed))?;
    let indent = here.indentation_of(id);
    let mut draft = Draft::default();
    for part in parts_of(here, id).into_iter().filter(is_closed) {
        draft.put(syntax.range(part), text_at(code, simple(part)?, indent));
        if syntax.role(part) == Role::Then && syntax.child(id, Role::Else).is_some() {
            draft.put(before_the_else(here, id)?, format!("\n{indent}"));
        }
    }
    offer(t!("editor.refactor.intentions.remove_braces"), draft)
}

/// The body of an arrow function that returns an expression, as a block.
pub fn returning(here: &Here, body: Id, indent: &str) -> String {
    let (code, syntax) = (here.code, &here.code.syntax);
    let bare = without_parentheses(code, body);
    // The parentheses around several lines are there to be seen, but for the ones that an object needs.
    let has_lines = code.of(body).contains('\n') && syntax.kind(bare) != Kind::Object;
    let value = if has_lines { body } else { bare };
    let value = text_at(code, value, &here.deeper(indent));
    here.in_braces(&format!("return {value}{}", here.end()), indent)
}

/// `(a) => a.b` becomes `(a) => { return a.b; }`.
pub fn add_to_an_arrow(here: &Here) -> Option<Offer> {
    let syntax = &here.code.syntax;
    let body = |id: Id| {
        let body = syntax.child(id, Role::Body);
        body.filter(|body| syntax.kind(id) == Kind::Arrow && syntax.kind(*body) != Kind::Block)
    };
    let arrow = here.find(|id| syntax.kind(id) == Kind::Arrow)?;
    let body = body(arrow)?;
    let own = syntax.range(body);
    if here.caret > own.start {
        return None;
    }
    let mut draft = Draft::default();
    draft.put(own, returning(here, body, here.indentation_of(arrow)));
    offer(t!("editor.refactor.intentions.add_braces_to_arrow"), draft)
}

/// `(a) => { return a.b; }` becomes `(a) => a.b`.
pub fn remove_from_an_arrow(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let arrow = here.find(|id| syntax.kind(id) == Kind::Arrow)?;
    let body = syntax.child(arrow, Role::Body)?;
    let only = here.only_statement(body)?;
    if syntax.kind(body) != Kind::Block || syntax.kind(only) != Kind::Return {
        return None;
    }
    let value = syntax.child(only, Role::Value)?;
    let text = text_at(code, value, here.indentation_of(arrow));
    let needs_them = text.starts_with('{') || syntax.kind(value) == Kind::Sequence;
    let text = if needs_them {
        format!("({text})")
    } else {
        text
    };
    let mut draft = Draft::default();
    draft.put(syntax.range(body), text);
    offer(
        t!("editor.refactor.intentions.remove_braces_from_arrow"),
        draft,
    )
}
