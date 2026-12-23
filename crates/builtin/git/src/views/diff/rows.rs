//! The rows of a difference (docs/decisions/0163): what is drawn at each line of the tab, in two columns or in one, with
//! the unchanged lines far from a change folded. Pure: made of the groups of the difference and the choice of the
//! person, and every row is as high as another, so the place of a row on the screen is its number.

use std::collections::BTreeSet;

use crate::diff::Group;

/// The fewest lines a fold hides: one line takes the place of its fold.
const SMALLEST_FOLD: usize = 2;

/// A row. The lines are counted from zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// An unchanged line, on both sides.
    Same { old: usize, new: usize },
    /// Of a group: the line that goes and the line that comes, side by side; in one column one of them.
    Changed {
        group: usize,
        old: Option<usize>,
        new: Option<usize>,
    },
    /// Unchanged lines that are folded: the first of them on both sides, and how many.
    Fold {
        old: usize,
        new: usize,
        count: usize,
    },
}

/// A line that a row is found by again when the rows are others: the tab stays where it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Old(usize),
    New(usize),
}

/// How the rows are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Two columns, else one.
    pub split: bool,
    /// The unchanged lines that stay around a change when the others are folded; `None`: nothing is folded.
    pub context: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    rows: Vec<Row>,
    /// The first row of each group.
    groups: Vec<usize>,
}

impl Rows {
    /// The rows of the groups between `lines` lines of the old and the new side. `opened`: the folds the person opened,
    /// by the first line of the unchanged stretch they are in on the old side.
    pub fn new(
        groups: &[Group],
        lines: (usize, usize),
        layout: Layout,
        opened: &BTreeSet<usize>,
    ) -> Self {
        let mut made = Self::default();
        let (mut old, mut new) = (0, 0);
        for (index, group) in groups.iter().enumerate() {
            let before = index > 0;
            made.unchanged(
                (old, new),
                group.old.start - old,
                (before, true),
                layout,
                opened,
            );
            made.groups.push(made.rows.len());
            made.changed(index, group, layout.split);
            (old, new) = (group.old.end, group.new.end);
        }
        let rest = lines.0.saturating_sub(old);
        made.unchanged(
            (old, new),
            rest,
            (!groups.is_empty(), false),
            layout,
            opened,
        );
        made
    }

    /// The rows of a stretch of unchanged lines, `around` whether a change is before and after it.
    fn unchanged(
        &mut self,
        (old, new): (usize, usize),
        count: usize,
        around: (bool, bool),
        layout: Layout,
        opened: &BTreeSet<usize>,
    ) {
        let same = |at: usize| Row::Same {
            old: old + at,
            new: new + at,
        };
        let context = layout.context.filter(|_| !opened.contains(&old));
        let (head, tail) = match context {
            None => (count, 0),
            Some(context) => (
                if around.0 { context } else { 0 },
                if around.1 { context } else { 0 },
            ),
        };
        if head + tail + SMALLEST_FOLD > count {
            self.rows.extend((0..count).map(same));
            return;
        }
        self.rows.extend((0..head).map(same));
        self.rows.push(Row::Fold {
            old: old + head,
            new: new + head,
            count: count - head - tail,
        });
        self.rows.extend((count - tail..count).map(same));
    }

    fn changed(&mut self, index: usize, group: &Group, split: bool) {
        let row = |old, new| Row::Changed {
            group: index,
            old,
            new,
        };
        if !split {
            // In one column the lines that go come first.
            self.rows
                .extend(group.old.clone().map(|line| row(Some(line), None)));
            self.rows
                .extend(group.new.clone().map(|line| row(None, Some(line))));
            return;
        }
        let count = group.old.len().max(group.new.len());
        let at = |lines: &std::ops::Range<usize>, at: usize| {
            let line = lines.start + at;
            lines.contains(&line).then_some(line)
        };
        self.rows
            .extend((0..count).map(|line| row(at(&group.old, line), at(&group.new, line))));
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn get(&self, row: usize) -> Option<Row> {
        self.rows.get(row).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter()
    }

    /// The first row of a group.
    pub fn of_group(&self, group: usize) -> Option<usize> {
        self.groups.get(group).copied()
    }

    /// The line the row is found by again. An unchanged line is found by the old side: the new one is what the person
    /// writes, its lines move with every line above them.
    pub fn anchor(&self, row: usize) -> Option<Anchor> {
        Some(match self.get(row)? {
            Row::Same { old, .. } | Row::Fold { old, .. } => Anchor::Old(old),
            Row::Changed { old: Some(old), .. } => Anchor::Old(old),
            Row::Changed { new: Some(new), .. } => Anchor::New(new),
            Row::Changed { .. } => return None,
        })
    }

    /// The row where the line of an anchor is now: the fold it is in, or the first row after its place.
    pub fn find(&self, anchor: Anchor) -> usize {
        let is_there = |row: &Row| match (anchor, *row) {
            (Anchor::Old(line), Row::Same { old, .. }) => old >= line,
            (Anchor::New(line), Row::Same { new, .. }) => new >= line,
            (Anchor::Old(line), Row::Changed { old, .. }) => old.is_some_and(|old| old >= line),
            (Anchor::New(line), Row::Changed { new, .. }) => new.is_some_and(|new| new >= line),
            (Anchor::Old(line), Row::Fold { old, count, .. }) => old + count > line,
            (Anchor::New(line), Row::Fold { new, count, .. }) => new + count > line,
        };
        let found = self.rows.iter().position(is_there);
        found.unwrap_or(self.rows.len().saturating_sub(1))
    }

    /// The first line on the old side of the unchanged stretch that a fold is in: what [`Rows::new`] knows an opened
    /// fold by.
    pub fn stretch_of(&self, row: usize) -> Option<usize> {
        let Row::Fold { .. } = self.get(row)? else {
            return None;
        };
        let mut first = row;
        while let Some(Row::Same { .. }) = first.checked_sub(1).and_then(|row| self.get(row)) {
            first -= 1;
        }
        match self.get(first)? {
            Row::Same { old, .. } | Row::Fold { old, .. } => Some(old),
            Row::Changed { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: Layout = Layout {
        split: true,
        context: None,
    };

    fn group(old: std::ops::Range<usize>, new: std::ops::Range<usize>) -> Group {
        Group { old, new }
    }

    fn rows(groups: &[Group], lines: (usize, usize), layout: Layout) -> Rows {
        Rows::new(groups, lines, layout, &BTreeSet::new())
    }

    /// A row in a few letters: `=1:1` unchanged, `~0 1:-` of the first group with an old line only, `…3:3+4` a fold.
    fn written(rows: &Rows) -> Vec<String> {
        let line = |line: &Option<usize>| line.map_or("-".into(), |line| line.to_string());
        let row = |row: &Row| match row {
            Row::Same { old, new } => format!("={old}:{new}"),
            Row::Changed { group, old, new } => format!("~{group} {}:{}", line(old), line(new)),
            Row::Fold { old, new, count } => format!("…{old}:{new}+{count}"),
        };
        rows.iter().map(row).collect()
    }

    /// GIT-3: in two columns the lines of a group stand side by side, the shorter side ends in empty places; in one
    /// column the lines that go come before the ones that come.
    #[test]
    fn rs2_git3_the_lines_of_a_group_in_two_columns_and_in_one() {
        let groups = [group(1..3, 1..2), group(4..4, 3..5)];
        let split = rows(&groups, (5, 6), WHOLE);
        assert_eq!(
            written(&split),
            [
                "=0:0", "~0 1:1", "~0 2:-", "=3:2", "~1 -:3", "~1 -:4", "=4:5"
            ]
        );
        assert_eq!((split.of_group(0), split.of_group(1)), (Some(1), Some(4)));
        assert_eq!(split.of_group(2), None);
        let unified = Layout {
            split: false,
            ..WHOLE
        };
        let unified = rows(&groups, (5, 6), unified);
        assert_eq!(
            written(&unified),
            [
                "=0:0", "~0 1:-", "~0 2:-", "~0 -:1", "=3:2", "~1 -:3", "~1 -:4", "=4:5"
            ]
        );
        assert_eq!(unified.of_group(1), Some(5));
    }

    /// UI-28: the unchanged lines far from a change are folded, the ones around it stay; at the ends of the file there is
    /// a change on one side only; a fold of one line is that line; an opened fold shows its lines and the others stay.
    #[test]
    fn rs2_ui28_the_unchanged_lines_far_from_a_change_are_folded() {
        let folded = Layout {
            split: true,
            context: Some(2),
        };
        let groups = [group(10..11, 10..11), group(20..21, 20..21)];
        let made = rows(&groups, (30, 30), folded);
        assert_eq!(
            written(&made),
            [
                "…0:0+8",
                "=8:8",
                "=9:9",
                "~0 10:10",
                "=11:11",
                "=12:12",
                "…13:13+5",
                "=18:18",
                "=19:19",
                "~1 20:20",
                "=21:21",
                "=22:22",
                "…23:23+7"
            ]
        );
        // The fold between the groups is known by the first line of its stretch.
        assert_eq!(made.stretch_of(6), Some(11));
        assert_eq!(made.stretch_of(0), Some(0));
        assert_eq!(made.stretch_of(1), None);
        let opened = Rows::new(&groups, (30, 30), folded, &BTreeSet::from([11]));
        assert_eq!(opened.count(), made.count() + 4);
        assert_eq!(opened.get(0), made.get(0));
        // Five unchanged lines between two groups: four of them stay, the fold would hide one.
        let near = [group(0..1, 0..1), group(6..7, 6..7)];
        assert_eq!(
            written(&rows(&near, (7, 7), folded)),
            ["~0 0:0", "=1:1", "=2:2", "=3:3", "=4:4", "=5:5", "~1 6:6"]
        );
        let far = [group(0..1, 0..1), group(7..8, 7..8)];
        assert_eq!(
            written(&rows(&far, (8, 8), folded))[3],
            "…3:3+2",
            "two lines are folded"
        );
    }

    /// GIT-3: the tab stays at its line when a line comes above it, when the layout changes and when the line is folded.
    #[test]
    fn rs2_git3_a_row_is_found_again_by_its_line() {
        let before = rows(&[group(1..2, 1..2)], (9, 9), WHOLE);
        let at = before.anchor(6).unwrap();
        assert_eq!(at, Anchor::Old(6));
        // Two lines more in the group above.
        let after = rows(&[group(1..2, 1..4)], (9, 11), WHOLE);
        assert_eq!(
            after.get(after.find(at)),
            Some(Row::Same { old: 6, new: 8 })
        );
        let folded = Layout {
            split: true,
            context: Some(1),
        };
        let folded = rows(&[group(1..2, 1..2)], (9, 9), folded);
        assert_eq!(folded.find(at), 3);
        assert!(matches!(folded.get(3), Some(Row::Fold { old: 3, .. })));
        // A line in a fold that is not the last row: the fold, not a line after it.
        let folded = Layout {
            split: true,
            context: Some(1),
        };
        let between = rows(&[group(1..2, 1..2), group(9..10, 9..10)], (12, 12), folded);
        assert!(matches!(
            between.get(3),
            Some(Row::Fold {
                old: 3,
                count: 5,
                ..
            })
        ));
        assert_eq!(between.find(Anchor::Old(6)), 3);
        assert_eq!(between.find(Anchor::New(6)), 3);
        // A line that only the new side has.
        let added = rows(&[group(1..1, 1..4)], (4, 7), WHOLE);
        assert_eq!(added.anchor(2), Some(Anchor::New(2)));
        assert_eq!(added.find(Anchor::New(2)), 2);
        assert_eq!(
            added.find(Anchor::Old(99)),
            added.count() - 1,
            "past the end"
        );
    }
}
