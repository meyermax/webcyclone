//! The program behind a setting, started once to see what it is (G56, GT-205, docs/decisions/0199): its version and where it
//! is stand under the field, or why it does not work. An empty field shows the program that is found by itself. The button
//! Test looks again: the program may have been installed meanwhile.
//!
//! What starts it is behind the windows ([`crate::program::Program::test_program`]): the window knows no program by itself.

use std::collections::HashMap;

use async_channel::Receiver;
use rune::{El, TextStyle, Tx, text};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::Look;

use super::{Open, SettingRow, commit, fields::text_of};
use crate::{projects::welcome, surface::Face, window::State};

/// What a program says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub version: String,
    /// A path, or the name it is found by in `PATH`.
    pub path: String,
}

/// The program, or why there is none.
pub type Answer = Result<Found, String>;
/// Where the program behind the windows says it.
pub type Say = Box<dyn FnOnce(Answer) + Send>;

/// The settings whose programs are tested.
const TESTED: &[&str] = &["git.path"];

const SMALL: TextStyle = TextStyle::new(12., 400.);

/// The key of the button of a setting, and of what is said of its program.
pub fn test_key(setting: &str) -> String {
    format!("setting-test-{setting}")
}
pub fn said_key(setting: &str) -> String {
    format!("setting-program-{setting}")
}

struct Test {
    /// The value that is tested.
    path: String,
    said: Receiver<Answer>,
    answer: Option<Answer>,
}

/// The programs that were started since the window opened, by the setting.
#[derive(Default)]
pub(super) struct Tests(HashMap<String, Test>);

/// What the person sees in the field.
fn path_of(open: &Open, row: &SettingRow) -> String {
    let field = open.fields.get(&row.key);
    field.map_or_else(|| text_of(&row.value), |field| field.text.clone())
}

fn is_tested(row: &SettingRow) -> bool {
    TESTED.contains(&row.key.as_str())
}

/// Starts the program of a setting. Whether this build knows one.
fn start(s: &mut State, setting: &str) -> bool {
    let (Some(program), Some(open)) = (s.program.clone(), &mut s.settings_window.open) else {
        return false;
    };
    let Some(row) = open.model.rows.iter().find(|row| row.key == setting) else {
        return false;
    };
    let path = path_of(open, row);
    let (sender, said) = async_channel::bounded(1);
    let bell = s.bell.clone();
    let say: Say = Box::new(move |answer| {
        if sender.try_send(answer).is_ok() {
            bell.ring();
        }
    });
    let is_known = program.test_program(setting, path.clone(), say);
    let test = Test {
        path,
        said,
        answer: None,
    };
    open.tests.0.insert(setting.to_owned(), test);
    is_known
}

/// Starts the programs of the page in sight whose settings changed, hears what they said. Whether the window changed.
pub(super) fn poll(s: &mut State) -> bool {
    if s.program.is_none() {
        return false;
    }
    let Some(open) = &mut s.settings_window.open else {
        return false;
    };
    let mut changed = false;
    for test in open.tests.0.values_mut() {
        if let Ok(answer) = test.said.try_recv() {
            test.answer = Some(answer);
            changed = true;
        }
    }
    let rows = open.settings().into_iter().filter(|row| is_tested(row));
    // Not at every key that the person types.
    let rows = rows.filter(|row| open.editing.as_ref() != Some(&row.key));
    let rows = rows.filter(|row| {
        let test = open.tests.0.get(&row.key);
        test.is_none_or(|test| test.path != path_of(open, row))
    });
    let rows: Vec<String> = rows.map(|row| row.key.clone()).collect();
    for setting in rows {
        changed |= start(s, &setting);
    }
    changed
}

/// The button Test beside the field.
pub(super) fn button(s: &State, found: &SettingRow) -> Option<El> {
    if !is_tested(found) || s.program.is_none() {
        return None;
    }
    let setting = found.key.clone();
    let title = t!("settings_window.test").into_owned();
    let button = welcome::small_button(
        s,
        &test_key(&found.key),
        title,
        Face::Plain,
        move |s: &mut State, _tx: &mut Tx| {
            commit(s, &setting);
            start(s, &setting);
        },
    );
    Some(button.description(found.name.as_str()))
}

/// What an empty field says: the program that is found by itself.
pub(super) fn found_by_itself(open: &Open, found: &SettingRow) -> Option<String> {
    let test = open.tests.0.get(&found.key)?;
    let program = test.answer.as_ref()?.as_ref().ok()?;
    let is_empty = test.path.trim().is_empty();
    is_empty.then(|| t!("settings_window.auto_detected", path = program.path).into_owned())
}

/// What is known of the program, under the field.
pub(super) fn line(open: &Open, found: &SettingRow, look: &Look) -> Option<El> {
    let test = open.tests.0.get(&found.key)?;
    let (words, color, role) = match &test.answer {
        Some(Ok(program)) => {
            let (version, path) = (&program.version, &program.path);
            let words = t!("settings_window.program", version = version, path = path);
            (words.into_owned(), look.muted(), "status")
        }
        Some(Err(why)) => (why.clone(), look.color(ColorRole::Error), "alert"),
        // The program behind the windows does not know this one.
        None if is_over(&test.said) => return None,
        None => {
            let words = t!("settings_window.program_starts").into_owned();
            (words, look.muted(), "status")
        }
    };
    let line = text(words).key(said_key(&found.key)).role(role);
    Some(line.wrap().font(SMALL).color(color))
}

/// Nobody says anything any more. An answer that is there stays for the next [`poll`]: the drawing takes none.
fn is_over(said: &Receiver<Answer>) -> bool {
    said.is_closed() && said.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-205: an answer that came between two frames is not lost by the drawing between them.
    #[test]
    fn g56_gt205_the_drawing_takes_no_answer() {
        let (says, said) = async_channel::bounded(1);
        assert!(!is_over(&said));
        says.try_send(Err("why".to_owned())).unwrap();
        drop(says);
        assert!(!is_over(&said));
        assert!(said.try_recv().is_ok());
        assert!(is_over(&said));
    }
}
