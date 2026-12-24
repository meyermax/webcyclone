//! The flash of the line a jump lands on (RS-1, docs/decisions/0162): the eye finds the caret after a file opened at a
//! place, after Back and after Go to Line. The line is lit at once and goes out by the exit transition of its element
//! ([`super::view`]); the shape is the one of the prototype of the main window.

use rune::Tx;

use super::Editor;

/// How long the line stays lit, in seconds, before it goes out.
pub const LIT: f64 = 0.22;

/// The line that is lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flash {
    pub tab: u64,
    /// From zero.
    pub line: usize,
    /// When it goes out, on the clock of the window: known from the first frame that shows it.
    until: Option<f64>,
}

/// Lights the line of an offset of the text of a tab.
pub fn start(editor: &mut Editor, id: u64, at: usize) {
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let before = &tab.edit.text.as_bytes()[..at.min(tab.edit.text.len())];
    editor.flash = Some(Flash {
        tab: id,
        line: super::text::count_line_feeds(before),
        until: None,
    });
}

/// The time goes: the line goes out when it was lit long enough. Whether the view changes.
pub fn tick(editor: &mut Editor, now: f64, tx: &mut Tx) -> bool {
    let Some(flash) = &mut editor.flash else {
        return false;
    };
    match flash.until {
        None => {
            flash.until = Some(now + LIT);
            tx.wake_at(now + LIT);
            false
        }
        Some(until) if now < until => {
            tx.wake_at(until);
            false
        }
        Some(_) => {
            editor.flash = None;
            // Nothing a person did: without this it would go out in one frame.
            tx.animated();
            true
        }
    }
}
