//! Split and join declarations, write their types (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, offer};
use crate::editor::{
    refactor::{code::Draft, expressions::text_at, typed::type_of},
    syntax::{Id, Kind, Role},
};

/// The declaration of variables at the caret that stands in a list of statements.
fn variables(here: &Here) -> Option<Id> {
    let syntax = &here.code.syntax;
    here.find(|id| syntax.is_a_statement(id))
        .filter(|id| syntax.kind(*id) == Kind::Variables && syntax.role(*id) == Role::Item)
}

/// The words before the first name: `export const `.
fn words_before(here: &Here, statement: Id, first: Id) -> String {
    let syntax = &here.code.syntax;
    let words = syntax.range(statement).start..syntax.range(first).start;
    here.code.text[words].to_owned()
}

/// `const a = 1, b = 2;` becomes two of them.
pub fn split(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let statement = variables(here)?;
    let items: Vec<Id> = syntax.all(statement, Role::Item).collect();
    let mut gaps = items.windows(2).map(|pair| {
        let gap = syntax.range(pair[0]).end..syntax.range(pair[1]).start;
        &code.text[gap]
    });
    if items.len() < 2 || gaps.any(|gap| gap.trim() != ",") {
        return None;
    }
    let words = words_before(here, statement, items[0]);
    let indent = here.indentation_of(statement);
    let own = syntax.range(statement);
    let end = if code.of(statement).ends_with(';') {
        ";"
    } else {
        ""
    };
    let all = items.iter();
    let all = all.map(|item| format!("{words}{}{end}", text_at(code, *item, indent)));
    let mut draft = Draft::default();
    draft.put(own, all.collect::<Vec<_>>().join(&format!("\n{indent}")));
    offer(t!("editor.refactor.intentions.split_declaration"), draft)
}

/// `let a = 1;` becomes `let a; a = 1;`, with the type that the text says.
pub fn split_off_the_value(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let statement = variables(here)?;
    let has = |word: &str| syntax.has_word(&code.text, statement, word);
    let mut items = syntax.all(statement, Role::Item);
    let item = items.next().filter(|_| items.next().is_none())?;
    let child = |role| syntax.child(item, role);
    let (name, value) = (child(Role::Name)?, child(Role::Value)?);
    if !(has("let") || has("var")) || syntax.kind(name) != Kind::Binding {
        return None;
    }
    let own = child(Role::Type);
    let said = own.is_none().then(|| type_of(code, value)).flatten();
    let said = said.filter(|_| code.is_typed);
    let said = said.map_or_else(String::new, |of| format!(": {of}"));
    let start = syntax.range(own.unwrap_or(name)).end;
    let end = if code.of(statement).ends_with(';') {
        ";"
    } else {
        ""
    };
    let indent = here.indentation_of(statement);
    let name = code.of(name);
    let mut draft = Draft::default();
    draft.put(
        start..syntax.range(value).start,
        format!("{said}{end}\n{indent}{name} = "),
    );
    offer(
        t!("editor.refactor.intentions.split_declaration_and_value"),
        draft,
    )
}

/// `let a; a = 1;` becomes `let a = 1;`.
pub fn join(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let statement = variables(here)?;
    let mut items = syntax.all(statement, Role::Item);
    let item = items.next().filter(|_| items.next().is_none())?;
    let name = syntax.child(item, Role::Name)?;
    let of = code.names.declared(name)?;
    let list = syntax.parent(statement)?;
    let mut next = syntax
        .all(list, Role::Item)
        .skip_while(|id| *id != statement);
    let next = next.nth(1)?;
    let assigned = syntax.child(next, Role::Value)?;
    let (left, right) = (
        syntax.child(assigned, Role::Left)?,
        syntax.child(assigned, Role::Right)?,
    );
    let is_its_value = syntax.kind(next) == Kind::ExpressionStatement
        && syntax.kind(assigned) == Kind::Assignment
        && syntax.operator(&code.text, assigned) == "="
        && syntax.kind(left) == Kind::Name
        && code.names.declared(left) == Some(of);
    let says_it = syntax
        .inside(right)
        .any(|id| code.names.declared(id) == Some(of));
    let start = syntax.range(item).end;
    let value = syntax.range(right).start;
    if !is_its_value
        || says_it
        || syntax.child(item, Role::Value).is_some()
        || here.has_comments(start..value)
    {
        return None;
    }
    let mut draft = Draft::default();
    draft.put(start..value, " = ");
    offer(t!("editor.refactor.intentions.join_declaration"), draft)
}

/// `const a = 1` becomes `const a: number = 1`, where the text says what the type is.
pub fn annotate(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let declares = |id: Id| {
        matches!(
            syntax.kind(id),
            Kind::Declarator | Kind::Parameter | Kind::Field
        )
    };
    let id = here.find(declares).filter(|_| code.is_typed)?;
    let name = syntax.child(id, Role::Name);
    let name = name.or_else(|| syntax.child(id, Role::Key))?;
    let is_a_name = matches!(syntax.kind(name), Kind::Binding | Kind::Word);
    let own = syntax.range(name);
    if !is_a_name || syntax.child(id, Role::Type).is_some() || here.caret > own.end {
        return None;
    }
    let of = type_of(code, syntax.child(id, Role::Value)?)?;
    let mut draft = Draft::default();
    draft.put(own.end..own.end, format!(": {of}"));
    offer(t!("editor.refactor.intentions.annotate"), draft)
}
