//! Move Symbol (N19, NV-150, docs/decisions/0187): what a file declares goes to another file, which is made when it is
//! not there. [`taken`] makes the two texts with the imports they need, [`importers`] corrects the files that import what
//! went. F6 where nothing of the kind is moves the file, as before.

use std::{collections::BTreeSet, ops::Range, sync::Arc};

use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::{Argument, Parameter},
        documents::Documents as _,
        errors::ApiError,
        positions::Lines,
        values::{Value, ValueKind},
    },
    line_changes::compare,
};

use self::{
    importers::{Went, followed},
    taken::{Met, Movable, Stays, applied, at_the_top, movable_at, movables, moved},
};
use super::{
    asked::{self, MOVE, PREVIEW, join, why},
    code::Code,
    conflicts::Conflict,
    copying::OPENS,
    file_names::{called_after, is_a_script},
    form::{self, Answer, Field, Form, Look, Next, Tick},
    moving::{Services, Wanted},
    paths::{Files as _, Move, directory, from_directory, last},
    plan::{Change, Plan, stale},
    preview::Pending,
};
use crate::{
    editor::{
        Editor,
        files::{self, TO},
        follow_the_front,
        plugin::PATH,
        source::imports::carried::File,
    },
    window::State,
};

pub mod importers;
pub mod taken;
#[cfg(test)]
mod tests;

/// Move…: the dialog about the declaration at the caret, or the one about the file.
pub const MOVE_SYMBOL: &str = "editor.move-symbol";
/// The move itself: `path`, `names`, `to`.
pub const MOVE_DECLARATIONS: &str = "editor.move-declarations";
const NAMES: &str = "names";

/// The check box that opens the other file, and the ones of what the file declares.
pub const OPENS_ID: &str = "refactor-open-the-other-file";

pub fn member_key(at: usize) -> String {
    format!("refactor-member-{at}")
}

pub fn parameters() -> Vec<Parameter> {
    let of = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    vec![
        of(PATH, ValueKind::Text, true),
        of(NAMES, ValueKind::Texts, true),
        of(TO, ValueKind::Text, true),
        of(PREVIEW, ValueKind::Boolean, false),
        of(OPENS, ValueKind::Boolean, false),
    ]
}

/// What is said by the arguments of [`MOVE_DECLARATIONS`].
struct Said {
    path: String,
    names: BTreeSet<String>,
    to: String,
}

impl Said {
    fn of(args: &[Argument]) -> Self {
        let mut said = Self {
            path: String::new(),
            names: BTreeSet::new(),
            to: String::new(),
        };
        for argument in args {
            match (argument.name.as_str(), &argument.value) {
                (PATH, Value::Text(path)) => said.path.clone_from(path),
                (TO, Value::Text(to)) => said.to.clone_from(to),
                (NAMES, Value::Texts(names)) => said.names.extend(names.iter().cloned()),
                _ => {}
            }
        }
        said
    }
}

fn changes(edits: Vec<(Range<usize>, String)>) -> Vec<Change> {
    let edits = edits.into_iter();
    edits.map(|(range, new)| Change::code(range, new)).collect()
}

/// What is another one between two texts, by their lines: what stays keeps its carets and its bookmarks.
fn between(before: &str, after: &str) -> Vec<(Range<usize>, String)> {
    let starts = |text: &str| {
        let ends = text.split_inclusive('\n').scan(0, |end, line| {
            *end += line.len();
            Some(*end)
        });
        std::iter::once(0).chain(ends).collect::<Vec<usize>>()
    };
    let (old, new) = (starts(before), starts(after));
    let edits = compare(before, after).into_iter().map(|group| {
        let gone = *old.get(group.old.start)?..*old.get(group.old.end)?;
        let came = *new.get(group.new.start)?..*new.get(group.new.end)?;
        Some((gone, after[came].to_owned()))
    });
    let edits: Option<Vec<_>> = edits.collect();
    let edits = edits.filter(|edits| applied(before, edits.clone()) == after);
    // The line break at the end of a text is no line of its own.
    edits.unwrap_or_else(|| vec![(0..before.len(), after.to_owned())])
}

impl Services {
    /// The changes of [`MOVE_DECLARATIONS`] by its arguments; `None`: nothing of it is declared any more.
    pub async fn moving_declarations(
        &self,
        args: &[Argument],
    ) -> Result<Option<Pending>, ApiError> {
        let Said { path, names, to } = Said::of(args);
        let is_new = !self.is_file(&to) && self.documents.text(to.clone()).is_none();
        let text: Arc<str> = self.documents.read(path.clone()).await?.into();
        let there: Arc<str> = match is_new {
            true => "".into(),
            false => self.documents.read(to.clone()).await?.into(),
        };
        let languages = [&path, &to].map(|name| self.documents.language_of(name.clone()));
        let [language, language_there] = &languages;
        let code = Code::read(language, text.clone()).ok_or_else(|| stale(&path))?;
        let own = Code::read(language_there, there.clone()).ok_or_else(|| stale(&to))?;
        let going = movables(&code).into_iter();
        let going: Vec<Movable> = going
            .filter(|movable| movable.names.iter().any(|name| names.contains(name)))
            .collect();
        if going.is_empty() {
            return Ok(None);
        }
        // `const a = 1, b = 2` goes as one.
        let names: BTreeSet<String> = going.iter().flat_map(|it| it.names.clone()).collect();
        let types = going.iter().filter(|movable| movable.is_type);
        let types: BTreeSet<String> = types.flat_map(|it| it.names.clone()).collect();
        let all = names.iter().map(String::as_str).collect::<Vec<_>>();
        let all = all.join(", ");
        let went = Went {
            names: &names,
            types: &types,
        };

        let (mut conflicts, mut others) = (Vec::new(), Plan::default());
        let mut there_now = there.to_string();
        let change = Move {
            from: path.clone(),
            to: to.clone(),
            is_directory: false,
        };
        let wanted = Wanted {
            references: true,
            mentions: false,
        };
        for document in self.moving(&change, wanted).await?.documents {
            if document.name == path {
                continue; // its own imports stay
            }
            let is_the_other = document.name == to;
            let named = document.changes.into_iter();
            let named: Vec<(Range<usize>, Option<String>)> = named
                .map(|change| (change.range, (!is_the_other).then_some(change.new)))
                .collect();
            let lines = Lines::new(&document.text);
            let mut meets = |range: Range<usize>, what: String| {
                conflicts.push(Conflict {
                    path: document.name.clone(),
                    range: lines.range(&document.text, range),
                    what,
                });
            };
            let language = self.documents.language_of(document.name.clone());
            let Some(code) = Code::read(&language, document.text.clone()) else {
                // The script of a component is not read by the refactorings.
                if names
                    .iter()
                    .any(|name| document.text.contains(name.as_str()))
                {
                    for (range, _) in named {
                        meets(range, t!("editor.refactor.conflicts.not_read").into_owned());
                    }
                }
                continue;
            };
            let followed = followed(&code, &named, &went);
            for range in followed.unsure {
                let what = t!("editor.refactor.conflicts.as_a_whole", name = all);
                meets(range, what.into_owned());
            }
            match is_the_other {
                true => there_now = applied(&there, followed.edits),
                false => others.add(document.name, document.text, changes(followed.edits)),
            }
        }

        let from = File {
            path: &path,
            language,
            text: &text,
        };
        let into = File {
            path: &to,
            language: language_there,
            text: &there_now,
        };
        let moved = moved(&from, &into, &names).map_err(|_| stale(&path))?;
        for met in moved.met {
            conflicts.push(in_the_way(&met, (&path, &code), (&to, &own)));
        }
        conflicts.sort_by_key(|conflict| {
            let start = conflict.range.start;
            (conflict.path.clone(), start.line, start.character)
        });
        let mut plan = Plan::default();
        plan.add(
            path.clone(),
            text.clone(),
            changes(between(&text, &moved.from)),
        );
        plan.add(
            to.clone(),
            there.clone(),
            changes(between(&there, &moved.to)),
        );
        plan.join(others);
        if is_new {
            plan.creates.push(to.clone());
        }
        Ok(Some(Pending {
            from: all,
            to,
            change: None,
            plan,
            conflicts,
        }))
    }
}

fn in_the_way(met: &Met, from: (&str, &Code), to: (&str, &Code)) -> Conflict {
    let ((path, code), range, what) = match met {
        Met::IsWritten(name, range) => {
            let what = t!("editor.refactor.conflicts.is_written", name = name);
            (from, range.clone(), what)
        }
        Met::Declared(name) | Met::SaysAnother(name) => {
            let what = match met {
                Met::Declared(_) => t!("editor.refactor.conflicts.declared", name = name),
                _ => t!("editor.refactor.conflicts.is_another", name = name),
            };
            let (_, code) = to;
            let place = at_the_top(code, name)
                .map(|of| code.syntax.range(code.names.declaration(of).name))
                .unwrap_or_default();
            (to, place, what)
        }
    };
    Conflict {
        path: path.to_owned(),
        range: Lines::new(&code.text).range(&code.text, range),
        what: what.into_owned(),
    }
}

// The dialog.

fn said(stays: &Stays) -> String {
    match stays {
        Stays::HasAnotherName(name) => {
            t!("editor.refactor.declarations.has_another_name", name = name)
        }
        Stays::NotUnderstood => t!("editor.refactor.declarations.not_understood"),
        Stays::IsNoModule => t!("editor.refactor.declarations.is_no_module"),
    }
    .into_owned()
}

/// The command at the caret.
pub fn ask(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    follow_the_front(editor);
    let found = editor.front().and_then(|tab| {
        let code = Code::read(&tab.language, tab.edit.text.as_str().into())?;
        let movable = movable_at(&code, tab.edit.focus)?;
        Some((tab.name.clone(), code, movable))
    });
    match found {
        Some((path, code, movable)) => open(editor, path, code, &movable),
        None => asked::run(editor, MOVE, Vec::new()),
    }
    Ok(())
}

/// The file that is offered: beside the first one, with the name of what goes, written in its way.
fn offered(path: &str, name: &str) -> String {
    let name = called_after(last(path), name);
    name.map_or_else(|| path.to_owned(), |name| join(directory(path), &name))
}

fn open(editor: &mut Editor, path: String, code: Code, movable: &Movable) {
    let all = movables(&code);
    let to = offered(&path, &movable.names[0]);
    let ticks = all.iter().enumerate().map(|(at, it)| Tick {
        key: member_key(at),
        label: format!("{} {}", it.word, it.names.join(", ")),
        is_on: it == movable,
    });
    let mut ticks: Vec<Tick> = ticks.collect();
    ticks.push(Tick {
        key: OPENS_ID.to_owned(),
        label: t!("editor.refactor.declarations.open").into_owned(),
        is_on: true,
    });
    let title = t!("editor.refactor.declarations.title").into_owned();
    let text = t!("editor.refactor.declarations.text", path = path).into_owned();
    let confirm = t!("editor.refactor.dialog.refactor").into_owned();
    let mut form = Form::new(title, text, confirm, move |editor, answer| {
        answered(editor, answer, &path, &code, &all)
    });
    form.preview = Some(t!("editor.refactor.dialog.preview").into_owned());
    let label = t!("editor.refactor.declarations.to").into_owned();
    let mut field = Field::new(label, &to);
    // The name without its end: what is typed stays a script beside the first file.
    let start = to.len() - last(&to).len();
    let end = to.rfind('.').filter(|end| *end > start);
    field.edit.set_selection(start, end.unwrap_or(to.len()));
    form.fields.push(field);
    form.ticks = ticks;
    form::open(editor, form);
}

fn answered(
    editor: &mut Editor,
    answer: &Answer,
    path: &str,
    code: &Code,
    all: &[Movable],
) -> Result<Next, String> {
    let typed = answer.fields.first().map_or("", String::as_str);
    let to = from_directory("", typed.trim_start_matches('/'))
        .ok_or_else(|| t!("editor.refactor.dialog.outside").into_owned())?;
    if !is_a_script(last(&to)) {
        return Err(t!("editor.refactor.declarations.not_a_script").into_owned());
    }
    if to == path {
        return Err(t!("editor.refactor.declarations.the_same").into_owned());
    }
    let chosen = all.iter().zip(&answer.ticks).filter(|(_, is_on)| **is_on);
    let names: BTreeSet<String> = chosen.flat_map(|(it, _)| it.names.clone()).collect();
    if names.is_empty() {
        return Err(t!("editor.refactor.declarations.nothing").into_owned());
    }
    if let Some(stays) = taken::stays(code, &names) {
        return Err(said(&stays));
    }
    let Some(link) = &editor.link else {
        return Ok(Next::Done);
    };
    let opens = answer.ticks.last().copied().unwrap_or_default();
    let args = vec![
        Argument::new(PATH, path),
        Argument::new(NAMES, Value::Texts(names.into_iter().collect())),
        Argument::new(TO, to.as_str()),
        Argument::new(PREVIEW, Value::Boolean(answer.previews)),
        Argument::new(OPENS, Value::Boolean(opens)),
    ];
    let paths = link.paths.clone();
    let language = link.calls.registry().language_of(&to);
    Ok(Next::Look(Look {
        at: Box::new(move || {
            let file = files::may_take_code(&paths, &to).map_err(|error| why(&error))?;
            let Some(file) = file else {
                return Ok(()); // it is made
            };
            let text = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
            match Code::read(&language, text.as_str().into()) {
                None => Err(said(&Stays::NotUnderstood)),
                Some(code) if taken::is_no_module(&code) => Err(said(&Stays::IsNoModule)),
                Some(_) => Ok(()),
            }
        }),
        then: Box::new(move |editor| asked::run(editor, MOVE_DECLARATIONS, args)),
    }))
}
