//! The ways to write a function, and `async` (N45, docs/decisions/0187).

use rust_i18n::t;

use super::{Here, Offer, braces::returning, offer};
use crate::editor::{
    refactor::{
        code::{Code, Draft},
        placed::holds_an_arrow,
        signature::has_signatures,
    },
    syntax::{Id, Kind, Role, names::is_written},
};

/// The function whose head the caret is in, or the name of what it is the value of.
pub fn function_here(here: &Here) -> Option<Id> {
    let syntax = &here.code.syntax;
    let function = |id: Id| match syntax.kind(id) {
        kind if kind.is_a_function() => Some(id),
        Kind::Declarator | Kind::Field | Kind::Property => {
            let value = syntax.bare(syntax.child(id, Role::Value)?);
            syntax.kind(value).is_a_function().then_some(value)
        }
        Kind::Variables => {
            let mut items = syntax.all(id, Role::Item);
            let only = items.next().filter(|_| items.next().is_none())?;
            let value = syntax.bare(syntax.child(only, Role::Value)?);
            syntax.kind(value).is_a_function().then_some(value)
        }
        _ => None,
    };
    let found = here.touching().into_iter().find_map(function)?;
    let body = syntax.range(syntax.child(found, Role::Body)?).start;
    (here.caret <= body && syntax.is_whole(found)).then_some(found)
}

fn has(code: &Code, id: Id, word: &str) -> bool {
    code.syntax.has_word(&code.text, id, word)
}

/// Whether the function says a `this`, a `super` or the `arguments` of itself, or, `of_others`, of one around it.
fn says_this(code: &Code, function: Id, of_others: bool) -> bool {
    let syntax = &code.syntax;
    let mut inside = syntax.inside(function);
    inside.any(|id| {
        let is_one = code.of_the_function(id) == Some(true);
        is_one
            && match of_others {
                true => !syntax.is_in(code.owner(id, true), function),
                false => code.owner(id, true) == function,
            }
    })
}

/// The parameters with their parentheses, the types before them and the one behind.
fn signature(code: &Code, function: Id, of_an_arrow: bool) -> Option<String> {
    let syntax = &code.syntax;
    let parameters = syntax.range(syntax.child(function, Role::Parameters)?);
    let types: Vec<Id> = syntax.all(function, Role::TypeParameter).collect();
    let start = match types.first() {
        Some(first) => code.text[..syntax.range(*first).start].rfind('<')?,
        None => parameters.start,
    };
    let body = syntax.range(syntax.child(function, Role::Body)?).start;
    let text = code.text[start..body].trim_end();
    if syntax.kind(function) == Kind::Arrow {
        let text = text.strip_suffix("=>")?.trim_end();
        return Some(match text.starts_with(['(', '<']) {
            true => text.to_owned(),
            false => format!("({text})"),
        });
    }
    // `<T>(a) => a` is a tag where there may be tags.
    match types[..] {
        [only] if of_an_arrow && !code.of(only).contains(" extends ") => {
            let own = syntax.range(only);
            let (before, behind) = (&code.text[start..own.end], &code.text[own.end..body]);
            let behind = behind.trim_end();
            let comma = if behind.starts_with(',') { "" } else { "," };
            Some(format!("{before}{comma}{behind}"))
        }
        _ => Some(text.to_owned()),
    }
}

/// The braces of a function; an arrow function may have an expression there.
fn block(here: &Here, function: Id) -> Option<String> {
    let syntax = &here.code.syntax;
    let body = syntax.child(function, Role::Body)?;
    Some(match syntax.kind(body) {
        Kind::Block => here.code.of(body).to_owned(),
        _ => returning(here, body, here.indentation_of(function)),
    })
}

fn before(code: &Code, function: Id) -> &'static str {
    match has(code, function, "async") {
        true => "async ",
        false => "",
    }
}

/// `function (a) { … }` becomes `(a) => { … }`.
pub fn to_an_arrow(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let function = function_here(here)?;
    let is_wanted = syntax.kind(function) == Kind::Function
        && !syntax.is_a_statement(function)
        && !has(code, function, "*")
        && !has(code, function, "export");
    let calls_itself = syntax
        .child(function, Role::Name)
        .and_then(|name| code.names.declared(name))
        .is_some_and(|of| !code.names.usages(of).is_empty());
    let is_created = syntax.role(function) == Role::Callee;
    if !is_wanted || calls_itself || is_created || says_this(code, function, false) {
        return None;
    }
    let body = code.of(syntax.child(function, Role::Body)?);
    let text = signature(code, function, true)?;
    let text = format!("{}{text} => {body}", before(code, function));
    let text = match holds_an_arrow(code, function) {
        true => text,
        false => format!("({text})"),
    };
    let mut draft = Draft::default();
    draft.put(syntax.range(function), text);
    offer(t!("editor.refactor.intentions.to_arrow"), draft)
}

/// `(a) => a.b` becomes `function (a) { return a.b; }`.
pub fn to_a_function(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let arrow = function_here(here).filter(|id| syntax.kind(*id) == Kind::Arrow)?;
    let around = syntax.parent(arrow).map(|around| syntax.kind(around));
    if around == Some(Kind::ExpressionStatement) || says_this(code, arrow, true) {
        return None;
    }
    let mut draft = Draft::default();
    let text = format!(
        "{}function {} {}",
        before(code, arrow),
        signature(code, arrow, false)?,
        block(here, arrow)?
    );
    draft.put(syntax.range(arrow), text);
    offer(t!("editor.refactor.intentions.to_function"), draft)
}

/// `function f(a) { … }` becomes `const f = (a) => { … };`.
pub fn to_a_variable(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let function = function_here(here)?;
    let is_wanted = syntax.kind(function) == Kind::Function
        && syntax.is_a_statement(function)
        && syntax.role(function) == Role::Item
        && !["*", "default", "declare"]
            .map(|word| has(code, function, word))
            .contains(&true);
    if !is_wanted || has_signatures(code, function) || says_this(code, function, false) {
        return None;
    }
    let name = syntax.child(function, Role::Name)?;
    let own = syntax.range(function);
    // A variable has no value before its declaration was run, and never another one.
    let usages = code.names.usages(code.names.declared(name)?);
    let is_early = |usage: &Id| {
        syntax.range(*usage).start < own.start
            && syntax.function_of(*usage) == syntax.function_of(function)
    };
    if usages
        .iter()
        .any(|usage| is_early(usage) || is_written(syntax, *usage))
    {
        return None;
    }
    let text = format!(
        "{}const {} = {}{} => {}{}",
        if has(code, function, "export") {
            "export "
        } else {
            ""
        },
        code.of(name),
        before(code, function),
        signature(code, function, true)?,
        code.of(syntax.child(function, Role::Body)?),
        here.end(),
    );
    let mut draft = Draft::default();
    draft.put(own, text);
    offer(t!("editor.refactor.intentions.to_variable"), draft)
}

/// `const f = (a) => a.b;` becomes `function f(a) { return a.b; }`.
pub fn to_a_declaration(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let function = function_here(here)?;
    let is_a_declarator = |id: &Id| syntax.kind(*id) == Kind::Declarator;
    let mut around = syntax.around(function);
    let declarator = around.find(|id| syntax.kind(*id) != Kind::Parenthesized);
    let declarator = declarator.filter(is_a_declarator)?;
    let statement = syntax.parent(declarator)?;
    let name = syntax.child(declarator, Role::Name);
    let name = name.filter(|name| syntax.kind(*name) == Kind::Binding)?;
    let usages = code.names.usages(code.names.declared(name)?);
    let is_wanted = syntax.is_a_statement(statement)
        && syntax.role(statement) == Role::Item
        && syntax.all(statement, Role::Item).count() == 1
        && syntax.child(declarator, Role::Type).is_none()
        && syntax.child(function, Role::Name).is_none()
        && !has(code, statement, "declare")
        && !usages.iter().any(|usage| is_written(syntax, *usage));
    let is_of_others = syntax.kind(function) == Kind::Arrow && says_this(code, function, true);
    if !is_wanted || is_of_others {
        return None;
    }
    let text = format!(
        "{}{}function{} {}{} {}",
        if has(code, statement, "export") {
            "export "
        } else {
            ""
        },
        before(code, function),
        if has(code, function, "*") { "*" } else { "" },
        code.of(name),
        signature(code, function, false)?,
        block(here, function)?
    );
    let mut draft = Draft::default();
    draft.put(syntax.range(statement), text);
    offer(t!("editor.refactor.intentions.to_declaration"), draft)
}

/// Where the word `async` goes in a function that may have it and does not.
pub fn becomes_async(code: &Code, function: Id) -> Option<usize> {
    let syntax = &code.syntax;
    let is_one = ["async", "*", "get", "set"].map(|word| has(code, function, word));
    let own = syntax.range(function);
    let key = syntax.child(function, Role::Key);
    if is_one.contains(&true) || key.is_some_and(|key| code.of(key) == "constructor") {
        return None;
    }
    Some(match syntax.kind(function) {
        Kind::Method => syntax.range(key?).start,
        Kind::Function => {
            let words = syntax.children(function).iter().copied();
            let words =
                words.filter(|id| matches!(syntax.role(*id), Role::Modifier | Role::Decorator));
            let from = words.map(|id| syntax.range(id).end).max();
            let from = from.unwrap_or(own.start);
            from + code.text[from..own.end].find("function")?
        }
        _ => own.start,
    })
}

/// `function f(): T { … }` becomes `async function f(): Promise<T> { … }`.
pub fn add_async(here: &Here) -> Option<Offer> {
    let (code, syntax) = (here.code, &here.code.syntax);
    let function = function_here(here)?;
    let at = becomes_async(code, function)?;
    let mut draft = Draft::default();
    draft.put(at..at, "async ");
    if let Some(of) = syntax.child(function, Role::Returns) {
        let text = code.of(of);
        // `a is B` is no type of a value.
        if text.contains(" is ") || text.starts_with("asserts ") {
            return None;
        }
        if !text.starts_with("Promise") {
            draft.put(syntax.range(of), format!("Promise<{text}>"));
        }
    }
    offer(t!("editor.refactor.intentions.add_async"), draft)
}
