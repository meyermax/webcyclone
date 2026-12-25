//! The question of Delete… of the window Project (RS-13, UI-23, docs/decisions/0147, 0174): the name, what goes with a
//! directory, how many open files lose changes that are not saved. Only the button Delete moves it to the Trash of the
//! system; Escape, Return, Cancel and a press outside of the card change nothing.

use rune::El;
use rust_i18n::t;

use super::{Found, deleted::Deleted, tabs, to_the_trash};
use crate::{
    dialog::{self, Words},
    editor::{Editor, News, refactor::paths::last},
    surface::{self, Face},
    window::State,
};

/// The question for the tests and the screen reader: its label is the question.
pub const QUESTION_ID: &str = "delete-question";
/// What goes where, and what is lost.
pub const DETAIL_ID: &str = "delete-detail";
/// The button that deletes.
pub const DELETE_ID: &str = "delete-confirm";
/// The button that changes nothing.
pub const KEEP_ID: &str = "delete-cancel";

/// Whether the person is asked now.
pub fn is_asked(s: &State) -> bool {
    !s.editor.deleting.is_empty()
}

fn keep(s: &mut State) {
    s.editor.deleting.clear();
    s.editor.groups.keeps_what_was_made();
}

/// The person said Delete.
fn delete(editor: &mut Editor) {
    let found = std::mem::take(&mut editor.deleting);
    trash(editor, found);
}

/// To the Trash on a thread of the core, one after another, then the tabs close ([`News::Trashed`]).
pub(in crate::editor) fn trash(editor: &Editor, all: Vec<Found>) {
    let Some(link) = &editor.link else {
        return;
    };
    let (paths, send) = (link.paths.clone(), link.send.clone());
    link.runtime.spawn(Box::pin(async move {
        let mut went = Vec::new();
        for found in all {
            let kept = Deleted::read(&found);
            let trashed = to_the_trash(paths.clone(), &found).await;
            went.extend(trashed.is_ok().then_some(kept));
            let name = found.name;
            let _ = send.try_send(News::Trashed { name, trashed });
        }
        let _ = send.try_send(News::Deleted(went));
    }));
}

fn title(all: &[Found]) -> String {
    let title = match all {
        [found] if found.is_directory => {
            t!("editor.delete.directory_title", name = last(&found.name))
        }
        [found] => t!("editor.delete.file_title", name = last(&found.name)),
        several => t!("editor.delete.several_title", count = several.len()),
    };
    title.into_owned()
}

/// More names than these are only counted.
const MOST_NAMES: usize = 8;

/// What goes where, and what is lost.
pub(in crate::editor) fn detail(editor: &Editor, all: &[Found]) -> String {
    let detail = match all {
        [found] if found.is_directory => t!("editor.delete.directory_detail"),
        [_] => t!("editor.delete.file_detail"),
        several => {
            let shown = several.iter().take(MOST_NAMES);
            let shown: Vec<&str> = shown.map(|found| last(&found.name)).collect();
            let mut names = shown.join(", ");
            if several.len() > MOST_NAMES {
                let more = t!("editor.delete.more", count = several.len() - MOST_NAMES);
                names = format!("{names} {more}");
            }
            t!("editor.delete.several_detail", names = names)
        }
    };
    let unsaved = all
        .iter()
        .map(|found| tabs::unsaved_in(editor, &found.name));
    match unsaved.sum::<usize>() {
        0 => detail.into_owned(),
        1 => format!("{detail} {}", t!("editor.delete.unsaved_one")),
        count => format!(
            "{detail} {}",
            t!("editor.delete.unsaved_many", count = count)
        ),
    }
}

pub(crate) fn overlay(s: &State) -> Option<El> {
    let found = &s.editor.deleting;
    if found.is_empty() {
        return None;
    }
    let look = &s.look;
    let (title, detail) = (title(found), detail(&s.editor, found));
    let words = Words {
        key: "delete-dialog",
        title_key: QUESTION_ID,
        title: &title,
        detail_key: DETAIL_ID,
        detail: &detail,
        is_private: false,
    };
    let cancel = t!("editor.delete.cancel").into_owned();
    let confirm = t!("editor.delete.delete").into_owned();
    let pressed = rune::TxHandler::new(|s: &mut State, _tx: &mut rune::Tx| delete(&mut s.editor));
    let buttons = [
        dialog::button(look, KEEP_ID, cancel, false, |s, _| keep(s)),
        surface::button(DELETE_ID, confirm, Face::Danger, look, pressed).no_press_on_return(),
    ];
    let card = dialog::card(look, words, keep, buttons);
    let card = dialog::return_closes(card, keep);
    Some(dialog::layer("delete-layer", look, card))
}
