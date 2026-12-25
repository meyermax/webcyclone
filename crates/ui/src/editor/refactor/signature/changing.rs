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
    callers::{PASSES, THROUGH, places_of},
    calls::{Edited, Says, give, says},
    change::{Cells, Change, Fault, Met, Parameter, Signature, signature_of, written},
    declared_function, function_at,
};
use crate::{
    editor::{
        Editor,
        files::TO,
        refactor::{
            asked::{self, PREVIEW},
            code::{Code, Refused},
            conflicts::{Conflict, clashes},
            exports::{arguments_of_a_place, parameters_of_a_place},
            form::{self, Answer, Choice, Field, Form, Line, Next, Table, Tick},
            introduce::{code_in_front, refuse},
            moving::Services,
            placed::placed,
            plan::{self, Plan, stale},
            preview::Pending,
            removal::is_known_outside,
            symbol::Rename,
        },
        syntax::{Id, Role},
        text,
    },
    window::State,
};

/// The dialog about the function at the caret; it runs [`CHANGE_FUNCTION`].
pub const CHANGE_SIGNATURE: &str = "editor.change-signature";
/// The change itself: `path`, `line`, `character`, and the signature.
pub const CHANGE_FUNCTION: &str = "editor.change-function";
/// The calls follow a signature that the person changed in the text.
pub const UPDATE_USAGES: &str = "editor.update-usages";

/// The key of the check box that asks which callers get the new parameters too.
pub const PASSES_ID: &str = "refactor-signature-passes";

const VISIBILITY: &str = "visibility";
const RETURNS: &str = "returns";
/// Five texts for each parameter: the number of the one it was, what stands before the type, the type, the default, and
/// what the calls give for it.
const PARAMETERS: &str = "parameters";
const PARTS: usize = 5;
/// The parameters that the function had, three texts for each: it has the new ones in the text already.
const FORMER: &str = "former";

/// Who may see a member, as the dialog lists it: without a word everybody.
const WORDS: [&str; 4] = ["", "public", "protected", "private"];

pub fn parameters() -> Vec<Accepted> {
    let others = [
        (TO, ValueKind::Text),
        (VISIBILITY, ValueKind::Text),
        (RETURNS, ValueKind::Text),
        (PARAMETERS, ValueKind::Texts),
        (FORMER, ValueKind::Texts),
        (PASSES, ValueKind::Boolean),
        (THROUGH, ValueKind::Texts),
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

/// The parameters of before, when the person changed the function in the text.
fn former(args: &[Argument]) -> Option<Vec<Parameter>> {
    let mut args = args.iter();
    let cells = args.find_map(|argument| match &argument.value {
        Value::Texts(cells) if argument.name == FORMER => Some(cells),
        _ => None,
    })?;
    let (cells, _) = cells.as_chunks::<3>();
    let parameters = cells.iter().enumerate().map(|(at, cells)| Parameter {
        from: Some(at),
        cells: cells.clone(),
        value: String::new(),
    });
    Some(parameters.collect())
}

/// A function that gets another signature.
struct Of {
    path: String,
    node: Id,
    change: Change,
    is_a_constructor: bool,
    /// It is the one that the person asked about, and has the signature already.
    is_made: bool,
    /// The names of the new parameters that it gives on.
    names: Option<Vec<String>>,
}

/// A file with what is known of it.
#[derive(Default)]
struct File {
    text: Arc<str>,
    /// Where the functions are said, by their numbers.
    said: BTreeMap<usize, Vec<Range<usize>>>,
    edited: Edited,
}

/// The file of a text; what is known of it was read from the same one.
fn file_of<'a>(
    files: &'a mut BTreeMap<String, File>,
    name: &str,
    text: &Arc<str>,
) -> Result<&'a mut File, ApiError> {
    let file = files.entry(name.to_owned()).or_insert_with(|| File {
        text: text.clone(),
        ..File::default()
    });
    match file.text == *text {
        true => Ok(file),
        false => Err(stale(name)),
    }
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
        let Some((change, is_made)) = change_of(args, &code, &function) else {
            return Ok(None);
        };
        let mut files: BTreeMap<String, File> = BTreeMap::new();
        for (file, (text, said)) in self.said(calls, &path, &code, &function.declared).await? {
            file_of(&mut files, &file, &text)?.said.insert(0, said);
        }
        let mut functions = vec![Of {
            path: path.clone(),
            node: function.node,
            change: change.clone(),
            is_a_constructor: function.is_a_constructor,
            is_made,
            names: None,
        }];
        let through = places_of(args);
        if !through.is_empty() {
            let callers = self.callers(calls, &path, &code, &function, Some(&through));
            for caller in callers.await?.found {
                let (change, names) = change.through(&caller.code, &caller.function);
                let said = self.said_of(calls, &caller).await?;
                for (file, (text, said)) in said {
                    let said_there = &mut file_of(&mut files, &file, &text)?.said;
                    said_there.insert(functions.len(), said);
                }
                file_of(&mut files, &caller.path, &caller.code.text)?;
                functions.push(Of {
                    path: caller.path,
                    node: caller.function.node,
                    change,
                    is_a_constructor: caller.function.is_a_constructor,
                    is_made: false,
                    names: Some(names),
                });
            }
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
                    let file = file_of(&mut files, &file, &text)?;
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
                true => Some(code.clone()),
                false => Code::read(&language, file.text.clone()),
            };
            let mut said = file.said;
            let lines = Lines::new(&file.text);
            let mut says = |range: Range<usize>, what: String| {
                conflicts.push(Conflict {
                    path: name.clone(),
                    range: lines.range(&file.text, range),
                    what,
                });
            };
            let not_changed = || t!("editor.refactor.conflicts.not_changed", name = old);
            let Some(code) = read else {
                for range in said.into_values().flatten() {
                    says(range, not_changed().into_owned());
                }
                plan.add(name, file.text, changes_of(file.edited));
                continue;
            };
            let here = functions.iter().enumerate().map(|(at, of)| Changed {
                change: &of.change,
                own: (of.path == name && !of.is_made).then_some(of.node),
                said: said.remove(&at).unwrap_or_default(),
                is_a_constructor: of.is_a_constructor,
                names: of.names.as_deref(),
            });
            let found = in_a_file(&code, &here.collect::<Vec<_>>(), file.edited);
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
            for (at, range) in found.left {
                let of = &functions[at].change.before.name;
                let of = of.as_ref().unwrap_or(&old);
                let what = t!("editor.refactor.conflicts.not_changed", name = of);
                says(range, what.into_owned());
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

/// What the arguments of the command change of a function, and whether it has its new signature already; `None`: it is
/// another function by now, or nothing changes.
fn change_of(args: &[Argument], code: &Code, function: &Function) -> Option<(Change, bool)> {
    let now = signature_of(code, function);
    let after = wanted(args, &now);
    let Some(parameters) = former(args) else {
        let change = Change { before: now, after };
        let is_good = !change.is_none() && change.check(code).is_ok();
        return is_good.then_some((change, false));
    };
    let cells = |of: &Signature| -> Vec<Cells> {
        let parameters = of.parameters.iter();
        parameters
            .map(|parameter| parameter.cells.clone())
            .collect()
    };
    let is_as_said = cells(&now) == cells(&after) && now.name == after.name;
    let before = Signature { parameters, ..now };
    let change = Change { before, after };
    (is_as_said && change.check_the_values(code).is_ok()).then_some((change, true))
}

/// A function that gets another signature, as one file has it.
pub(super) struct Changed<'a> {
    pub change: &'a Change,
    /// The function itself, in the file that declares it and unless it has the signature already.
    pub own: Option<Id>,
    /// Where it is said.
    pub said: Vec<Range<usize>>,
    pub is_a_constructor: bool,
    /// The names of the new parameters that it gives on.
    pub names: Option<&'a [String]>,
}

/// What the change does in one file.
pub(super) struct InAFile {
    pub edited: Edited,
    pub met: Vec<(Range<usize>, Met)>,
    /// The places that say a function, by its number, and stay as they are.
    pub left: Vec<(usize, Range<usize>)>,
}

enum Job {
    Call(Id),
    Head(Id),
}

/// `edited` has the new names of the first function, the one that the person asked about.
pub(super) fn in_a_file(code: &Code, functions: &[Changed], mut edited: Edited) -> InAFile {
    let (mut heads, mut calls, mut left) = (Vec::<(usize, Id)>::new(), BTreeMap::new(), Vec::new());
    for (at, function) in functions.iter().enumerate() {
        let mut others = Vec::new();
        // One that has another signature by the function before it does not get a second one.
        let mut put = |node: Id| {
            if !heads.iter().any(|(_, own)| *own == node) {
                heads.push((at, node));
            }
        };
        function.own.into_iter().for_each(&mut put);
        for range in &function.said {
            match says(code, range, function.is_a_constructor) {
                Says::Calls(found) => calls.extend(found.into_iter().map(|call| (call, at))),
                Says::Nothing => {}
                Says::Declares => match declared_function(code, code.syntax.at(range)) {
                    Some(node) => put(node),
                    None => others.push((at, range.clone())),
                },
                Says::Unsure => others.push((at, range.clone())),
            }
        }
        if function.change.is_for_the_calls() {
            left.extend(others);
        }
    }
    // The names first: an argument of a call and a default of a parameter have some of them inside.
    let mut met = Vec::new();
    for (at, node) in &heads {
        met.extend(functions[*at].change.names(code, *node, &mut edited));
    }
    let names_at = |call: Id| {
        code.syntax.from(call).find_map(|around| {
            let own = functions.iter().enumerate();
            let mut own = own.filter(|(_, function)| function.own == Some(around));
            let (at, function) = own.next()?;
            function.names.filter(|_| heads.contains(&(at, around)))
        })
    };
    // Then what is inside of something else: a call in an argument or in a default, a function in an argument.
    let length = |id: Id| code.syntax.range(id).len();
    let of_a_head = |node: Id| {
        let parameters = code.syntax.child(node, Role::Parameters);
        parameters.map_or(0, length)
    };
    let of_calls = calls
        .iter()
        .map(|(call, at)| (length(*call), *at, Job::Call(*call)));
    let of_heads = heads
        .iter()
        .map(|(at, node)| (of_a_head(*node), *at, Job::Head(*node)));
    let mut jobs: Vec<(usize, usize, Job)> = of_calls.chain(of_heads).collect();
    jobs.sort_by_key(|(length, ..)| *length);
    for (_, at, job) in jobs {
        let change = functions[at].change;
        match job {
            Job::Call(call) => {
                let names = names_at(call);
                if !give(code, call, &mut edited, |given| {
                    change.arguments(given, names)
                }) {
                    left.push((at, code.syntax.range(call)));
                }
            }
            Job::Head(node) => change.head(code, node, &mut edited),
        }
    }
    left.sort_by_key(|(at, range)| (range.start, *at));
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
            let mut args = arguments(&change.after, answer.previews);
            let mut new = change.after.parameters.iter();
            let passes = answer.ticks == [true] && new.any(Parameter::goes_through);
            args.push(Argument::new(PASSES, Value::Boolean(passes)));
            asked::run(editor, CHANGE_FUNCTION, [place.clone(), args].concat());
        }
        Ok(Next::Done)
    });
    form.preview = Some(t!("editor.refactor.dialog.preview").into_owned());
    form.ticks.push(Tick {
        key: PASSES_ID.to_owned(),
        label: t!("editor.refactor.signature.passes").into_owned(),
        is_on: false,
    });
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

/// The calls follow what the person changed in the text of the function at the caret. The values of its new parameters are
/// asked for first.
pub fn update(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((id, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let Some(tab) = editor.tab(id) else {
        return Ok(());
    };
    let caret = tab.edit.focus;
    let place = arguments_of_a_place(&tab.name, text::position(&code.text, caret));
    let former = tab.parts.refactor.watched.former();
    let changed = former.and_then(|former| former.change(&tab.language, &code, caret));
    let Some((function, change)) = changed else {
        refuse(editor, &Refused::IsAsBefore);
        return Ok(());
    };
    let before = change.before.parameters.iter();
    let before: Vec<String> = before.flat_map(|it| it.cells.clone()).collect();
    let run = move |editor: &mut Editor, after: &Signature, previews: bool| {
        let former = Argument::new(FORMER, Value::Texts(before.clone()));
        let args = [place.clone(), arguments(after, previews), vec![former]];
        asked::run(editor, CHANGE_FUNCTION, args.concat());
    };
    let is_asked = |it: &Parameter| it.from.is_none() && !it.may_be_left_out();
    if !change.after.parameters.iter().any(is_asked) {
        run(editor, &change.after, false);
        return Ok(());
    }
    let name = code.of(function.declared.name).to_owned();
    let fields = change.after.parameters.iter().filter(|it| is_asked(it));
    let fields = fields.map(|parameter| Field::new(written(&parameter.cells), ""));
    let fields = fields.collect();
    let mut form = Form::new(
        t!("editor.refactor.signature.update").into_owned(),
        t!("editor.refactor.signature.values", name = name).into_owned(),
        t!("editor.refactor.dialog.refactor").into_owned(),
        move |editor, answer: &Answer| {
            let mut change = change.clone();
            let new = change.after.parameters.iter_mut().filter(|it| is_asked(it));
            for (parameter, value) in new.zip(&answer.fields) {
                parameter.value.clone_from(value);
            }
            change
                .check_the_values(&code)
                .map_err(|fault| why(&fault))?;
            run(editor, &change.after, answer.previews);
            Ok(Next::Done)
        },
    );
    form.fields = fields;
    form.preview = Some(t!("editor.refactor.dialog.preview").into_owned());
    form::open(editor, form);
    Ok(())
}
