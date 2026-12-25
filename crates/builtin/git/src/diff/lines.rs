//! A part of a group (G5, GT-26, docs/decisions/0196): some of its lines go into a commit and the others stay as HEAD has
//! them. A line that goes and a line that comes are chosen apart, by their places in the group.

use std::collections::BTreeSet;

use super::{Difference, Group};

/// Lines of a group by their places in it: of the old side, and of the new one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lines {
    pub old: BTreeSet<usize>,
    pub new: BTreeSet<usize>,
}

/// What a commit takes of a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Takes {
    All,
    Nothing,
    /// The group without these lines.
    Without(Lines),
}

impl Lines {
    /// All the lines of a group.
    pub fn of(group: &Group) -> Self {
        Self {
            old: (0..group.old.len()).collect(),
            new: (0..group.new.len()).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.old.is_empty() && self.new.is_empty()
    }

    /// Whether all of the other lines are among these.
    pub fn has(&self, other: &Self) -> bool {
        other.old.is_subset(&self.old) && other.new.is_subset(&self.new)
    }

    /// Whether some of the other lines are among these.
    pub fn has_some(&self, other: &Self) -> bool {
        !self.old.is_disjoint(&other.old) || !self.new.is_disjoint(&other.new)
    }

    pub fn join(&mut self, other: &Self) {
        self.old.extend(&other.old);
        self.new.extend(&other.new);
    }

    pub fn leave(&mut self, other: &Self) {
        self.old.retain(|line| !other.old.contains(line));
        self.new.retain(|line| !other.new.contains(line));
    }
}

impl Difference {
    /// The new side with what is taken of each group only, the rest as the old side has it: what a commit of a part of a
    /// file puts into the index. Of a group taken in part the lines are in the order the two columns show them: beside a
    /// line that comes is the one it stands for.
    pub fn partial(&self, takes: &[Takes]) -> Vec<u8> {
        let mut text = Vec::with_capacity(self.new.text().len());
        let mut at = 0;
        let nothing = Takes::Nothing;
        for (index, group) in self.groups.iter().enumerate() {
            text.extend_from_slice(self.bytes_of(true, at..group.old.start));
            match takes.get(index).unwrap_or(&nothing) {
                Takes::All => text.extend_from_slice(self.bytes_of(false, group.new.clone())),
                Takes::Nothing => text.extend_from_slice(self.bytes_of(true, group.old.clone())),
                Takes::Without(left_out) => self.put_a_part(&mut text, group, left_out),
            }
            at = group.old.end;
        }
        text.extend_from_slice(self.bytes_of(true, at..self.line_count(true)));
        text
    }

    fn put_a_part(&self, text: &mut Vec<u8>, group: &Group, left_out: &Lines) {
        for place in 0..group.old.len().max(group.new.len()) {
            // A line that goes and is left out stays in the file.
            if place < group.old.len() && left_out.old.contains(&place) {
                self.put_a_line(text, true, group.old.start + place);
            }
            if place < group.new.len() && !left_out.new.contains(&place) {
                self.put_a_line(text, false, group.new.start + place);
            }
        }
    }

    /// The last line of a side may have no line break: one is put when another line comes after it.
    fn put_a_line(&self, text: &mut Vec<u8>, old: bool, line: usize) {
        if !text.is_empty() && !text.ends_with(b"\n") {
            let is_crlf = self.old.text().windows(2).any(|pair| pair == b"\r\n");
            text.extend_from_slice(if is_crlf { b"\r\n" } else { b"\n" });
        }
        text.extend_from_slice(self.bytes_of(old, line..line + 1));
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::texts::Message;

    use super::*;
    use crate::diff::Side;

    fn difference(old: &str, new: &str) -> Difference {
        let side = |text: &str| Side::bytes("a.ts", Message::new("side"), text.as_bytes());
        Difference::new(side(old), side(new))
    }

    fn lines(old: &[usize], new: &[usize]) -> Lines {
        Lines {
            old: old.iter().copied().collect(),
            new: new.iter().copied().collect(),
        }
    }

    fn without(difference: &Difference, old: &[usize], new: &[usize]) -> String {
        let takes = [Takes::Without(lines(old, new))];
        String::from_utf8(difference.partial(&takes)).unwrap()
    }

    /// G5: of a changed group a pair of lines goes alone, in its place; a line that comes without the one it stands for is
    /// after it, and a line that only goes is taken away.
    #[test]
    fn g5_gt26_a_part_of_a_group_is_in_the_order_of_the_columns() {
        let changed = difference("0\na\nb\nc\n9\n", "0\nA\nB\nC\n9\n");
        assert_eq!(changed.groups().len(), 1);
        assert_eq!(without(&changed, &[1, 2], &[1, 2]), "0\nA\nb\nc\n9\n");
        assert_eq!(without(&changed, &[0, 2], &[0, 2]), "0\na\nB\nc\n9\n");
        assert_eq!(
            without(&changed, &[0, 1, 2], &[1, 2]),
            "0\na\nA\nb\nc\n9\n",
            "only what comes"
        );
        assert_eq!(
            without(&changed, &[1, 2], &[0, 1, 2]),
            "0\nb\nc\n9\n",
            "only what goes"
        );
        assert_eq!(without(&changed, &[], &[]), "0\nA\nB\nC\n9\n");
        let all = Lines::of(&changed.groups()[0]);
        assert_eq!(all, lines(&[0, 1, 2], &[0, 1, 2]));
        let nothing = changed.partial(&[Takes::Without(all)]);
        assert_eq!(nothing, b"0\na\nb\nc\n9\n");
        let added = difference("0\n9\n", "0\none\ntwo\nthree\n9\n");
        assert_eq!(without(&added, &[], &[1]), "0\none\nthree\n9\n");
    }

    /// G5: a last line without a line break gets one when a line comes after it, the one the file has.
    #[test]
    fn g5_gt26_the_last_line_without_a_line_break() {
        let unix = difference("0\nlast", "0\nLAST\nmore\n");
        assert_eq!(without(&unix, &[0], &[0]), "0\nlast\nmore\n");
        assert_eq!(without(&unix, &[0], &[0, 1]), "0\nlast");
        let windows = difference("0\r\nlast", "0\r\nLAST\r\nmore");
        assert_eq!(without(&windows, &[0], &[0]), "0\r\nlast\r\nmore");
    }
}
