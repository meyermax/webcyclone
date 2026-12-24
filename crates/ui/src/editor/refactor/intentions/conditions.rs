//! Flip, invert, merge and split what decides (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, offer};
use crate::editor::{
    refactor::{
        code::{Code, Draft},
        expressions::{text_at, without_parentheses},
        placed::{Beside, beside, placed},
    },
    syntax::{Id, Kind, Role, names::Declares},
};

/// The operators that say the same with the sides the other way round.
const FLIPPED: [(&str, &str); 8] = [
    ("===", "==="),
    ("!==", "!=="),
    ("==", "=="),
    ("!=", "!="),
    ("<", ">"),
    (">", "<"),
    ("<=", ">="),
    (">=", "<="),
];

const OPPOSITE: [(&str, &str); 4] = [("===", "!=="), ("==", "!="), ("<", ">="), (">", "<=")];

/// `a === b` becomes `b === a`.
pub fn flip(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let flipped = |id: Id| {
        let operator = syntax.operator(&code.text, id);
        let mut all = FLIPPED.iter();
        all.find(|(own, _)| *own == operator && syntax.kind(id) == Kind::Binary)
    };
    let id = here.find(|id| flipped(id).is_some())?;
    let (from, to) = flipped(id)?;
    let child = |role| syntax.child(id, role);
    let (left, right) = (child(Role::Left)?, child(Role::Right)?);
    let text = |id: Id| code.of(id).to_owned();
    let mut draft = Draft::default();
    draft.put(
        syntax.range(left),
        placed(code, left, Some(right), text(right)),
    );
    draft.put(syntax.range(child(Role::Operator)?), *to);
    draft.put(
        syntax.range(right),
        placed(code, right, Some(left), text(left)),
    );
    offer(
        t!("editor.refactor.intentions.flip", operator = from),
        draft,
    )
}

/// What is true when an expression is not.
pub fn negated(code: &Code, test: Id) -> String {
    let syntax = &code.syntax;
    let test = without_parentheses(code, test);
    let operator = syntax.operator(&code.text, test);
    let opposite = OPPOSITE.iter().find_map(|(one, other)| match operator {
        own if own == *one => Some(*other),
        own if own == *other => Some(*one),
        _ => None,
    });
    let child = |role| syntax.child(test, role);
    match (syntax.kind(test), opposite) {
        (Kind::Unary, _) if operator == "!" => child(Role::Value).map_or_else(String::new, |of| {
            code.of(without_parentheses(code, of)).to_owned()
        }),
        (Kind::Constant, _) if code.of(test) == "true" => "false".to_owned(),
        (Kind::Constant, _) if code.of(test) == "false" => "true".to_owned(),
        (Kind::Binary, Some(opposite)) => {
            let own = syntax.range(test);
            let word = child(Role::Operator).map_or(own.start..own.start, |id| syntax.range(id));
            let (before, behind) = (
                &code.text[own.start..word.start],
                &code.text[word.end..own.end],
            );
            format!("{before}{opposite}{behind}")
        }
        _ => format!("!{}", beside(code, test, Beside::Not)),
    }
}

/// A part of an `if` in the place of the other one. An `if` in it needs braces: the `else` would be another one.
fn as_a_part(here: &Here, id: Id, indent: &str) -> String {
    let is_simple = matches!(
        here.code.syntax.kind(id),
        Kind::Block | Kind::ExpressionStatement | Kind::Return | Kind::Throw
    );
    match is_simple {
        true => text_at(here.code, id, indent),
        false => here.as_a_block(id, indent),
    }
}

/// The word that leaves a block at its end: the one of a function or of a loop.
fn leaves(code: &Code, block: Id) -> Option<&'static str> {
    let syntax = &code.syntax;
    let around = syntax
        .parent(block)
        .filter(|_| syntax.role(block) == Role::Body)?;
    match syntax.kind(around) {
        kind if kind.is_a_function() => Some("return"),
        Kind::For | Kind::ForEach | Kind::While | Kind::DoWhile => Some("continue"),
        _ => None,
    }
}

/// `if (a) { b(); } else { c(); }` becomes `if (!a) { c(); } else { b(); }`. Without an `else` what follows is the other
/// part, and at the end of a function or a loop the `if` leaves it at once.
pub fn invert(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let statement = here.find(|id| syntax.kind(id) == Kind::If)?;
    let child = |role| syntax.child(statement, role);
    let (test, then) = (child(Role::Test)?, child(Role::Then)?);
    let indent = here.indentation_of(statement);
    let mut draft = Draft::default();
    draft.put(syntax.range(test), negated(code, test));
    match child(Role::Else) {
        Some(other) => {
            draft.put(syntax.range(then), as_a_part(here, other, indent));
            draft.put(syntax.range(other), as_a_part(here, then, indent));
        }
        None => {
            let (range, text) = without_an_else(here, statement, then, indent)?;
            draft.put(range, text);
        }
    }
    offer(t!("editor.refactor.intentions.invert_if"), draft)
}

/// What takes the place of the part of an `if` that has no `else`, and of what is behind it.
fn without_an_else(
    here: &Here,
    statement: Id,
    then: Id,
    indent: &str,
) -> Option<(std::ops::Range<usize>, String)> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let block = syntax
        .parent(statement)
        .filter(|_| syntax.role(statement) == Role::Item)?;
    let word = leaves(code, block)?;
    let own = syntax.range(then);
    let rest = syntax.all(block, Role::Item);
    let rest: Vec<Id> = rest
        .skip_while(|id| *id != statement)
        .skip(1)
        .collect();
    let Some(first) = rest.first() else {
        // The end of the function or of the loop.
        let is_apart = here.has_comments(own.end..syntax.range(block).end - 1);
        let (range, scope) = match syntax.kind(then) {
            Kind::Block => (here.inside_of(then)?, Some(then)),
            _ => (own.clone(), None),
        };
        // What is declared there comes out of its braces.
        let mut declared = code.names.declarations();
        let clashes = declared.any(|(_, declaration)| {
            let name = code.of(declaration.name);
            Some(declaration.scope) == scope
                && code.names.known_at(syntax, statement, name).is_some()
        });
        let leaving = here.in_braces(&format!("{word}{}", here.end()), indent);
        let lines = here.lines(range, indent);
        return (!is_apart && !clashes).then(|| (own, format!("{leaving}\n{indent}{lines}")));
    };
    let only = here.only_statement(then)?;
    let is_the_word = syntax.children(only).is_empty()
        && matches!(
            (syntax.kind(only), word),
            (Kind::Return, "return") | (Kind::Continue, "continue")
        );
    let start = code.start_with_comments(*first);
    if !is_the_word || here.has_comments(own.end..start) {
        return None;
    }
    // A function that is called before it is declared is not known out of the braces.
    let mut declared = code.names.declarations();
    let is_hoisted = declared.any(|(of, declaration)| {
        let is_there = |id: Id| syntax.range(id).start >= start;
        declaration.declares == Declares::Function
            && declaration.scope == block
            && is_there(declaration.name)
            && !code.names.usages(of).iter().all(|usage| is_there(*usage))
    });
    let end = here.inside_of(block)?.end;
    let lines = here.lines(start..end, &here.deeper(indent));
    (!is_hoisted).then(|| (own.start..end, here.in_braces(&lines, indent)))
}

/// `if (a) { if (b) { c(); } }` becomes `if (a && b) { c(); }`.
pub fn merge(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let is_alone =
        |id: Id| syntax.kind(id) == Kind::If && syntax.child(id, Role::Else).is_none();
    let outer = here.find(is_alone)?;
    let then = syntax.child(outer, Role::Then)?;
    let inner = here.only_statement(then).filter(|id| is_alone(*id))?;
    let tests = [outer, inner].map(|id| syntax.child(id, Role::Test));
    let [Some(first), Some(second)] = tests else {
        return None;
    };
    let last = syntax.child(inner, Role::Then)?;
    let mut draft = Draft::default();
    let both = [first, second].map(|test| beside(code, test, Beside::Operator("&&")));
    draft.put(syntax.range(first), both.join(" && "));
    draft.put(
        syntax.range(then),
        text_at(code, last, here.indentation_of(outer)),
    );
    offer(t!("editor.refactor.intentions.merge_if"), draft)
}

/// `if (a && b) { c(); }` becomes `if (a) { if (b) { c(); } }`: at the `&&` of the caret, or at the last one.
pub fn split(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let statement = here.find(|id| syntax.kind(id) == Kind::If)?;
    let child = |role| syntax.child(statement, role);
    let test = without_parentheses(code, child(Role::Test)?);
    let is_and = |id: &Id| {
        syntax.kind(*id) == Kind::Binary && syntax.operator(&code.text, *id) == "&&"
    };
    // `a && b && c` is `(a && b) && c`.
    let left = |id: &Id| syntax.child(*id, Role::Left).filter(is_and);
    let all = std::iter::successors(Some(test).filter(is_and), left);
    let all: Vec<Id> = all.collect();
    let has_the_caret = |id: &&Id| {
        let operator = syntax.child(**id, Role::Operator);
        operator.is_some_and(|word| {
            let own = syntax.range(word);
            own.start <= here.caret && here.caret <= own.end
        })
    };
    let at = *all.iter().find(has_the_caret).or(all.first())?;
    if child(Role::Else).is_some() {
        return None;
    }
    let (first, second) = (syntax.child(at, Role::Left)?, syntax.child(at, Role::Right)?);
    let text = |id: Id| code.of(without_parentheses(code, id)).to_owned();
    let rest = match at == test {
        true => text(second),
        false => code.text[syntax.range(second).start..syntax.range(test).end].to_owned(),
    };
    let then = child(Role::Then)?;
    let indent = here.indentation_of(statement);
    let body = text_at(code, then, &here.deeper(indent));
    let mut draft = Draft::default();
    draft.put(syntax.range(child(Role::Test)?), text(first));
    let inner = format!("if ({rest}) {body}");
    draft.put(syntax.range(then), here.in_braces(&inner, indent));
    offer(t!("editor.refactor.intentions.split_if"), draft)
}
