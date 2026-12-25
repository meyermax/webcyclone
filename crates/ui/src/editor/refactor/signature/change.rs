//! Another signature for a function (N49, NV-149, docs/decisions/0187): the name, who sees it, what it returns and its
//! parameters. The functions that a class overrides, or that an interface declares, get what changed and keep the rest.

use std::{collections::HashSet, ops::Range};

use super::{
    Function,
    calls::{Edited, laid},
};
use crate::editor::{
    refactor::{
        code::Code,
        conflicts::{Clash, clashes},
        placed::placed,
        rename::is_a_name,
    },
    syntax::{Id, Kind, Role, comments, is_reserved},
};

/// The parts of a parameter: what stands before its type, as `private a` or `...rest`, the type and the default.
pub const NAME: usize = 0;
pub const TYPE: usize = 1;
pub const DEFAULT: usize = 2;
pub type Cells = [String; 3];

const VISIBILITY: [&str; 3] = ["public", "protected", "private"];
/// The words before the name of a parameter that make a field of it.
const OF_A_FIELD: [&str; 5] = ["public", "protected", "private", "readonly", "override"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parameter {
    /// The place that it has now; `None`: it is new.
    pub from: Option<usize>,
    pub cells: Cells,
    /// What the calls give that say nothing for it.
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    /// `None`: a constructor has none.
    pub name: Option<String>,
    /// The word of a member, or an empty one; `None`: nobody asks who sees it.
    pub visibility: Option<String>,
    pub returns: String,
    pub parameters: Vec<Parameter>,
}

/// Why a signature is no good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The name of the function.
    Name,
    /// The parameter with this number, from one on, has no name.
    NoName(usize),
    Twice(String),
    RestIsNotLast,
    /// The value for the calls is no expression.
    Value(String),
    /// A parameter that is a field too has its other usages: Rename knows them.
    IsAField(String),
    NotUnderstood,
}

/// The name in the first part of a parameter; empty for a pattern.
pub fn bare(name: &str) -> &str {
    let name = name.trim_end_matches('?').trim_end();
    let is_of_it = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    let start = name.trim_end_matches(is_of_it).len();
    &name[start..]
}

impl Parameter {
    fn is_rest(&self) -> bool {
        self.cells[NAME].starts_with("...")
    }

    /// A new parameter that a caller may have too and give on.
    pub fn goes_through(&self) -> bool {
        let has_a_name = !bare(&self.cells[NAME]).is_empty();
        self.from.is_none() && has_a_name && !self.is_rest() && !self.is_this()
    }

    pub fn may_be_left_out(&self) -> bool {
        self.is_rest() || self.cells[NAME].ends_with('?') || !self.cells[DEFAULT].is_empty()
    }

    /// `this: T` is no parameter that a call gives.
    fn is_this(&self) -> bool {
        self.cells[NAME] == "this"
    }
}

pub fn written(cells: &Cells) -> String {
    let [name, of, default] = cells;
    let of = if of.is_empty() {
        String::new()
    } else {
        format!(": {of}")
    };
    let default = match default.is_empty() {
        true => String::new(),
        false => format!(" = {default}"),
    };
    format!("{name}{of}{default}")
}

fn cells_of(code: &Code, parameter: Id) -> Cells {
    let syntax = &code.syntax;
    let own = syntax.range(parameter);
    let text = |role| {
        let part = syntax.child(parameter, role);
        part.map_or_else(String::new, |part| code.of(part).to_owned())
    };
    let before = syntax.children(parameter).iter().copied();
    let before = before.filter(|id| !matches!(syntax.role(*id), Role::Type | Role::Value));
    let end = before.map(|id| syntax.range(id).end).max();
    let name = code.text[own.start..end.unwrap_or(own.end)].to_owned();
    [name, text(Role::Type), text(Role::Value)]
}

fn parameters_of(code: &Code, node: Id) -> Vec<Id> {
    let parameters = code.syntax.child(node, Role::Parameters);
    let items = parameters.map(|of| code.syntax.all(of, Role::Item));
    items.map_or_else(Vec::new, Iterator::collect)
}

/// The member of a class that a function is: the method, or the field whose value it is.
fn member_of(code: &Code, node: Id) -> Option<Id> {
    let syntax = &code.syntax;
    let is_a_member = |id: &Id| {
        let around = syntax
            .parent(*id)
            .filter(|list| syntax.kind(*list) == Kind::Members);
        let class = around.and_then(|list| syntax.parent(list));
        class.is_some_and(|class| syntax.kind(class) == Kind::Class)
    };
    syntax.from(node).take(3).find(is_a_member)
}

fn visibility_of(code: &Code, node: Id) -> Option<(Id, Option<Id>)> {
    let syntax = &code.syntax;
    let member = member_of(code, node)?;
    let key = syntax.child(member, Role::Key)?;
    let mut words = syntax.all(member, Role::Modifier);
    let word = words.find(|word| VISIBILITY.contains(&code.of(*word)));
    // `#a` is private by its name.
    (code.is_typed && !code.of(key).starts_with('#')).then_some((member, word))
}

/// The signature that a function has.
pub fn signature_of(code: &Code, function: &Function) -> Signature {
    let node = function.node;
    let of =
        |(_, word): (Id, Option<Id>)| word.map_or_else(String::new, |id| code.of(id).to_owned());
    let returns = code.syntax.child(node, Role::Returns);
    let parameters = parameters_of(code, node).into_iter().enumerate();
    let parameters = parameters.map(|(at, id)| Parameter {
        from: Some(at),
        cells: cells_of(code, id),
        value: String::new(),
    });
    Signature {
        name: (!function.is_a_constructor).then(|| code.of(function.declared.name).to_owned()),
        visibility: visibility_of(code, node).map(of),
        returns: returns.map_or_else(String::new, |id| code.of(id).to_owned()),
        parameters: parameters.collect(),
    }
}

/// The change that a person made in the text by hand: which parameter is which one of before is seen by its name, or by its
/// type and its place between the others when it got another one.
pub fn followed(before: Signature, mut after: Signature) -> Change {
    let old = &before.parameters;
    for parameter in &mut after.parameters {
        let own = &parameter.cells[NAME];
        let name = bare(own);
        let is_it = |it: &Parameter| match name.is_empty() {
            true => it.cells[NAME] == *own,
            false => bare(&it.cells[NAME]) == name,
        };
        parameter.from = old.iter().position(is_it);
    }
    let places: Vec<Option<usize>> = after.parameters.iter().map(|it| it.from).collect();
    let mut at = 0;
    while at < places.len() {
        let end = places[at..].iter().position(Option::is_some);
        let end = end.map_or(places.len(), |count| at + count);
        // The ones of before between the same neighbours.
        let first = at
            .checked_sub(1)
            .map_or(0, |at| places[at].map_or(0, |it| it + 1));
        let behind = places.get(end).copied().flatten().unwrap_or(old.len());
        let mut gone = (first..behind).filter(|it| !places.contains(&Some(*it)));
        let mut next = gone.next();
        for parameter in &mut after.parameters[at..end] {
            let is_of_its_type = |from: &usize| old[*from].cells[TYPE] == parameter.cells[TYPE];
            if next.as_ref().is_some_and(is_of_its_type) {
                parameter.from = next;
                next = gone.next();
            }
        }
        at = end + 1;
    }
    Change { before, after }
}

/// What a person wants of a signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub before: Signature,
    pub after: Signature,
}

/// Whether a text is what it should be in a small text of its own.
fn reads(code: &Code, text: &str, is_right: impl Fn(&Code) -> bool) -> bool {
    let language = if code.is_typed {
        "typescript"
    } else {
        "javascript"
    };
    let read = Code::read(language, text.into());
    read.is_some_and(|read| {
        let root = read.syntax.root();
        let is_one = read.syntax.children(root).len() == 1;
        is_one && read.syntax.is_whole(root) && is_right(&read)
    })
}

impl Change {
    pub fn is_none(&self) -> bool {
        self.before == self.after
    }

    /// Whether a call may have to give something else. A parameter that may be left out at the end asks for nothing.
    pub fn is_for_the_calls(&self) -> bool {
        let (before, after) = (&self.before.parameters, &self.after.parameters);
        let is_as_before = |(at, parameter): (usize, &Parameter)| match parameter.from {
            Some(from) => from == at,
            None => at >= before.len() && parameter.value.is_empty() && parameter.may_be_left_out(),
        };
        after.len() < before.len() || !after.iter().enumerate().all(is_as_before)
    }

    pub fn check(&self, code: &Code) -> Result<(), Fault> {
        let after = &self.after;
        let is_good = |name: &str| is_a_name(name) && !is_reserved(name);
        let is_new = after.name != self.before.name;
        if is_new && !after.name.as_deref().is_some_and(is_good) {
            return Err(Fault::Name);
        }
        let mut names = HashSet::new();
        for (at, parameter) in after.parameters.iter().enumerate() {
            let name = &parameter.cells[NAME];
            if name.is_empty() {
                return Err(Fault::NoName(at + 1));
            }
            let word = bare(name);
            if !word.is_empty() && !names.insert(word) {
                return Err(Fault::Twice(word.to_owned()));
            }
            if parameter.is_rest() && at + 1 < after.parameters.len() {
                return Err(Fault::RestIsNotLast);
            }
            let old = parameter
                .from
                .and_then(|from| self.before.parameters.get(from));
            if let Some(old) = old {
                let old = &old.cells[NAME];
                let first = old.split_whitespace().next().unwrap_or_default();
                if OF_A_FIELD.contains(&first) && first != old.as_str() && bare(old) != word {
                    return Err(Fault::IsAField(bare(old).to_owned()));
                }
            }
        }
        self.check_the_values(code)?;
        // In a constructor, whose parameters may be fields.
        let all = after.parameters.iter().map(|it| written(&it.cells));
        let all: Vec<String> = all.collect();
        let has_as_many = |code: &Code| {
            let syntax = &code.syntax;
            let mut inside = syntax.inside(syntax.root());
            let method = inside.find(|id| syntax.kind(*id) == Kind::Method);
            method.is_some_and(|method| parameters_of(code, method).len() == all.len())
        };
        let list = format!("class A {{ constructor({}) {{}} }}", all.join(", "));
        let returns = format!("function f(): {} {{}}", after.returns);
        let is_a_function = |_: &Code| true;
        let is_read = reads(code, &list, has_as_many)
            && (after.returns.is_empty() || reads(code, &returns, is_a_function));
        is_read.then_some(()).ok_or(Fault::NotUnderstood)
    }

    /// What the calls give for the new parameters is one expression each, or nothing.
    pub fn check_the_values(&self, code: &Code) -> Result<(), Fault> {
        let is_a_value = |code: &Code| {
            let syntax = &code.syntax;
            let mut calls = syntax.inside(syntax.root());
            let call = calls.find(|id| syntax.kind(*id) == Kind::Call);
            call.is_some_and(|call| syntax.all(call, Role::Argument).count() == 1)
        };
        let mut values = self.after.parameters.iter().map(|it| &it.value);
        let wrong = values
            .find(|value| !value.is_empty() && !reads(code, &format!("f({value});"), is_a_value));
        wrong.map_or(Ok(()), |value| Err(Fault::Value(value.clone())))
    }

    /// A caller that gets the new parameters too, before the ones that may be left out: its change, and the names there.
    pub fn through(&self, code: &Code, function: &Function) -> (Self, Vec<String>) {
        let before = signature_of(code, function);
        let (mut new, mut names) = (Vec::new(), Vec::new());
        for parameter in self.after.parameters.iter().filter(|it| it.goes_through()) {
            let [name, of, default] = &parameter.cells;
            let own = code.free_name(bare(name), function.node);
            let mark = if code.is_typed && name.ends_with('?') {
                "?"
            } else {
                ""
            };
            let of = if code.is_typed {
                of.clone()
            } else {
                String::new()
            };
            new.push(Parameter {
                from: None,
                cells: [format!("{own}{mark}"), of, default.clone()],
                value: parameter.value.clone(),
            });
            names.push(own);
        }
        let has_to_be_given = !new.iter().all(Parameter::may_be_left_out);
        let stands_behind =
            |it: &Parameter| it.is_rest() || has_to_be_given && it.may_be_left_out();
        let mut after = before.clone();
        let at = after.parameters.iter().position(stands_behind);
        let at = at.unwrap_or(after.parameters.len());
        after.parameters.splice(at..at, new);
        (Self { before, after }, names)
    }

    /// The arguments of a call that gave `given`; `None`: it is not known what it should give. `names`: the ones of the new
    /// parameters in the function around the call, when that one gives them on.
    pub fn arguments(&self, given: &[String], names: Option<&[String]>) -> Option<Vec<String>> {
        let mut names = names.unwrap_or_default().iter();
        let before = self.before.parameters.iter().filter(|it| !it.is_this());
        let before: Vec<&Parameter> = before.collect();
        let has_a_rest = before.last().is_some_and(|last| last.is_rest());
        let mut left_out = before.iter().skip(given.len());
        if given.len() > before.len() && !has_a_rest || !left_out.all(|it| it.may_be_left_out()) {
            return None;
        }
        let mut new: Vec<Option<String>> = Vec::new();
        for parameter in self.after.parameters.iter().filter(|it| !it.is_this()) {
            let own = before
                .iter()
                .position(|it| it.from == parameter.from && it.from.is_some());
            if let Some(at) = own.filter(|at| before[*at].is_rest()) {
                new.extend(given.iter().skip(at).cloned().map(Some));
                continue;
            }
            let said = match parameter.goes_through() {
                true => names.next(),
                false => own.and_then(|at| given.get(at)),
            };
            let said = said.cloned();
            let value = Some(&parameter.value).filter(|value| !value.is_empty());
            let said = said.or_else(|| value.cloned());
            if said.is_none() && !parameter.may_be_left_out() {
                return None;
            }
            new.push(said);
        }
        while new.last().is_some_and(Option::is_none) {
            new.pop();
        }
        let undefined = || "undefined".to_owned();
        Some(
            new.into_iter()
                .map(|it| it.unwrap_or_else(undefined))
                .collect(),
        )
    }

    /// The parts of a parameter of another function that stands for this one: what changed, and its own rest.
    fn cells(&self, code: &Code, node: Id, own: Option<Id>, wanted: &Parameter) -> Cells {
        let from = wanted
            .from
            .and_then(|from| self.before.parameters.get(from));
        let mut cells = match own.zip(from) {
            Some((own, before)) => {
                let mut cells = cells_of(code, own);
                for (at, cell) in cells.iter_mut().enumerate() {
                    if *cell == before.cells[at] {
                        cell.clone_from(&wanted.cells[at]);
                    }
                }
                cells
            }
            None => wanted.cells.clone(),
        };
        // Only a function with a body says a default.
        let has_a_body = code.syntax.child(node, Role::Body).is_some();
        if !has_a_body && !cells[DEFAULT].is_empty() {
            cells[DEFAULT].clear();
            if !cells[NAME].ends_with('?') {
                cells[NAME].push('?');
            }
        }
        cells
    }

    /// The parameters that a function gets, each with the node of the one it was. A function that takes fewer than the
    /// changed one gets none behind its last.
    fn list(&self, code: &Code, node: Id) -> Vec<(Option<Id>, Cells)> {
        let own = parameters_of(code, node);
        let mut list = Vec::new();
        for wanted in &self.after.parameters {
            let place = wanted.from.map(|from| own.get(from).copied());
            if place == Some(None) {
                break;
            }
            let place = place.flatten();
            list.push((place, self.cells(code, node, place, wanted)));
        }
        list
    }

    /// The new names of the parameters where a function says them; what they meet there, and the usages of the ones that
    /// go, come back.
    pub fn names(&self, code: &Code, node: Id, edited: &mut Edited) -> Vec<(Range<usize>, Met)> {
        let (syntax, names) = (&code.syntax, &code.names);
        let list = self.list(code, node);
        let own = parameters_of(code, node);
        let mut met = Vec::new();
        let kept = |id: Id| list.iter().find(|(place, _)| *place == Some(id));
        // A name that another parameter had is free again.
        let stays = |name: &str| {
            let mut own = own
                .iter()
                .filter(|id| bare(&cells_of(code, **id)[NAME]) == name);
            own.any(|id| kept(*id).is_some_and(|(_, cells)| bare(&cells[NAME]) == name))
        };
        for id in &own {
            let Some((_, cells)) = kept(*id) else {
                let inside = syntax
                    .inside(*id)
                    .filter(|id| syntax.kind(*id) == Kind::Binding);
                for of in inside.filter_map(|id| names.declared(id)) {
                    let usages = names.usages(of).iter().map(|usage| syntax.range(*usage));
                    let usages = usages.filter(|usage| !syntax.range(*id).contains(&usage.start));
                    let name = code.of(names.declaration(of).name).to_owned();
                    met.extend(usages.map(|usage| (usage, Met::IsGone(name.clone()))));
                }
                continue;
            };
            let name = syntax.child(*id, Role::Name);
            let name = name.filter(|name| syntax.kind(*name) == Kind::Binding);
            let new = bare(&cells[NAME]);
            let Some(name) = name.filter(|name| code.of(*name) != new && !new.is_empty()) else {
                continue;
            };
            let Some(of) = names.declared(name) else {
                continue;
            };
            let usages = names.usages(of);
            let places = usages.iter().chain([&name]).map(|id| syntax.range(*id));
            let places: Vec<Range<usize>> = places.collect();
            let is_free =
                own.iter().any(|id| bare(&cells_of(code, *id)[NAME]) == new) && !stays(new);
            if !is_free {
                let clashes = clashes(code, &places, new).into_iter();
                met.extend(clashes.map(|(at, clash)| (at, Met::Clash(clash, new.to_owned()))));
            }
            for usage in usages {
                let text = placed(code, *usage, None, new.to_owned());
                edited.edits.push((syntax.range(*usage), text));
            }
        }
        met
    }

    /// The head of a function. What is inside its parameters was edited before.
    pub fn head(&self, code: &Code, node: Id, edited: &mut Edited) {
        let syntax = &code.syntax;
        let Some(parameters) = syntax.child(node, Role::Parameters) else {
            return;
        };
        let (own, list) = (parameters_of(code, node), self.list(code, node));
        let returns = syntax.child(node, Role::Returns);
        let said = returns.map_or("", |id| code.of(id));
        let is_other = self.before.returns != self.after.returns
            && said == self.before.returns
            && said != self.after.returns;
        let all = syntax.range(parameters);
        let has_parentheses = code.of(parameters).starts_with('(');
        let is_kept = |(at, (place, cells)): (usize, &(Option<Id>, Cells))| {
            *place == own.get(at).copied() && place.is_some_and(|id| cells_of(code, id) == *cells)
        };
        let is_same = own.len() == list.len() && list.iter().enumerate().all(is_kept);
        if !is_same || !has_parentheses && is_other {
            let first = own.first().map(|id| syntax.range(*id).start);
            let first = first.filter(|start| code.begins_its_line(*start));
            let texts = list.iter().map(|(place, cells)| {
                let Some(id) = *place else {
                    return written(cells);
                };
                // The comments before a parameter go with it.
                let range = syntax.range(id);
                let mut before = own.iter().map(|id| syntax.range(*id).end);
                let before = before.rfind(|end| *end <= range.start).unwrap_or(all.start);
                let comments = comments(&code.text, before..range.start);
                let start = comments.first().map_or(range.start, |first| first.start);
                let comments = code.text[start..range.start].to_owned();
                let text = edited.take(code, range);
                match cells_of(code, id) == *cells {
                    true => comments + &text,
                    false => comments + &written(cells),
                }
            });
            let texts: Vec<String> = texts.collect();
            let mut text = laid(code, first, all.start, &texts);
            // Nothing may stand behind a rest, a comma neither.
            let ends_with_a_rest = list
                .last()
                .is_some_and(|(_, cells)| cells[NAME].starts_with("..."));
            if let Some(comma) = text
                .rfind(',')
                .filter(|_| ends_with_a_rest && first.is_some())
                && text[comma + 1..].trim().is_empty()
            {
                text.remove(comma);
            }
            // The ones behind the last parameter stay there.
            let end = own.last().map_or(all.start, |last| syntax.range(*last).end);
            for comment in comments(&code.text, end..all.end) {
                let comment = &code.text[comment];
                match first {
                    Some(first) => {
                        let line = format!("\n{}{comment}", code.indentation_at(first));
                        let end = text.rfind('\n').unwrap_or(text.len());
                        text.insert_str(end, &line);
                    }
                    None => {
                        text.push_str(if text.is_empty() { "" } else { " " });
                        text.push_str(comment);
                        text.push_str(if comment.starts_with("//") { "\n" } else { "" });
                    }
                }
            }
            let inside = if has_parentheses {
                all.start + 1..all.end - 1
            } else {
                all.clone()
            };
            edited.take(code, inside.clone());
            edited.edits.push(match has_parentheses {
                true => (inside, text),
                false => (inside, format!("({text})")),
            });
        }
        if is_other {
            edited
                .edits
                .push(match (returns, self.after.returns.as_str()) {
                    (Some(id), "") => (all.end..syntax.range(id).end, String::new()),
                    (Some(id), new) => (syntax.range(id), new.to_owned()),
                    (None, new) => (all.end..all.end, format!(": {new}")),
                });
        }
        self.who_sees_it(code, node, edited);
    }

    fn who_sees_it(&self, code: &Code, node: Id, edited: &mut Edited) {
        let syntax = &code.syntax;
        let Some((member, word)) = visibility_of(code, node) else {
            return;
        };
        let (Some(before), Some(after)) = (&self.before.visibility, &self.after.visibility) else {
            return;
        };
        if before == after || word.map_or("", |word| code.of(word)) != before {
            return;
        }
        let mut parts = syntax.children(member).iter();
        let first = parts.find(|id| syntax.role(**id) != Role::Decorator);
        edited.edits.push(match (word, first) {
            (Some(word), _) if after.is_empty() => {
                let own = syntax.range(word);
                let rest = &code.text[own.end..];
                let blanks = rest.len() - rest.trim_start().len();
                (own.start..own.end + blanks, String::new())
            }
            (Some(word), _) => (syntax.range(word), after.clone()),
            (None, Some(first)) => {
                let start = syntax.range(*first).start;
                (start..start, format!("{after} "))
            }
            (None, None) => return,
        });
    }
}

/// What the change meets in the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Met {
    /// A parameter that goes is said here.
    IsGone(String),
    /// The new name of a parameter is no good here.
    Clash(Clash, String),
}
