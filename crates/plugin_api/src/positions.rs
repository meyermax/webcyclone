//! Positions in texts: the only unit of the API (`text.wit`) and the byte offsets Rust works with.
//!
//! Whoever needs them, the plugins and the core, takes them from here: the mistakes of such code are seen
//! only with a text that is not ASCII. A text that is kept in another way, such as the rope of the
//! editor, has faster ways; they must give the same.

use std::{error::Error, fmt, ops};

use crate::text::{Position, Range, TextEdit};

/// Where the lines of a text start. Made once, it answers for any number of positions of that text; a
/// changed text needs another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lines {
    /// Byte offsets; the first one is 0.
    starts: Vec<usize>,
}

impl Lines {
    pub fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut starts = vec![0];
        for (index, byte) in bytes.iter().enumerate() {
            match byte {
                b'\r' if bytes.get(index + 1) == Some(&b'\n') => {}
                b'\n' | b'\r' => starts.push(index + 1),
                _ => {}
            }
        }
        Self { starts }
    }

    /// At least one: the last line may be empty.
    pub fn count(&self) -> usize {
        self.starts.len()
    }

    /// The byte range of a line without its line break; absent past the end of the text.
    pub fn line(&self, text: &str, line: usize) -> Option<ops::Range<usize>> {
        let start = *self.starts.get(line)?;
        let end = match self.starts.get(line + 1) {
            Some(next) => {
                let line = &text[start..*next];
                let line = line.strip_suffix('\n').unwrap_or(line);
                start + line.strip_suffix('\r').unwrap_or(line).len()
            }
            None => text.len(),
        };
        Some(start..end)
    }

    /// The position of a byte offset. An offset inside a character is taken as the start of it, one
    /// inside a line break as the end of the line, one past the end as the end of the text.
    pub fn position(&self, text: &str, offset: usize) -> Position {
        let offset = floor(text, offset);
        let line = self.starts.partition_point(|start| *start <= offset) - 1;
        let content = self.line(text, line).unwrap_or(offset..offset);
        let offset = offset.min(content.end);
        Position::new(saturated(line), utf16_len(&text[content.start..offset]))
    }

    /// The byte offset of a position.
    pub fn offset(&self, text: &str, position: Position) -> usize {
        let Some(content) = self.line(text, position.line as usize) else {
            return text.len();
        };
        let mut left = position.character as usize;
        for (offset, character) in text[content.clone()].char_indices() {
            // A position inside of a character is the one before it.
            if left < character.len_utf16() {
                return content.start + offset;
            }
            left -= character.len_utf16();
        }
        content.end
    }

    pub fn range(&self, text: &str, offsets: ops::Range<usize>) -> Range {
        Range {
            start: self.position(text, offsets.start),
            end: self.position(text, offsets.end),
        }
    }

    pub fn offsets(&self, text: &str, range: Range) -> ops::Range<usize> {
        let start = self.offset(text, range.start);
        start..self.offset(text, range.end).max(start)
    }
}

/// [`Lines::position`] of a text for which one is enough.
pub fn position(text: &str, offset: usize) -> Position {
    Lines::new(text).position(text, offset)
}

/// [`Lines::offset`] of a text for which one is enough.
pub fn offset(text: &str, position: Position) -> usize {
    Lines::new(text).offset(text, position)
}

/// How many UTF-16 code units a text takes.
pub fn utf16_len(text: &str) -> u32 {
    saturated(text.encode_utf16().count())
}

/// Two edits of one list that change the same part of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overlap {
    pub first: Range,
    pub second: Range,
}

impl fmt::Display for Overlap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { first, second } = self;
        write!(f, "the edits of {first} and of {second} overlap")
    }
}

impl Error for Overlap {}

/// The text after edits whose ranges are all in `text` (`documents.document-edits`).
pub fn apply(text: &str, edits: &[TextEdit]) -> Result<String, Overlap> {
    let mut result = String::with_capacity(text.len());
    let mut end = 0;
    for (offsets, edit) in sorted(text, edits)? {
        result.push_str(&text[end..offsets.start]);
        result.push_str(&edit.new_text);
        end = offsets.end;
    }
    result.push_str(&text[end..]);
    Ok(result)
}

/// The same edits in an order in which they can be made one after another, so that each range is in the
/// text the edits before it left (`documents.document-change`).
pub fn in_sequence(text: &str, edits: &[TextEdit]) -> Result<Vec<TextEdit>, Overlap> {
    // From the end: an edit does not move what is before it.
    let edits = sorted(text, edits)?.into_iter().rev();
    Ok(edits.map(|(_, edit)| edit.clone()).collect())
}

/// The text after edits that are made one after another.
pub fn apply_in_sequence(text: &str, edits: &[TextEdit]) -> String {
    let mut text = text.to_owned();
    for edit in edits {
        let offsets = Lines::new(&text).offsets(&text, edit.range);
        text.replace_range(offsets, &edit.new_text);
    }
    text
}

/// The edits in the order of their places, with their byte offsets. At one position insertions keep the
/// order of the list and come before a replacement.
fn sorted<'a>(
    text: &str,
    edits: &'a [TextEdit],
) -> Result<Vec<(ops::Range<usize>, &'a TextEdit)>, Overlap> {
    let lines = Lines::new(text);
    let offsets = edits.iter().map(|edit| lines.offsets(text, edit.range));
    let mut sorted: Vec<_> = offsets.zip(edits).collect();
    sorted.sort_by_key(|(offsets, _)| (offsets.start, offsets.end));
    let overlapping = sorted
        .windows(2)
        .find(|pair| pair[1].0.start < pair[0].0.end);
    match overlapping {
        Some(pair) => Err(Overlap {
            first: pair[0].1.range,
            second: pair[1].1.range,
        }),
        None => Ok(sorted),
    }
}

/// The start of the character the offset is in.
fn floor(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// A text with more lines or a longer line than this is not a text anybody edits.
fn saturated(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cyrillic takes one unit and two bytes, the emoji two units and four bytes, the family is five
    /// characters. All the line breaks, also the ones that are not: a line separator, a vertical tab.
    const TEXTS: &[&str] = &[
        "",
        "plain",
        "\n",
        "\r",
        "\r\n",
        "\n\r",
        "\r\r\n\n",
        "const a = 1;\nconst b = 2;\n",
        "const привет = 'мир';\r\nпока",
        "😀 привет\nlet 👋x = '👩‍👩‍👧';\rй = и\u{306}\r\n\r\nend 🎉",
        "a\u{2028}b\u{b}c\u{85}d\ne",
        "🎉",
    ];

    /// Knows nothing about tables of lines: reads the units of the text one by one, the way a server
    /// written in JavaScript does.
    fn reference(text: &str, offset: usize) -> Position {
        let units: Vec<u16> = text[..offset].encode_utf16().collect();
        let after: Option<char> = text[offset..].chars().next();
        let mut position = Position::new(0, 0);
        for (index, unit) in units.iter().enumerate() {
            let next = units.get(index + 1).copied();
            let next = next.or_else(|| after.map(|next| next as u32 as u16));
            match *unit {
                0x0d if next == Some(0x0a) => {}
                0x0a | 0x0d => position = Position::new(position.line + 1, 0),
                _ => position.character += 1,
            }
        }
        position
    }

    fn boundaries(text: &str) -> impl Iterator<Item = usize> {
        (0..=text.len()).filter(|offset| text.is_char_boundary(*offset))
    }

    #[test]
    fn ed7_positions_are_lines_and_utf16_units() {
        let text = "const 👋 = 'мир';\r\nй\rx";
        for (part, line, character) in [
            ("const", 0, 0),
            ("👋", 0, 6),
            (" = ", 0, 8),
            ("мир", 0, 12),
            ("ир", 0, 13),
            (";", 0, 16),
            ("й", 1, 0),
            ("x", 2, 0),
        ] {
            let offset = text.find(part).unwrap();
            let expected = Position::new(line, character);
            assert_eq!(position(text, offset), expected, "{part}");
            assert_eq!(super::offset(text, expected), offset, "{part}");
        }
    }

    #[test]
    fn ed7_every_offset_has_the_position_of_the_reference_and_comes_back() {
        for text in TEXTS {
            let lines = Lines::new(text);
            for offset in boundaries(text) {
                // Between the two characters of a line break: the end of the line.
                let is_inside = text[..offset].ends_with('\r') && text[offset..].starts_with('\n');
                let expected = if is_inside { offset - 1 } else { offset };
                let position = lines.position(text, offset);
                assert_eq!(position, reference(text, expected), "{text:?} at {offset}");
                assert_eq!(lines.offset(text, position), expected, "{text:?}");
            }
        }
    }

    #[test]
    fn ed7_an_offset_inside_a_character_is_the_start_of_it() {
        let text = "й😀";
        for (offset, character) in [(0, 0), (1, 0), (2, 1), (3, 1), (5, 1), (6, 3), (100, 3)] {
            let expected = Position::new(0, character);
            assert_eq!(position(text, offset), expected, "{offset}");
        }
    }

    #[test]
    fn ed7_a_position_between_two_units_is_the_one_before_the_character() {
        let text = "a😀b";
        for (character, expected) in [(0, 0), (1, 1), (2, 1), (3, 5), (4, 6), (5, 6)] {
            let position = Position::new(0, character);
            assert_eq!(offset(text, position), expected, "{character}");
        }
    }

    #[test]
    fn ed7_a_position_past_the_end_is_the_end_of_the_line_or_of_the_text() {
        let text = "ab\r\nй\rc\n";
        for (line, character, expected) in [
            (0, 2, 2),
            (0, 3, 2),
            (0, u32::MAX, 2),
            (1, 9, 6),
            (2, 9, 8),
            (3, 0, 9),
            (3, 9, 9),
            (4, 0, 9),
            (u32::MAX, u32::MAX, 9),
        ] {
            let position = Position::new(line, character);
            assert_eq!(offset(text, position), expected, "{position}");
        }
    }

    #[test]
    fn ed7_the_lines_are_the_ones_of_the_protocol() {
        for (text, expected) in [
            ("", vec![""]),
            ("a", vec!["a"]),
            ("a\n", vec!["a", ""]),
            ("a\r\nb\rc\nd", vec!["a", "b", "c", "d"]),
            ("\r\r\n\n", vec!["", "", "", ""]),
            ("\n\r", vec!["", "", ""]),
            ("a\u{2028}b\u{b}c", vec!["a\u{2028}b\u{b}c"]),
        ] {
            let lines = Lines::new(text);
            let found = (0..lines.count()).map(|line| &text[lines.line(text, line).unwrap()]);
            assert_eq!(found.collect::<Vec<_>>(), expected, "{text:?}");
            assert_eq!(lines.line(text, lines.count()), None);
        }
    }

    /// A range that a server sends as the whole text, and one whose end is before its start.
    #[test]
    fn ed7_a_range_never_ends_before_it_starts() {
        let text = "ab\ncd";
        let lines = Lines::new(text);
        let range = |start: (u32, u32), end: (u32, u32)| {
            Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1))
        };
        assert_eq!(lines.offsets(text, range((0, 0), (9, 0))), 0..5);
        assert_eq!(lines.offsets(text, range((1, 1), (0, 0))), 4..4);
        assert_eq!(lines.range(text, 1..4), range((0, 1), (1, 1)));
    }

    fn edit(start: (u32, u32), end: (u32, u32), new_text: &str) -> TextEdit {
        TextEdit {
            range: Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1)),
            new_text: new_text.into(),
        }
    }

    /// The edits are listed in any order and their ranges are in the text before all of them.
    #[test]
    fn pl7_edits_of_one_text_are_made_together() {
        let text = "let 👋 = имя;\r\nимя();";
        let edits = [
            edit((1, 0), (1, 3), "name"),
            edit((0, 4), (0, 6), "wave"),
            edit((0, 9), (0, 12), "name"),
            edit((1, 6), (1, 6), "\n// end"),
        ];
        let expected = "let wave = name;\r\nname();\n// end";
        assert_eq!(apply(text, &edits).unwrap(), expected);

        let sequence = in_sequence(text, &edits).unwrap();
        assert_eq!(apply_in_sequence(text, &sequence), expected);
    }

    #[test]
    fn pl7_insertions_at_one_position_keep_their_order_and_come_before_a_replacement() {
        let text = "abc";
        let edits = [
            edit((0, 1), (0, 2), "X"),
            edit((0, 1), (0, 1), "1"),
            edit((0, 1), (0, 1), "2"),
            edit((0, 2), (0, 2), "3"),
        ];
        assert_eq!(apply(text, &edits).unwrap(), "a12X3c");
        let sequence = in_sequence(text, &edits).unwrap();
        assert_eq!(apply_in_sequence(text, &sequence), "a12X3c");
    }

    #[test]
    fn pl7_edits_that_overlap_are_refused() {
        let text = "abcdef";
        for (first, second) in [((0, 3), (2, 4)), ((1, 5), (2, 3)), ((2, 4), (2, 5))] {
            let edits = [
                edit((0, second.0), (0, second.1), "x"),
                edit((0, first.0), (0, first.1), "y"),
            ];
            let overlap = apply(text, &edits).unwrap_err();
            assert_eq!(overlap, in_sequence(text, &edits).unwrap_err());
            assert_eq!(overlap.first.start.character, first.0);
        }
        // Past the end of the line the two ranges are the same place.
        let edits = [edit((0, 5), (0, 99), "x"), edit((0, 0), (0, 5), "y")];
        assert_eq!(apply(text, &edits).unwrap(), "yx");
        let message = apply(text, &[edit((0, 0), (0, 3), ""), edit((0, 2), (0, 4), "")]);
        assert_eq!(
            message.unwrap_err().to_string(),
            "the edits of 0:0-0:3 and of 0:2-0:4 overlap"
        );
    }

    /// The order in which a plugin gets the edits of a change.
    #[test]
    fn pl6_edits_in_sequence_count_from_the_text_the_last_one_left() {
        let edits = [edit((0, 0), (0, 0), "🎉\r\n"), edit((1, 1), (1, 2), "й")];
        assert_eq!(apply_in_sequence("abc", &edits), "🎉\r\naйc");
    }

    #[test]
    fn ed7_the_length_is_in_utf16_units() {
        for (text, expected) in [("", 0), ("abc", 3), ("мир", 3), ("👋", 2), ("👩‍👩‍👧", 8)]
        {
            assert_eq!(utf16_len(text), expected, "{text}");
        }
    }
}
