//! The rows of a difference (docs/decisions/0163): what is drawn at each line of the tab, in two columns or in one, with
//! the unchanged lines far from a change folded. Pure: made of the groups of the difference and the choice of the
//! person, and every row is as high as another, so the place of a row on the screen is its number.

use std::collections::BTreeMap;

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
    /// A line that one side has and the other has not, and that is no difference (G19): it is drawn as an unchanged one.
    Quiet {
        old: Option<usize>,
        new: Option<usize>,
    },
    /// Unchanged lines that are folded: the first of them on both sides, how many rows they would take and how many of
    /// them each side has.
    Fold {
        old: usize,
        new: usize,
        count: usize,
        lines: (usize, usize),
    },
    /// Room for a conversation under a line (G29): which one, and the line.
    Talk { block: usize, under: Anchor },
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

/// The lines of a fold that a press shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    All,
    /// The next ones after the lines above the fold.
    Below,
    /// The ones before the lines under it.
    Above,
}

/// How many lines a press shows of a fold that has more.
pub const PART: usize = 20;

/// The folds the person opened, by the first line on the old side of the unchanged stretch they are in: how many more
/// lines are shown at its beginning and at its end.
pub type Opened = BTreeMap<usize, (usize, usize)>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    rows: Vec<Row>,
    /// The first row of each group.
    groups: Vec<usize>,
    /// The first line on the old side of the unchanged stretch each fold is in, by its row.
    folds: BTreeMap<usize, usize>,
    /// Which part of its line each row has, when the lines go on below themselves; empty when they do not.
    parts: Vec<usize>,
    /// The first row of each conversation.
    blocks: Vec<usize>,
}

impl Rows {
    /// The rows of the groups between `lines` lines of the old and the new side. `quiet` are the lines that one side has
    /// more of and that are no difference.
    pub fn new(
        (groups, quiet): (&[Group], &[Group]),
        lines: (usize, usize),
        layout: Layout,
        opened: &Opened,
    ) -> Self {
        let mut made = Self::default();
        let mut quiet = quiet.iter().peekable();
        let mut from = (0, 0);
        for (index, group) in groups.iter().enumerate() {
            let to = (group.old.start, group.new.start);
            let is_before =
                |part: &&Group| (part.old.start, part.new.start) < (group.old.end, group.new.end);
            let between = std::iter::from_fn(|| quiet.next_if(is_before));
            let stretch = Stretch::new(from, to, between, layout.split);
            made.unchanged(stretch, (index > 0, true), layout, opened);
            made.groups.push(made.rows.len());
            made.changed(index, group, layout.split);
            from = (group.old.end, group.new.end);
        }
        let stretch = Stretch::new(from, lines, quiet, layout.split);
        made.unchanged(stretch, (!groups.is_empty(), false), layout, opened);
        made
    }

    /// The rows of a stretch of unchanged lines, `around` whether a change is before and after it.
    fn unchanged(
        &mut self,
        stretch: Stretch,
        around: (bool, bool),
        layout: Layout,
        opened: &Opened,
    ) {
        let (first, count) = (stretch.places[0], stretch.rows.len());
        let (above, below) = opened.get(&first.0).copied().unwrap_or_default();
        let (head, tail) = match layout.context {
            None => (count, 0),
            Some(context) => (
                if around.0 { context + above } else { above },
                if around.1 { context + below } else { below },
            ),
        };
        if head + tail + SMALLEST_FOLD > count {
            self.rows.extend(stretch.rows);
            return;
        }
        let (start, end) = (stretch.places[head], stretch.places[count - tail]);
        self.rows.extend(&stretch.rows[..head]);
        self.folds.insert(self.rows.len(), first.0);
        self.rows.push(Row::Fold {
            old: start.0,
            new: start.1,
            count: count - head - tail,
            lines: (end.0 - start.0, end.1 - start.1),
        });
        self.rows.extend(&stretch.rows[count - tail..]);
    }

    /// The same rows, each one as many times as `parts` says its line needs (GT-139, Soft Wraps).
    pub fn wrapped(self, parts: impl Fn(&Row) -> usize) -> Self {
        let mut made = Self::default();
        // Where each row begins.
        let mut starts = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            starts.push(made.rows.len());
            for part in 0..parts(row).max(1) {
                made.rows.push(*row);
                made.parts.push(part);
            }
        }
        made.keep_places(self.groups, self.folds, &starts);
        made
    }

    /// The same rows with room for conversations, each under its line and so many rows high (G29). Of a line that is folded
    /// it is under the fold; several under one line are in their order.
    pub fn with_talk(self, blocks: &[(Anchor, usize)]) -> Self {
        if blocks.is_empty() {
            return self;
        }
        // The last row of each line that has one: it may go on below itself.
        let last = |anchor: Anchor| {
            let mut row = self.find(anchor);
            while self.part(row + 1) > 0 {
                row += 1;
            }
            row
        };
        let places: Vec<usize> = blocks.iter().map(|(anchor, _)| last(*anchor)).collect();
        let mut made = Self {
            blocks: vec![0; blocks.len()],
            ..Self::default()
        };
        let mut starts = Vec::with_capacity(self.rows.len());
        for (index, row) in self.rows.iter().enumerate() {
            starts.push(made.rows.len());
            made.rows.push(*row);
            if !self.parts.is_empty() {
                made.parts.push(self.part(index));
            }
            let here = places.iter().enumerate().filter(|(_, at)| **at == index);
            for (block, _) in here {
                let (under, count) = blocks[block];
                made.blocks[block] = made.rows.len();
                let row = Row::Talk { block, under };
                made.rows.extend(std::iter::repeat_n(row, count.max(1)));
                if !self.parts.is_empty() {
                    made.parts.resize(made.rows.len(), 0);
                }
            }
        }
        made.keep_places(self.groups, self.folds, &starts);
        made
    }

    /// The groups and the folds of the rows that these are made of; `starts`: where each of the old rows begins.
    fn keep_places(&mut self, groups: Vec<usize>, folds: BTreeMap<usize, usize>, starts: &[usize]) {
        let end = self.rows.len();
        let start = |row: usize| starts.get(row).copied().unwrap_or(end);
        self.groups = groups.into_iter().map(start).collect();
        let folds = folds.into_iter();
        self.folds = folds.map(|(row, first)| (start(row), first)).collect();
    }

    /// The first row of a conversation, by its place among the ones that were given.
    pub fn of_block(&self, block: usize) -> Option<usize> {
        self.blocks.get(block).copied()
    }

    /// Which part of its line a row has, from zero.
    pub fn part(&self, row: usize) -> usize {
        self.parts.get(row).copied().unwrap_or_default()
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
            Row::Quiet { old: Some(old), .. } => Anchor::Old(old),
            Row::Quiet { new: Some(new), .. } => Anchor::New(new),
            Row::Talk { under, .. } => under,
            Row::Changed { .. } | Row::Quiet { .. } => return None,
        })
    }

    /// The row where the line of an anchor is now: the fold it is in, or the first row after its place.
    pub fn find(&self, anchor: Anchor) -> usize {
        let is_there = |row: &Row| match (anchor, *row) {
            (Anchor::Old(line), Row::Same { old, .. }) => old >= line,
            (Anchor::New(line), Row::Same { new, .. }) => new >= line,
            (Anchor::Old(line), Row::Changed { old, .. } | Row::Quiet { old, .. }) => {
                old.is_some_and(|old| old >= line)
            }
            (Anchor::New(line), Row::Changed { new, .. } | Row::Quiet { new, .. }) => {
                new.is_some_and(|new| new >= line)
            }
            (Anchor::Old(line), Row::Fold { old, lines, .. }) => old + lines.0 > line,
            (Anchor::New(line), Row::Fold { new, lines, .. }) => new + lines.1 > line,
            (_, Row::Talk { .. }) => false,
        };
        let found = self.rows.iter().position(is_there);
        found.unwrap_or(self.rows.len().saturating_sub(1))
    }

    /// Whether the fold at a row can show a part of its lines: after the lines above it, and before the ones under it.
    pub fn parts_of(&self, row: usize) -> (bool, bool) {
        match self.get(row) {
            Some(Row::Fold { count, .. }) if count > PART => (row > 0, row + 1 < self.count()),
            _ => (false, false),
        }
    }

    /// Opens a fold, or a part of it.
    pub fn open(&self, row: usize, shows: Shows, opened: &mut Opened) {
        let Some(Row::Fold { count, .. }) = self.get(row) else {
            return;
        };
        let Some(stretch) = self.stretch_of(row) else {
            return;
        };
        let (above, below) = opened.entry(stretch).or_default();
        match shows {
            Shows::All => *above += count,
            Shows::Below => *above += PART,
            Shows::Above => *below += PART,
        }
    }

    /// The first line on the old side of the unchanged stretch that a fold is in: what [`Rows::new`] knows an opened
    /// fold by.
    pub fn stretch_of(&self, row: usize) -> Option<usize> {
        self.folds.get(&row).copied()
    }
}

/// The rows between two groups when nothing is folded.
struct Stretch {
    rows: Vec<Row>,
    /// The next line of each side at every row, and after the last one.
    places: Vec<(usize, usize)>,
}

impl Stretch {
    fn new<'a>(
        from: (usize, usize),
        to: (usize, usize),
        quiet: impl Iterator<Item = &'a Group>,
        split: bool,
    ) -> Self {
        let mut made = Self {
            rows: Vec::new(),
            places: Vec::new(),
        };
        let mut at = from;
        for part in quiet {
            let before = part.old.start.saturating_sub(at.0);
            made.pairs(&mut at, before);
            made.pairs(&mut at, part.old.len().min(part.new.len()));
            // In one column the text is the one of the new side.
            if split {
                for old in at.0..part.old.end {
                    made.push((old, at.1), (Some(old), None));
                }
            }
            for new in at.1..part.new.end {
                made.push((part.old.end, new), (None, Some(new)));
            }
            at = (part.old.end, part.new.end);
        }
        let after = to.0.saturating_sub(at.0);
        made.pairs(&mut at, after);
        made.places.push(to);
        made
    }

    fn push(&mut self, place: (usize, usize), (old, new): (Option<usize>, Option<usize>)) {
        self.places.push(place);
        self.rows.push(Row::Quiet { old, new });
    }

    /// Lines that both sides have.
    fn pairs(&mut self, at: &mut (usize, usize), count: usize) {
        for _ in 0..count {
            let (old, new) = *at;
            self.places.push(*at);
            self.rows.push(Row::Same { old, new });
            *at = (old + 1, new + 1);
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
        Rows::new((groups, &[]), lines, layout, &Opened::new())
    }

    /// A row in a few letters: `=1:1` unchanged, `~0 1:-` of the first group with an old line only, `…3:3+4` a fold.
    fn written(rows: &Rows) -> Vec<String> {
        let line = |line: &Option<usize>| line.map_or("-".into(), |line| line.to_string());
        let row = |row: &Row| match row {
            Row::Same { old, new } => format!("={old}:{new}"),
            Row::Changed { group, old, new } => format!("~{group} {}:{}", line(old), line(new)),
            Row::Quiet { old, new } => format!("·{}:{}", line(old), line(new)),
            Row::Fold {
                old, new, count, ..
            } => format!("…{old}:{new}+{count}"),
            Row::Talk { block, .. } => format!("#{block}"),
        };
        rows.iter().map(row).collect()
    }

    /// GT-185: a conversation has its rows under its line, under all of it when it goes on below itself, and under the fold
    /// when the line is folded; the groups and the folds are found where they went.
    #[test]
    fn g29_gt185_a_conversation_has_room_under_its_line() {
        let groups = [group(1..2, 1..3)];
        let blocks = [
            (Anchor::New(2), 2),
            (Anchor::Old(0), 1),
            (Anchor::New(2), 0),
        ];
        let made = rows(&groups, (3, 4), WHOLE).with_talk(&blocks);
        assert_eq!(
            written(&made),
            ["=0:0", "#1", "~0 1:1", "~0 -:2", "#0", "#0", "#2", "=2:3"]
        );
        assert_eq!(made.of_group(0), Some(2));
        let places = [0, 1, 2, 3].map(|block| made.of_block(block));
        assert_eq!(places, [Some(4), Some(1), Some(6), None]);
        // The place of the tab is found again by the line, not by the conversation under it.
        assert_eq!(made.anchor(5), Some(Anchor::New(2)));
        assert_eq!(made.find(Anchor::New(2)), 3);

        let twice = rows(&groups, (3, 4), WHOLE).wrapped(|_| 2);
        let twice = twice.with_talk(&[(Anchor::Old(0), 1)]);
        assert_eq!(written(&twice)[..4], ["=0:0", "=0:0", "#0", "~0 1:1"]);
        assert_eq!([1, 2, 3, 4].map(|row| twice.part(row)), [1, 0, 0, 1]);

        let folds = Layout {
            context: Some(1),
            ..WHOLE
        };
        let far = [group(9..10, 9..10)];
        let folded = rows(&far, (10, 10), folds).with_talk(&[(Anchor::New(3), 1)]);
        assert_eq!(written(&folded), ["…0:0+8", "#0", "=8:8", "~0 9:9"]);
        assert_eq!(
            (folded.stretch_of(0), folded.of_group(0)),
            (Some(0), Some(3))
        );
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
        let mut opened = Opened::new();
        made.open(6, Shows::All, &mut opened);
        let opened = Rows::new((&groups, &[]), (30, 30), folded, &opened);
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

    /// RS-12: a fold of more than twenty lines shows them by twenty, from the side that has lines beside it; the rest
    /// stays folded until there is nothing to hide.
    #[test]
    fn rs12_a_long_fold_shows_its_lines_by_parts() {
        let folded = Layout {
            split: true,
            context: Some(3),
        };
        let groups = [group(0..1, 0..1), group(60..61, 60..61)];
        let mut opened = Opened::new();
        let made = |opened: &Opened| Rows::new((&groups, &[]), (100, 100), folded, opened);
        let folds = |rows: &Rows| -> Vec<(usize, usize, usize)> {
            let folds = rows.iter().enumerate();
            let folds = folds.filter_map(|(at, row)| match *row {
                Row::Fold { old, count, .. } => Some((at, old, count)),
                _ => None,
            });
            folds.collect()
        };
        let rows = made(&opened);
        assert_eq!(folds(&rows), [(4, 4, 53), (12, 64, 36)]);
        assert_eq!(rows.parts_of(4), (true, true));
        assert_eq!(rows.parts_of(12), (true, false), "nothing is under it");
        rows.open(4, Shows::Below, &mut opened);
        let rows = made(&opened);
        assert_eq!(folds(&rows)[0], (24, 24, 33));
        rows.open(24, Shows::Above, &mut opened);
        let rows = made(&opened);
        assert_eq!(folds(&rows)[0], (24, 24, 13));
        assert_eq!(rows.parts_of(24), (false, false), "all of them at once");
        rows.open(24, Shows::All, &mut opened);
        let rows = made(&opened);
        assert_eq!(folds(&rows).len(), 1);
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(row, Row::Same { .. }))
                .count(),
            62
        );
    }
    /// GT-137: the lines that one side has more of and that are no difference are rows between the others: they fold with
    /// them, and in one column the text of the new side stands for both.
    #[test]
    fn g19_gt137_the_quiet_lines_are_rows_as_the_unchanged_ones() {
        let (groups, quiet) = ([group(4..5, 6..7)], [group(1..2, 1..4)]);
        let made = |layout| Rows::new((&groups, &quiet), (6, 8), layout, &Opened::new());
        assert_eq!(
            written(&made(WHOLE)),
            [
                "=0:0", "=1:1", "·-:2", "·-:3", "=2:4", "=3:5", "~0 4:6", "=5:7"
            ]
        );
        let folded = Layout {
            split: true,
            context: Some(1),
        };
        let folded = made(folded);
        assert_eq!(written(&folded), ["…0:0+5", "=3:5", "~0 4:6", "=5:7"]);
        let Some(Row::Fold { lines, .. }) = folded.get(0) else {
            panic!("a fold");
        };
        assert_eq!(lines, (3, 5));
        assert_eq!(folded.find(Anchor::New(4)), 0);
        assert_eq!(folded.find(Anchor::New(5)), 1);
        let (groups, quiet) = ([], [group(1..4, 1..2)]);
        let made = |layout| Rows::new((&groups, &quiet), (5, 3), layout, &Opened::new());
        assert_eq!(
            written(&made(WHOLE)),
            ["=0:0", "=1:1", "·2:-", "·3:-", "=4:2"]
        );
        let unified = Layout {
            split: false,
            ..WHOLE
        };
        assert_eq!(written(&made(unified)), ["=0:0", "=1:1", "=4:2"]);
    }

    /// GT-139: a long line takes several rows; the groups and the folds are where their first rows are now.
    #[test]
    fn g48_gt139_a_long_line_takes_several_rows() {
        let folded = Layout {
            split: true,
            context: Some(1),
        };
        let groups = [group(5..6, 5..6)];
        let long = |row: &Row| match row {
            Row::Same { old: 4, .. } => 3,
            Row::Changed { .. } => 2,
            _ => 0,
        };
        let made = rows(&groups, (20, 20), folded).wrapped(long);
        assert_eq!(
            written(&made),
            [
                "…0:0+4",
                "=4:4",
                "=4:4",
                "=4:4",
                "~0 5:5",
                "~0 5:5",
                "=6:6",
                "…7:7+13"
            ]
        );
        let parts: Vec<usize> = (0..made.count()).map(|row| made.part(row)).collect();
        assert_eq!(parts, [0, 0, 1, 2, 0, 1, 0, 0]);
        assert_eq!(made.of_group(0), Some(4));
        assert_eq!((made.stretch_of(0), made.stretch_of(7)), (Some(0), Some(6)));
        assert_eq!(made.stretch_of(4), None);
    }
}
