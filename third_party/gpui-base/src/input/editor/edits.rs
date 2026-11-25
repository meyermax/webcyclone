// Added by The WebCyclone Authors, see third_party/README.md.
use std::ops::Range;

use gpui::{Context, Window};
use ropey::Rope;
use sum_tree::Bias;

use crate::input::{EditorMode, InputBaseState, change::Change, cursor::CursorSelection};

impl InputBaseState<EditorMode> {
    /// Replace several ranges of the text as one change: one undo step, one reparse and one
    /// [`crate::input::InputEvent::Change`].
    ///
    /// `edits` are pairs of a UTF-8 byte range of the current text and its replacement, in any
    /// order. Insertions at the same offset are made in the order given, before a replacement
    /// that starts there.
    ///
    /// The edits belong to no cursor. Every selection stays on its text, and so does the view:
    /// the first visible line keeps its place, unless it is the first line of the text. A cursor
    /// stays before text inserted at its offset, a selection does not grow at its edges, and
    /// inside a replaced range an offset keeps its distance from the start of it, in bytes.
    ///
    /// Changes nothing and returns `false` when the ranges overlap, when one of them is not a
    /// range of whole characters of the text, and while an input method composes text.
    pub fn apply_edits(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.ime_marked_range.is_some() {
            return false;
        }
        let Some(edits) = disjoint_edits(&self.text, edits) else {
            return false;
        };
        if edits.is_empty() {
            return true;
        }

        let moved = OffsetsAfter::new(&edits);
        let before: Vec<CursorSelection> = self.selections.iter().copied().collect();
        let mut after = before.clone();
        for selection in &mut after {
            // A cursor has one offset, not two edges.
            let start_bias = if selection.is_collapsed() {
                Bias::Left
            } else {
                Bias::Right
            };
            selection.start = moved.offset(selection.start, start_bias);
            selection.end = moved.offset(selection.end, Bias::Left);
            selection.column_anchor = None;
        }
        // Where the first visible line is, if there is a layout and it is scrolled.
        let scroll_y = self
            .deferred_scroll_y_f64
            .unwrap_or_else(|| self.effective_scroll_y_f64());
        let view = self.last_layout.as_ref().map(|layout| {
            let line_height = f64::from(f32::from(layout.line_height));
            let row = (-scroll_y / line_height) as usize;
            let first_line = (scroll_y < 0.).then(|| {
                let offset = self.display_map.display_row_column_to_offset(row, 0);
                (row, moved.offset(offset, Bias::Right))
            });
            (line_height, first_line)
        });

        self.with_edits_allowed(|this| {
            this.undo_manager.begin_transaction();
            this.replace_text_in_ranges(&edits, window, cx);
            for selection in &mut after {
                selection.start = this.cursor_boundary(selection.start, Bias::Left);
                selection.end = this.cursor_boundary(selection.end, Bias::Left);
            }
            this.selections.replace_all(after);
            this.selections.merge_overlapping();
            let after = this.selections.iter().copied().collect();
            this.undo_manager.record_selections(before, after);
            this.undo_manager.commit_transaction();
        });
        self.selected_word_range = None;
        self.update_preferred_column();

        if let Some((line_height, first_line)) = view {
            // Without this the next layout would bring the moved cursor into view.
            let rows = first_line.map_or(0., |(row, offset)| {
                self.display_map.offset_to_display_row(offset, false) as f64 - row as f64
            });
            self.set_scroll_y_f64(scroll_y - rows * line_height, cx);
        }
        true
    }
}

/// `edits` in the order of their offsets, without those that change nothing. `None` if they
/// cannot be made.
fn disjoint_edits(
    text: &Rope,
    mut edits: Vec<(Range<usize>, String)>,
) -> Option<Vec<(Range<usize>, String)>> {
    let is_boundary = |offset| offset <= text.len() && text.is_char_boundary(offset);
    let is_range = |range: &Range<usize>| {
        range.start <= range.end && is_boundary(range.start) && is_boundary(range.end)
    };
    if !edits.iter().all(|(range, _)| is_range(range)) {
        return None;
    }
    // Stable: insertions at one offset keep their order.
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let mut edits = join_edits(edits)?;
    edits.retain(|(range, new_text)| text.slice(range.clone()) != new_text.as_str());
    Some(edits)
}

/// Make one edit of those that start at the same offset. `None` if the edits overlap or are not
/// sorted.
fn join_edits(
    edits: impl IntoIterator<Item = (Range<usize>, String)>,
) -> Option<Vec<(Range<usize>, String)>> {
    let mut joined: Vec<(Range<usize>, String)> = Vec::new();
    for (range, new_text) in edits {
        match joined.last_mut() {
            Some((last, last_text)) if last.start == last.end && last.end == range.start => {
                last.end = range.end;
                last_text.push_str(&new_text);
            }
            Some((last, _)) if range.start < last.end => return None,
            _ => joined.push((range, new_text)),
        }
    }
    Some(joined)
}

/// Where the offsets of a text are after `edits`, which are disjoint and sorted.
struct OffsetsAfter<'a> {
    edits: &'a [(Range<usize>, String)],
    /// How far the edits before the one with the same index move the text.
    shifts: Vec<isize>,
}

impl<'a> OffsetsAfter<'a> {
    fn new(edits: &'a [(Range<usize>, String)]) -> Self {
        let mut shift = 0;
        let mut shifts = vec![shift];
        for (range, new_text) in edits {
            shift += new_text.len() as isize - range.len() as isize;
            shifts.push(shift);
        }
        Self { edits, shifts }
    }

    /// `bias` says on which side of text inserted at `offset` the result is. In replaced text
    /// the result may be inside of a character.
    fn offset(&self, offset: usize, bias: Bias) -> usize {
        let before = self.edits.partition_point(|(range, _)| {
            range.end < offset || range.end == offset && (!range.is_empty() || bias == Bias::Right)
        });
        let offset = match self.edits.get(before) {
            Some((range, new_text)) if range.start < offset => {
                range.start + (offset - range.start).min(new_text.len())
            }
            _ => offset,
        };
        offset.saturating_add_signed(self.shifts[before])
    }
}

/// The changes of a transaction, in the order of their replay, as edits of the text they are
/// replayed on, so that a batch is replayed as one. `None` if they were not a batch: then one of
/// them was made where, or behind where, the one before it was.
pub(super) fn batch_edits(changes: &[Change], undo: bool) -> Option<Vec<(Range<usize>, String)>> {
    if changes.len() < 2 {
        return None;
    }
    // A batch is made from its last edit to the first, so undo goes over the edits in their order.
    if !undo {
        let redo = |change: &Change| (change.old_range.into(), change.new_text.clone());
        return join_edits(changes.iter().rev().map(redo));
    }
    // A change was made when those before it in the text were not.
    let mut shift = 0;
    join_edits(changes.iter().map(|change| {
        let Range { start, end } = change.new_range.into();
        let range = start.saturating_add_signed(shift)..end.saturating_add_signed(shift);
        shift += change.new_range.len() as isize - change.old_range.len() as isize;
        (range, change.old_text.clone())
    }))
}
