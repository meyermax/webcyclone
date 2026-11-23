//! Position units at the client boundary.
//!
//! Three units meet here, and they only agree on ASCII text:
//!
//! | Who | Type | Column unit |
//! | --- | --- | --- |
//! | Language server | `lsp_types::Position` on the wire | UTF-16 code units |
//! | Editor, edits | `Point` in `InputEdit`, all offsets | UTF-8 bytes |
//! | Editor, LSP hooks | `lsp_types::Position` passed to `RopeExt::position_to_offset` | Unicode scalar values |
//!
//! The editor row is checked against gpui-base 0.11.0 by the tests below
//! (`src/input/base/rope_ext.rs`): the two research notes of stage 0 disagreed
//! on bytes versus characters because the editor uses both. `"👋"` is 4 bytes,
//! 2 UTF-16 units and 1 scalar value, so no two of the units match on it.
//!
//! Rule of this module: everything the client sends is converted from byte
//! offsets with [`offset_to_lsp`]; everything the editor will interpret is
//! converted with [`lsp_to_editor_position`]; our own code turns server
//! positions into byte offsets with [`lsp_to_offset`].

use std::ops::Range;

use gpui_kit::component::input::{Position, Rope, RopeExt as _};
use ropey::LineType;

/// How the protocol counts lines: `\n`, `\r\n` and a lone `\r` each end
/// one. The editor's rows split on `\n` only, so in a file with a lone `\r`
/// an editor row and a server line are different things, and every line
/// number that crosses the client boundary is computed here, from byte
/// offsets, with this line type. (`tsc --lsp` 7.0.2 follows the protocol:
/// checked by `tsc_nav_3_a_lone_carriage_return_is_a_line_break_for_the_server`.)
const SERVER_LINES: LineType = LineType::LF_CR;

/// Byte range of server line `line` without its line break, or `None` past
/// the end of the document.
fn server_line(text: &Rope, line: usize) -> Option<Range<usize>> {
    if line >= text.len_lines(SERVER_LINES) {
        return None;
    }
    let start = text.line_to_byte_idx(line, SERVER_LINES);
    let mut end = if line + 1 < text.len_lines(SERVER_LINES) {
        text.line_to_byte_idx(line + 1, SERVER_LINES)
    } else {
        text.len()
    };
    // Line breaks are ASCII, so stepping back over them stays on character boundaries.
    if end > start && text.byte(end - 1) == b'\n' {
        end -= 1;
    }
    if end > start && text.byte(end - 1) == b'\r' {
        end -= 1;
    }
    Some(start..end)
}

/// Byte offset → position for the server (UTF-16 column).
///
/// An offset inside a character is moved back to its start, an offset inside
/// a line break to the end of the line's text, and an offset past the end
/// gives the end of the document.
pub fn offset_to_lsp(text: &Rope, offset: usize) -> Position {
    let offset = text.floor_char_boundary(offset.min(text.len()));
    let line = text.byte_to_line_idx(offset, SERVER_LINES);
    let content = server_line(text, line).unwrap_or(offset..offset);
    let offset = offset.clamp(content.start, content.end);
    let column = text.byte_to_utf16_idx(offset) - text.byte_to_utf16_idx(content.start);
    Position::new(line as u32, column as u32)
}

/// Byte range → range for the server.
pub fn range_to_lsp(text: &Rope, range: Range<usize>) -> lsp_types::Range {
    lsp_types::Range::new(
        offset_to_lsp(text, range.start),
        offset_to_lsp(text, range.end),
    )
}

/// Position from the server (UTF-16 column) → byte offset.
///
/// The protocol asks for clamping: a column past the end of the line means
/// the end of the line, a line past the end means the end of the document. A
/// column in the middle of a surrogate pair is moved back to the character
/// start, so the result is always a character boundary.
pub fn lsp_to_offset(text: &Rope, position: Position) -> usize {
    let Some(content) = server_line(text, position.line as usize) else {
        return text.len();
    };
    let line = text.slice(content.clone());
    let column = (position.character as usize).min(line.len_utf16());
    content.start + line.floor_char_boundary(line.utf16_to_byte_idx(column))
}

/// Range from the server → byte range.
#[cfg(test)]
pub fn lsp_range_to_offsets(text: &Rope, range: lsp_types::Range) -> Range<usize> {
    let start = lsp_to_offset(text, range.start);
    let end = lsp_to_offset(text, range.end);
    start..end.max(start)
}

/// Position from the server → the position the editor expects in its LSP
/// hooks (completion `textEdit`, `originSelectionRange`): same row, column in
/// Unicode scalar values.
pub fn lsp_to_editor_position(text: &Rope, position: Position) -> Position {
    text.offset_to_position(lsp_to_offset(text, position))
}

/// Range from the server → range in the editor's own position unit.
pub fn lsp_range_to_editor(text: &Rope, range: lsp_types::Range) -> lsp_types::Range {
    lsp_types::Range::new(
        lsp_to_editor_position(text, range.start),
        lsp_to_editor_position(text, range.end),
    )
}

/// Byte range → range in the editor's own position unit.
pub fn offsets_to_editor_range(text: &Rope, range: Range<usize>) -> lsp_types::Range {
    lsp_types::Range::new(
        text.offset_to_position(range.start),
        text.offset_to_position(range.end),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::Point;

    use super::*;

    /// Lines that mix ASCII, Cyrillic (2 bytes, 1 UTF-16 unit), emoji outside
    /// the BMP (4 bytes, 2 units), a ZWJ sequence and a combining mark.
    const SAMPLE: &str = "const a = 1;\n\
        const привет = 'мир';\n\
        const wave = '👋'; wave;\n\
        // 👩‍💻 пишет код, й = и + \u{306}\n\
        \n\
        last 🎉";

    /// Reference implementation that knows nothing about ropes: walks the
    /// string, ends a line at `\n`, `\r\n` or a lone `\r` as the protocol
    /// says, and counts UTF-16 units of the line's text before `offset`.
    fn reference_position(text: &str, offset: usize) -> Position {
        let (mut line, mut column) = (0u32, 0u32);
        let mut characters = text.char_indices().peekable();
        while let Some((index, character)) = characters.next() {
            if index >= offset {
                break;
            }
            match character {
                '\r' if matches!(characters.peek(), Some((_, '\n'))) => {
                    // The pair is one break; an offset between the two stays at the line end.
                    if index + 1 < offset {
                        characters.next();
                        (line, column) = (line + 1, 0);
                    }
                }
                '\r' | '\n' => (line, column) = (line + 1, 0),
                _ => column += character.len_utf16() as u32,
            }
        }
        Position::new(line, column)
    }

    fn char_boundaries(text: &str) -> impl Iterator<Item = usize> + '_ {
        text.char_indices()
            .map(|(offset, _)| offset)
            .chain(std::iter::once(text.len()))
    }

    #[test]
    fn nav_2_editor_units_point_column_is_bytes_and_position_column_is_chars() {
        // Settles the disagreement of the two research notes, against the real crate.
        let rope = Rope::from("я👋x\nвторая");
        let x = "я👋".len();
        assert_eq!(x, 6);

        // `Point` (used by `InputEdit`) counts bytes.
        assert_eq!(rope.offset_to_point(x), Point::new(0, 6));
        assert_eq!(rope.point_to_offset(Point::new(0, 6)), x);
        // The editor's `Position` counts Unicode scalar values: я, 👋.
        assert_eq!(rope.offset_to_position(x), Position::new(0, 2));
        assert_eq!(rope.position_to_offset(&Position::new(0, 2)), x);
        // The server counts UTF-16 code units: я is 1, 👋 is 2.
        assert_eq!(offset_to_lsp(&rope, x), Position::new(0, 3));

        // Feeding a server column to the editor unconverted lands one character too far.
        assert_eq!(rope.position_to_offset(&Position::new(0, 3)), x + 1);
    }

    #[test]
    fn nav_2_offsets_convert_to_utf16_columns_on_cyrillic_and_emoji() {
        let rope = Rope::from(SAMPLE);
        for offset in char_boundaries(SAMPLE) {
            assert_eq!(
                offset_to_lsp(&rope, offset),
                reference_position(SAMPLE, offset),
                "offset {offset}"
            );
        }

        // Spot checks with hand-counted columns.
        let cyrillic = SAMPLE.find("= 'мир'").unwrap();
        assert_eq!(offset_to_lsp(&rope, cyrillic), Position::new(1, 13));
        let after_wave = SAMPLE.find("; wave;").unwrap();
        // `const wave = '` is 14 units, 👋 is 2, the quote is 1.
        assert_eq!(offset_to_lsp(&rope, after_wave), Position::new(2, 17));
        let after_coder = SAMPLE.find(" пишет").unwrap();
        // `// ` is 3 units; 👩‍💻 is woman (2) + ZWJ (1) + laptop (2).
        assert_eq!(offset_to_lsp(&rope, after_coder), Position::new(3, 8));
    }

    #[test]
    fn nav_3_utf16_positions_convert_back_to_the_same_offsets() {
        let rope = Rope::from(SAMPLE);
        for offset in char_boundaries(SAMPLE) {
            let position = offset_to_lsp(&rope, offset);
            assert_eq!(lsp_to_offset(&rope, position), offset, "offset {offset}");
        }
    }

    #[test]
    fn nav_3_server_positions_become_editor_positions_in_chars() {
        let rope = Rope::from(SAMPLE);
        for offset in char_boundaries(SAMPLE) {
            let from_server = reference_position(SAMPLE, offset);
            let for_editor = lsp_to_editor_position(&rope, from_server);
            // The editor resolves our converted position to the intended byte.
            assert_eq!(
                rope.position_to_offset(&for_editor),
                offset,
                "offset {offset}"
            );
        }

        // `wave` after the emoji: UTF-16 column 19, character column 18.
        let wave = SAMPLE.find("wave;").unwrap();
        let server_range = lsp_types::Range::new(Position::new(2, 19), Position::new(2, 23));
        assert_eq!(lsp_range_to_offsets(&rope, server_range), wave..wave + 4);
        assert_eq!(
            lsp_range_to_editor(&rope, server_range),
            lsp_types::Range::new(Position::new(2, 18), Position::new(2, 22))
        );
        assert_eq!(
            offsets_to_editor_range(&rope, wave..wave + 4),
            lsp_types::Range::new(Position::new(2, 18), Position::new(2, 22))
        );
        assert_eq!(range_to_lsp(&rope, wave..wave + 4), server_range);
    }

    #[test]
    fn nav_3_out_of_range_positions_are_clamped() {
        let rope = Rope::from(SAMPLE);
        let line_1_end = SAMPLE.find("\nconst wave").unwrap();
        // Column past the end of the line: the end of that line, not the next one.
        assert_eq!(lsp_to_offset(&rope, Position::new(1, 10_000)), line_1_end);
        // Line past the end of the document.
        assert_eq!(lsp_to_offset(&rope, Position::new(99, 0)), SAMPLE.len());
        // Offset past the end of the document.
        assert_eq!(
            offset_to_lsp(&rope, SAMPLE.len() + 50),
            reference_position(SAMPLE, SAMPLE.len())
        );
        // An inverted range collapses instead of panicking on a slice.
        let inverted = lsp_types::Range::new(Position::new(2, 5), Position::new(1, 0));
        let offsets = lsp_range_to_offsets(&rope, inverted);
        assert_eq!(offsets.start, offsets.end);
    }

    #[test]
    fn nav_3_positions_inside_a_character_snap_to_its_start() {
        let rope = Rope::from("a👋b");
        // UTF-16 column 2 is the low surrogate of 👋.
        assert_eq!(lsp_to_offset(&rope, Position::new(0, 2)), 1);
        assert_eq!(lsp_to_offset(&rope, Position::new(0, 3)), 5);
        // Byte offsets 2..=4 are inside 👋.
        for inside in 2..=4 {
            assert_eq!(offset_to_lsp(&rope, inside), Position::new(0, 1));
        }
    }

    #[test]
    fn nav_3_crlf_and_empty_documents_convert() {
        let text = "первая\r\nвторая 👋\r\n";
        let rope = Rope::from(text);
        for offset in char_boundaries(text) {
            let position = offset_to_lsp(&rope, offset);
            assert_eq!(
                position,
                reference_position(text, offset),
                "offset {offset}"
            );
            // An offset between `\r` and `\n` is not a caret position: it
            // reads as the end of the line and comes back as the place before the pair.
            let inside_break = offset > 0 && text.as_bytes()[offset - 1] == b'\r';
            let expected = if inside_break { offset - 1 } else { offset };
            assert_eq!(lsp_to_offset(&rope, position), expected, "offset {offset}");
        }
        // The line break itself is not part of the line: columns clamp before it.
        assert_eq!(lsp_to_offset(&rope, Position::new(0, 100)), "первая".len());
        assert_eq!(offset_to_lsp(&rope, text.len()), Position::new(2, 0));

        let empty = Rope::from("");
        assert_eq!(offset_to_lsp(&empty, 0), Position::new(0, 0));
        assert_eq!(lsp_to_offset(&empty, Position::new(0, 0)), 0);
        assert_eq!(lsp_to_offset(&empty, Position::new(3, 7)), 0);
    }

    /// Found by the independent review: `tsc --lsp` counts a lone `\r` as a
    /// line break, the editor does not. Before the fix the client said `0:27`
    /// where the server meant `1:4`, and every later position was shifted.
    #[test]
    fn nav_3_a_lone_carriage_return_is_a_line_break_for_the_server() {
        let text = "const a = 1; // привет 👋\rlet b = a;\nlet c = b;\r\nlet d = c;\r\rend";
        let rope = Rope::from(text);

        // The editor sees 3 rows here; the server sees 6 lines.
        assert_eq!(rope.lines_len(), 3);
        let b = text.find("b = a").unwrap();
        assert_eq!(rope.offset_to_point(b).row, 0, "same editor row as line 0");
        assert_eq!(offset_to_lsp(&rope, b), Position::new(1, 4));
        assert_eq!(lsp_to_offset(&rope, Position::new(1, 4)), b);

        let expected_lines = [
            "const a = 1; // привет 👋",
            "let b = a;",
            "let c = b;",
            "let d = c;",
            "",
            "end",
        ];
        for (line, expected) in expected_lines.iter().enumerate() {
            let start = lsp_to_offset(&rope, Position::new(line as u32, 0));
            let end = lsp_to_offset(&rope, Position::new(line as u32, u32::MAX));
            assert_eq!(&text[start..end], *expected, "line {line}");
        }
        assert_eq!(lsp_to_offset(&rope, Position::new(6, 0)), text.len());

        // Every offset agrees with the walk over the string, and comes back.
        for offset in char_boundaries(text) {
            let position = offset_to_lsp(&rope, offset);
            assert_eq!(
                position,
                reference_position(text, offset),
                "offset {offset}"
            );
            let inside_crlf = offset > 0
                && text.as_bytes()[offset - 1] == b'\r'
                && text.as_bytes().get(offset) == Some(&b'\n');
            let expected = if inside_crlf { offset - 1 } else { offset };
            assert_eq!(lsp_to_offset(&rope, position), expected, "offset {offset}");
        }

        // What the editor reads back lands on the same byte, although its own
        // row for that byte is another one.
        let d = text.find("d = c").unwrap();
        let for_editor = lsp_to_editor_position(&rope, Position::new(3, 4));
        assert_eq!(rope.position_to_offset(&for_editor), d);
        assert_eq!(for_editor.line, 2);
    }

    /// A document that ends in a line break has one more, empty line.
    #[test]
    fn nav_3_the_position_after_a_trailing_line_break_is_on_the_next_line() {
        for (text, last_line) in [("a\n", 1), ("a\r", 1), ("a\r\n", 1), ("a\n\r", 2)] {
            let rope = Rope::from(text);
            let end = offset_to_lsp(&rope, text.len());
            assert_eq!(end, Position::new(last_line, 0), "{text:?}");
            assert_eq!(lsp_to_offset(&rope, end), text.len(), "{text:?}");
        }
    }
}
