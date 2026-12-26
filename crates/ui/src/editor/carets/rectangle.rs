//! The selection by columns with the pointer and the keys (E33): Column Selection Mode, where a drag and Shift with an
//! arrow select a rectangle, and Alt with a drag or a drag with the middle button, which do without the mode.
//!
//! The field of Rune drags as ever, from the place of the press to the pointer; at each step the rectangle between the two
//! takes the place of what it selected ([`dragged`]). Its drag has an anchor of its own, which the carets do not change.
//! The middle button never comes to the field: the element around it hears the drag, and Rune is asked what letter is
//! under the pointer ([`with_the_middle_button`]).

use rune::{
    Caret, Drag as Dragged, DragAutoScroll, El, InputPress, Key, KeyEvent, Mods, Phase,
    PointerButton, Tx,
};

use super::{
    MOST,
    columns::{Place, Step, block},
    occurrences::Carets,
};
use crate::{
    editor::{Editor, Tab, sight, splits, view::text_key},
    window::State,
};

/// What a tab remembers of its rectangle.
#[derive(Debug, Default)]
pub struct Rectangle {
    /// Column Selection Mode.
    pub is_mode: bool,
    /// The rectangle the last key or drag made: it has columns that short lines do not.
    corners: Option<Corners>,
    drag: Option<Drag>,
    middle: Option<Middle>,
}

/// The middle button while it is held.
#[derive(Clone, Copy, Debug)]
struct Middle {
    /// The byte where it went down.
    from: usize,
    /// Whether it was dragged: a hand that shakes over one letter does not.
    is_drag: bool,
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
    /// The carets before a press with Alt, which adds one to them if no drag comes of it ([`click`]).
    before: Option<Carets>,
}

/// So near to an edge of the text a drag with the middle button scrolls it.
const EDGE: f32 = 24.;

/// Ctrl+Alt+Shift, as Rune reports Control on this system.
fn is_one_more(mods: Mods) -> bool {
    let is_cmd = cfg!(target_os = "macos") && (mods.cmd || mods.logo);
    mods.ctrl && mods.alt && mods.shift && !is_cmd
}

/// A press in the text: the field takes it, and a drag from there is a rectangle.
pub fn press(tab: &mut Tab, press: &InputPress) {
    click_in(tab);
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
    // With Alt the field keeps the carets there are through the drag, and joins them with what it selects: the place of
    // the pointer would be lost in a selection it goes over. So there is one caret, and the click adds the others.
    let before = (mods == Mods::ALT).then(|| tab.edit.carets());
    if before.is_some() {
        tab.edit.set_caret(from);
    }
    tab.parts.carets.rectangle.drag = Some(Drag {
        from,
        beside,
        is_one_more,
        before,
    });
}

/// The start of a frame after a press with Alt: without a drag it adds a caret to the ones there were, or takes away the
/// one that is there. Whether the carets changed.
pub fn click(editor: &mut Editor) -> bool {
    let is_done = editor.front_mut().is_some_and(click_in);
    if is_done {
        editor.touched();
    }
    is_done
}

fn click_in(tab: &mut Tab) -> bool {
    let Some(drag) = tab.parts.carets.rectangle.drag.as_mut() else {
        return false;
    };
    let Some(mut carets) = drag.before.take() else {
        return false;
    };
    let new = Caret::caret(drag.from);
    let had = carets.len();
    if had > 1 {
        carets.retain(|caret| *caret != new);
    }
    if carets.len() == had {
        carets.insert(0, new);
    }
    if let Some((main, others)) = carets.split_first() {
        tab.edit.set_carets(*main, others.iter().copied());
    }
    true
}

/// The field moved the caret, with a press, a drag or a key: a drag that goes on selects the rectangle from the press to
/// where the field dragged the caret.
///
/// Rune does not say when a drag of its field ends: a key ends it here ([`let_go`]), and so does another press. Until
/// then nothing else moves the caret by the hand of the field.
pub fn dragged(editor: &mut Editor) {
    let Some(tab) = editor.front_mut() else {
        return;
    };
    let Some(mut drag) = tab.parts.carets.rectangle.drag.take() else {
        return;
    };
    let text = &tab.edit.text;
    let carets = tab.edit.carets();
    let Some(main) = carets.first() else {
        return;
    };
    let is_text = drag.from <= text.len() && text.is_char_boundary(drag.from);
    // The field selects from the place of the press; Shift goes on with what was selected before it.
    let (start, end) = main.range();
    if !is_text || !drag.is_one_more && !(start..=end).contains(&drag.from) {
        return;
    }
    // The field says nothing of a press with Alt alone, so this is no click: [`click`] adds no caret.
    drag.before = None;
    let tab_size = tab.indentation.size as usize;
    let anchor = Place::of(text, drag.from, tab_size);
    let head = Place::of(text, main.focus, tab_size);
    select(tab, anchor, head, &drag.beside);
    tab.parts.carets.rectangle.drag = Some(drag);
}

/// The field of a tab with the drag of the middle button (ED-63). A click with it changes nothing.
pub fn with_the_middle_button(field: El, id: u64) -> El {
    field.pointer_buttons([PointerButton::Middle]).on_drag(
        move |s: &mut State, drag: &mut Dragged, tx: &mut Tx| {
            // The drags with the main button are the ones of the field inside.
            if tx.button() != PointerButton::Middle {
                return;
            }
            let phase = drag.phase;
            if phase == Phase::Up {
                if let Some(tab) = s.editor.tab_mut(id) {
                    tab.parts.carets.rectangle.middle = None;
                }
                return;
            }
            let [x, y] = drag.window_point();
            tx.text_at_in(text_key(id), x, y, true, move |s: &mut State, hit, _| {
                if let Some(hit) = hit {
                    dragged_by_the_middle(&mut s.editor, id, hit.offset(), phase == Phase::Down);
                }
            });
        },
    )
}

/// What scrolls the text goes on at its edges while the middle button drags there, as it does by itself for the field.
pub fn scrolls_at_its_edges(tab: &Tab, viewport: El) -> El {
    if tab.parts.carets.rectangle.middle.is_none() {
        return viewport;
    }
    let speed = DragAutoScroll::DEFAULT_MAX_SPEED;
    viewport.scroll_drag_auto_scroll(DragAutoScroll::new(EDGE, speed).on_pointer_drag(true))
}

/// The middle button went down at a byte, or was dragged to it: the rectangle is between the two.
fn dragged_by_the_middle(editor: &mut Editor, id: u64, at: usize, begins: bool) {
    let Some(tab) = editor.tab_mut(id).filter(|tab| !tab.is_composing()) else {
        return;
    };
    let rectangle = &mut tab.parts.carets.rectangle;
    if begins {
        rectangle.drag = None;
        rectangle.middle = Some(Middle {
            from: at,
            is_drag: false,
        });
        return;
    }
    let text = &tab.edit.text;
    let Some(middle) = rectangle.middle.as_mut() else {
        return;
    };
    middle.is_drag |= middle.from != at;
    let from = middle.from;
    if !middle.is_drag || !text.is_char_boundary(from) {
        return;
    }
    let tab_size = tab.indentation.size as usize;
    let place = |at| Place::of(text, at, tab_size);
    let (anchor, head) = (place(from), place(at));
    select(tab, anchor, head, &Vec::new());
    splits::view::enter_tab(editor, id);
    editor.touched();
}

/// A key came: the drag is over, and what the field does with the key is no rectangle.
pub fn let_go(editor: &mut Editor) {
    if let Some(tab) = editor.front_mut() {
        click_in(tab);
        let rectangle = &mut tab.parts.carets.rectangle;
        (rectangle.drag, rectangle.middle) = (None, None);
    }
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
