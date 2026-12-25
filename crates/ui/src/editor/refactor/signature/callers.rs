//! The functions that call a changed one, and the ones that call them (N49, NV-149, docs/decisions/0187): a new parameter
//! may go through them, so that who calls them says its value. The server knows them, also in files that are not open.

use std::collections::{BTreeMap, VecDeque};

use rust_i18n::t;
use webcyclone_core::{
    Calls,
    api::{
        code_insight::{CallDirection, Hierarchy, HierarchyCall},
        commands::Argument,
        documents::Documents as _,
        errors::ApiError,
        languages::Location,
        positions::Lines,
        text::Position,
        values::Value,
    },
};

use super::{Function, changing::CHANGE_FUNCTION, function_around, function_at};
use crate::editor::{
    Editor,
    refactor::{
        asked::{self, PREVIEW},
        code::Code,
        form::{self, Form, Next, Tick},
        moving::Services,
        removal::is_known_outside,
        symbol::Rename,
        usages::{Said, not_known},
    },
    syntax::Role,
    text,
};

/// Arguments of [`CHANGE_FUNCTION`]: the person is asked which callers get the new parameters too, and the answer, three
/// texts for each: the path of its file, the line and the character of its name.
pub const PASSES: &str = "passes";
pub const THROUGH: &str = "through";

/// More callers than these are not listed, and none that is further from the function.
const MOST: usize = 60;
const FURTHEST: usize = 5;

/// The key of the check box of a caller.
pub fn caller_key(at: usize) -> String {
    format!("refactor-caller-{at}")
}

/// The place of the name of a function.
pub type Place = (String, Position);

/// The callers that the arguments of the command name.
pub fn places_of(args: &[Argument]) -> Vec<Place> {
    let all = args.iter().filter(|argument| argument.name == THROUGH);
    let texts = all.filter_map(|argument| match &argument.value {
        Value::Texts(texts) => Some(texts.as_chunks::<3>().0),
        _ => None,
    });
    let places = texts.flatten().filter_map(|[path, line, character]| {
        let line = line.parse().ok()?;
        let character = character.parse().ok()?;
        Some((path.clone(), Position { line, character }))
    });
    places.collect()
}

/// A function that calls the changed one, or one that does.
pub struct Caller {
    pub path: String,
    pub code: Code,
    pub function: Function,
    /// Where its name is.
    position: Position,
    /// The numbers of the callers that it calls; `None`: the changed one itself.
    calls: Vec<Option<usize>>,
    distance: usize,
    /// Where it is called itself, as far as it was asked for.
    called: Vec<Location>,
}

#[derive(Default)]
pub struct Callers {
    pub found: Vec<Caller>,
    /// There are more of them.
    is_cut: bool,
}

/// A row of the dialog.
#[derive(Clone, Debug)]
struct Row {
    label: String,
    place: Place,
    calls: Vec<Option<usize>>,
}

/// What the person is asked: which of the callers get the new parameters. `args` are the ones of the command that asks.
#[derive(Clone, Debug)]
pub struct Question {
    name: String,
    args: Vec<Argument>,
    rows: Vec<Row>,
    is_cut: bool,
}

impl Callers {
    /// Each caller behind the one that it calls, by their numbers.
    fn in_order(&self) -> Vec<usize> {
        let mut order = Vec::new();
        let mut waiting = vec![None];
        while let Some(of) = waiting.pop() {
            order.extend(of);
            let first = |caller: &Caller| caller.calls.first() == Some(&of);
            let callers = (0..self.found.len()).filter(|at| first(&self.found[*at]));
            let callers: Vec<Option<usize>> = callers.map(Some).collect();
            waiting.extend(callers.into_iter().rev());
        }
        order
    }

    fn rows(&self) -> Vec<Row> {
        let order = self.in_order();
        let place_of = |at: usize| order.iter().position(|it| *it == at);
        let rows = order.iter().map(|at| {
            let caller = &self.found[*at];
            let calls = caller.calls.iter();
            Row {
                label: caller.label(),
                place: (caller.path.clone(), caller.position),
                calls: calls.map(|of| of.and_then(place_of)).collect(),
            }
        });
        rows.collect()
    }
}

impl Caller {
    /// `A.run  src/a.ts:12`, as far to the right as it is from the changed function.
    fn label(&self) -> String {
        let Self { code, function, .. } = self;
        let name = code.of(function.declared.name);
        let class = code.syntax.class_of(function.node);
        let class = class.filter(|_| function.declared.of.is_none());
        let class = class.and_then(|class| code.syntax.child(class, Role::Name));
        let class = class.map_or_else(String::new, |class| format!("{}.", code.of(class)));
        let before = "    ".repeat(self.distance);
        let line = self.position.line + 1;
        format!("{before}{class}{name}  {}:{line}", self.path)
    }
}

impl Services {
    /// What the person is asked by the arguments of [`CHANGE_FUNCTION`]; `None`: nothing calls the function that could give
    /// a parameter on, or nobody wants to be asked.
    pub async fn who_passes(
        &self,
        calls: &Calls,
        args: &[Argument],
    ) -> Result<Option<Question>, ApiError> {
        if asked::said(args, PASSES) != Some(true) {
            return Ok(None);
        }
        let Rename { path, position, .. } = Rename::of(args);
        let text = self.documents.read(path.clone()).await?;
        let language = self.documents.language_of(path.clone());
        let Some(code) = Code::read(&language, text.into()) else {
            return Ok(None);
        };
        let at = Lines::new(&code.text).offset(&code.text, position);
        let Ok(function) = function_at(&code, at) else {
            return Ok(None);
        };
        let callers = self.callers(calls, &path, &code, &function, None).await?;
        let rows = callers.rows();
        Ok((!rows.is_empty()).then(|| Question {
            name: code.of(function.declared.name).to_owned(),
            args: args.to_vec(),
            rows,
            is_cut: callers.is_cut,
        }))
    }

    /// The callers of a function, the nearest ones first. With `wanted` only these, and where they are called themselves.
    pub(super) async fn callers(
        &self,
        calls: &Calls,
        path: &str,
        code: &Code,
        function: &Function,
        wanted: Option<&[Place]>,
    ) -> Result<Callers, ApiError> {
        let own = text::position(&code.text, code.syntax.range(function.declared.name).start);
        let Some((provider, data)) = self.asked_about(calls, path, own).await? else {
            return Err(not_known(path, code.of(function.declared.name)));
        };
        let mut read: BTreeMap<String, Option<Code>> = BTreeMap::new();
        read.insert(path.to_owned(), Some(code.clone()));
        let mut callers = Callers::default();
        let mut waiting = VecDeque::from([(None, data)]);
        while let Some((of, data)) = waiting.pop_front() {
            let level = calls.hierarchy_calls(&provider, &data, CallDirection::Incoming)?;
            for HierarchyCall { item, places } in level.await? {
                let file = item.location.path;
                if let Some(of) = of {
                    let called: &mut Vec<Location> = &mut callers.found[of].called;
                    called.extend(places.iter().map(|range| Location {
                        path: file.clone(),
                        range: *range,
                    }));
                }
                if !read.contains_key(&file) {
                    let text = self.documents.read(file.clone()).await?;
                    let language = self.documents.language_of(file.clone());
                    read.insert(file.clone(), Code::read(&language, text.into()));
                }
                let (Some(Some(code)), Some(place)) = (read.get(&file), places.first()) else {
                    continue;
                };
                let lines = Lines::new(&code.text);
                let offset = |position| lines.offset(&code.text, position);
                let place = offset(place.start)..offset(place.end);
                let Some(function) = function_around(code, &place) else {
                    continue;
                };
                let position = lines
                    .range(&code.text, code.syntax.range(function.declared.name))
                    .start;
                if file == path && position == own {
                    continue; // it calls itself
                }
                let is_it = |it: &Caller| it.path == file && it.position == position;
                if let Some(known) = callers.found.iter_mut().find(|it| is_it(it)) {
                    if !known.calls.contains(&of) {
                        known.calls.push(of);
                    }
                    continue;
                }
                let is_wanted =
                    |all: &[Place]| all.iter().any(|it| (&it.0, it.1) == (&file, position));
                if !wanted.is_none_or(is_wanted) {
                    continue;
                }
                if wanted.is_none() && callers.found.len() == MOST {
                    callers.is_cut = true;
                    continue;
                }
                // The server names the function without a name that is around the call: the one that has a name is asked about
                // by itself then.
                let body = code.syntax.child(function.node, Role::Body);
                let body = body.map_or(0, |body| code.syntax.range(body).start);
                let is_named = offset(item.location.range.start) <= body;
                let code = code.clone();
                let data = match is_named {
                    true => Some(item.data),
                    false => {
                        let asked = self.asked_about(calls, &file, position).await?;
                        asked.map(|(_, data)| data)
                    }
                };
                let Some(data) = data else {
                    continue;
                };
                let distance = of.map_or(0, |of| callers.found[of].distance + 1);
                if wanted.is_some() || distance + 1 < FURTHEST {
                    waiting.push_back((Some(callers.found.len()), data));
                }
                callers.found.push(Caller {
                    path: file,
                    code,
                    function,
                    position,
                    calls: vec![of],
                    distance,
                    called: Vec::new(),
                });
            }
        }
        Ok(callers)
    }

    /// The provider that knows the function whose name is at a place, and what it asks for to say who calls it. `None`: no
    /// provider does, or the file is not open.
    async fn asked_about(
        &self,
        calls: &Calls,
        path: &str,
        position: Position,
    ) -> Result<Option<(String, String)>, ApiError> {
        let mut open = self.documents.open_documents().into_iter();
        let Some(document) = open.find(|open| open.path == path) else {
            return Ok(None);
        };
        let roots = calls.prepare_hierarchy(&document, position, Hierarchy::Calls)?;
        let answer = roots.await?;
        let root = answer.and_then(|answer| {
            let root = answer.value.into_iter().next()?;
            Some((answer.provider, root.data))
        });
        Ok(root)
    }

    /// Where a caller is said: all the places when the text or the server says them, else its calls.
    pub(super) async fn said_of(&self, calls: &Calls, caller: &Caller) -> Result<Said, ApiError> {
        let Caller {
            path,
            code,
            function,
            ..
        } = caller;
        let mut open = self.documents.open_documents().into_iter();
        if !is_known_outside(code, &function.declared) || open.any(|it| it.path == *path) {
            let said = self.said(calls, path, code, &function.declared).await;
            if said.is_ok() {
                return said;
            }
        }
        let mut said = Said::new();
        self.take_in(&mut said, caller.called.clone()).await?;
        for (_, ranges) in said.values_mut() {
            ranges.sort_by_key(|range| (range.start, range.end));
            ranges.dedup();
        }
        Ok(said)
    }
}

/// The dialog about the callers; it runs [`CHANGE_FUNCTION`] again.
pub fn ask(editor: &mut Editor, question: Question) {
    let Question {
        name,
        args,
        rows,
        is_cut,
    } = question;
    let ticks = rows.iter().enumerate().map(|(at, row)| Tick {
        key: caller_key(at),
        label: row.label.clone(),
        is_on: false,
    });
    let ticks = ticks.collect();
    let mut form = Form::new(
        t!("editor.refactor.callers.title").into_owned(),
        t!("editor.refactor.callers.text", name = name).into_owned(),
        t!("editor.refactor.dialog.refactor").into_owned(),
        move |editor, answer| {
            let through = chosen(&rows, &answer.ticks).flat_map(|row| {
                let (path, Position { line, character }) = &row.place;
                [path.clone(), line.to_string(), character.to_string()]
            });
            let through = Argument::new(THROUGH, Value::Texts(through.collect()));
            let previews = Argument::new(PREVIEW, Value::Boolean(answer.previews));
            let is_other = |it: &&Argument| ![PASSES, PREVIEW].contains(&it.name.as_str());
            let others = args.iter().filter(is_other).cloned();
            let args = others.chain([through, previews]).collect();
            asked::run(editor, CHANGE_FUNCTION, args);
            Ok(Next::Done)
        },
    );
    form.ticks = ticks;
    form.preview = Some(t!("editor.refactor.dialog.preview").into_owned());
    if is_cut {
        let line = t!("editor.refactor.callers.is_cut", count = MOST);
        form.lines = vec![line.into_owned()];
    }
    form::open(editor, form);
}

/// The rows with a tick that give a parameter to somebody: to the changed function, or to a row that does.
fn chosen<'a>(rows: &'a [Row], ticks: &[bool]) -> impl Iterator<Item = &'a Row> {
    let has_a_tick = |at: usize| ticks.get(at) == Some(&true);
    let mut is_chosen = vec![false; rows.len()];
    loop {
        let gives = |of: &Option<usize>| of.is_none_or(|of| is_chosen[of]);
        let next = (0..rows.len())
            .find(|at| !is_chosen[*at] && has_a_tick(*at) && rows[*at].calls.iter().any(gives));
        let Some(next) = next else {
            break;
        };
        is_chosen[next] = true;
    }
    let rows = rows.iter().zip(is_chosen);
    rows.filter(|(_, is_chosen)| *is_chosen).map(|(row, _)| row)
}
