//! What is folded in the text of a tab (E35, docs/decisions/0180). Only the outermost regions are seen as folded, and the
//! field of Rune shows their placeholders (`TextEdit::set_replacements`); a region folded inside of another one is kept in
//! it, by its place from the start of the one around, so that it is folded still when that one unfolds, and an edit of
//! the text before does not touch it.
//!
//! The field moves its placeholders with every edit, undo too, and drops the one an edit goes into: such a region is
//! unfolded, with what was folded in it. [`Folds::follow`] takes what the field has after an edit, so the two never
//! differ, however many carets typed.

use std::ops::Range;

use super::regions::Region;
use crate::editor::text;

/// A folded region with the ones that are folded inside of it. The places of an inner one are counted from the first
/// byte and the first line of the one around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    pub region: Region,
    pub placeholder: String,
    inner: Vec<Fold>,
}

/// What an edit did to the text: the one difference between the text before and after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The bytes of the text before it that went.
    pub replaced: Range<usize>,
    /// How many bytes came in their place.
    pub inserted: usize,
    /// How many lines the text has more, fewer than zero: less.
    pub lines: isize,
}

impl From<&text::Change> for Change {
    fn from(change: &text::Change) -> Self {
        Self {
            replaced: change.replaced.clone(),
            inserted: change.inserted,
            lines: change.lines,
        }
    }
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

fn has(folds: &[Fold], hidden: &Range<usize>) -> bool {
    // The folds of a level are in their order and do not overlap.
    let after = folds.partition_point(|fold| fold.region.hidden.start <= hidden.start);
    let Some(fold) = after.checked_sub(1).map(|at| &folds[at]) else {
        return false;
    };
    let around = &fold.region.hidden;
    if around == hidden {
        return true;
    }
    is_in(hidden, around) && {
        let start = around.start;
        has(&fold.inner, &(hidden.start - start..hidden.end - start))
    }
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

    /// Whether a region is folded, seen or not.
    pub fn has(&self, hidden: &Range<usize>) -> bool {
        has(&self.0, hidden)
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

    /// Whether a placeholder stands for a letter of the text.
    pub fn hides(&self, at: usize) -> bool {
        let after = self
            .0
            .partition_point(|fold| fold.region.hidden.start <= at);
        let before = after.checked_sub(1).map(|before| &self.0[before]);
        before.is_some_and(|fold| at < fold.region.hidden.end)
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

    /// The text is `text` now, by the edit `change`, and the field shows `shown`: the folds are where their placeholders
    /// are, and the ones the field dropped are unfolded.
    pub fn follow(&mut self, shown: &[(Range<usize>, String)], change: &Change, text: &str) {
        let mut before = std::mem::take(&mut self.0).into_iter();
        let edited_to = change.replaced.start + change.inserted;
        // A place of the text whose line is known.
        let mut known = (0, 0);
        for (hidden, placeholder) in shown {
            // The field keeps the order, so the next one that looks the same is it.
            let is_it = |fold: &Fold| {
                fold.region.hidden.len() == hidden.len() && fold.placeholder == *placeholder
            };
            let Some(mut fold) = before.find(is_it) else {
                return;
            };
            let old = &fold.region;
            let height = old.last - old.first;
            let first = if hidden.end <= change.replaced.start {
                old.first
            } else if hidden.start >= edited_to && old.hidden.start >= change.replaced.end {
                old.first.saturating_add_signed(change.lines)
            } else {
                // Between two of the places that several carets typed at.
                text::line_near(text, hidden.start, known)
            };
            known = (hidden.start, first);
            fold.region = Region {
                kind: old.kind,
                hidden: hidden.clone(),
                first,
                last: first + height,
            };
            self.0.push(fold);
        }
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
            assert_eq!(seen(&folds), std::slice::from_ref(&(10..90)), "{order:?}");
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
        assert_eq!(seen(&folds), [Range { start: 50, end: 60 }]);
    }

    /// E35: the folds stay with their placeholders in the field of Rune through every edit, those inside of others too; an
    /// edit in a folded region unfolds it, one at its edge does not; several carets and undo go the same way.
    #[test]
    fn e35_the_folds_are_where_the_field_shows_them() {
        const TEXT: &str = "a {\n  b {\n  }\n}\nc();\nd {\n  e();\n}\nf {\n}\n";
        let regions = super::super::regions::regions("typescript", TEXT);
        let after = |edit_the_field: &dyn Fn(&mut rune::TextEdit)| {
            let mut folds = Folds::default();
            for (index, region) in regions.iter().enumerate() {
                folds.fold(region.clone(), format!("{{{index}}}"));
            }
            let mut field = rune::TextEdit::new(TEXT);
            field.set_replacements(folds.placeholders());
            edit_the_field(&mut field);
            if let Some(change) = text::change(TEXT, &field.text, (0, 0)) {
                folds.follow(field.replacements(), &Change::from(&change), &field.text);
            }
            assert_eq!(
                folds.placeholders(),
                field.replacements(),
                "the two are one"
            );
            // Each fold is a region of the new text, on its lines.
            let now = super::super::regions::regions("typescript", &field.text);
            let all = folds.all();
            for fold in &all {
                assert!(now.contains(fold), "{fold:?} of {now:?}");
            }
            let all = all.iter();
            all.map(|fold| (fold.first, fold.last)).collect::<Vec<_>>()
        };
        let insert = |at: usize, new: &'static str| {
            move |field: &mut rune::TextEdit| {
                field.set_caret(at);
                field.insert(new);
            }
        };
        let whole = [(0, 3), (1, 2), (5, 7), (8, 9)];
        assert_eq!(after(&|_| {}), whole);
        let moved = [(1, 4), (2, 3), (6, 8), (9, 10)];
        assert_eq!(after(&insert(0, "x();\n")), moved, "before all of them");
        let call = TEXT.find("c()").unwrap();
        let between = [(0, 3), (1, 2), (7, 9), (10, 11)];
        assert_eq!(after(&insert(call, "x();\n\n")), between);
        let block = TEXT.find("d {").unwrap() + 2;
        assert_eq!(after(&insert(block, "{")), whole, "at the edge of one");
        let end = TEXT.find("c()").unwrap() - 1;
        assert_eq!(after(&insert(end, "\n")), [(0, 3), (1, 2), (6, 8), (9, 10)]);
        let over = |field: &mut rune::TextEdit| {
            field.set_selection(call, TEXT.find("f {").unwrap());
            field.insert("");
        };
        assert_eq!(after(&over), [(0, 3), (1, 2), (4, 5)], "one is gone");
        let two = |field: &mut rune::TextEdit| {
            field.set_carets(rune::Caret::caret(0), [rune::Caret::caret(call)]);
            field.insert("\n");
        };
        assert_eq!(
            after(&two),
            [(1, 4), (2, 3), (7, 9), (10, 11)],
            "two carets"
        );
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
