//! Extract Method and Extract Interface of a class in the window (N47, NV-143, NV-146, docs/decisions/0187): what is
//! selected, where it goes, the types that only the server knows, then the name.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::api::{commands::Argument, errors::ApiError, values::Value};

use super::{
    asked::{self, PREVIEW, REFERENCES},
    choice::{self, List, Row},
    code::Code,
    exports::arguments_of_a_place,
    form::{self, Answer, Field, Form, Next, Tick},
    function::{self, Part, Target, Written},
    in_place::{self, Drafts, OF_A_METHOD, Words},
    interface,
    interface_usages::{EXTRACT_AN_INTERFACE, INDENT, MEMBERS, TYPES},
    introduce::{code_in_front, refuse, unit_in, with_one_of},
    rename::is_a_name,
    server_types::{self, Name, Types},
};
use crate::{
    editor::{
        Editor, edits,
        files::TO,
        find,
        syntax::{Id, Role, is_reserved},
        text,
    },
    window::State,
};

/// The command of Extract Method.
pub const METHOD: &str = "editor.extract-method";

/// The key of the check box that puts the interface where the class stood.
pub const EVERYWHERE: &str = "refactor-interface-everywhere";

/// The key of the check box of a member.
pub fn member_key(at: usize) -> String {
    format!("refactor-member-{at}")
}

/// Extract Method: asks what there is to ask, then the name is in the text.
pub fn method(s: &mut State) -> Result<(), ApiError> {
    let Some((id, code)) = code_in_front(&mut s.editor) else {
        return Ok(());
    };
    let selection = s.editor.tab(id).map(find::selected).unwrap_or_default();
    if selection.is_empty() {
        let found = super::expressions::candidates(&code, selection);
        let title = t!("editor.refactor.choice.expressions").into_owned();
        with_one_of(s, id, code, found, title, move |s, code, value| {
            let part = Part::of_a_value(&code, value);
            ask_where(&mut s.editor, id, code, part);
        });
        return Ok(());
    }
    match function::selected(&code, selection) {
        Ok(part) => ask_where(&mut s.editor, id, Arc::new(code), part),
        Err(refused) => refuse(&mut s.editor, &refused),
    }
    Ok(())
}

/// Whether what is selected, or an expression at the caret, can be a function.
pub fn is_possible(code: &Code, selection: std::ops::Range<usize>) -> bool {
    match selection.is_empty() {
        true => super::expressions::candidates(code, selection).is_ok(),
        false => function::selected(code, selection)
            .is_ok_and(|part| function::targets(code, &part).is_ok()),
    }
}

fn label(code: &Code, target: Target) -> String {
    match target {
        Target::Method(member) => {
            let class = code.syntax.class_of(member);
            match class.and_then(|class| code.name_of_what(class)) {
                Some(name) => t!("editor.refactor.choice.method_of", name = name),
                None => t!("editor.refactor.choice.method"),
            }
        }
        Target::Inside(function) => match code.name_of_what(function) {
            Some(name) => t!("editor.refactor.choice.inside", name = name),
            None => {
                let before = &code.text[..code.syntax.range(function).start];
                let line = before.matches('\n').count() + 1;
                t!("editor.refactor.choice.inside_at", line = line)
            }
        },
        Target::Module => t!("editor.refactor.choice.of_the_module"),
    }
    .into_owned()
}

fn ask_where(editor: &mut Editor, id: u64, code: Arc<Code>, part: Part) {
    let targets = match function::targets(&code, &part) {
        Ok(targets) => targets,
        Err(refused) => return refuse(editor, &refused),
    };
    if let [only] = targets[..] {
        return ask_the_types(editor, id, code, part, only);
    }
    let rows = targets.iter();
    let rows = rows.map(|target| Row::new(label(&code, *target), Vec::new()));
    let list = List {
        title: t!("editor.refactor.choice.targets").into_owned(),
        rows: rows.collect(),
        has_digits: false,
    };
    choice::ask(editor, id, list, move |s, at| {
        ask_the_types(&mut s.editor, id, code, part, targets[at]);
    });
}

fn ask_the_types(editor: &mut Editor, id: u64, code: Arc<Code>, part: Part, target: Target) {
    let untyped = function::untyped(&code, &part, target).into_iter();
    let names = untyped.map(|of| Name {
        of,
        range: code.syntax.range(code.names.declaration(of).name),
    });
    let of_it = code.clone();
    server_types::ask(editor, id, &code, names.collect(), move |editor, types| {
        name(editor, id, &of_it, &part, target, types);
    });
}

/// Everything is known but the name, which the person types where the function is and where it is called.
fn name(editor: &mut Editor, id: u64, code: &Code, part: &Part, target: Target, types: &Types) {
    let words: Words = match function::has_a_word(code, part, target) {
        true => OF_A_METHOD,
        false => &[],
    };
    let word = in_place::chosen(editor, OF_A_METHOD);
    let unit = unit_in(editor, id);
    let type_of = |of: usize| types.get(&of).cloned();
    let made = |is_documented| {
        let written = Written {
            word,
            unit: &unit,
            is_documented,
        };
        function::extracted(code, part, target, written, &type_of)
    };
    match made(false) {
        Ok(plain) => {
            let documented = made(true).ok().filter(|documented| *documented != plain);
            let drafts = Drafts { plain, documented };
            let wanted = function::name_for(code, part);
            let name = match target {
                Target::Method(member) => code.free_member(&wanted, member),
                _ => code.free_name(&wanted, code.syntax.root()),
            };
            in_place::begin(editor, id, drafts, &name, words);
        }
        Err(refused) => refuse(editor, &refused),
    }
}

/// The dialog of an interface of a class: its name and a check box for each member.
pub(super) fn interface_of(editor: &mut Editor, id: u64, code: Arc<Code>, class: Id) {
    let members = interface::members(&code, class);
    if members.is_empty() {
        return refuse(editor, &super::code::Refused::NoMembers);
    }
    let ticks = members.iter().enumerate().map(|(at, member)| Tick {
        key: member_key(at),
        label: interface::shown(&code, *member),
        is_on: true,
    });
    let mut ticks: Vec<Tick> = ticks.collect();
    // Without a name nobody says the class.
    let start = code.syntax.child(class, Role::Name);
    let start = start.map(|name| code.syntax.range(name).start);
    let place = editor.tab(id).zip(start).map(|(tab, start)| {
        let position = text::position(&code.text, start);
        arguments_of_a_place(&tab.name, position)
    });
    if place.is_some() {
        ticks.push(Tick {
            key: EVERYWHERE.to_owned(),
            label: t!("editor.refactor.interface.everywhere").into_owned(),
            is_on: false,
        });
    }
    let has_a_place = place.is_some();
    let of_it = match code.name_of_what(class) {
        Some(name) => t!("editor.refactor.interface.text", name = name),
        None => t!("editor.refactor.interface.of_a_class"),
    }
    .into_owned();
    let title = t!("editor.refactor.interface.title").into_owned();
    let confirm = t!("editor.refactor.dialog.refactor").into_owned();
    let name = interface::name_for(&code, class);
    let mut form = Form::new(title, of_it, confirm, move |editor, answer: &Answer| {
        let name = answer.fields.first().cloned().unwrap_or_default();
        if name.is_empty() {
            return Err(t!("editor.refactor.dialog.no_name").into_owned());
        }
        if !is_a_name(&name) || name.starts_with('#') || is_reserved(&name) {
            return Err(t!("editor.refactor.symbol.not_a_name").into_owned());
        }
        if code.free_name(&name, code.syntax.root()) != name {
            let error = t!("editor.refactor.conflicts.declared", name = name);
            return Err(error.into_owned());
        }
        let ticks = answer.ticks.iter().zip(&members);
        let chosen: Vec<Id> = ticks
            .filter_map(|(is_on, member)| is_on.then_some(*member))
            .collect();
        if chosen.is_empty() {
            return Err(t!("editor.refactor.interface.no_member").into_owned());
        }
        let names = interface::untyped(&code, &chosen);
        let of_it = code.clone();
        let everywhere = answer.ticks.get(members.len()) == Some(&true);
        let previews = answer.previews;
        // The project changes with it, or the person looks first: the command does it.
        let place = place.clone().filter(|_| everywhere || previews);
        server_types::ask(editor, id, &code, names, move |editor, types| {
            let unit = unit_in(editor, id);
            if let Some(place) = place {
                let shown = chosen.iter().map(|it| interface::shown(&of_it, *it));
                let types = (0..chosen.len()).map(|at| types.get(&at).cloned().unwrap_or_default());
                let args = [
                    Argument::new(TO, name.as_str()),
                    Argument::new(MEMBERS, Value::Texts(shown.collect())),
                    Argument::new(TYPES, Value::Texts(types.collect())),
                    Argument::new(INDENT, unit.as_str()),
                    Argument::new(REFERENCES, Value::Boolean(everywhere)),
                    Argument::new(PREVIEW, Value::Boolean(previews)),
                ];
                let args = place.into_iter().chain(args).collect();
                asked::run(editor, EXTRACT_AN_INTERFACE, args);
                return;
            }
            match interface::extracted(&of_it, class, &chosen, &name, &unit, types) {
                Ok(made) => {
                    let edits = made.draft.named("").edits;
                    let at = edits.first().map_or(0, |(range, _)| range.start);
                    edits::make(editor, id, &edits, Some((at, at)));
                }
                Err(refused) => refuse(editor, &refused),
            }
        });
        Ok(Next::Done)
    });
    let label = t!("editor.refactor.interface.name").into_owned();
    form.fields = vec![Field::new(label, &name)];
    form.ticks = ticks;
    form.preview = has_a_place.then(|| t!("editor.refactor.dialog.preview").into_owned());
    form::open(editor, form);
}
