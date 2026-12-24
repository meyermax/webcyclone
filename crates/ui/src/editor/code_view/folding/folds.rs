//! What is folded in the text of a tab (E35, docs/decisions/0180). Only the outermost regions are seen as folded, and the
//! field of Rune shows their placeholders (`TextEdit::set_replacements`); a region folded inside of another one is kept in
//! it, by its place from the start of the one around, so that it is folded still when that one unfolds, and an edit of
//! the text before does not touch it.
//!
//! The field moves its placeholders with every edit, undo too, and drops the one an edit goes into: such a region is
//! unfolded. [`Folds::moved`] does the same with what is kept here.

use std::ops::Range;

use super::regions::Region;

/// A folded region with the ones that are folded inside of it. The places of an inner one are counted from the first
/// byte and the first line of the one around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    pub region: Region,
    pub placeholder: String,
    inner: Vec<Fold>,
}

/// What an edit did to the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The bytes of the text before it that went.
    pub replaced: Range<usize>,
    /// How many bytes came in their place.
    pub inserted: usize,
    /// How many lines the text has more, fewer than zero: less.
    pub lines: isize,
}

/// What is folded, in the order of the text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folds(Vec<Fold>);

fn shifted(region: &Region, bytes: isize, lines: isize) -> Region {
    let byte = |at: usize| at.saturating_add_signed(bytes);
    let line = |at: usize| at.saturating_add_signed(lines);
    Region {
        kind: region.kind,
        hidden: byte(region.hidden.start)..byte(region.hidden.end),
        first: line(region.first),
        last: line(region.last),
    }
}

impl Fold {
    /// The fold as one inside of `around`, or out of it with `out`.
    fn relative(mut self, around: &Region, out: bool) -> Self {
        let sign = if out { 1 } else { -1 };
        let (bytes, lines) = (around.hidden.start as isize, around.first as isize);
        self.region = shifted(&self.region, sign * bytes, sign * lines);
        self
    }

    fn collect(&self, around: Option<&Region>, all: &mut Vec<Region>) {
        let region = match around {
            Some(around) => shifted(
                &self.region,
                around.hidden.start as isize,
                around.first as isize,
            ),
            None => self.region.clone(),
        };
        let at = all.len();
        all.push(region);
        for inner in &self.inner {
            let around = all[at].clone();
            inner.collect(Some(&around), all);
        }
    }
}

/// Whether two regions have a part in common and none is inside of the other.
fn cross(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end && !is_in(a, b) && !is_in(b, a)
}

fn is_in(inner: &Range<usize>, outer: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn fold(folds: &mut Vec<Fold>, region: Region, placeholder: String) {
    if folds.iter().any(|fold| fold.region.hidden == region.hidden) {
        return;
    }
    let around = folds
        .iter_mut()
        .find(|fold| is_in(&region.hidden, &fold.region.hidden));
    if let Some(around) = around {
        let new = Fold {
            region,
            placeholder,
            inner: Vec::new(),
        };
        let new = new.relative(&around.region, false);
        return fold(&mut around.inner, new.region, new.placeholder);
    }
    // One placeholder cannot stand for a part of another one.
    folds.retain(|fold| !cross(&fold.region.hidden, &region.hidden));
    let from = folds.partition_point(|fold| fold.region.hidden.start < region.hidden.start);
    let to = folds.partition_point(|fold| fold.region.hidden.start < region.hidden.end);
    let inner = folds.drain(from..to);
    let inner = inner.map(|fold| fold.relative(&region, false)).collect();
    folds.insert(
        from,
        Fold {
            region,
            placeholder,
            inner,
        },
    );
}

fn unfold(folds: &mut Vec<Fold>, hidden: &Range<usize>) -> bool {
    let Some(at) = folds
        .iter()
        .position(|fold| is_in(hidden, &fold.region.hidden))
    else {
        return false;
    };
    if folds[at].region.hidden == *hidden {
        let fold = folds.remove(at);
        let inner = fold.inner.into_iter();
        folds.splice(
            at..at,
            inner.map(|inner| inner.relative(&fold.region, true)),
        );
        return true;
    }
    let start = folds[at].region.hidden.start;
    let hidden = hidden.start - start..hidden.end - start;
    unfold(&mut folds[at].inner, &hidden)
}

impl Folds {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The ones whose placeholders are seen.
    pub fn seen(&self) -> &[Fold] {
        &self.0
    }

    /// Every folded region, the ones inside of others too, by their places in the text.
    pub fn all(&self) -> Vec<Region> {
        let mut all = Vec::new();
        for fold in &self.0 {
            fold.collect(None, &mut all);
        }
        all
    }

    /// Folds a region: around the ones folded in it, or inside of the one that hides it. One that begins or ends in the
    /// middle of it is unfolded.
    pub fn fold(&mut self, region: Region, placeholder: String) {
        fold(&mut self.0, region, placeholder);
    }

    /// Unfolds a region, wherever it is; the ones folded in it stay folded. Whether it was folded.
    pub fn unfold(&mut self, hidden: &Range<usize>) -> bool {
        unfold(&mut self.0, hidden)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Unfolds whatever hides a byte of the text: between two characters behind a placeholder there is no place for the
    /// caret. Whether something was unfolded.
    pub fn reveal(&mut self, at: usize) -> bool {
        let hides = |fold: &Fold| fold.region.hidden.start < at && at < fold.region.hidden.end;
        let mut revealed = false;
        while let Some(fold) = self.0.iter().find(|fold| hides(fold)) {
            let hidden = fold.region.hidden.clone();
            self.unfold(&hidden);
            revealed = true;
        }
        revealed
    }

    /// The text changed: the folds after the edit move with the text, one the edit goes into is unfolded, with what is
    /// folded in it. As the field does with its placeholders.
    pub fn moved(&mut self, change: &Change) {
        let bytes = change.inserted as isize - change.replaced.len() as isize;
        self.0.retain_mut(|fold| {
            let hidden = &fold.region.hidden;
            if hidden.start >= change.replaced.end {
                fold.region = shifted(&fold.region, bytes, change.lines);
                return true;
            }
            hidden.end <= change.replaced.start
        });
    }

    /// What the field shows: the bytes of each placeholder and its text.
    pub fn placeholders(&self) -> Vec<(Range<usize>, String)> {
        let seen = self.0.iter();
        seen.map(|fold| (fold.region.hidden.clone(), fold.placeholder.clone()))
            .collect()
    }
}

/// The regions of a text after an edit, until the text is read again: one the edit is inside of grows with it, one it
/// crosses is not known any more.
pub fn move_regions(regions: &mut Vec<Region>, change: &Change) {
    let bytes = change.inserted as isize - change.replaced.len() as isize;
    regions.retain_mut(|region| {
        let hidden = &region.hidden;
        if hidden.start >= change.replaced.end {
            *region = shifted(region, bytes, change.lines);
        } else if hidden.start < change.replaced.start && change.replaced.end < hidden.end {
            region.hidden.end = region.hidden.end.saturating_add_signed(bytes);
            region.last = region.last.saturating_add_signed(change.lines);
        } else if hidden.end > change.replaced.start {
            return false;
        }
        region.last > region.first
    });
}

#[cfg(test)]
mod tests {
    use super::{super::regions::Kind, *};

    fn region(hidden: Range<usize>, first: usize, last: usize) -> Region {
        Region {
            kind: Kind::Block,
            hidden,
            first,
            last,
        }
    }

    fn folds(of: &[(Range<usize>, usize, usize)]) -> Folds {
        let mut folds = Folds::default();
        for (hidden, first, last) in of {
            folds.fold(region(hidden.clone(), *first, *last), format!("{first}"));
        }
        folds
    }

    fn all(folds: &Folds) -> Vec<(Range<usize>, usize, usize)> {
        let all = folds.all().into_iter();
        all.map(|region| (region.hidden, region.first, region.last))
            .collect()
    }

    fn seen(folds: &Folds) -> Vec<Range<usize>> {
        let seen = folds.placeholders().into_iter();
        seen.map(|(hidden, _)| hidden).collect()
    }

    /// E35: a region folded inside of another one is not seen, and is folded still when the outer one unfolds, whichever
    /// was folded first.
    #[test]
    fn e35_a_fold_inside_of_another_one_stays_folded() {
        let of = [
            (10..90, 1, 9),
            (20..40, 2, 4),
            (25..30, 3, 4),
            (50..60, 6, 7),
        ];
        let orders: [[usize; 4]; 3] = [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]];
        for order in orders {
            let mut folds = folds(&order.map(|at| of[at].clone()));
            assert_eq!(all(&folds), of, "{order:?}");
            assert_eq!(seen(&folds), [10..90], "{order:?}");
            // The inner one unfolds behind the outer one.
            assert!(folds.unfold(&(20..40)));
            assert!(folds.unfold(&(10..90)));
            assert_eq!(seen(&folds), [25..30, 50..60], "{order:?}");
            assert_eq!(all(&folds), [of[2].clone(), of[3].clone()], "{order:?}");
            assert!(!folds.unfold(&(10..90)), "it is unfolded already");
        }
    }

    /// E35: a region that begins in a folded one and ends out of it takes its place: a placeholder stands for a whole
    /// region.
    #[test]
    fn e35_regions_that_cross_are_not_folded_together() {
        let folds = folds(&[(10..30, 1, 3), (40..50, 5, 6), (20..60, 2, 7)]);
        assert_eq!(all(&folds), [(20..60, 2, 7), (40..50, 5, 6)]);
    }

    /// E35: the caret that a command puts behind a placeholder unfolds what hides it, and only that; the edges of a
    /// placeholder are places of the caret.
    #[test]
    fn e35_a_place_behind_a_placeholder_is_revealed() {
        let of = [(10..90, 1, 9), (20..40, 2, 4), (50..60, 6, 7)];
        let mut folds = folds(&of);
        assert!(!folds.reveal(10) && !folds.reveal(90));
        assert!(folds.reveal(30));
        assert_eq!(seen(&folds), [50..60]);
    }

    /// E35: the folds move with the edits before them, those inside of others too; an edit in a folded region unfolds
    /// it, one at its edge does not.
    #[test]
    fn e35_the_folds_move_with_the_text() {
        let of = [(10..30, 1, 3), (15..20, 2, 3), (40..60, 5, 7)];
        let change = |replaced: Range<usize>, inserted, lines| Change {
            replaced,
            inserted,
            lines,
        };
        let after = |change: Change| {
            let mut folds = folds(&of);
            folds.moved(&change);
            all(&folds)
        };
        assert_eq!(
            after(change(2..4, 5, 1)),
            [(13..33, 2, 4), (18..23, 3, 4), (43..63, 6, 8)]
        );
        assert_eq!(
            after(change(30..40, 0, -1)),
            [(10..30, 1, 3), (15..20, 2, 3), (30..50, 4, 6)],
            "between two of them"
        );
        assert_eq!(after(change(12..12, 1, 0)), [(41..61, 5, 7)], "inside");
        assert_eq!(
            after(change(59..65, 0, 0)),
            of[..2].to_vec(),
            "over an edge"
        );
        assert_eq!(after(change(60..60, 3, 1)), of.to_vec(), "behind the last");
    }

    /// E35: the arrows stay beside the regions while the person types in them, until the text is read again.
    #[test]
    fn e35_the_regions_move_with_the_text() {
        let after = |replaced: Range<usize>, inserted, lines| {
            let mut regions = vec![
                region(10..90, 1, 9),
                region(20..40, 2, 4),
                region(50..60, 6, 7),
            ];
            let change = Change {
                replaced,
                inserted,
                lines,
            };
            move_regions(&mut regions, &change);
            let regions = regions.into_iter();
            regions
                .map(|region| (region.hidden, region.first, region.last))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            after(30..30, 5, 1),
            [(10..95, 1, 10), (20..45, 2, 5), (55..65, 7, 8)]
        );
        assert_eq!(after(5..5, 2, 1)[0], (12..92, 2, 10), "before them");
        assert_eq!(
            after(10..10, 2, 0)[0],
            (12..92, 1, 9),
            "at the start of one"
        );
        assert_eq!(after(35..55, 0, -3), [(10..70, 1, 6)], "over two edges");
        assert_eq!(after(90..90, 1, 0)[0], (10..90, 1, 9), "behind the last");
        assert_eq!(after(22..38, 0, -2), [(10..74, 1, 7), (34..44, 4, 5)]);
    }
}
