//! The places that say a function, and its calls with other arguments (N48, N49, docs/decisions/0187).

use std::ops::Range;

use crate::editor::{
    refactor::code::Code,
    syntax::{Id, Kind, Role},
};

/// What a place that says a function does with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
    /// These calls. For a class whose constructor it is a class that extends it has the ones of `super`.
    Calls(Vec<Id>),
    /// An import, an export, a type: they stay as they are.
    Nothing,
    /// Another function with the name: the one that a class overrides, the one of an interface.
    Declares,
    /// Something else is done with the function: it is given to somebody.
    Unsure,
}

pub fn says(code: &Code, at: &Range<usize>, is_a_constructor: bool) -> Says {
    let syntax = &code.syntax;
    let name = syntax.at(at);
    let around = syntax.parent(name).unwrap_or(syntax.root());
    let role = syntax.role(name);
    let is_a_name = matches!(
        syntax.kind(name),
        Kind::Name | Kind::Word | Kind::Binding | Kind::TypeReference
    );
    if !is_a_name || syntax.range(name) != *at {
        return Says::Unsure;
    }
    match syntax.kind(around) {
        Kind::Imported | Kind::ImportedDefault | Kind::Exported | Kind::ExportValue => {
            return Says::Nothing;
        }
        Kind::Class if role == Role::Extends && is_a_constructor => {
            return of_a_subclass(code, around);
        }
        Kind::Type | Kind::TypeName => return Says::Nothing,
        Kind::Function | Kind::Method | Kind::Field | Kind::Property | Kind::Declarator
            if matches!(role, Role::Key | Role::Name) =>
        {
            return Says::Declares;
        }
        _ => {}
    }
    let mut callee = match (syntax.kind(around), role) {
        (Kind::Member, Role::Name) => around,
        _ => name,
    };
    while let Some(around) = syntax.parent(callee)
        && matches!(syntax.kind(around), Kind::Parenthesized | Kind::NonNull)
    {
        callee = around;
    }
    let Some(call) = syntax
        .parent(callee)
        .filter(|_| syntax.role(callee) == Role::Callee)
    else {
        return Says::Unsure;
    };
    let wanted = match is_a_constructor {
        true => Kind::New,
        false => Kind::Call,
    };
    match syntax.kind(call) == wanted {
        true => Says::Calls(vec![call]),
        false => Says::Unsure,
    }
}

/// The calls of `super` in a class that extends the one of a constructor; without a constructor of its own its `new` give
/// the arguments, and they are not looked for.
fn of_a_subclass(code: &Code, class: Id) -> Says {
    let syntax = &code.syntax;
    let members = syntax.child(class, Role::Body);
    let mut members = members
        .into_iter()
        .flat_map(|of| syntax.all(of, Role::Item));
    let constructor = members.find(|member| {
        let key = syntax.child(*member, Role::Key);
        syntax.kind(*member) == Kind::Method
            && syntax.child(*member, Role::Body).is_some()
            && key.is_some_and(|key| code.of(key) == "constructor")
    });
    let Some(constructor) = constructor else {
        return Says::Unsure;
    };
    let calls = syntax.inside(constructor).filter(|id| {
        let callee = syntax.child(*id, Role::Callee);
        syntax.kind(*id) == Kind::Call
            && callee.is_some_and(|callee| syntax.kind(callee) == Kind::Super)
            && syntax.class_of(*id) == Some(class)
    });
    Says::Calls(calls.collect())
}

/// Texts of a file that change, some of them inside of others.
#[derive(Debug, Default)]
pub struct Edited {
    pub edits: Vec<(Range<usize>, String)>,
}

impl Edited {
    /// A part of the text with the edits in it, which are done then.
    pub fn take(&mut self, code: &Code, range: Range<usize>) -> String {
        let is_inside = |own: &Range<usize>| range.start <= own.start && own.end <= range.end;
        let (mut inside, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.edits)
            .into_iter()
            .partition(|(own, _)| is_inside(own));
        self.edits = others;
        inside.sort_by_key(|(own, _)| (own.start, own.end));
        let mut text = String::new();
        let mut at = range.start;
        for (own, new) in inside {
            text.push_str(&code.text[at..own.start]);
            text.push_str(&new);
            at = own.end;
        }
        text.push_str(&code.text[at..range.end]);
        text
    }
}

/// What stands between parentheses: in one line, or each part in its own as the one at `first` does. `owner` is what the
/// line with the closing one is indented as.
pub fn laid(code: &Code, first: Option<usize>, owner: usize, parts: &[String]) -> String {
    match first {
        _ if parts.is_empty() => String::new(),
        Some(first) => {
            let indent = code.indentation_at(first);
            let behind = code.indentation_at(owner);
            let lines = parts.iter().map(|it| format!("\n{indent}{it},"));
            format!("{}\n{behind}", lines.collect::<String>())
        }
        None => parts.join(", "),
    }
}

/// Gives calls other arguments, as [`give`] does it. The places of the calls that stay as they are come back.
pub fn changed(
    code: &Code,
    calls: &[Id],
    edited: &mut Edited,
    make: impl Fn(&[String]) -> Option<Vec<String>>,
) -> Vec<Range<usize>> {
    let mut calls = calls.to_vec();
    calls.sort_by_key(|call| (code.syntax.range(*call).len(), *call));
    calls.dedup();
    let left = calls
        .into_iter()
        .filter(|call| !give(code, *call, edited, &make));
    left.map(|call| code.syntax.range(call)).collect()
}

/// Gives a call other arguments: `make` has the texts of the ones it gives; `None`: it does not know what to do. Whether the
/// call is as it should be then. An argument may be such a call too: the inner ones have to come first.
pub fn give(
    code: &Code,
    call: Id,
    edited: &mut Edited,
    make: impl Fn(&[String]) -> Option<Vec<String>>,
) -> bool {
    let syntax = &code.syntax;
    let own = syntax.range(call);
    let arguments: Vec<Id> = syntax.all(call, Role::Argument).collect();
    let head = [Role::Callee, Role::TypeArgument];
    let head = head.into_iter().flat_map(|role| syntax.all(call, role));
    let head = head.map(|id| syntax.range(id).end).max();
    let head = head.unwrap_or(own.start);
    // `new A` has no parentheses.
    let open = code.text[head..own.end].find('(').map(|at| head + at + 1);
    let inside = match open {
        Some(open) => open..own.end - 1,
        None => own.end..own.end,
    };
    // Between the arguments are commas and, now and then, a comment, which would be lost.
    let starts = arguments.iter().map(|id| syntax.range(*id).start);
    let ends = arguments.iter().map(|id| syntax.range(*id).end);
    let mut gaps = std::iter::once(inside.start)
        .chain(ends)
        .zip(starts.chain([inside.end]));
    let has_a_comment = gaps.any(|(from, to)| code.text[from..to].contains('/'));
    let is_spread = |id: &Id| syntax.kind(*id) == Kind::Spread;
    if has_a_comment || arguments.iter().any(is_spread) {
        return false;
    }
    let given = arguments.iter().map(|id| code.of(*id).to_owned());
    let given: Vec<String> = given.collect();
    // Whether the call is known is asked with the text as it is; then the inner calls are changed ones.
    let Some(same) = make(&given) else {
        return false;
    };
    if same == given {
        return true;
    }
    let given = arguments
        .iter()
        .map(|id| edited.take(code, syntax.range(*id)));
    let given: Vec<String> = given.collect();
    let new = make(&given).unwrap_or(same);
    let first = arguments.first().map(|id| syntax.range(*id).start);
    let first = first.filter(|start| code.begins_its_line(*start));
    let text = laid(code, first, own.start, &new);
    edited.edits.push(match open {
        Some(_) => (inside, text),
        None => (inside, format!("({text})")),
    });
    true
}
