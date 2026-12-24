//! Strings and templates (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, offer};
use crate::editor::{
    refactor::{
        code::{Code, Draft},
        expressions::without_parentheses,
    },
    syntax::{Id, Kind, Role},
};

/// The words of a string as a template has them.
fn in_a_template(text: &str) -> String {
    let quote = text.chars().next().unwrap_or('\'');
    let inside = &text[1..text.len() - 1];
    let mut words = String::new();
    let mut letters = inside.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' if letters.peek() == Some(&quote) => {}
            '\\' => {
                words.push('\\');
                words.extend(letters.next());
            }
            '`' => words.push_str("\\`"),
            '$' if letters.peek() == Some(&'{') => words.push_str("\\$"),
            _ => words.push(letter),
        }
    }
    words
}

/// Whether a string may be another expression where it stands: no key, no module, no type, no `'use strict'`.
fn is_a_value(code: &Code, id: Id) -> bool {
    let syntax = &code.syntax;
    let Some(around) = syntax.parent(id) else {
        return false;
    };
    let is_elsewhere = matches!(
        syntax.role(id),
        Role::Key | Role::Name | Role::Source | Role::Type
    );
    let is_a_word = matches!(
        syntax.kind(around),
        Kind::ExpressionStatement
            | Kind::Attribute
            | Kind::Import
            | Kind::Export
            | Kind::ImportEquals
            | Kind::EnumMember
            | Kind::TaggedTemplate
    );
    let mut around = syntax.around(id);
    let is_of_a_type = around.any(|id| syntax.kind(id).is_a_type());
    !is_elsewhere && !is_a_word && !is_of_a_type
}

/// The operands of a sum, in the order of the text.
fn operands(code: &Code, sum: Id) -> Option<Vec<Id>> {
    let syntax = &code.syntax;
    let mut found = Vec::new();
    let mut at = sum;
    while is_a_sum(code, at) {
        found.push(syntax.child(at, Role::Right)?);
        at = syntax.child(at, Role::Left)?;
    }
    found.push(at);
    found.reverse();
    Some(found)
}

fn is_a_sum(code: &Code, id: Id) -> bool {
    code.syntax.kind(id) == Kind::Binary && code.syntax.operator(&code.text, id) == "+"
}

fn is_a_text(code: &Code, id: Id) -> bool {
    matches!(code.syntax.kind(id), Kind::String | Kind::Template)
}

/// `'a' + b` and `'a'` become templates.
pub fn to_a_template(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let part = |id: Id| match syntax.kind(id) {
        Kind::String => in_a_template(code.of(id)),
        Kind::Template => code.of(id)[1..code.of(id).len() - 1].to_owned(),
        _ => format!("${{{}}}", code.of(without_parentheses(code, id))),
    };
    let has_text = |id: Id| {
        let all = operands(code, id).unwrap_or_default();
        is_a_sum(code, id) && all.iter().any(|id| is_a_text(code, *id))
    };
    let mut draft = Draft::default();
    if let Some(sum) = here.find(has_text) {
        // The whole of it.
        let longer = std::iter::successors(Some(sum), |id| {
            let is_longer = syntax.role(*id) == Role::Left;
            syntax
                .parent(*id)
                .filter(|around| is_longer && is_a_sum(code, *around))
        });
        let sum = longer.last()?;
        let all = operands(code, sum)?;
        let first = all.iter().position(|id| is_a_text(code, *id))?;
        // What is added before the first string is a sum of its own.
        let mut text = String::new();
        let mut rest = &all[first..];
        match first {
            0 => {}
            1 => rest = &all,
            _ => {
                let own = syntax.range(all[0]).start..syntax.range(all[first - 1]).end;
                text = format!("${{{}}}", &code.text[own]);
            }
        }
        if here.has_comments(syntax.range(sum)) {
            return None;
        }
        text.extend(rest.iter().map(|id| part(*id)));
        draft.put(syntax.range(sum), format!("`{text}`"));
    } else {
        let is_wanted = |id: Id| syntax.kind(id) == Kind::String && is_a_value(code, id);
        let string = here.find(is_wanted)?;
        draft.put(syntax.range(string), format!("`{}`", part(string)));
    }
    offer(t!("editor.refactor.intentions.to_template"), draft)
}

/// A template that has no values in it becomes a string, in the quotes that the text has.
pub fn to_a_string(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let template = here.find(|id| syntax.kind(id) == Kind::Template)?;
    let text = code.of(template);
    if !syntax.children(template).is_empty() || text.contains('\n') || !is_a_value(code, template) {
        return None;
    }
    let strings = syntax.inside(syntax.root());
    let strings = strings.filter(|id| syntax.kind(*id) == Kind::String);
    let (double, single): (Vec<Id>, Vec<Id>) =
        strings.partition(|id| code.of(*id).starts_with('"'));
    let quote = if double.len() > single.len() {
        '"'
    } else {
        '\''
    };
    let mut words = String::from(quote);
    let mut letters = text[1..text.len() - 1].chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' if letters.peek().is_some_and(|next| matches!(next, '`' | '$')) => {}
            '\\' => {
                words.push('\\');
                words.extend(letters.next());
            }
            _ if letter == quote => words.extend(['\\', quote]),
            _ => words.push(letter),
        }
    }
    words.push(quote);
    let mut draft = Draft::default();
    draft.put(syntax.range(template), words);
    offer(t!("editor.refactor.intentions.to_string"), draft)
}
