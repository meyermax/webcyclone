//! Positions of the contract (`text.wit`) in the rope of the editor (ED-7), without copying the text: each
//! one takes O(log n). `webcyclone_plugin_api::positions` counts the same on a string; tests compare.
//!
//! The editor breaks lines at `\n` only. A document has `\n` for every line break of its file, but a pasted
//! text may bring a `\r`, and for the contract a `\r` ends a line too. A rope with one is counted on a
//! copy of the text, the slow way, until the `\r` is gone.

use std::ops::Range as Offsets;

use gpui_kit::component::input::{InputEdit, Rope, RopeExt as _};
use webcyclone_core::{
    api::{
        positions,
        text::{Position, Range},
    },
    documents::TextSnapshot,
};

/// The position of a byte offset.
pub(crate) fn position(rope: &Rope, offset: usize, has_carriage_return: bool) -> Position {
    if has_carriage_return {
        return positions::position(&rope.to_string(), offset);
    }
    // An offset inside a character is the start of it, past the end the end.
    let point = rope.offset_to_point(offset.min(rope.len()));
    let start = rope.line_start_offset(point.row);
    let offset = start + point.column;
    let character = rope.offset_to_offset_utf16(offset) - rope.offset_to_offset_utf16(start);
    Position::new(saturated(point.row), saturated(character))
}

/// The byte offset of a position.
pub(crate) fn offset(rope: &Rope, position: Position, has_carriage_return: bool) -> usize {
    if has_carriage_return {
        return positions::offset(&rope.to_string(), position);
    }
    let line = position.line as usize;
    if line >= rope.lines_len() {
        return rope.len();
    }
    let start = rope.line_start_offset(line);
    let end = rope.line_end_offset(line);
    let start_utf16 = rope.offset_to_offset_utf16(start);
    let end_utf16 = rope.offset_to_offset_utf16(end);
    let wanted = (start_utf16 + position.character as usize).min(end_utf16);
    // Inside a pair of surrogates the rope gives the start of the character, as the contract wants.
    rope.offset_utf16_to_offset(wanted)
}

/// The bytes of many positions of one text at once: a text with carriage returns is made a string once, not
/// for every position (the decorations of plugins, PL-8).
pub(crate) fn offsets(
    rope: &Rope,
    wanted: impl Iterator<Item = Position>,
    has_carriage_return: bool,
) -> Vec<usize> {
    if has_carriage_return {
        let text = rope.to_string();
        let lines = positions::Lines::new(&text);
        return wanted
            .map(|position| lines.offset(&text, position))
            .collect();
    }
    wanted
        .map(|position| offset(rope, position, false))
        .collect()
}

pub(crate) fn range(rope: &Rope, offsets: Offsets<usize>, has_carriage_return: bool) -> Range {
    if has_carriage_return {
        let text = rope.to_string();
        return positions::Lines::new(&text).range(&text, offsets);
    }
    Range::new(
        position(rope, offsets.start, false),
        position(rope, offsets.end, false),
    )
}

/// How many `\r` a part of a text has.
pub(crate) fn carriage_returns(rope: &Rope, offsets: Offsets<usize>) -> usize {
    let part = rope.slice(offsets);
    part.chunks()
        .map(|chunk| chunk.bytes().filter(|byte| *byte == b'\r').count())
        .sum()
}

/// The part of an edit of the editor that changes something, without the beginning and the end that stay
/// as they were: byte ranges in the text before it and after it. When an input method ends its
/// composition, the editor says that the whole text was replaced.
pub(crate) fn changed_part(
    before: &Rope,
    after: &Rope,
    edit: &InputEdit,
) -> (Offsets<usize>, Offsets<usize>) {
    let old = edit.start_byte..edit.old_end_byte.min(before.len());
    let new = edit.start_byte..edit.new_end_byte.min(after.len());
    if old.is_empty() || new.is_empty() {
        return (old, new);
    }
    let old_part = before.slice(old.clone());
    let new_part = after.slice(new.clone());
    let mut prefix = 0;
    for (old_character, new_character) in old_part.chars().zip(new_part.chars()) {
        if old_character != new_character {
            break;
        }
        prefix += old_character.len_utf8();
    }
    let longest = (old.len() - prefix).min(new.len() - prefix);
    let mut suffix = 0;
    let reversed = old_part.chars_at(old_part.len()).reversed();
    let new_reversed = new_part.chars_at(new_part.len()).reversed();
    for (old_character, new_character) in reversed.zip(new_reversed) {
        if old_character != new_character || suffix + old_character.len_utf8() > longest {
            break;
        }
        suffix += old_character.len_utf8();
    }
    (
        old.start + prefix..old.end - suffix,
        new.start + prefix..new.end - suffix,
    )
}

/// A snapshot of the text of a document for plugins: a clone of the rope, which shares it.
pub(crate) struct RopeText {
    rope: Rope,
    has_carriage_return: bool,
}

impl RopeText {
    pub(crate) fn new(rope: Rope, has_carriage_return: bool) -> Self {
        Self {
            rope,
            has_carriage_return,
        }
    }
}

impl TextSnapshot for RopeText {
    fn text(&self) -> String {
        self.rope.to_string()
    }

    fn position(&self, offset: usize) -> Position {
        position(&self.rope, offset, self.has_carriage_return)
    }
}

fn saturated(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::Point;

    use super::*;

    /// The texts on which no two units of positions agree.
    const TEXTS: [&str; 7] = [
        "",
        "const 👋 = '👩‍👩‍👧'; let пользователь = 1;\nuser.\n",
        "// 🎉 праздник\nuse(user);\nй user\n\n",
        "e\u{301}\u{1F1FA}\u{1F1E6} flags\nтри\n",
        "no line break at the end",
        "\n\n\nempty lines\n",
        "tab\tand 𝄞 music\n🏳️‍🌈",
    ];

    fn boundaries(text: &str) -> impl Iterator<Item = usize> + '_ {
        (0..=text.len()).filter(|offset| text.is_char_boundary(*offset))
    }

    #[test]
    fn ed7_the_positions_of_the_rope_are_the_ones_of_the_contract() {
        for text in TEXTS {
            let rope = Rope::from(text);
            let lines = positions::Lines::new(text);
            for offset in 0..=text.len() + 2 {
                assert_eq!(
                    position(&rope, offset, false),
                    lines.position(text, offset),
                    "offset {offset} of {text:?}"
                );
            }
            for line in 0..lines.count() as u32 + 2 {
                for character in 0..40 {
                    let at = Position::new(line, character);
                    assert_eq!(
                        offset(&rope, at, false),
                        lines.offset(text, at),
                        "{at} of {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn ed7_a_carriage_return_is_counted_as_the_contract_counts_it() {
        for text in ["one\r\ntwo\rthree\nfour", "\r", "a\r\n", "👋\r🎉\r\nя"] {
            let rope = Rope::from(text);
            let lines = positions::Lines::new(text);
            assert!(carriage_returns(&rope, 0..rope.len()) > 0);
            for at in boundaries(text) {
                assert_eq!(position(&rope, at, true), lines.position(text, at));
            }
            let all = range(&rope, 0..text.len(), true);
            assert_eq!(all, lines.range(text, 0..text.len()));
            let end = lines.position(text, text.len());
            assert_eq!(offset(&rope, end, true), text.len());
            let snapshot = RopeText::new(rope, true);
            assert_eq!(snapshot.text(), text);
            assert_eq!(snapshot.position(text.len()), end);
        }
        let rope = Rope::from("a\r\nb\rc");
        assert_eq!(carriage_returns(&rope, 0..2), 1);
        assert_eq!(carriage_returns(&rope, 0..rope.len()), 2);
    }

    #[test]
    fn ed7_what_an_input_method_replaced_is_only_what_changed() {
        let edit = |before: &str, after: &str| {
            let (before, after) = (Rope::from(before), Rope::from(after));
            let whole = InputEdit {
                start_byte: 0,
                old_end_byte: before.len(),
                new_end_byte: after.len(),
                start_position: Point::new(0, 0),
                old_end_position: Point::new(0, 0),
                new_end_position: Point::new(0, 0),
            };
            let (old, new) = changed_part(&before, &after, &whole);
            (before.slice(old).to_string(), after.slice(new).to_string())
        };
        assert_eq!(
            edit("let x = 1;", "let 日本 = 1;"),
            ("x".into(), "日本".into())
        );
        assert_eq!(edit("aaa", "aaaa"), (String::new(), "a".into()));
        assert_eq!(edit("👩‍👩‍👧", "👩‍👩‍👦"), ("👧".into(), "👦".into()));
        assert_eq!(edit("e", "e\u{301}"), (String::new(), "\u{301}".into()));
        assert_eq!(edit("same", "same"), (String::new(), String::new()));
        assert_eq!(edit("ab", ""), ("ab".into(), String::new()));
    }
}
