//! Change Signature in all the project (N49, NV-149, docs/decisions/0187): the dialog at the caret, and the change of the
//! function, of the ones that stand for it in other classes and of the calls.

use std::{collections::BTreeMap, ops::Range, sync::Arc};

use rust_i18n::t;
use webcyclone_core::{
    Calls,
    api::{
        commands::{Argument, Parameter as Accepted},
        documents::Documents as _,
        errors::ApiError,
        positions::Lines,
        values::{Value, ValueKind},
    },
};

use super::{
    Function,
    calls::{Edited, Says, changed, says},
    change::{Change, Fault, Met, Parameter, Signature, signature_of},
    declared_function, function_at,
};
use crate::{
    editor::{
        Editor,
        files::TO,
        refactor::{
            asked::{self, PREVIEW},
            code::Code,
            conflicts::{Conflict, clashes},
            exports::{arguments_of_a_place, parameters_of_a_place},
            form::{self, Answer, Choice, Field, Form, Line, Next, Table},
            introduce::{code_in_front, refuse},
            moving::Services,
            placed::placed,
            plan::{self, Plan},
            preview::Pending,
            removal::is_known_outside,
            symbol::Rename,
        },
        syntax::Id,
        text,
    },
    window::State,
};

/// The dialog about the function at the caret; it runs [`CHANGE_FUNCTION`].
pub const CHANGE_SIGNATURE: &str = "editor.change-signature";
/// The change itself: `path`, `line`, `character`, and the signature.
pub const CHANGE_FUNCTION: &str = "editor.change-function";

const VISIBILITY: &str = "visibility";
const RETURNS: &str = "returns";
/// Five texts for each parameter: the number of the one it was, what stands before the type, the type, the default, and
/// what the calls give for it.
const PARAMETERS: &str = "parameters";
const PARTS: usize = 5;

/// Who may see a member, as the dialog lists it: without a word everybody.
const WORDS: [&str; 4] = ["", "public", "protected", "private"];

pub fn parameters() -> Vec<Accepted> {
    let others = [
        (TO, ValueKind::Text),
        (VISIBILITY, ValueKind::Text),
        (RETURNS, ValueKind::Text),
        (PARAMETERS, ValueKind::Texts),
        (PREVIEW, ValueKind::Boolean),
    ];
    let others = others.map(|(name, kind)| Accepted {
        name: name.into(),
        kind,
        required: false,
    });
    parameters_of_a_place().into_iter().chain(others).collect()
}

fn arguments(after: &Signature, previews: bool) -> Vec<Argument> {
    let text = |name: &str, value: &str| Argument::new(name, value);
    let parameters = after.parameters.iter().flat_map(|parameter| {
        let from = parameter
            .from
            .map_or_else(String::new, |from| from.to_string());
        let [name, of, default] = parameter.cells.clone();
        [from, name, of, default, parameter.value.clone()]
    });
    let name = after.name.iter().map(|name| text(TO, name));
    let word = after.visibility.iter().map(|word| text(VISIBILITY, word));
    let others = [
        text(RETURNS, &after.returns),
        Argument::new(PARAMETERS, Value::Texts(parameters.collect())),
        Argument::new(PREVIEW, Value::Boolean(previews)),
    ];
    name.chain(word).chain(others).collect()
}

/// The signature that the arguments of the command say; what they do not say stays.
fn wanted(args: &[Argument], before: &Signature) -> Signature {
    let mut after = before.clone();
    for argument in args {
        match (argument.name.as_str(), &argument.value) {
            (TO, Value::Text(name)) if before.name.is_some() => after.name = Some(name.clone()),
            (VISIBILITY, Value::Text(word)) if before.visibility.is_some() => {
                after.visibility = Some(word.clone());
            }
            (RETURNS, Value::Text(of)) => after.returns.clone_from(of),
            (PARAMETERS, Value::Texts(parts)) => {
                let (parts, _) = parts.as_chunks::<PARTS>();
                let parts = parts
                    .iter()
                    .map(|[from, name, of, default, value]| Parameter {
                        from: from.parse().ok(),
                        cells: [name, of, default].map(Clone::clone),
                        value: value.clone(),
                    });
                after.parameters = parts.collect();
            }
            _ => {}
        }
    }
    after
}

/// A file with what is known of it.
struct File {
    text: Arc<str>,
    /// Where the function is said.
    said: Vec<Range<usize>>,
    edited: Edited,
}

impl Services {
    /// All that [`CHANGE_FUNCTION`] changes by its arguments; `None`: there is no such function any more, or nothing is
    /// another one.
    pub async fn changing_a_function(
        &self,
        calls: &Calls,
        args: &[Argument],
    ) -> Result<Option<Pending>, ApiError> {
        // The place and the name are said as the ones of a rename are.
        let mut rename = Rename::of(args);
        let path = rename.path.clone();
        let text: Arc<str> = self.documents.read(path.clone()).await?.into();
        let language = self.documents.language_of(path.clone());
        let Some(code) = Code::read(&language, text.clone()) else {
            return Ok(None);
        };
        let lines = Lines::new(&text);
        let Ok(function) = function_at(&code, lines.offset(&text, rename.position)) else {
            return Ok(None);
        };
        let before = signature_of(&code, &function);
        let after = wanted(args, &before);
        let change = Change { before, after };
        if change.is_none() || change.check(&code).is_err() {
            return Ok(None);
        }
        let mut files: BTreeMap<String, File> = BTreeMap::new();
        for (file, (text, said)) in self.said(calls, &path, &code, &function.declared).await? {
            let edited = Edited::default();
            files.insert(file, File { text, said, edited });
        }
        let mut conflicts = Vec::new();
        let own = code.syntax.range(function.declared.name);
        let old = code.of(function.declared.name).to_owned();
        let new = change.after.name.clone().filter(|new| *new != old);
        if let Some(new) = &new {
            if is_known_outside(&code, &function.declared) {
                rename.position = lines.range(&text, own).start;
                rename.new.clone_from(new);
                let renamed = self.renamed(calls, &rename).await?;
                conflicts.extend(renamed.conflicts(&self.documents));
                for (file, (text, changes)) in renamed.places() {
                    let file = files.entry(file).or_insert_with(|| File {
                        text,
                        said: Vec::new(),
                        edited: Edited::default(),
                    });
                    let changes = changes.into_iter().map(|change| (change.range, change.new));
                    file.edited.edits.extend(changes);
                }
            } else if let Some(file) = files.get_mut(&path) {
                let of = function.declared.of;
                let usages = of.map_or(&[][..], |of| code.names.usages(of));
                let mut places = vec![own.clone()];
                places.extend(usages.iter().map(|usage| code.syntax.range(*usage)));
                let clashes = clashes(&code, &places, new).into_iter();
                conflicts.extend(
                    clashes.map(|(at, clash)| Conflict::of_a_name(&path, &text, at, clash, new)),
                );
                file.edited.edits.push((own, new.clone()));
                let usages = usages.iter().map(|usage| {
                    let text = placed(&code, *usage, None, new.clone());
                    (code.syntax.range(*usage), text)
                });
                file.edited.edits.extend(usages);
            }
        }
        let mut plan = Plan::default();
        for (name, file) in files {
            let language = self.documents.language_of(name.clone());
            let read = match name == path {
                true => Some((code.clone(), Some(function.node))),
                false => Code::read(&language, file.text.clone()).map(|code| (code, None)),
            };
            let lines = Lines::new(&file.text);
            let mut says = |range: Range<usize>, what: String| {
                conflicts.push(Conflict {
                    path: name.clone(),
                    range: lines.range(&file.text, range),
                    what,
                });
            };
            let not_changed = || t!("editor.refactor.conflicts.not_changed", name = old);
            let Some((code, own)) = read else {
                for range in file.said {
                    says(range, not_changed().into_owned());
                }
                plan.add(name, file.text, changes_of(file.edited));
                continue;
            };
            let found = in_a_file(
                &change,
                &code,
                own,
                file.said,
                file.edited,
                function.is_a_constructor,
            );
            for (at, met) in found.met {
                match met {
                    Met::IsGone(name) => {
                        let what = t!("editor.refactor.conflicts.is_gone", name = name);
                        says(at, what.into_owned());
                    }
                    Met::Clash(clash, new) => {
                        let clash = Conflict::of_a_name("", &file.text, at.clone(), clash, &new);
                        says(at, clash.what);
                    }
                }
            }
            for range in found.left {
                says(range, not_changed().into_owned());
            }
            plan.add(name.clone(), file.text.clone(), changes_of(found.edited));
        }
        conflicts.sort_by_key(|conflict| {
            let start = conflict.range.start;
            (conflict.path.clone(), start.line, start.character)
        });
        Ok(Some(Pending {
            from: old,
            to: new.unwrap_or_default(),
            change: None,
            plan,
            conflicts,
        }))
    }
}

fn changes_of(edited: Edited) -> Vec<plan::Change> {
    let edits = edited.edits.into_iter();
    let edits = edits.map(|(range, new)| plan::Change::code(range, new));
    let mut changes: Vec<plan::Change> = edits.collect();
    changes.sort_by_key(|change| (change.range.start, change.range.end));
    changes
}

/// What the change does in one file.
pub(super) struct InAFile {
    pub edited: Edited,
    pub met: Vec<(Range<usize>, Met)>,
    /// The places that say the function and stay as they are.
    pub left: Vec<Range<usize>>,
}

/// `own` is the function itself in the file that declares it, `edited` has the new names of it.
pub(super) fn in_a_file(
    change: &Change,
    code: &Code,
    own: Option<Id>,
    said: Vec<Range<usize>>,
    mut edited: Edited,
    is_a_constructor: bool,
) -> InAFile {
    let (mut nodes, mut called, mut left) = (Vec::from_iter(own), Vec::new(), Vec::new());
    for range in said {
        match says(code, &range, is_a_constructor) {
            Says::Calls(found) => called.extend(found),
            Says::Nothing => {}
            Says::Declares => match declared_function(code, code.syntax.at(&range)) {
                Some(node) if !nodes.contains(&node) => nodes.push(node),
                Some(_) => {}
                None => left.push(range),
            },
            Says::Unsure => left.push(range),
        }
    }
    if !change.is_for_the_calls() {
        left.clear();
    }
    // The names first: an argument of a call and a default of a parameter have some of them inside.
    let mut met = Vec::new();
    for node in &nodes {
        met.extend(change.names(code, *node, &mut edited));
    }
    left.extend(changed(code, &called, &mut edited, |given| {
        change.arguments(given)
    }));
    for node in &nodes {
        change.head(code, *node, &mut edited);
    }
    InAFile { edited, met, left }
}

// The dialog.

fn why(fault: &Fault) -> String {
    match fault {
        Fault::Name => t!("editor.refactor.symbol.not_a_name"),
        Fault::NoName(at) => t!("editor.refactor.signature.no_name", number = at),
        Fault::Twice(name) => t!("editor.refactor.signature.twice", name = name),
        Fault::RestIsNotLast => t!("editor.refactor.signature.rest_is_last"),
        Fault::Value(value) => t!("editor.refactor.signature.no_value", value = value),
        Fault::IsAField(name) => t!("editor.refactor.signature.is_a_field", name = name),
        Fault::NotUnderstood => t!("editor.refactor.signature.not_understood"),
    }
    .into_owned()
}

/// The signature that an answer of the dialog says.
fn answered(answer: &Answer, before: &Signature, has_types: bool) -> Signature {
    let mut fields = answer.fields.iter().cloned();
    let name = before.name.as_ref().and_then(|_| fields.next());
    let returns = (has_types && before.name.is_some()).then(|| fields.next());
    let word = answer.choices.first().and_then(|at| WORDS.get(*at));
    let parameters = answer.rows.iter().map(|(from, cells)| {
        let mut cells = cells.iter().cloned();
        let mut next = || cells.next().unwrap_or_default();
        let name = next();
        let of = if has_types { next() } else { String::new() };
        Parameter {
            from: *from,
            cells: [name, of, next()],
            value: next(),
        }
    });
    Signature {
        name,
        visibility: before
            .visibility
            .as_ref()
            .and(word)
            .map(|word| (*word).to_owned()),
        returns: returns.flatten().unwrap_or_else(|| before.returns.clone()),
        parameters: parameters.collect(),
    }
}

/// The command at the caret.
pub fn ask(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((id, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let Some(tab) = editor.tab(id) else {
        return Ok(());
    };
    let (path, caret) = (tab.name.clone(), tab.edit.focus);
    match function_at(&code, caret) {
        Ok(function) => open(editor, &path, caret, code, &function),
        Err(refused) => refuse(editor, &refused),
    }
    Ok(())
}

fn open(editor: &mut Editor, path: &str, caret: usize, code: Code, function: &Function) {
    let before = signature_of(&code, function);
    let place = arguments_of_a_place(path, text::position(&code.text, caret));
    let name = code.of(function.declared.name).to_owned();
    let has_types = code.is_typed;
    let title = t!("editor.refactor.signature.title").into_owned();
    let of_it = t!("editor.refactor.signature.text", name = name).into_owned();
    let confirm = t!("editor.refactor.dialog.refactor").into_owned();
    let own = before.clone();
    let mut form = Form::new(title, of_it, confirm, move |editor, answer: &Answer| {
        let after = answered(answer, &own, has_types);
        let before = own.clone();
        let change = Change { before, after };
        change.check(&code).map_err(|fault| why(&fault))?;
        if !change.is_none() {
            let args = arguments(&change.after, answer.previews);
            asked::run(editor, CHANGE_FUNCTION, [place.clone(), args].concat());
        }
        Ok(Next::Done)
    });
    form.preview = Some(t!("editor.refactor.dialog.preview").into_owned());
    if let Some(name) = &before.name {
        let label = t!("editor.refactor.signature.name").into_owned();
        form.fields.push(Field::new(label, name));
        if has_types {
            let label = t!("editor.refactor.signature.returns").into_owned();
            form.fields.push(Field::new(label, &before.returns));
        }
    }
    if let Some(word) = &before.visibility {
        let everybody = t!("editor.refactor.signature.everybody").into_owned();
        let options = WORDS.map(|word| match word {
            "" => everybody.clone(),
            word => word.to_owned(),
        });
        form.choices.push(Choice {
            label: t!("editor.refactor.signature.visibility").into_owned(),
            options: options.to_vec(),
            chosen: WORDS.iter().position(|it| it == word).unwrap_or_default(),
        });
    }
    let of = has_types.then(|| t!("editor.refactor.signature.type").into_owned());
    let columns = [
        Some(t!("editor.refactor.signature.parameter").into_owned()),
        of,
    ];
    let columns = columns.into_iter().flatten().chain([
        t!("editor.refactor.signature.default").into_owned(),
        t!("editor.refactor.signature.value").into_owned(),
    ]);
    let rows = before.parameters.iter().map(|parameter| {
        let [name, of, default] = &parameter.cells;
        let of = has_types.then_some(of);
        let cells = [Some(name), of, Some(default), Some(&parameter.value)];
        let cells = cells.into_iter().flatten();
        Line::new(parameter.from, cells.map(String::as_str))
    });
    form.table = Some(Table {
        label: t!("editor.refactor.signature.parameters").into_owned(),
        columns: columns.collect(),
        rows: rows.collect(),
        add: t!("editor.refactor.signature.add").into_owned(),
    });
    form::open(editor, form);
}
