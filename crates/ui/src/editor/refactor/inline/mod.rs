//! Inline (N48, NV-148, docs/decisions/0187): the value of a variable, or what a function does, stands in the places of its
//! name. Only the text in front is changed: what it exports stays declared for the others.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::api::errors::ApiError;

use super::{
    choice::{self, List, Row},
    code::{Code, Draft, Refused},
    introduce::{code_in_front, is_of, refuse, unit_in},
    removal::{a_member, is_exported, parts_of},
};
use crate::{
    editor::{
        Editor, edits,
        syntax::{Id, Kind, Role, names::Declares},
    },
    window::State,
};

pub mod function;
#[cfg(test)]
mod tests;
pub mod value;

/// The command.
pub const INLINE: &str = "editor.inline";

/// What is inlined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub name: String,
    /// The number of the declaration among the names; a method has none.
    pub of: Option<usize>,
    /// The function that is called by the name.
    function: Option<Id>,
    /// The places that say it, in the order of the text.
    usages: Vec<Id>,
    /// The one at the caret, when the caret is not in the declaration.
    here: Option<Id>,
    /// Others may use it: the declaration stays.
    is_kept: bool,
}

/// What the name at a place says.
pub fn subject(code: &Code, caret: usize) -> Result<Subject, Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    for id in syntax.touching(caret) {
        if let Some(method) = a_method(code, id) {
            return Ok(method);
        }
        let Some(of) = names.declared(id) else {
            continue;
        };
        let declaration = names.declaration(of);
        let is_one = matches!(
            declaration.declares,
            Declares::Constant | Declares::Variable | Declares::OldVariable | Declares::Function
        );
        if !is_one {
            return Err(Refused::NothingToInline);
        }
        let node = declaration.node;
        let value = syntax.child(node, Role::Value).map(|it| syntax.bare(it));
        let function = [Some(node), value]
            .into_iter()
            .flatten()
            .find(|id| matches!(syntax.kind(*id), Kind::Function | Kind::Arrow));
        // `export { a }` needs the declaration, which stays.
        let is_said = |usage: &Id| {
            let around = syntax.parent(*usage).map(|around| syntax.kind(around));
            around != Some(Kind::Exported)
        };
        let usages = names.usages(of).iter().copied().filter(is_said);
        return Ok(Subject {
            name: code.of(declaration.name).to_owned(),
            of: Some(of),
            function,
            usages: usages.collect(),
            here: (id != declaration.name && is_said(&id)).then_some(id),
            is_kept: is_exported(code, of),
        });
    }
    Err(Refused::NothingToInline)
}

/// The class whose object a `this` is, and whether it is the class itself: in a member that is `static`.
fn object_of(code: &Code, this: Id) -> Option<(Id, bool)> {
    let syntax = &code.syntax;
    let member = code.owner(this, true);
    let members = syntax.parent(member)?;
    let is_a_member = syntax.kind(members) == Kind::Members;
    let is_static = syntax.has_word(&code.text, member, "static");
    is_a_member.then_some((members, is_static))
}

/// The method whose name is at a place: where it is declared, or behind a `this.`.
fn a_method(code: &Code, word: Id) -> Option<Subject> {
    let syntax = &code.syntax;
    let around = syntax
        .parent(word)
        .filter(|_| syntax.kind(word) == Kind::Word)?;
    let name = code.of(word);
    let is_said = |member: Id| {
        let object = syntax.child(member, Role::Object)?;
        let is_this = syntax.kind(member) == Kind::Member && syntax.kind(object) == Kind::This;
        is_this.then(|| object_of(code, object)).flatten()
    };
    let (members, is_static) = match syntax.role(word) {
        Role::Key if syntax.kind(around) == Kind::Method => {
            let members = syntax.parent(around)?;
            (members, syntax.has_word(&code.text, around, "static"))
        }
        Role::Name => is_said(around)?,
        _ => return None,
    };
    let is_it = |member: &Id| {
        let key = syntax.child(*member, Role::Key);
        syntax.kind(*member) == Kind::Method
            && syntax.child(*member, Role::Body).is_some()
            && key.is_some_and(|key| code.of(key) == name)
            && syntax.has_word(&code.text, *member, "static") == is_static
    };
    let method = syntax.all(members, Role::Item).find(is_it)?;
    // Another object of the class may be asked for it as well.
    let mut said: Vec<Id> = syntax
        .inside(syntax.root())
        .filter(|id| {
            let own = syntax.child(*id, Role::Name);
            syntax.kind(*id) == Kind::Member && own.is_some_and(|own| code.of(own) == name)
        })
        .collect();
    said.sort_by_key(|id| syntax.range(*id).start);
    let (usages, others): (Vec<Id>, Vec<Id>) = said
        .into_iter()
        .partition(|id| is_said(*id) == Some((members, is_static)));
    let is_private = name.starts_with('#') || syntax.has_word(&code.text, method, "private");
    Some(Subject {
        name: name.to_owned(),
        of: None,
        function: Some(method),
        here: usages.contains(&around).then_some(around),
        usages,
        is_kept: !is_private || !others.is_empty(),
    })
}

impl Subject {
    /// The edits that inline it in the places.
    fn drafted(&self, code: &Code, places: &[Id], unit: &str) -> Result<Draft, Refused> {
        let mut draft = Draft::default();
        let removes = !self.is_kept && places.len() == self.usages.len();
        let by_the_calls = |draft: &mut Draft, function| {
            function::Inliner::new(code, function, &self.usages, places, unit)?.put(draft)
        };
        let of_a_variable = |draft: &mut Draft| {
            let value = value::value_of(code, self)?;
            value::put(code, draft, value, places)
        };
        let is_a_variable = self.of.is_some_and(|of| {
            code.syntax.kind(code.names.declaration(of).node) == Kind::Declarator
        });
        match self.function {
            // A variable with a function: as a function when it is only called.
            Some(function) if is_a_variable => {
                value::value_of(code, self)?;
                let mut calls = Draft::default();
                match by_the_calls(&mut calls, function) {
                    Ok(()) => draft = calls,
                    Err(_) => of_a_variable(&mut draft)?,
                }
            }
            Some(function) => by_the_calls(&mut draft, function)?,
            None => of_a_variable(&mut draft)?,
        }
        if removes {
            let parts = match (self.of, self.function) {
                (Some(of), _) => parts_of(code, code.names.declaration(of).node),
                (None, Some(method)) => {
                    let key = code.syntax.child(method, Role::Key);
                    let member = key.and_then(|key| a_member(code, key));
                    member.map(|member| member.parts).unwrap_or_default()
                }
                (None, None) => Vec::new(),
            };
            for part in parts {
                draft.put(part, "");
            }
        }
        Ok(draft)
    }
}

/// Whether there is something to inline at a place.
pub fn is_possible(code: &Code, caret: usize) -> bool {
    subject(code, caret).is_ok_and(|subject| {
        let one = subject.here.map(|here| vec![here]);
        let all = subject.drafted(code, &subject.usages, "  ").is_ok();
        all && !subject.usages.is_empty()
            || one.is_some_and(|one| subject.drafted(code, &one, "  ").is_ok())
    })
}

/// Inline: at one of several usages the person says whether all of them are meant.
pub fn inline(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((tab, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let caret = editor.tab(tab).map(|tab| tab.edit.focus);
    let found = subject(&code, caret.unwrap_or_default());
    let found = found.and_then(|subject| match subject.usages.is_empty() {
        true => Err(Refused::HasNoUsages(subject.name)),
        false => Ok(subject),
    });
    let subject = match found {
        Ok(subject) => subject,
        Err(refused) => {
            refuse(editor, &refused);
            return Ok(());
        }
    };
    let unit = unit_in(editor, tab);
    let count = subject.usages.len();
    let one = subject.here.filter(|_| count > 1 || subject.is_kept);
    let one = one.map(|here| vec![here]);
    let all = Some(subject.usages.clone()).filter(|_| count > 1 || one.is_none());
    let mut offers = Vec::new();
    let mut why = None;
    for (is_all, places) in [(true, all), (false, one)] {
        let Some(places) = places else {
            continue;
        };
        match subject.drafted(&code, &places, &unit) {
            Ok(draft) => offers.push((is_all, places, draft)),
            Err(refused) => {
                why.get_or_insert(refused);
            }
        }
    }
    let code = Arc::new(code);
    if offers.len() < 2 {
        match (offers.pop(), why) {
            // All of them cannot be: the person hears why, and which one it is about.
            (Some((false, _, _)), Some(why)) | (None, Some(why)) => refuse(editor, &why),
            (Some((_, _, draft)), _) => make(editor, tab, &code, draft),
            (None, None) => {}
        }
        return Ok(());
    }
    let label = |is_all: bool| match (is_all, subject.is_kept) {
        (true, false) => t!("editor.refactor.inline.all", count = count),
        (true, true) => t!("editor.refactor.inline.all_here", count = count),
        (false, _) => t!("editor.refactor.inline.this_only"),
    };
    let rows = offers.iter().map(|(is_all, places, _)| {
        let places = places.iter().map(|id| code.syntax.range(*id));
        Row::new(label(*is_all).into_owned(), places.collect())
    });
    let list = List {
        title: t!("editor.refactor.inline.title", name = subject.name).into_owned(),
        rows: rows.collect(),
        has_digits: false,
    };
    choice::ask(editor, tab, list, move |s, at| {
        let (_, _, draft) = offers.swap_remove(at);
        make(&mut s.editor, tab, &code, draft);
    });
    Ok(())
}

fn make(editor: &mut Editor, tab: u64, code: &Code, draft: Draft) {
    if is_of(editor, tab, code) {
        edits::make(editor, tab, &draft.named("").edits, None);
    }
}
