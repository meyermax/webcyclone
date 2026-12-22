//! What of a text is in sight (UI-3, NAV-7, RS-2, docs/decisions/0163): a jump to a place that is not in sight brings its
//! line to the middle, and a tab that comes back to the front shows the lines it showed. Rune's field scrolls to the caret
//! when the person types and moves it; a caret the program puts and a viewport that is built again are the window's to
//! scroll.

use std::{cell::Cell, rc::Rc};

use rune::{ScrollPos, Tx};

use super::{
    Editor,
    view::{PAD_Y, scroll_key},
};
use crate::bell::Bell;

/// How high the viewport of the texts is: one for the tabs, which lie in the same place. Zero before the first text.
#[derive(Clone, Default)]
pub(super) struct Height {
    points: Rc<Cell<f32>>,
    bell: Bell,
}

impl Height {
    pub(super) fn of(bell: &Bell) -> Self {
        Self {
            points: Rc::default(),
            bell: bell.clone(),
        }
    }

    pub(super) fn points(&self) -> f32 {
        self.points.get()
    }
}

/// Where a tab is scrolled to, and what it waits for.
#[derive(Default)]
pub struct Sight {
    /// How far down the first line in sight is, in points; kept while the tab is behind another one.
    top: Rc<Cell<f32>>,
    /// The tab came to the front: its viewport is built again, at the start of the text.
    built_again: bool,
    /// The program put the caret: its line has to be in sight.
    to_the_caret: bool,
}

impl Sight {
    pub(super) fn comes_to_the_front(&mut self) {
        self.built_again = true;
    }

    pub(super) fn show_the_caret(&mut self) {
        self.to_the_caret = true;
    }

    /// Hears where the viewport of the tab is scrolled to.
    pub(super) fn follow(&self, height: &Height) -> impl Fn(ScrollPos) + 'static {
        let (top, height) = (self.top.clone(), height.clone());
        move |at: ScrollPos| {
            top.set(at.offset[1]);
            let was = height.points.replace(at.viewport[1]);
            // The first text of the window: a jump into it waits for the height.
            if was == 0. && at.viewport[1] > 0. {
                height.bell.ring();
            }
        }
    }
}

/// How far down the text has to be scrolled so that the line at `line_top`, `line` high, is in sight: as it is when the
/// line is there, otherwise with the line in the middle.
pub(super) fn top_for(line_top: f32, line: f32, top: f32, height: f32) -> f32 {
    if line_top >= top && line_top + line <= top + height {
        top
    } else {
        (line_top - (height - line) / 2.).max(0.)
    }
}

/// Scrolls the text in front where it has to be, before the frame is built; `line` is the height of a line.
pub(super) fn poll(editor: &mut Editor, line: f32, tx: &mut Tx) {
    let height = editor.height.points.get();
    let Some(tab) = editor.front.and_then(|id| editor.tab_mut(id)) else {
        return;
    };
    let sight = &mut tab.sight;
    let was = sight.top.get();
    let mut top = was;
    if sight.to_the_caret {
        if height == 0. {
            return; // the first text is not laid out yet
        }
        sight.to_the_caret = false;
        top = top_for(PAD_Y + tab.caret_line as f32 * line, line, was, height);
    }
    let built_again = std::mem::take(&mut sight.built_again);
    if top != was || built_again {
        tx.scroll_to_y(scroll_key(tab.id), top);
    }
}
