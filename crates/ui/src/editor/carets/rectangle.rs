//! The selection by columns with the pointer and the keys (E33): Column Selection Mode, where a drag and Shift with an
//! arrow select a rectangle, and Alt with a drag, which does without the mode.
//!
//! The field of Rune drags as ever, from the place of the press to the pointer; at the start of the frame the rectangle
//! between the two takes the place of what it selected ([`follow`]). Its drag has an anchor of its own, which the carets do
//! not change.

use rune::{InputPress, Key, KeyEvent, Mods, Tx};

use super::{
    MOST,
    columns::{Place, Step, block},
    occurrences::Carets,
};
use crate::editor::{Editor, Tab, sight};

/// What a tab remembers of its rectangle.
#[derive(Debug, Default)]
pub struct Rectangle {
    /// Column Selection Mode.
    pub is_mode: bool,
    /// The rectangle the last key or drag made: it has columns that short lines do not.
    corners: Option<Corners>,
    drag: Option<Drag>,
}

#[derive(Debug)]
struct Corners {
    anchor: Place,
    head: Place,
    /// The carets as the field has them; any others mean that something else came in between.
    left: Carets,
}

/// A drag that goes on.
#[derive(Debug)]
struct Drag {
    /// The byte of the press.
    from: usize,
    /// The carets that stay beside the rectangle: Ctrl+Alt+Shift makes one more.
    beside: Carets,
    is_one_more: bool,
    /// The carets as [`follow`] left them.
    left: Carets,
}

/// Ctrl+Alt+Shift, as Rune reports Control on this system.
fn is_one_more(mods: Mods) -> bool {
    let is_cmd = cfg!(target_os = "macos") && (mods.cmd || mods.logo);
    mods.ctrl && mods.alt && mods.shift && !is_cmd
}

/// A press in the text: the field takes it, and a drag from there is a rectangle.
pub fn press(tab: &mut Tab, press: &InputPress) {
    let is_one_more = is_one_more(press.mods());
    let rectangle = &mut tab.parts.carets.rectangle;
    rectangle.drag = None;
    let mods = press.mods();
    let is_drag = is_one_more || mods == Mods::ALT || rectangle.is_mode && mods == Mods::NONE;
    // A double click selects words, and the drag goes on by words.
    if !is_drag || press.clicks() != 1 || press.touch() {
        return;
    }
    let Some(from) = press.offset() else {
        return;
    };
    let beside = match is_one_more {
        true => tab.edit.carets(),
        false => Vec::new(),
    };
    rectangle.drag = Some(Drag {
        from,
        beside,
        is_one_more,
        left: Vec::new(),
    });
}

/// The start of a frame while the pointer is down: the rectangle from the press to where the field dragged the caret.
/// Whether the carets changed.
pub fn follow(editor: &mut Editor, tx: &Tx) -> bool {
    let Some(tab) = editor.front_mut() else {
        return false;
    };
    let Some(mut drag) = tab.parts.carets.rectangle.drag.take() else {
        return false;
    };
    let carets = tab.edit.carets();
    let is_text = drag.from <= tab.edit.text.len() && tab.edit.text.is_char_boundary(drag.from);
    let head = carets.first().map_or(0, |caret| caret.focus);
    // A press alone is the field's: it put the caret there, or one more.
    let is_moved = head != drag.from || drag.is_one_more || !drag.left.is_empty();
    let changes = is_text && is_moved && carets != drag.left;
    if changes {
        let tab_size = tab.indentation.size as usize;
        let text = &tab.edit.text;
        let anchor = Place::of(text, drag.from, tab_size);
        let head = Place::of(text, head, tab_size);
        let beside = std::mem::take(&mut drag.beside);
        select(tab, anchor, head, &beside);
        drag.beside = beside;
        drag.left = tab.edit.carets();
    }
    if tx.pressing() {
        tab.parts.carets.rectangle.drag = Some(drag);
    }
    if changes {
        editor.touched();
    }
    changes
}

/// Selects the rectangle, and keeps the carets beside it.
fn select(tab: &mut Tab, anchor: Place, head: Place, beside: &Carets) {
    let tab_size = tab.indentation.size as usize;
    let is_mode = tab.parts.carets.rectangle.is_mode;
    let carets = block(&tab.edit.text, anchor, head, tab_size, is_mode);
    if let Some((main, others)) = carets.split_first() {
        let others = others.iter().chain(beside).copied().take(MOST - 1);
        tab.edit.set_carets(*main, others);
    }
    tab.parts.carets.rectangle.corners = Some(Corners {
        anchor,
        head,
        left: tab.edit.carets(),
    });
}

/// The corners of the rectangle that is selected now; of the main selection when it is no rectangle.
fn corners(tab: &Tab) -> Option<(Place, Place)> {
    let carets = tab.edit.carets();
    let known = tab.parts.carets.rectangle.corners.as_ref();
    if let Some(corners) = known.filter(|corners| corners.left == carets) {
        return Some((corners.anchor, corners.head));
    }
    let main = carets.first()?;
    let place = |offset| Place::of(&tab.edit.text, offset, tab.indentation.size as usize);
    Some((place(main.anchor), place(main.focus)))
}

/// Column Selection Mode goes on or off. What is selected is a rectangle then, or the text from its first corner to the
/// other one.
pub fn turn(editor: &mut Editor) -> bool {
    let Some(tab) = editor.front_mut().filter(|tab| !tab.is_composing()) else {
        return false;
    };
    let rectangle = &mut tab.parts.carets.rectangle;
    rectangle.is_mode = !rectangle.is_mode;
    let is_mode = rectangle.is_mode;
    let is_selected = tab.edit.has_any_selection() || tab.edit.has_extra_carets();
    if let Some((anchor, head)) = corners(tab).filter(|_| is_selected) {
        if is_mode {
            select(tab, anchor, head, &Vec::new());
        } else {
            let tab_size = tab.indentation.size as usize;
            let text = &tab.edit.text;
            let (anchor, head) = (anchor.offset(text, tab_size), head.offset(text, tab_size));
            tab.edit.set_selection(anchor, head);
        }
    }
    editor.touched();
    true
}

/// Shift with an arrow in the mode moves the corner of the rectangle at the caret. Whether the key was taken.
pub fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    let step = match event.key {
        Key::Left => Step::Left,
        Key::Right => Step::Right,
        Key::Up => Step::Up,
        Key::Down => Step::Down,
        _ => return false,
    };
    let Some(tab) = editor.front_mut().filter(|tab| !tab.is_composing()) else {
        return false;
    };
    if event.mods != Mods::SHIFT || !tab.parts.carets.rectangle.is_mode {
        return false;
    }
    let Some((anchor, head)) = corners(tab) else {
        return false;
    };
    let head = head.moved(&tab.edit.text, step);
    select(tab, anchor, head, &Vec::new());
    let id = tab.id;
    sight::want(editor, id);
    editor.touched();
    true
}
