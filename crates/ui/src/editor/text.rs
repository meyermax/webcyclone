//! The text of a document as the core sees it (docs/decisions/0021, 0024): a snapshot of each version that any thread
//! may read, the positions of the contract (`text.wit`: lines from zero, characters in UTF-16), and what one version
//! changed of the one before — found by comparing them, since the field of Rune edits its text in place.
//!
//! A document has `\n` for every line break (`webcyclone_core::documents::text_file`). The scans go a word at a time:
//! a file of 200 000 lines is several megabytes, and a keystroke has a few milliseconds (`docs/decisions/0034`).

use std::{ops::Range as Offsets, sync::Arc};

use webcyclone_core::{
    api::text::{Position, Range, TextEdit},
    documents::TextSnapshot,
};

/// One version of a text, shared by the tab and the store of the documents.
pub struct Snapshot {
    text: Arc<str>,
    /// A place whose line is known, the caret (see [`line_near`]): the store is asked where the caret is several times for
    /// each key.
    near: (usize, usize),
}

impl Snapshot {
    pub fn new(text: Arc<str>, near: (usize, usize)) -> Self {
        Self { text, near }
    }
}

impl TextSnapshot for Snapshot {
    fn text(&self) -> String {
        self.text.to_string()
    }

    fn position(&self, offset: usize) -> Position {
        position_near(&self.text, offset, self.near)
    }
}

/// The number of `\n` in `bytes`, eight bytes at a time.
pub fn count_line_feeds(bytes: &[u8]) -> usize {
    let (chunks, rest) = bytes.as_chunks::<8>();
    let mut count = 0;
    for chunk in chunks {
        let word = u64::from_le_bytes(*chunk) ^ 0x0a0a_0a0a_0a0a_0a0a;
        // A zero byte of `word` is a line feed of the chunk.
        let low = (word & 0x7f7f_7f7f_7f7f_7f7f).wrapping_add(0x7f7f_7f7f_7f7f_7f7f);
        let zero = !(low | word | 0x7f7f_7f7f_7f7f_7f7f);
        count += zero.count_ones() as usize;
    }
    count + rest.iter().filter(|&&byte| byte == b'\n').count()
}

/// The position of a byte offset of a text with `\n` line breaks. An offset inside a character is the start of it, one
/// past the end the end of the text.
pub fn position(text: &str, offset: usize) -> Position {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text.as_bytes()[..offset];
    let line = count_line_feeds(before);
    let start = before
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |at| at + 1);
    let character: usize = text[start..offset].chars().map(char::len_utf16).sum();
    Position::new(saturated(line), saturated(character))
}

/// The line of a byte offset, counted from a place whose line is known (`anchor`: an offset and its line), so that a
/// place near the anchor costs as much as the text between them.
pub fn line_near(text: &str, offset: usize, anchor: (usize, usize)) -> usize {
    let bytes = text.as_bytes();
    let offset = offset.min(bytes.len());
    let (at, line) = (anchor.0.min(bytes.len()), anchor.1);
    if offset >= at {
        line + count_line_feeds(&bytes[at..offset])
    } else {
        line - count_line_feeds(&bytes[offset..at])
    }
}

/// [`position`], counted from a place whose line is known (see [`line_near`]).
pub fn position_near(text: &str, offset: usize, anchor: (usize, usize)) -> Position {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let line = line_near(text, offset, anchor);
    let start = text.as_bytes()[..offset]
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |at| at + 1);
    Position::new(saturated(line), saturated(utf16(&text[start..offset])))
}

/// The byte offset of a position of a text with `\n` line breaks: a line past the end is the end of the text, a
/// character past the end of its line the end of the line, one inside a character the start of it.
pub fn offset(text: &str, position: Position) -> usize {
    match start_of(text.as_bytes(), position.line as usize) {
        Some(start) => in_the_line(text, start, position.character),
        None => text.len(),
    }
}

/// Where the line `line` of a text starts; `None` when there are fewer lines. The lines of a block are counted, and only the
/// block that has the line is gone through.
fn start_of(bytes: &[u8], line: usize) -> Option<usize> {
    const BLOCK: usize = 4096;
    let (mut at, mut left) = (0, line);
    while left > 0 {
        let block = &bytes[at..bytes.len().min(at + BLOCK)];
        let count = count_line_feeds(block);
        if count >= left {
            for _ in 0..left {
                at += memchr_line_feed(&bytes[at..])? + 1;
            }
            return Some(at);
        }
        if block.is_empty() {
            return None;
        }
        (at, left) = (at + block.len(), left - count);
    }
    Some(at)
}

/// Whether two texts are the same one: a comparison goes over all of both when they are.
pub fn is_the_same(a: &str, b: &str) -> bool {
    #[cfg(test)]
    if a.len() == b.len() {
        COMPARED.with(|compared| compared.set(compared.get() + 1));
    }
    a == b
}

#[cfg(test)]
thread_local! {
    /// How often [`is_the_same`] went over two texts — of another length they are not the same at once —, for the tests that
    /// count the walks of a frame.
    pub static COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The offsets of many positions of one text: each is counted from the one before it, so a list in the order of the text
/// costs one walk, and not one for each.
pub struct Places<'a> {
    text: &'a str,
    /// Where the line found last starts, and its number.
    last: (usize, usize),
}

impl<'a> Places<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, last: (0, 0) }
    }

    /// [`offset`] of a position.
    pub fn offset(&mut self, position: Position) -> usize {
        let line = position.line as usize;
        if line < self.last.1 {
            self.last = (0, 0);
        }
        let (at, known) = self.last;
        let Some(start) = start_of(&self.text.as_bytes()[at..], line - known) else {
            return self.text.len();
        };
        self.last = (at + start, line);
        in_the_line(self.text, at + start, position.character)
    }
}

/// [`offset`], counted from a place whose line is known (see [`line_near`]).
pub fn offset_near(text: &str, position: Position, anchor: (usize, usize)) -> usize {
    let bytes = text.as_bytes();
    let line_of = |at: usize| bytes[..at].iter().rposition(|&byte| byte == b'\n');
    let (mut start, wanted) = (anchor.0.min(bytes.len()), position.line as usize);
    start = line_of(start).map_or(0, |at| at + 1);
    for _ in wanted..anchor.1 {
        start = line_of(start.saturating_sub(1)).map_or(0, |at| at + 1);
    }
    for _ in anchor.1..wanted {
        match memchr_line_feed(&bytes[start..]) {
            Some(at) => start += at + 1,
            None => return text.len(),
        }
    }
    in_the_line(text, start, position.character)
}

/// The byte offset of a character, in UTF-16, of the line that starts at `start`.
fn in_the_line(text: &str, start: usize, character: u32) -> usize {
    let end = memchr_line_feed(&text.as_bytes()[start..]).map_or(text.len(), |at| start + at);
    let mut left = character as usize;
    for (at, character) in text[start..end].char_indices() {
        if left < character.len_utf16() {
            return start + at;
        }
        left -= character.len_utf16();
    }
    end
}

/// Where the line `lines` lines after the one that starts at `from` starts; the end of the text when there is none.
pub fn line_start(text: &str, from: usize, lines: usize) -> usize {
    start_of(&text.as_bytes()[from..], lines).map_or(text.len(), |start| from + start)
}

fn memchr_line_feed(bytes: &[u8]) -> Option<usize> {
    bytes.iter().position(|&byte| byte == b'\n')
}

fn saturated(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// How many bytes `a` and `b` share at their start, a whole number of characters.
fn common_prefix(a: &str, b: &str) -> usize {
    let (left, right) = (a.as_bytes(), b.as_bytes());
    let length = left.len().min(right.len());
    let mut at = 0;
    // Slices compare as `memcmp`: blocks first, then the bytes of the block that differs.
    const BLOCK: usize = 4096;
    while at + BLOCK <= length && left[at..at + BLOCK] == right[at..at + BLOCK] {
        at += BLOCK;
    }
    while at < length && left[at] == right[at] {
        at += 1;
    }
    while !a.is_char_boundary(at) || !b.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// How many bytes `a` and `b` share at their end after `prefix`, a whole number of characters.
fn common_suffix(a: &str, b: &str, prefix: usize) -> usize {
    let (left, right) = (a.as_bytes(), b.as_bytes());
    let length = (left.len() - prefix).min(right.len() - prefix);
    let mut count = 0;
    const BLOCK: usize = 4096;
    while count + BLOCK <= length
        && left[left.len() - count - BLOCK..left.len() - count]
            == right[right.len() - count - BLOCK..right.len() - count]
    {
        count += BLOCK;
    }
    while count < length && left[left.len() - count - 1] == right[right.len() - count - 1] {
        count += 1;
    }
    while !a.is_char_boundary(a.len() - count) || !b.is_char_boundary(b.len() - count) {
        count -= 1;
    }
    count
}

/// The one edit that makes `after` of `before`: the bytes of `before` it replaces and the new text. `None` when they are
/// the same.
pub fn difference(before: &str, after: &str) -> Option<(Offsets<usize>, String)> {
    if before.len() == after.len() && before == after {
        return None;
    }
    let prefix = common_prefix(before, after);
    let suffix = common_suffix(before, after, prefix);
    let replaced = prefix..before.len() - suffix;
    Some((replaced, after[prefix..after.len() - suffix].to_owned()))
}

/// What a new version changed: the edit as the event `changed` tells it, the bytes of the text before it replaced, and
/// how many lines it added (fewer than zero: removed).
pub struct Change {
    pub edit: TextEdit,
    pub replaced: Offsets<usize>,
    pub inserted: usize,
    pub lines: isize,
}

/// [`difference`] as the event `changed` tells it: a range of positions of `before` and the new text. `anchor` is a
/// place of `before` whose line is known (see [`line_near`]).
pub fn change(before: &str, after: &str, anchor: (usize, usize)) -> Option<Change> {
    let (replaced, new_text) = difference(before, after)?;
    let start = position_near(before, replaced.start, anchor);
    // The end is counted from the start: the scan of the text before it is not done twice.
    let end = if replaced.is_empty() {
        start
    } else {
        let inside = &before[replaced.start..replaced.end];
        let lines = count_line_feeds(inside.as_bytes());
        let character = match inside.rfind('\n') {
            Some(at) => utf16(&inside[at + 1..]),
            None => start.character as usize + utf16(inside),
        };
        Position::new(start.line + saturated(lines), saturated(character))
    };
    let removed = count_line_feeds(&before.as_bytes()[replaced.clone()]) as isize;
    let added = count_line_feeds(new_text.as_bytes()) as isize;
    Some(Change {
        inserted: new_text.len(),
        replaced,
        lines: added - removed,
        edit: TextEdit {
            range: Range::new(start, end),
            new_text,
        },
    })
}

fn utf16(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The edits of `old` that make `new` by whole lines: the lines both start and end with stay, the ones between are
/// replaced. A caret on a line that stays stays there (ED-5, a reload from the disk).
pub fn line_edits(old: &str, new: &str) -> Vec<(Offsets<usize>, String)> {
    let Some((replaced, _)) = difference(old, new) else {
        return Vec::new();
    };
    // Out to the whole lines around the difference.
    let start = old[..replaced.start].rfind('\n').map_or(0, |at| at + 1);
    let from_end = old.len() - replaced.end;
    let old_end = match old[replaced.end..].find('\n') {
        Some(at) => replaced.end + at + 1,
        None => old.len(),
    };
    let tail = old.len() - old_end;
    // The same lines at the end of the new text: what the old one has after `old_end`.
    let new_end = new.len() - tail.min(from_end);
    let new_end = new_end.max(start);
    vec![(start..old_end, new[start..new_end].to_owned())]
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::positions;

    use super::*;

    const TEXT: &str = "one\nдва 👋\n\nfour\n";

    /// PL-7: the positions of the editor are the ones of the contract, for every offset of a text that is not ASCII.
    #[test]
    fn ru5_pl7_positions_are_the_ones_of_the_contract() {
        for at in 0..=TEXT.len() + 2 {
            assert_eq!(position(TEXT, at), positions::position(TEXT, at), "{at}");
        }
        for line in 0..6 {
            for character in 0..8 {
                let place = Position::new(line, character);
                assert_eq!(
                    offset(TEXT, place),
                    positions::offset(TEXT, place),
                    "{place:?}"
                );
            }
        }
        // The same from any place whose line is known, before it and after it.
        for (near, _) in TEXT.char_indices().chain([(TEXT.len(), ' ')]) {
            let near = (near, count_line_feeds(&TEXT.as_bytes()[..near]));
            let snapshot = Snapshot::new(TEXT.into(), near);
            for at in 0..=TEXT.len() + 2 {
                let found = snapshot.position(at);
                assert_eq!(found, positions::position(TEXT, at), "{at} from {near:?}");
            }
            for (line, character) in (0..6).flat_map(|line| (0..8).map(move |at| (line, at))) {
                let place = Position::new(line, character);
                assert_eq!(
                    offset_near(TEXT, place, near),
                    positions::offset(TEXT, place),
                    "{place:?} from {near:?}"
                );
            }
        }
        assert_eq!(count_line_feeds(TEXT.repeat(9).as_bytes()), 36);
    }

    /// NFR-1: the lines are found by blocks, and the places of a list one from another: both say what a walk from line to line
    /// does.
    #[test]
    fn nfr1_the_places_of_a_long_text_are_the_ones_of_its_lines() {
        let line = |n: usize| match n % 7 {
            0 => String::new(),
            1 => "é🚀 ends".to_owned(),
            _ => format!("line {n} {}", "x".repeat(n % 90)),
        };
        // Longer than several blocks, with and without a line break at the end.
        for text in [
            (0..900).map(line).collect::<Vec<_>>().join("\n"),
            (0..900).map(|n| line(n) + "\n").collect(),
            String::new(),
            "\n".repeat(5000),
        ] {
            // Line by line, as nobody could get it wrong.
            let slow = |at: Position| {
                let mut start = 0;
                for (number, line) in text.split('\n').enumerate() {
                    if number == at.line as usize {
                        let mut left = at.character as usize;
                        for (offset, letter) in line.char_indices() {
                            if left < letter.len_utf16() {
                                return start + offset;
                            }
                            left -= letter.len_utf16();
                        }
                        return start + line.len();
                    }
                    start += line.len() + 1;
                }
                text.len()
            };
            let mut places = Places::new(&text);
            // In the order of the text, back, far ahead and past the end.
            for line in (0..900)
                .step_by(13)
                .chain([3, 899, 898, 0, 901, 5, 4999, 5000, 9000, 1])
            {
                for character in [0, 1, 2, 3, 40, 500] {
                    let at = Position::new(line, character);
                    assert_eq!(offset(&text, at), slow(at), "{at:?}");
                    assert_eq!(places.offset(at), slow(at), "{at:?} after others");
                }
            }
        }
    }

    /// NFR-1: the text before the place that is known is not read, so a key in the middle of a long file costs as much as
    /// one at its start: a line that is wrong there stays wrong by as much.
    #[test]
    fn sa_nfr1_a_place_is_counted_from_the_one_that_is_known() {
        let near = (TEXT.len(), 1000);
        let snapshot = Snapshot::new(TEXT.into(), near);
        assert_eq!(snapshot.position(TEXT.len()), Position::new(1000, 0));
        assert_eq!(snapshot.position(1), Position::new(996, 1));
        assert_eq!(offset_near(TEXT, Position::new(1000, 0), near), TEXT.len());
        let four = TEXT.find("four").unwrap();
        assert_eq!(offset_near(TEXT, Position::new(999, 1), near), four + 1);
    }

    /// PL-6: the change of one version to the next is the one edit between their common start and end, in positions of
    /// the text before; applied to it, it gives the text after.
    #[test]
    fn ru5_pl6_a_change_is_the_edit_between_the_common_start_and_end() {
        let long = "x".repeat(10_000);
        for (before, after) in [
            ("let a = 1;\n", "let ab = 1;\n"),
            ("let a = 1;\n", "let  = 1;\n"),
            ("one\nдва 👋\n", "one\nдва 👋👋\n"),
            ("one\nдва\nthree", "one\nthree"),
            ("", "new\ntext"),
            ("text", ""),
            ("aaaa", "aaaaa"),
            (&format!("{long}\nend"), &format!("{long}\nthe end")),
        ] {
            // From the start, and from the end of the text before, as the line of the caret does.
            let end = (before.len(), count_line_feeds(before.as_bytes()));
            for anchor in [(0, 0), end] {
                let found = change(before, after, anchor).unwrap();
                let edit = found.edit;
                assert_eq!(
                    positions::apply(before, std::slice::from_ref(&edit)).unwrap(),
                    after,
                    "{before:?} → {after:?}: {edit:?}"
                );
                let lines = |text: &str| count_line_feeds(text.as_bytes()) as isize;
                assert_eq!(
                    found.lines,
                    lines(after) - lines(before),
                    "{before:?} → {after:?}"
                );
            }
        }
        assert!(change("same", "same", (0, 0)).is_none());
        let edit = change("one\nдва 👋\n", "one\nдва 👋!\n", (0, 0))
            .unwrap()
            .edit;
        assert_eq!(
            edit.range,
            Range::new(Position::new(1, 6), Position::new(1, 6))
        );
        assert_eq!(edit.new_text, "!");
        for at in 0..=TEXT.len() {
            for anchor in [(0, 0), (TEXT.len(), 4), (4, 1)] {
                if TEXT.is_char_boundary(at) {
                    assert_eq!(
                        position_near(TEXT, at, anchor),
                        position(TEXT, at),
                        "{at} {anchor:?}"
                    );
                }
            }
        }
    }

    /// ED-5: a reload replaces the lines that changed and keeps the others, so a caret on them stays.
    #[test]
    fn ru5_ed5_the_edits_of_a_reload_make_the_text_of_the_disk_by_lines() {
        let old = "one\nдва\nthree 👋\nfour\nfive";
        for new in [
            "one\nдва\nthree 👋\nfour\nfive",
            "zero\none\nдва\nthree 👋\nfour\nfive",
            "one\nTWO\nthree 👋\nfour\nfive\nsix\n",
            "one\nfour\n",
            "",
            "five",
            "one\nдва\nthree 👋\nfour\nfive and more",
        ] {
            let mut text = old.to_owned();
            for (range, replacement) in line_edits(old, new).iter().rev() {
                text.replace_range(range.clone(), replacement);
            }
            assert_eq!(text, new, "{new:?}");
        }
        assert_eq!(
            line_edits(old, "one\nдва\nthree 👋\nчетыре\nfive"),
            [(22..27, "четыре\n".to_owned())],
            "the other lines stay"
        );
        assert_eq!(
            line_edits("one\ntwo three\nend", "one\ntwo four\nend"),
            [(4..14, "two four\n".to_owned())],
            "a change inside a line replaces the whole line"
        );
    }
}
