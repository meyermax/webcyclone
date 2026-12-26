//! What the editor does with the code beside typing it (stage E, docs/decisions/0183): the imports of the names nobody
//! knows, the formatting, what a save cleans, the code it writes for the person. The providers of the languages answer
//! where they can; the rest is read from the text here.
//!
//! What asks in the background has a channel of its own ([`Said`]): the questions of the tools of the language
//! (`language::tools`) are the ones of the person, and one of them does not drop these.

pub mod aligning;
pub mod bulk;
pub mod by_an_agent;
pub mod cleanup;
mod compose;
mod controls;
pub mod generate;
pub mod go_to_test;
pub mod imports;
pub mod prepared;
pub mod prettier;
pub mod reformat_file;
pub mod saving;
pub mod tidy;

#[cfg(test)]
mod tests;

use rune::Tx;

use super::{
    Editor,
    language::ask::{Question, Questions},
};
use crate::window::State;

/// What the tasks in the background say.
pub(in crate::editor) enum Said {
    Imports(imports::Found),
    /// The next step of a document on its way ([`tidy`]).
    Tidied(tidy::Found),
    /// Of the files of a directory ([`bulk`]).
    Bulk(bulk::Found),
    /// Of the files that are cleaned up ([`cleanup`]).
    Cleanup(cleanup::Found),
    /// Of the files of a commit ([`prepared`]).
    Prepared(prepared::Found),
}

/// The questions in the background, once the window has a project.
#[derive(Default)]
pub struct Background {
    questions: Option<Questions<Said>>,
}

/// Starts a task on the threads of the core; `None` without a project.
fn ask(editor: &mut Editor, task: impl Future<Output = Said> + Send + 'static) -> Option<Question> {
    let questions = editor.parts.source.background.questions.as_mut()?;
    Some(questions.ask(|_| task))
}

/// The start of a frame: what the tasks said, what is to be asked now. Whether what is shown changed.
pub(in crate::editor) fn poll(s: &mut State, _tx: &mut Tx) -> bool {
    let editor = &mut s.editor;
    let background = &mut editor.parts.source.background;
    if background.questions.is_none()
        && let Some(link) = &editor.link
    {
        background.questions = Some(Questions::new(link.runtime.clone(), &s.bell));
    }
    let questions = background.questions.as_ref();
    let mut changed = false;
    for (id, said) in questions.map_or_else(Vec::new, Questions::drain) {
        changed |= match said {
            Said::Imports(found) => imports::heard(editor, id, found),
            Said::Tidied(found) => tidy::heard(editor, id, found),
            Said::Bulk(found) => bulk::heard(editor, id, found),
            Said::Cleanup(found) => cleanup::heard(editor, id, found),
            Said::Prepared(found) => prepared::heard(editor, id, found),
        };
    }
    changed |= imports::poll(editor);
    changed |= cleanup::poll(s);
    prepared::answer(s);
    changed
}
