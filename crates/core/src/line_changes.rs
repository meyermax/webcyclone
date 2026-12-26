//! The lines of a document that differ from its base, the text the version control system has (GIT-1), and
//! the lines of the base that the lines of the document are (GIT-6). The editor keeps a document's groups,
//! moves them with every edit at once and compares the text with the base off the main thread
//! (docs/decisions/0050, 0054). Nothing here knows of windows.
//!
//! Lines are counted as the editor counts them: a line ends with `\n`, and the text of a document has `\n`
//! for every line break of its file (`documents::text_file`). The base is read the same way.

use std::ops::Range;

use crate::documents::text_file::{self, Encoding, Wanted};

pub mod words;

/// A base or a text bigger than this has no marks: its comparison would take long, and the base is kept in
/// memory. A file of 100 000 lines of code is 3–5 MiB.
pub const LARGEST: usize = 16 * 1024 * 1024;

/// A run of changed lines: the lines of the base that went, the lines of the document that came. Zero-based
/// and half-open; an empty side is the place of the other side's lines: a deletion is between two lines of
/// the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// What a group is, and its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Added,
    Modified,
    Deleted,
}

impl Group {
    pub fn kind(&self) -> Kind {
        match (self.old.is_empty(), self.new.is_empty()) {
            (true, _) => Kind::Added,
            (_, true) => Kind::Deleted,
            _ => Kind::Modified,
        }
    }

    /// Whether the group is at this line of the document: a deletion is at the line after it.
    pub fn touches(&self, line: usize) -> bool {
        match self.new.is_empty() {
            true => self.new.start == line,
            false => self.new.contains(&line),
        }
    }
}

/// The groups of `text` against `base`: Myers with the heuristics of git, as `git diff` shows them.
pub fn compare(base: &str, text: &str) -> Vec<Group> {
    let input = gix_imara_diff::InternedInput::new(base, text);
    let mut diff = gix_imara_diff::Diff::compute(gix_imara_diff::Algorithm::Myers, &input);
    diff.postprocess_lines(&input);
    let mut groups: Vec<Group> = Vec::new();
    for hunk in diff.hunks() {
        let old = hunk.before.start as usize..hunk.before.end as usize;
        let new = hunk.after.start as usize..hunk.after.end as usize;
        push(&mut groups, Group { old, new });
    }
    groups
}

/// Joins a group with the one before it when they touch: a replacement may come as a deletion and an
/// insertion.
fn push(groups: &mut Vec<Group>, group: Group) {
    if let Some(last) = groups.last_mut()
        && last.old.end == group.old.start
        && last.new.end == group.new.start
    {
        last.old.end = group.old.end;
        last.new.end = group.new.end;
        return;
    }
    groups.push(group);
}

/// An edit of the editor by its lines: the line it starts at, the line where the text it replaced ended,
/// the line where the new text ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineEdit {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
}

/// Moves the groups by an edit at once, before the text is compared again: the ones below go with their
/// lines, a group the edit touches covers the lines of the edit too. The next comparison says what really
/// changed. The groups stay in order and apart.
///
/// The unchanged lines that the edit took above the first group it touches and below the last one are lines of
/// the base, one for one: the old side of the group covers them too, so that a revert before the next
/// comparison puts them back with the group (review A, finding 19).
pub fn shift(groups: &mut Vec<Group>, edit: LineEdit) {
    let LineEdit {
        start,
        old_end,
        new_end,
    } = edit;
    let delta = new_end as isize - old_end as isize;
    let is_touched = |group: &Group| {
        group.new.start <= old_end
            && (group.new.end > start || (group.new.is_empty() && group.new.start == start))
    };
    let first = groups.iter().position(is_touched);
    let last = groups.iter().rposition(is_touched);
    if let (Some(first), Some(last)) = (first, last) {
        let above = groups[first].new.start.saturating_sub(start);
        groups[first].old.start = groups[first].old.start.saturating_sub(above);
        let below = (old_end + 1).saturating_sub(groups[last].new.end);
        groups[last].old.end += below;
    }
    let mut touched = false;
    for group in groups.iter_mut() {
        if group.new.start > old_end {
            group.new.start = group.new.start.saturating_add_signed(delta);
            group.new.end = group.new.end.saturating_add_signed(delta);
        } else if group.new.end > start || (group.new.is_empty() && group.new.start == start) {
            group.new.start = group.new.start.min(start);
            group.new.end = group.new.end.saturating_add_signed(delta).max(new_end + 1);
            touched = true;
        }
    }
    if touched {
        join_overlapping(groups);
    }
}

/// The same, and an edit that touches no group is a new one: the lines of the base are known before the next comparison.
pub fn shift_with_new(groups: &mut Vec<Group>, edit: LineEdit) {
    let old = base_line(groups, edit.start);
    shift(groups, edit);
    let is_known = groups.iter().any(|group| group.new.contains(&edit.start));
    if let Some(old) = old.filter(|_| !is_known) {
        let new = Group {
            old: old..old + edit.old_end - edit.start + 1,
            new: edit.start..edit.new_end + 1,
        };
        let place = groups.partition_point(|group| group.new.start < edit.start);
        groups.insert(place, new);
    }
}

fn join_overlapping(groups: &mut Vec<Group>) {
    let mut joined: Vec<Group> = Vec::with_capacity(groups.len());
    for group in groups.drain(..) {
        match joined.last_mut() {
            Some(last) if group.new.start < last.new.end => {
                last.old.end = last.old.end.max(group.old.end);
                last.new.end = last.new.end.max(group.new.end);
            }
            _ => joined.push(group),
        }
    }
    *groups = joined;
}

/// The line of the base that a line of the document is, if it is not changed.
pub fn base_line(groups: &[Group], line: usize) -> Option<usize> {
    // The last group that starts at the line or above it: the line is in it or after it.
    let count = groups.partition_point(|group| group.new.start <= line);
    let Some(group) = count.checked_sub(1).map(|last| &groups[last]) else {
        return Some(line);
    };
    match group.new.contains(&line) {
        true => None,
        false => Some(line - group.new.end + group.old.end),
    }
}

/// The group at a line of the document, as `Group::touches` says, and its index.
pub fn group_at(groups: &[Group], line: usize) -> Option<usize> {
    let from = groups.partition_point(|group| group.new.end.max(group.new.start + 1) <= line);
    let group = groups.get(from)?;
    group.touches(line).then_some(from)
}

/// The text of a base as the editor reads a document of the same encoding: `None` when it is not a text,
/// such as a binary file, or when it is bigger than [`LARGEST`]. A file in UTF-16 keeps its byte order mark
/// in the working tree; without one, the bytes are read in the order of the document. The base may be from before the
/// file was converted to UTF-16: a text in UTF-8 is read as one.
pub fn decode_base(bytes: &[u8], encoding: Encoding) -> Option<String> {
    if bytes.len() > LARGEST {
        return None;
    }
    let mark: &[u8] = match encoding {
        Encoding::Utf16Le => &[0xFF, 0xFE],
        Encoding::Utf16Be => &[0xFE, 0xFF],
        Encoding::Utf8 | Encoding::Utf8WithBom | Encoding::OneByte(_) => &[],
    };
    let has_mark = [[0xFF, 0xFE], [0xFE, 0xFF]]
        .iter()
        .any(|other| bytes.starts_with(other))
        || bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    let as_it_is = text_file::decode_wanted(bytes, Wanted::of(encoding));
    let file = match has_mark || mark.is_empty() || as_it_is.is_ok() {
        true => as_it_is,
        // UTF-16 has zero bytes in every line break and space, and a text in UTF-8 has none.
        false => text_file::decode(&[mark, bytes].concat()),
    };
    file.ok().map(|file| file.text)
}

/// The text of a base and where its lines start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    text: String,
    starts: Vec<usize>,
    revision: String,
}

impl Base {
    pub fn new(text: String, revision: String) -> Self {
        let mut starts = Vec::with_capacity(text.len() / 32 + 1);
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            starts.push(at);
            at += line.len();
        }
        Self {
            text,
            starts,
            revision,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the user reads about the base, such as a short commit id.
    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// How many lines it has; a line break at the end starts none.
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// Where a line begins, by the bytes of the text; the end of the text for one after the last.
    pub fn start_of(&self, line: usize) -> usize {
        self.starts.get(line).copied().unwrap_or(self.text.len())
    }

    /// The text of these lines with their line breaks.
    pub fn lines(&self, lines: Range<usize>) -> &str {
        let (start, end) = (self.start_of(lines.start), self.start_of(lines.end));
        &self.text[start..end.max(start)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(old: Range<usize>, new: Range<usize>) -> Group {
        Group { old, new }
    }

    /// GIT-1: an added, a changed and a deleted line, and what they are.
    #[test]
    fn git1_the_groups_are_the_added_changed_and_deleted_lines() {
        let base = "a\nb\nc\nd\ne\n";
        let text = "a\nnew\nb\nC\nd\n";
        let groups = compare(base, text);
        assert_eq!(
            groups,
            [group(1..1, 1..2), group(2..3, 3..4), group(4..5, 5..5)]
        );
        let kinds: Vec<_> = groups.iter().map(Group::kind).collect();
        assert_eq!(kinds, [Kind::Added, Kind::Modified, Kind::Deleted]);
        assert_eq!(compare(base, base), []);
    }

    /// GIT-1: a new file is all added; the line break at the end of a file counts.
    #[test]
    fn git1_a_new_file_is_added_and_the_last_line_break_counts() {
        assert_eq!(compare("", "a\nb\n"), [group(0..0, 0..2)]);
        assert_eq!(compare("", ""), []);
        assert_eq!(compare("a\nb", "a\nb\n"), [group(1..2, 1..2)]);
        assert_eq!(compare("a\nb\n", "a\nb"), [group(1..2, 1..2)]);
        assert_eq!(compare("a\nb\n", "a\n"), [group(1..2, 1..1)]);
    }

    /// GIT-1, AR-4: an edit moves the groups below it and widens the one it touches until the next
    /// comparison.
    #[test]
    fn git1_an_edit_moves_the_groups_at_once() {
        let mut groups = vec![group(2..3, 2..3), group(6..6, 8..9), group(9..10, 12..12)];
        // A line break typed in line 0: everything below goes one line down.
        shift(
            &mut groups,
            LineEdit {
                start: 0,
                old_end: 0,
                new_end: 1,
            },
        );
        assert_eq!(
            groups,
            [group(2..3, 3..4), group(6..6, 9..10), group(9..10, 13..13)]
        );
        // Typing in the changed line keeps it as it is.
        shift(
            &mut groups,
            LineEdit {
                start: 3,
                old_end: 3,
                new_end: 3,
            },
        );
        assert_eq!(groups[0], group(2..3, 3..4));
        // A deletion of lines 8..=10 joins the line before the added one with the line after it. The two
        // unchanged lines it took, 8 and 10, are lines of the base around the added one: the old side covers
        // them, a revert puts them back (review A, finding 19).
        shift(
            &mut groups,
            LineEdit {
                start: 8,
                old_end: 10,
                new_end: 8,
            },
        );
        assert_eq!(
            groups,
            [group(2..3, 3..4), group(5..7, 8..9), group(9..10, 11..11)]
        );
        // An edit right at the line of a deleted group (a line break in it) covers the new line, and the old
        // side the unchanged line it split.
        shift(
            &mut groups,
            LineEdit {
                start: 11,
                old_end: 11,
                new_end: 12,
            },
        );
        assert_eq!(groups[2], group(9..11, 11..13));
        // An edit over two groups joins them.
        shift(
            &mut groups,
            LineEdit {
                start: 3,
                old_end: 8,
                new_end: 3,
            },
        );
        assert_eq!(groups, [group(2..7, 3..4), group(9..11, 6..8)]);
    }

    /// GIT-1: the moved groups of a late comparison are the groups of the text it did not see.
    #[test]
    fn git1_a_late_comparison_with_the_edits_after_it_is_right() {
        let base: String = (0..200).map(|line| format!("line {line}\n")).collect();
        let mut text = base.replace("line 50\n", "fifty\n");
        let mut groups = compare(&base, &text);
        // Lines typed above the change while it was compared.
        text.insert_str(0, "one\ntwo\n");
        shift(
            &mut groups,
            LineEdit {
                start: 0,
                old_end: 0,
                new_end: 2,
            },
        );
        // The new lines are marked by the next comparison.
        assert_eq!(groups, compare(&base, &text)[1..]);
        assert_eq!(groups, [group(50..51, 52..53)]);
    }

    /// GIT-6: a line of the document is a line of the base unless it changed.
    #[test]
    fn git6_the_lines_of_the_document_are_lines_of_the_base() {
        let base = "a\nb\nc\nd\ne\n";
        let text = "a\nnew\nb\nC\nd\n";
        let groups = compare(base, text);
        let lines: Vec<_> = (0..6).map(|line| base_line(&groups, line)).collect();
        assert_eq!(
            lines,
            [Some(0), None, Some(1), None, Some(3), Some(5)],
            "{groups:?}"
        );
        assert_eq!(base_line(&[], 7), Some(7));
        assert_eq!(group_at(&groups, 1), Some(0));
        assert_eq!(group_at(&groups, 3), Some(1));
        assert_eq!(
            group_at(&groups, 5),
            Some(2),
            "the deletion is at the line after it"
        );
        assert_eq!(group_at(&groups, 4), None);
    }

    /// GIT-1, ED-5: the base is read as the document is: CRLF as one line break, the byte order mark not
    /// a part of the text, UTF-16 without the mark in the order of the document; a binary or a huge file
    /// has none.
    #[test]
    fn git1_the_base_is_read_in_the_encoding_of_the_document() {
        let crlf = "a\r\nб\r\n".as_bytes();
        assert_eq!(decode_base(crlf, Encoding::Utf8).as_deref(), Some("a\nб\n"));
        let marked = [&[0xEF, 0xBB, 0xBF], "a\n".as_bytes()].concat();
        assert_eq!(
            decode_base(&marked, Encoding::Utf8WithBom).as_deref(),
            Some("a\n")
        );
        let utf16: Vec<u8> = "я\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(
            decode_base(&utf16, Encoding::Utf16Le).as_deref(),
            Some("я\n")
        );
        // The file was converted since.
        assert_eq!(
            decode_base("я\n".as_bytes(), Encoding::Utf16Le).as_deref(),
            Some("я\n")
        );
        assert_eq!(decode_base(&[0, 1, 2], Encoding::Utf8), None);
        assert_eq!(decode_base(&vec![b'a'; LARGEST + 1], Encoding::Utf8), None);
        assert_eq!(decode_base(b"", Encoding::Utf8).as_deref(), Some(""));
    }

    /// GIT-1: the old text of a group, a last line without a line break too.
    #[test]
    fn git1_the_lines_of_a_base_have_their_line_breaks() {
        let base = Base::new("a\nb\nc".into(), "abc1234".into());
        assert_eq!(base.line_count(), 3);
        assert_eq!(base.lines(1..3), "b\nc");
        assert_eq!(base.lines(0..1), "a\n");
        assert_eq!(base.lines(3..3), "");
        assert_eq!(base.revision(), "abc1234");
        assert_eq!(Base::new(String::new(), String::new()).line_count(), 0);
    }
}
