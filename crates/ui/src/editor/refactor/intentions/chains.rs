//! `a && a.b` as `a?.b` (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, offer};
use crate::editor::{
    refactor::{
        code::{Code, Draft},
        expressions::without_parentheses,
        inline::function::does_nothing,
    },
    syntax::{Id, Kind, Role},
};

/// The operands of a chain of `&&`, in the order of the text.
fn operands(code: &Code, all: Id) -> Vec<Id> {
    let syntax = &code.syntax;
    let mut found = Vec::new();
    let mut at = all;
    while is_and(code, at)
        && let (Some(left), Some(right)) =
            (syntax.child(at, Role::Left), syntax.child(at, Role::Right))
    {
        found.push(right);
        at = left;
    }
    found.push(at);
    found.reverse();
    found
}

fn is_and(code: &Code, id: Id) -> bool {
    code.syntax.kind(id) == Kind::Binary && code.syntax.operator(&code.text, id) == "&&"
}

/// What is behind `of` in a chain that begins with the same: `.b.c` of `a.b.c`, with the `?.` that it gets.
fn behind(code: &Code, chain: Id, of: Id) -> Option<String> {
    let syntax = &code.syntax;
    let before = |id: &Id| match syntax.kind(*id) {
        Kind::Member | Kind::Index => syntax.child(*id, Role::Object),
        Kind::Call => syntax.child(*id, Role::Callee),
        Kind::NonNull => syntax.child(*id, Role::Value),
        _ => None,
    };
    let mut parts = std::iter::successors(before(&chain), before);
    let same = parts.find(|id| code.is_same(*id, of))?;
    let rest = &code.text[syntax.range(same).end..syntax.range(chain).end];
    let words = rest.trim_start();
    let blanks = &rest[..rest.len() - words.len()];
    match words.chars().next()? {
        '?' => Some(rest.to_owned()),
        '.' => Some(format!("{blanks}?{words}")),
        '[' | '(' => Some(format!("{blanks}?.{words}")),
        _ => None,
    }
}

/// `a && a.b && a.b.c` becomes `a?.b?.c`, and `a ? a.b : undefined` becomes `a?.b`.
pub fn to_optional(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let mut draft = Draft::default();
    let is_wanted = |id: Id| is_and(code, id) || syntax.kind(id) == Kind::Conditional;
    let found = here.find(is_wanted)?;
    if here.has_comments(syntax.range(found)) {
        return None;
    }
    if syntax.kind(found) == Kind::Conditional {
        let child = |role| {
            syntax
                .child(found, role)
                .map(|id| without_parentheses(code, id))
        };
        let (test, then) = (child(Role::Test)?, child(Role::Then)?);
        let rest = behind(code, then, test).filter(|_| does_nothing(code, test))?;
        if code.of(child(Role::Else)?) != "undefined" {
            return None;
        }
        draft.put(syntax.range(found), format!("{}{rest}", code.of(test)));
        return offer(t!("editor.refactor.intentions.to_optional"), draft);
    }
    // All of the chain that it is a part of.
    let longer = std::iter::successors(Some(found), |id| {
        let is_longer = syntax.role(*id) == Role::Left;
        syntax
            .parent(*id)
            .filter(|around| is_longer && is_and(code, *around))
    });
    let all = longer.last()?;
    let mut parts: Vec<String> = Vec::new();
    let mut last: Option<Id> = None;
    let mut is_changed = false;
    for id in operands(code, all) {
        let rest = last
            .filter(|last| does_nothing(code, *last))
            .and_then(|last| behind(code, id, last));
        match (rest, parts.last_mut()) {
            (Some(rest), Some(before)) => {
                before.push_str(&rest);
                is_changed = true;
            }
            _ => parts.push(code.of(id).to_owned()),
        }
        last = Some(id);
    }
    if !is_changed {
        return None;
    }
    draft.put(syntax.range(all), parts.join(" && "));
    offer(t!("editor.refactor.intentions.to_optional"), draft)
}
