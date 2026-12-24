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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{session::Session, views::FIRST_SIZE};

    /// A screen after `history` lines, `display_offset` of them back.
    fn shown(history: usize, display_offset: usize) -> Snapshot {
        let mut snapshot = Session::empty(FIRST_SIZE);
        (snapshot.history, snapshot.display_offset) = (history, display_offset);
        snapshot
    }

    fn at(offset: f32, source: ScrollSource) -> ScrollPos {
        let mut at = ScrollPos::default();
        (at.offset[1], at.source) = (offset, source);
        at
    }

    /// RUN-1: a person takes the screen to the nearest line, never beyond the last one; what moved the viewport otherwise
    /// moves nothing.
    #[test]
    fn e18_run1_only_a_person_moves_the_screen() {
        let mut history = History::default();
        let screen = shown(100, 0);
        for (offset, line) in [(0., 0), (149., 7), (151., 8), (2100., 100), (-30., 0)] {
            for source in [ScrollSource::Direct, ScrollSource::Momentum] {
                let went = history.moved(at(offset, source), 20., &screen);
                assert_eq!(went, Some(line), "{offset}");
            }
            for source in [ScrollSource::None, ScrollSource::Programmatic] {
                let went = history.moved(at(offset, source), 20., &screen);
                assert_eq!(went, None, "{offset}");
            }
        }
    }

    /// RUN-1: the viewport is sent after the screen once, and again when it stood elsewhere since; one that shows the line
    /// already is left where it is, between two lines too.
    #[test]
    fn e18_run1_the_viewport_is_sent_once() {
        let mut history = History::default();
        let (end, more, back) = (shown(100, 0), shown(110, 0), shown(110, 85));
        assert_eq!(history.behind(20., &end), None, "not laid out yet");
        history.moved(at(0., ScrollSource::None), 20., &end);
        assert_eq!(history.behind(20., &end), Some(2000.));
        assert_eq!(history.behind(20., &end), None, "it is on its way");
        assert_eq!(history.behind(20., &more), Some(2200.), "more lines");
        history.moved(at(2200., ScrollSource::Programmatic), 20., &more);
        assert_eq!(history.behind(20., &more), None, "it is there");
        history.moved(at(509., ScrollSource::Direct), 20., &more);
        assert_eq!(history.behind(20., &back), None, "between two lines");
        assert_eq!(history.behind(20., &more), Some(2200.), "to the end again");
    }
}
