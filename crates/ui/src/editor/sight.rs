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

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use rune::{El, ScrollPos, Tx, el};

use super::{Editor, Tab, code_view::rows::Rows, view, words};
use crate::bell::Bell;

/// How many columns after the caret are in sight too.
const COLUMNS_AFTER: f32 = 4.;

/// How high the viewport of each text is: the groups of the splits differ. Zero before the first text of the window. The
/// lines are as high in all of them.
#[derive(Clone, Default)]
pub(super) struct Height {
    /// By the tab.
    points: Rc<RefCell<HashMap<u64, f32>>>,
    /// The last one that was heard: a tab that was not drawn yet most likely comes to the same place.
    last: Rc<Cell<f32>>,
    /// How wide they are, and the last one.
    across: Rc<RefCell<HashMap<u64, f32>>>,
    last_across: Rc<Cell<f32>>,
    /// How high a line is; zero before the first text.
    line: Rc<Cell<f32>>,
    /// The lines got another height in the last frame.
    resized: Rc<RefCell<Option<Resized>>>,
    /// The text is scrolled so far that the words in sight are others (`words`).
    moved: Rc<Cell<bool>>,
    bell: Bell,
}

impl Height {
    pub(super) fn of(bell: &Bell) -> Self {
        Self {
            points: Rc::default(),
            last: Rc::default(),
            across: Rc::default(),
            last_across: Rc::default(),
            line: Rc::default(),
            resized: Rc::default(),
            moved: Rc::default(),
            bell: bell.clone(),
        }
    }

    /// Of the text that was drawn last.
    pub(super) fn points(&self) -> f32 {
        self.last.get()
    }

    /// Of the text of a tab.
    pub(super) fn points_of(&self, tab: u64) -> f32 {
        let known = self.points.borrow().get(&tab).copied();
        known.unwrap_or_else(|| self.points())
    }

    /// How wide the viewport of the text of a tab is.
    pub(super) fn across_of(&self, tab: u64) -> f32 {
        let known = self.across.borrow().get(&tab).copied();
        known.unwrap_or_else(|| self.last_across.get())
    }

    /// The first and the last line of the rows in sight of a tab with `around` rows above and below them; `None` before the
    /// first frame.
    pub(super) fn lines_around(&self, tab: &Tab, around: usize) -> Option<(usize, usize)> {
        let (line, height) = (self.line.get(), self.points_of(tab.id));
        if line <= 0. || height <= 0. {
            return None;
        }
        let rows = tab.rows();
        let end = rows.count() - 1;
        let top = (tab.scroll.get()[1] - view::PAD_Y).max(0.) / line;
        let first = (top as usize).saturating_sub(around).min(end);
        let last = ((top + height / line).ceil() as usize + around).min(end);
        Some((rows.line_at(first).0, rows.line_at(last).0))
    }

    /// What stands at the top of the viewport of a tab that is scrolled down.
    pub(super) fn top_of(&self, tab: &Tab) -> Option<Top> {
        let (line, scroll) = (self.line.get(), tab.scroll.get()[1]);
        if line <= 0. || scroll <= view::PAD_Y {
            return None;
        }
        let rows = tab.rows();
        let row = ((scroll - view::PAD_Y) / line) as usize;
        let row = row.min(rows.count() - 1);
        Some(Top {
            at: rows.line_at(row),
            row,
        })
    }

    /// The change of the height of the lines, once.
    pub(super) fn take_resized(&self) -> Option<Resized> {
        self.resized.take()
    }

    /// The lines of a tab that is drawn are `line` high from this frame on.
    fn set_line(&self, tab: &Tab, line: f32) {
        let was = self.line.replace(line);
        let mut resized = self.resized.borrow_mut();
        if was > 0. && was != line {
            *resized = Some(Resized {
                by: line / was,
                drawn: Vec::new(),
            });
            self.bell.ring();
        }
        if let Some(resized) = &mut *resized {
            resized.drawn.push((tab.id, tab.scroll.get()));
        }
    }

    /// Whether other words are in sight than at the last call.
    pub(super) fn take_moved(&self) -> bool {
        self.moved.take()
    }
}

/// The lines got another height: by how much, and where the tabs that are drawn were scrolled to before, since Rune may put
/// them elsewhere when the text is not as high.
pub(super) struct Resized {
    by: f32,
    drawn: Vec<(u64, [f32; 2])>,
}

/// Scrolls a tab so that what was at the top stays there after the lines got another height. Sideways the letters are as
/// much wider as they are higher.
pub(super) fn resize(tab: &Tab, resized: &Resized) {
    let drawn = resized.drawn.iter().find(|(id, _)| *id == tab.id);
    let [x, y] = drawn.map_or_else(|| tab.scroll.get(), |(_, scroll)| *scroll);
    let y = match y > view::PAD_Y {
        true => view::PAD_Y + (y - view::PAD_Y) * resized.by,
        false => y,
    };
    tab.scroll.set([x * resized.by, y]);
}

/// What stood at the top of the viewport: a line with its row among the ones it wraps into, and the row it was in.
pub(super) struct Top {
    at: (usize, usize),
    row: usize,
}

/// Lines above the ones in sight were folded or unfolded, and not by a command: the ones in sight stay where they are.
/// `top` is what stood at the top before.
pub(super) fn keep(tab: &Tab, height: &Height, top: Option<Top>) -> bool {
    let Some(top) = top else {
        return false;
    };
    let (line, part) = top.at;
    let row = tab.rows().of(line) + part;
    if row == top.row {
        return false;
    }
    let [x, y] = tab.scroll.get();
    // A place of its own that is not the start: the next frame goes there (`tick`).
    let moved = (row as f32 - top.row as f32) * height.line.get();
    tab.scroll.set([x, (y + moved).max(1.)]);
    true
}

/// `above` lines that stay at the top cover the rows under them: the row `row` comes out from there. Whether the text is
/// scrolled for it.
pub(super) fn keep_clear(tab: &Tab, height: &Height, row: usize, above: usize) -> bool {
    let [x, y] = tab.scroll.get();
    let wanted = view::PAD_Y + row.saturating_sub(above) as f32 * height.line.get();
    if y <= wanted {
        return false;
    }
    tab.scroll.set([x, wanted.max(1.)]);
    true
}

/// Hears where the viewport of a tab, with lines `line` high, is scrolled to and how high it is.
pub(super) fn follow(tab: &Tab, height: &Height, line: f32) -> impl Fn(ScrollPos) + 'static {
    let (id, scroll, height) = (tab.id, tab.scroll.clone(), height.clone());
    let held = tab.parts.code_view.sticky.held.clone();
    let beside = tab.parts.beside.heard();
    height.set_line(tab, line);
    move |at: ScrollPos| {
        let before = scroll.replace(at.offset);
        if before[1] != at.offset[1] {
            beside.moved(&height.bell);
        }
        if held.differs(before[1], at.offset[1]) {
            height.bell.ring();
        }
        if words::step(before[1], line) != words::step(at.offset[1], line) {
            height.moved.set(true);
            height.bell.ring();
        }
        let [across, now] = at.viewport;
        height.last_across.set(across);
        // The lines that wrap are broken anew. The first text of the window waits to know whether it does.
        if height.across.borrow_mut().insert(id, across) != Some(across) {
            height.bell.ring();
        }
        height.last.set(now);
        let was = height.points.borrow_mut().insert(id, now);
        // The words in sight and the marks at the right edge were drawn for another height.
        if was != Some(now) {
            height.moved.set(true);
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

/// The scroll of a tab was set by its number: the window goes there. The one in front goes in [`tick`], unless a caret is on
/// its way.
pub(super) fn show(editor: &mut Editor, id: u64, tx: &mut Tx) {
    if editor.front == Some(id) {
        editor.seen = None;
        return;
    }
    if let Some([x, y]) = editor.tab(id).map(|tab| tab.scroll.get()) {
        tx.scroll_to_instant(view::scroll_key(id), x, y);
    }
}

/// The key of the place of a jump: another one for each, since Rune moves an element that stays by a spring, and the
/// scroll would stop on the way.
fn key(jump: u64) -> String {
    format!("editor-caret-place-{jump}")
}

/// The place of the caret for the scroll, in the frame that scrolls: as wide as what stands over the left edge of the
/// text — the marks of the changes and the numbers of the lines, `gutter` — and a few columns.
pub fn place(
    editor: &Editor,
    tab: &Tab,
    rows: &Rows,
    style: rune::TextStyle,
    gutter: f32,
) -> Option<El> {
    if editor.brought_in_sight != Some(tab.id) {
        return None;
    }
    let caret_line = rows.shown(tab.caret_line);
    let (part, before) = tab.in_its_row(caret_line, tab.edit.focus);
    let line = style.line_px();
    Some(
        el().key(key(editor.jumps))
            .pin(
                Some(rune::text::advance(&before, style)),
                Some(view::PAD_Y + (rows.of(caret_line) + part) as f32 * line),
                None,
                None,
            )
            .w(gutter + view::PAD_X + COLUMNS_AFTER * rune::text::advance("0", style))
            .h(line)
            .a11y_hidden(),
    )
}
