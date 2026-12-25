//! Edits that are made one after another as edits of the text before all of them (docs/decisions/0183): one step of undo.

use std::ops::Range;

use crate::editor::typing::change::Edit;

/// The text after the edits, and where the new pieces are in it.
pub(super) fn made(text: &str, edits: &[Edit]) -> (String, Vec<Range<usize>>) {
    let mut after = String::with_capacity(text.len());
    let mut pieces = Vec::with_capacity(edits.len());
    let mut at = 0;
    for (range, new) in edits {
        after.push_str(&text[at..range.start]);
        pieces.push(after.len()..after.len() + new.len());
        after.push_str(new);
        at = range.end;
    }
    after.push_str(&text[at..]);
    (after, pieces)
}

/// The edits of the text before that do both: the first ones and the ones of the text after them. `None`: one of the
/// second is across the edge of a new piece.
pub(super) fn composed(first: &[Edit], second: &[Edit]) -> Option<Vec<Edit>> {
    // Where the new pieces are in the text after the first ones, and how far what is behind each of them has moved.
    let mut shift = 0_isize;
    let pieces: Vec<(Range<usize>, isize)> = first
        .iter()
        .map(|(of, text)| {
            let start = of.start.saturating_add_signed(shift);
            shift += text.len() as isize - of.len() as isize;
            (start..start + text.len(), shift)
        })
        .collect();
    let mut within = first.to_vec();
    let mut outside = Vec::new();
    // From the end: an edit in a piece does not move the ones before it.
    for (range, new) in second.iter().rev() {
        // The first piece that ends at the edit or behind its start.
        let near = pieces.partition_point(|(piece, _)| piece.end <= range.start);
        let near = match near.checked_sub(1).map(|before| &pieces[before].0) {
            // An edit right at the end of a piece is a part of it, unless the piece is empty.
            Some(piece) if piece.end == range.start && range.is_empty() && !piece.is_empty() => {
                near - 1
            }
            _ => near,
        };
        if let Some((piece, _)) = pieces.get(near)
            && piece.start < range.end.max(range.start + 1)
            && !(range.is_empty() && range.start <= piece.start)
        {
            if range.start < piece.start || piece.end < range.end {
                return None;
            }
            let inside = range.start - piece.start..range.end - piece.start;
            within[near].1.replace_range(inside, new);
            continue;
        }
        let shift = near.checked_sub(1).map_or(0, |before| pieces[before].1);
        let at = |offset: usize| offset.saturating_add_signed(-shift);
        outside.push((at(range.start)..at(range.end), new.clone()));
    }
    // What goes in at the place of a piece stands over it.
    outside.reverse();
    outside.extend(within);
    outside.sort_by_key(|(range, _)| (range.start, range.end));
    Some(outside)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N24: two steps are one: an edit in the new piece, over it, below it; one across the edge of the piece is given
    /// up.
    #[test]
    fn n24_a_paste_and_its_imports_are_one_edit() {
        let paste = [(4..6, "[piece]".to_owned())];
        let both = |second: &[Edit]| {
            let edits = composed(&paste, second)?;
            Some(made("0123456789", &edits).0)
        };
        let new = |range: Range<usize>| (range, "+".to_owned());
        assert_eq!(both(&[]).as_deref(), Some("0123[piece]6789"));
        assert_eq!(both(&[new(1..2)]).as_deref(), Some("0+23[piece]6789"));
        assert_eq!(both(&[new(4..4)]).as_deref(), Some("0123+[piece]6789"));
        assert_eq!(both(&[new(5..6)]).as_deref(), Some("0123[+iece]6789"));
        assert_eq!(both(&[new(4..11)]).as_deref(), Some("0123+6789"));
        assert_eq!(both(&[new(11..11)]).as_deref(), Some("0123[piece]+6789"));
        assert_eq!(both(&[new(11..12)]).as_deref(), Some("0123[piece]+789"));
        assert_eq!(both(&[new(13..14)]).as_deref(), Some("0123[piece]67+9"));
        let three = [new(0..0), new(7..7), new(15..15)];
        assert_eq!(both(&three).as_deref(), Some("+0123[pi+ece]6789+"));
        let two_in_the_piece = [new(5..5), new(8..8)];
        assert_eq!(
            both(&two_in_the_piece).as_deref(),
            Some("0123[+pie+ce]6789")
        );
        assert_eq!(both(&[new(3..5)]), None);
        assert_eq!(both(&[new(10..12)]), None);
    }

    /// N24: every pair of edits of a text is the same made at once and one after another, also around a deletion.
    #[test]
    fn n24_two_steps_are_the_same_made_at_once() {
        let text = "abcdefgh";
        let mut checked = 0;
        for first in [
            vec![(2..4, String::new())],
            vec![(0..1, "XY".to_owned()), (3..3, "Z".to_owned())],
            vec![(1..3, "Q".to_owned()), (5..8, "RST".to_owned())],
        ] {
            let (between, _) = made(text, &first);
            for start in 0..=between.len() {
                for end in start..=between.len() {
                    let second = [(start..end, "+".to_owned())];
                    let Some(both) = composed(&first, &second) else {
                        continue;
                    };
                    let expected = made(&between, &second).0;
                    assert_eq!(made(text, &both).0, expected, "{first:?} {second:?}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 60, "{checked}");
    }
}
