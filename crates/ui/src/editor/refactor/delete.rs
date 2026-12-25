//! Safe Delete in the window (N50, NV-152, UI-63, docs/decisions/0187): the question with "Search in comments and
//! strings", and the places that use what would go. Nothing goes while something uses it, unless the person says so.

use rust_i18n::t;
use webcyclone_core::api::{
    commands::Argument, errors::ApiError, languages::Location, values::Value,
};

use super::{
    asked::{self, DO_REFACTOR, MENTIONS, run},
    code::Refused,
    deleting::{DELETE_SYMBOL, arguments},
    form::{self, Form, Next, Tick},
    introduce::{code_in_front, refuse},
    paths::last,
    preview::Pending,
    removal::declared_at,
};
use crate::{
    editor::{
        Editor,
        files::{Found, question},
        language::windows::Usages,
        text,
    },
    window::State,
};

/// Safe Delete…: of the symbol at the caret.
pub const SAFE_DELETE: &str = "editor.safe-delete";
/// The same of the file or the directory `path`; without `comments-and-strings` the person is asked first.
pub const SAFE_DELETE_FILE: &str = "editor.safe-delete-file";
/// Find Usages of the file or the directory `path`.
pub const FIND_FILE_USAGES: &str = "editor.find-file-usages";

/// The check box "Search in comments and strings".
pub const MENTIONS_ID: &str = "refactor-delete-mentions";

/// More places than this are only counted.
const MOST_LINES: usize = 100;

/// What goes.
#[derive(Clone, Debug)]
pub enum Deletes {
    Files(Vec<Found>),
    Symbol(Box<Pending>),
}

/// Something that would go, and who uses it.
#[derive(Clone, Debug)]
pub struct Used {
    pub name: String,
    pub usages: Vec<Location>,
    pub deletes: Deletes,
}

/// Safe Delete at the caret: the question, then [`DELETE_SYMBOL`].
pub fn symbol(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((id, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let Some(tab) = editor.tab(id) else {
        return Ok(());
    };
    let Some(declared) = declared_at(&code, tab.edit.focus) else {
        refuse(editor, &Refused::NothingToDelete);
        return Ok(());
    };
    let path = tab.name.clone();
    let start = code.syntax.range(declared.name).start;
    let position = text::position(&code.text, start);
    let name = code.of(declared.name).to_owned();
    ask(editor, &name, "", move |mentions| {
        (DELETE_SYMBOL, arguments(&path, position, mentions))
    });
    Ok(())
}

/// What the words call the files that go: the one by its name, several by how many there are (U10).
pub fn called(found: &[Found]) -> String {
    match found {
        [found] => last(&found.name).to_owned(),
        several => t!("editor.refactor.delete.several", count = several.len()).into_owned(),
    }
}

/// The question about files and directories.
pub(super) fn ask_about_files(editor: &mut Editor, found: &[Found]) {
    let paths: Vec<String> = found.iter().map(|found| found.name.clone()).collect();
    let detail = question::detail(editor, found);
    ask(editor, &called(found), &detail, move |mentions| {
        let mut args = asked::paths(&paths);
        args.push(Argument::new(MENTIONS, Value::Boolean(mentions)));
        (SAFE_DELETE_FILE, args)
    });
}

/// The dialog; `command` is what the answer runs.
fn ask(
    editor: &mut Editor,
    name: &str,
    detail: &str,
    command: impl Fn(bool) -> (&'static str, Vec<Argument>) + Send + Sync + 'static,
) {
    let words = t!("editor.refactor.delete.text", name = name);
    let mut form = Form::new(
        t!("editor.refactor.delete.title").into_owned(),
        format!("{words} {detail}").trim_end().to_owned(),
        t!("editor.refactor.delete.delete").into_owned(),
        move |editor, answer| {
            let mentions = answer.ticks.first().copied().unwrap_or_default();
            editor.parts.refactor.deletes_by_mentions = mentions;
            let (command, args) = command(mentions);
            run(editor, command, args);
            Ok(Next::Done)
        },
    );
    form.ticks.push(Tick {
        key: MENTIONS_ID.to_owned(),
        label: t!("editor.refactor.dialog.mentions").into_owned(),
        is_on: editor.parts.refactor.deletes_by_mentions,
    });
    form::open(editor, form);
}

fn delete(editor: &mut Editor, deletes: Deletes) {
    match deletes {
        Deletes::Files(found) => question::trash(editor, found),
        Deletes::Symbol(pending) => {
            let shared = editor.link.as_ref().and_then(|link| link.windows.shared());
            if let Some(shared) = shared {
                shared.hold(*pending);
                run(editor, DO_REFACTOR, Vec::new());
            }
        }
    }
}

/// The usages are known: without one it goes, with some the person says what happens.
pub(super) fn heard(editor: &mut Editor, used: Used) {
    if used.usages.is_empty() {
        return delete(editor, used.deletes);
    }
    let lines = used.usages.iter().take(MOST_LINES);
    let lines = lines.map(|place| format!("{}:{}", place.path, place.range.start.line + 1));
    let mut lines: Vec<String> = lines.collect();
    let more = used.usages.len().saturating_sub(MOST_LINES);
    if more > 0 {
        lines.push(t!("editor.refactor.delete.more", count = more).into_owned());
    }
    let count = used.usages.len();
    let words = match &used.deletes {
        Deletes::Files(several) if several.len() > 1 => t!(
            "editor.refactor.delete.used_several",
            chosen = several.len(),
            count = count
        ),
        _ => t!(
            "editor.refactor.delete.used",
            name = used.name,
            count = count
        ),
    };
    let mut used = Some(used);
    let mut form = Form::new(
        t!("editor.refactor.delete.usages").into_owned(),
        words.into_owned(),
        t!("editor.refactor.delete.anyway").into_owned(),
        move |editor, answer| {
            let Some(used) = used.take() else {
                return Ok(Next::Done);
            };
            if answer.previews {
                let shared = editor.link.as_ref().and_then(|link| link.windows.shared());
                if let Some(shared) = shared {
                    shared.set_usages(Usages {
                        name: used.name,
                        at: None,
                        locations: used.usages,
                    });
                }
            } else {
                delete(editor, used.deletes);
            }
            Ok(Next::Done)
        },
    );
    form.lines = lines;
    form.preview = Some(t!("editor.refactor.delete.view").into_owned());
    form::open(editor, form);
}
