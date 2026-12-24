//! Where a place of the text of a tab is drawn, with what the folds hide (E35, docs/decisions/0180): its row, what stands
//! before it there; and how a program puts the caret somewhere, so that no fold hides it.

use std::ops::Range;

use rune::{Caret, TextStyle};

use super::{folding, rows::Rows};
use crate::editor::{
    Tab, text,
    view::{PAD_X, PAD_Y},
};

/// The text as cells of one width: a tab goes to the next stop, as the field draws it.
pub(in crate::editor) fn cells(part: &str, tab_size: usize) -> String {
    let mut cells = String::with_capacity(part.len());
    let mut column = 0;
    for character in part.chars() {
        let width = match character {
            '\t' => tab_size - column % tab_size,
            _ => 1,
        };
        match character {
            '\t' => cells.extend(std::iter::repeat_n(' ', width)),
            other => cells.push(other),
        }
        column += width;
    }
    cells
}

impl Tab {
    /// The rows of the text, as the folds are now.
    pub(in crate::editor) fn rows(&self) -> Rows {
        let seen = self.parts.code_view.folding.folds().seen().iter();
        let folded = seen.map(|fold| (fold.region.first, fold.region.last));
        let wraps = &self.parts.code_view.wraps;
        let wrapped = wraps.seen(self.parts.code_view.folding.folds().seen());
        Rows::new(self.lines, folded, wrapped)
    }

    /// Where a line starts: counted from the line looked at last or from a fold, whatever is nearer, so that what a fold
    /// hides is not gone through.
    pub(in crate::editor) fn start_of(&self, line: usize) -> usize {
        let text = &*self.snapshot;
        let seen = self.parts.code_view.folding.folds().seen();
        let after = seen.partition_point(|fold| fold.region.last <= line);
        if let Some(fold) = after.checked_sub(1).map(|at| &seen[at]) {
            let region = &fold.region;
            self.near.known(text, region.hidden.end, region.last, line);
        }
        if let Some(fold) = seen.get(after) {
            let region = &fold.region;
            self.near
                .known(text, region.hidden.start, region.first, line);
        }
        self.near.start_of(text, line)
    }

    /// What stands before a place in its row, as it is drawn: the placeholders of the folds in it, too.
    pub(in crate::editor) fn before_in_row(&self, at: usize) -> String {
        let text = &self.edit.text;
        let at = text.floor_char_boundary(at.min(text.len()));
        let shown = self.edit.replacements();
        let before = shown.partition_point(|(hidden, _)| hidden.end <= at);
        let start_of = |at: usize| text[..at].rfind('\n').map_or(0, |feed| feed + 1);
        let mut parts = Vec::new();
        let mut upto = at;
        for (hidden, placeholder) in shown[..before].iter().rev() {
            if hidden.end < start_of(upto) {
                break;
            }
            parts.push(&text[hidden.end..upto]);
            parts.push(placeholder);
            upto = hidden.start;
        }
        parts.push(&text[start_of(upto)..upto]);
        parts.reverse();
        cells(&parts.concat(), self.indentation.size.max(1) as usize)
    }

    /// Where a part of one line is drawn: from the left and the top of the field, as wide and as high as it is.
    pub(in crate::editor) fn box_of(&self, range: &Range<usize>, style: TextStyle) -> [f32; 4] {
        let content = &*self.snapshot;
        let start = content.floor_char_boundary(range.start.min(content.len()));
        let end = content[start..]
            .find('\n')
            .map_or(content.len(), |at| start + at)
            .min(range.end.max(start));
        let rows = self.rows();
        let line = rows.shown(text::count_line_feeds(&content.as_bytes()[..start]));
        let (part, before) = self.in_its_row(line, start);
        let left = rune::text::advance(&before, style);
        let right = match self.in_its_row(line, end) {
            (of_the_end, before) if of_the_end == part => rune::text::advance(&before, style),
            // It goes on in the next row: here is where it begins.
            _ => left + rune::text::advance("0", style),
        };
        let height = style.line_px();
        [
            PAD_X + left,
            PAD_Y + (rows.of(line) + part) as f32 * height,
            (right - left).max(0.),
            height,
        ]
    }

    /// Puts the selection of a program somewhere — the caret is `focus` — and unfolds what hides it: the field would
    /// move it to the edge of a placeholder.
    pub(in crate::editor) fn select(&mut self, anchor: usize, focus: usize) {
        self.select_each(&[Caret::selection(anchor, focus)]);
    }

    /// Puts every caret of a program, the main one first, and unfolds what hides them.
    pub(in crate::editor) fn select_each(&mut self, carets: &[Caret]) {
        let [main, others @ ..] = carets else {
            return;
        };
        if self.edit.has_replacements() {
            if *self.edit.text == *self.snapshot {
                let folding = &mut self.parts.code_view.folding;
                for caret in carets {
                    folding.reveal(caret.anchor, caret.focus, &mut self.edit);
                }
            } else {
                // The folds are the ones of the text before an edit that is no version yet: the field alone is right.
                let ends = carets.iter().flat_map(|caret| [caret.anchor, caret.focus]);
                let ends: Vec<_> = ends.map(|at| (at..at, String::new())).collect();
                folding::reveal_edits(&mut self.edit, &ends);
            }
        }
        match others {
            [] => self.edit.set_selection(main.anchor, main.focus),
            others => self.edit.set_carets(*main, others.iter().copied()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E35: a tab goes to the next stop, also behind other letters.
    #[test]
    fn e35_a_tab_is_as_wide_as_the_field_draws_it() {
        assert_eq!(cells("\ta\tb", 4), "    a   b");
        assert_eq!(cells("ab\t", 2), "ab  ");
        assert_eq!(cells("", 4), "");
    }
}
