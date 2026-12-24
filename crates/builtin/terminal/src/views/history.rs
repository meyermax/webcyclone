//! The bar of the scrollback (E18, RUN-1): where the screen is in what the program printed, and how much of it there is.
//!
//! It is the bar of the other windows (`ViewHost::scroll_bar`), and that one stands beside a viewport of Rune. The screen
//! of the terminal is a grid of its own that holds only the lines in sight, so the viewport has the height of the whole
//! scrollback, and the screen is held at its top wherever it is scrolled. Where the terminal is, the model says: the
//! viewport goes after it ([`History::behind`]). Only the hand of a person on the bar goes the other way
//! ([`History::moved`]).

use rune::{ScrollPos, ScrollSource};

use crate::session::Snapshot;

/// Where the viewport stands, against the model.
#[derive(Default)]
pub(super) struct History {
    /// How far the viewport is scrolled, in points, as it said last; `None`: it was not laid out yet.
    offset: Option<f32>,
    /// The line the viewport was sent to and has not come to yet: it is not sent there in every frame.
    sent: Option<usize>,
}

/// The first line on the screen, counted from the first one of the scrollback.
pub(super) fn first_line(snapshot: &Snapshot) -> usize {
    snapshot.history.saturating_sub(snapshot.display_offset)
}

/// The line that a viewport scrolled so far shows first.
fn line_at(offset: f32, line_height: f32, history: usize) -> usize {
    ((offset.max(0.) / line_height).round() as usize).min(history)
}

impl History {
    /// The viewport said where it stands. The line a person went to with the bar; `None`: it was not a person.
    pub fn moved(&mut self, at: ScrollPos, line_height: f32, shown: &Snapshot) -> Option<usize> {
        let offset = at.offset[1];
        if self.offset != Some(offset) {
            self.offset = Some(offset);
            self.sent = None;
        }
        // What the view asked itself, and a scrollback that grew or went, come from the model.
        if !matches!(at.source, ScrollSource::Direct | ScrollSource::Momentum) {
            return None;
        }
        Some(line_at(offset, line_height, shown.history))
    }

    /// How far the viewport has to be scrolled when it does not show the line that the screen does.
    pub fn behind(&mut self, line_height: f32, shown: &Snapshot) -> Option<f32> {
        let line = first_line(shown);
        let stands = line_at(self.offset?, line_height, shown.history);
        if stands == line || self.sent == Some(line) {
            return None;
        }
        self.sent = Some(line);
        Some(line as f32 * line_height)
    }
}
