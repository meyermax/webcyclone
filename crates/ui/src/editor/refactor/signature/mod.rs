//! The parameters of a function with all of its calls (N48, N49, NV-149, NV-154, docs/decisions/0187): which function it
//! is, what the places that say it are, and new arguments for its calls.

pub mod callers;
pub mod calls;
pub mod change;
#[cfg(test)]
mod change_tests;
pub mod changing;
pub mod former;
pub mod object;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod through_tests;

use super::{
    code::{Code, Refused},
    removal::Declared,
};
use crate::editor::syntax::{Id, Kind, Role};

/// A function that is called by a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub node: Id,
    /// What the calls say: the function, the variable, the member or, for a constructor, the class.
    pub declared: Declared,
    pub is_a_constructor: bool,
}

/// The function whose head is at a place, or whose name the place says. In a body the caret is about something else.
pub fn function_at(code: &Code, caret: usize) -> Result<Function, Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    let found = syntax.touching(caret).into_iter().find_map(|id| {
        let said = names.declared(id).map(|of| names.declaration(of).node);
        let said = said.map(|node| match syntax.child(node, Role::Value) {
            Some(value) => syntax.bare(value),
            None => node,
        });
        // The name of a field says the function that it holds.
        let is_a_key = syntax.role(id) == Role::Key;
        let said = said.or_else(|| declared_function(code, id).filter(|_| is_a_key));
        let said = said.filter(|id| syntax.kind(*id).is_a_function());
        let around = syntax
            .from(id)
            .find(|id| syntax.kind(*id).is_a_function())
            .filter(|function| {
                let body = syntax.child(*function, Role::Body);
                body.is_none_or(|body| caret <= syntax.range(body).start)
            });
        said.or(around)
            .and_then(|function| with_a_name(code, function))
    });
    let function = found.ok_or(Refused::NotAFunction)?;
    let has_a_body = syntax.child(function.node, Role::Body).is_some();
    if !has_a_body || has_signatures(code, function.node) {
        let name = code.of(function.declared.name).to_owned();
        return Err(Refused::HasSignatures(name));
    }
    match syntax.is_whole(function.node) {
        true => Ok(function),
        false => Err(Refused::NotUnderstood),
    }
}

/// The function with a name whose body a place is in: what has no name is a part of the one around it. `None`: it is in none,
/// or in one that cannot get another signature.
pub fn function_around(code: &Code, at: &std::ops::Range<usize>) -> Option<Function> {
    let syntax = &code.syntax;
    let mut around = syntax.from(syntax.at(at));
    let function = around.find_map(|id| {
        let is_one = syntax.kind(id).is_a_function();
        is_one.then(|| with_a_name(code, id)).flatten()
    })?;
    let is_good = syntax.child(function.node, Role::Body).is_some()
        && !has_signatures(code, function.node)
        && syntax.is_whole(function.node);
    is_good.then_some(function)
}

/// `None`: nothing calls it by a name.
fn with_a_name(code: &Code, node: Id) -> Option<Function> {
    let (syntax, names) = (&code.syntax, &code.names);
    let of_the_text = |name: Id| {
        (syntax.kind(name) == Kind::Binding).then(|| Declared {
            name,
            of: names.declared(name),
            parts: Vec::new(),
        })
    };
    let of_a_member = |key: Id| {
        (syntax.kind(key) == Kind::Word).then(|| Declared {
            name: key,
            of: None,
            parts: Vec::new(),
        })
    };
    let mut is_a_constructor = false;
    let declared = match syntax.kind(node) {
        Kind::Method => {
            let is_an_accessor = ["get", "set"].map(|word| syntax.has_word(&code.text, node, word));
            if is_an_accessor.contains(&true) {
                return None;
            }
            let key = syntax.child(node, Role::Key)?;
            let is_of_a_class = syntax
                .parent(node)
                .is_some_and(|members| syntax.kind(members) == Kind::Members);
            if code.of(key) == "constructor" && is_of_a_class {
                is_a_constructor = true;
                of_the_text(syntax.child(syntax.class_of(node)?, Role::Name)?)
            } else {
                of_a_member(key)
            }
        }
        _ => match syntax.child(node, Role::Name) {
            Some(name) if syntax.is_a_statement(node) => of_the_text(name),
            _ => {
                // The value of something with a name.
                let mut value = node;
                while let Some(around) = syntax.parent(value)
                    && syntax.kind(around) == Kind::Parenthesized
                {
                    value = around;
                }
                let around = syntax
                    .parent(value)
                    .filter(|_| syntax.role(value) == Role::Value)?;
                match syntax.kind(around) {
                    Kind::Declarator => of_the_text(syntax.child(around, Role::Name)?),
                    Kind::Field | Kind::Property => of_a_member(syntax.child(around, Role::Key)?),
                    _ => None,
                }
            }
        },
    };
    Some(Function {
        node,
        declared: declared?,
        is_a_constructor,
    })
}

/// The function that a name declares: the one of a statement or a member, the value of a variable or a field, the type of
/// a member of an interface.
pub fn declared_function(code: &Code, name: Id) -> Option<Id> {
    let syntax = &code.syntax;
    let node = syntax.parent(name)?;
    let value = syntax
        .child(node, Role::Value)
        .map(|value| syntax.bare(value));
    let all = [Some(node), value, syntax.child(node, Role::Type)];
    let mut all = all.into_iter().flatten();
    all.find(|id| syntax.child(*id, Role::Parameters).is_some())
}

/// Whether other signatures with the same name stand beside a function.
pub fn has_signatures(code: &Code, node: Id) -> bool {
    let syntax = &code.syntax;
    let own = |id: Id| {
        let name = syntax.child(id, Role::Name);
        name.or_else(|| syntax.child(id, Role::Key))
    };
    let Some((name, list)) = own(node).zip(syntax.parent(node)) else {
        return false;
    };
    let is_static = |id: Id| syntax.has_word(&code.text, id, "static");
    let mut beside = syntax.children(list).iter().copied();
    let is_beside = matches!(syntax.kind(node), Kind::Function | Kind::Method);
    is_beside
        && beside.any(|id| {
            id != node
                && syntax.kind(id) == syntax.kind(node)
                && is_static(id) == is_static(node)
                && own(id).is_some_and(|other| code.of(other) == code.of(name))
        })
}
