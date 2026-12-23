//! The place of a jump comes into sight (RS-1, NAV-7, docs/decisions/0162). Rune scrolls to the caret after a key the
//! field took; a caret that a command moved — a file opened at a place, Back, Go to Line, the next problem — stays
//! where it was drawn, so the editor asks for the scroll itself.
//!
//! A line that is already in sight does not move; another one goes to the middle, where a person reads what is around
//! it. Sideways the text moves just far enough.
//!
//! Rune forgets the scroll of what is not drawn, and only the tab in front is: another tab that comes to the front goes
//! back to the part of its text that was seen. How high the place of the texts is, the marks of the changes at the right
//! edge need too ([`Height`], S2).

use std::{cell::Cell, rc::Rc};

use rune::{El, ScrollPos, Tx, el};

use super::{Editor, Tab, view, words};
use crate::bell::Bell;

/// How many columns after the caret are in sight too.
const COLUMNS_AFTER: f32 = 4.;

/// How high the viewport of the texts is: one for the tabs, which lie in the same place. Zero before the first text.
#[derive(Clone, Default)]
pub(super) struct Height {
    points: Rc<Cell<f32>>,
    /// The text is scrolled so far that the words in sight are others (`words`).
    moved: Rc<Cell<bool>>,
    bell: Bell,
}

impl Height {
    pub(super) fn of(bell: &Bell) -> Self {
        Self {
            points: Rc::default(),
            moved: Rc::default(),
            bell: bell.clone(),
        }
    }

    pub(super) fn points(&self) -> f32 {
        self.points.get()
    }

    /// Whether other words are in sight than at the last call.
    pub(super) fn take_moved(&self) -> bool {
        self.moved.take()
    }
}

/// Hears where the viewport of a tab, with lines `line` high, is scrolled to and how high it is.
pub(super) fn follow(tab: &Tab, height: &Height, line: f32) -> impl Fn(ScrollPos) + 'static {
    let (scroll, height) = (tab.scroll.clone(), height.clone());
    move |at: ScrollPos| {
        let before = scroll.replace(at.offset);
        if words::step(before[1], line) != words::step(at.offset[1], line) {
            height.moved.set(true);
            height.bell.ring();
        }
        let was = height.points.replace(at.viewport[1]);
        // The first text of the window: the marks at the right edge wait for the height.
        if was == 0. && at.viewport[1] > 0. {
            height.bell.ring();
        }
    }
}

/// The caret of a tab was moved by a command: the next frame shows it.
pub fn want(editor: &mut Editor, id: u64) {
    editor.wanted_in_sight = Some(id);
}

/// Asks the window to scroll to the caret of the tab in front, when a command moved it; whether it did.
pub fn tick(editor: &mut Editor, tx: &mut Tx) -> bool {
    // The frame before this one showed the last place.
    editor.brought_in_sight = None;
    let Some(id) = editor.front else {
        editor.seen = None;
        return false;
    };
    let is_another = editor.seen.replace(id) != Some(id);
    if editor
        .wanted_in_sight
        .take_if(|wanted| *wanted == id)
        .is_some()
    {
        editor.brought_in_sight = Some(id);
        editor.jumps += 1;
        tx.scroll_center_unless_visible_in_instant(view::scroll_key(id), key(editor.jumps));
        return true;
    }
    let scroll = editor.tab(id).map(|tab| tab.scroll.get());
    if let Some([x, y]) = scroll.filter(|scroll| is_another && *scroll != [0., 0.]) {
        tx.scroll_to_instant(view::scroll_key(id), x, y);
        return true;
    }
    false
}

/// The key of the place of a jump: another one for each, since Rune moves an element that stays by a spring, and the
/// scroll would stop on the way.
fn key(jump: u64) -> String {
    format!("editor-caret-place-{jump}")
}

/// The place of the caret for the scroll, in the frame that scrolls: as wide as what stands over the left edge of the
/// text — the marks of the changes and the numbers of the lines, `gutter` — and a few columns.
pub fn place(editor: &Editor, tab: &Tab, style: rune::TextStyle, gutter: f32) -> Option<El> {
    if editor.brought_in_sight != Some(tab.id) {
        return None;
    }
    let text = &tab.edit.text;
    let caret = text.floor_char_boundary(tab.edit.focus);
    let start = text[..caret].rfind('\n').map_or(0, |at| at + 1);
    let before = text[start..caret].replace('\t', &" ".repeat(tab.indentation.size as usize));
    let line = style.line_px();
    Some(
        el().key(key(editor.jumps))
            .pin(
                Some(rune::text::advance(&before, style)),
                Some(view::PAD_Y + tab.caret_line as f32 * line),
                None,
                None,
            )
            .w(gutter + view::PAD_X + COLUMNS_AFTER * rune::text::advance("0", style))
            .h(line)
            .a11y_hidden(),
    )
}
