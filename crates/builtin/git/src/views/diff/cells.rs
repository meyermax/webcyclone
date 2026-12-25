//! Where a line goes on below itself (GT-139, Soft Wraps), and the signs of its spaces (Show Whitespaces). The code of a
//! difference is in a font of one width: a letter is a cell, a letter of the wide scripts is two, a tab goes to its next
//! stop.

use std::ops::Range;

/// A tab ends at a column that this divides, as Rune draws it.
const TAB: usize = 4;
/// How many cells a letter takes at a column.
fn cells(letter: char, column: usize) -> usize {
    match letter {
        '\t' => TAB - column % TAB,
        // The scripts of East Asia and the pictures.
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff00}'..='\u{ff60}'
        | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3fffd}' => 2,
        _ => 1,
    }
}

/// The parts of a line that is drawn in `columns` cells: after a space when there is one, else in a word. One part, the
/// whole of it, when it has room.
pub fn parts(line: &str, columns: usize) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    let mut start = 0;
    while let Some(end) = end_of_a_part(&line[start..], columns) {
        parts.push(start..start + end);
        start += end;
    }
    if start < line.len() || parts.is_empty() {
        parts.push(start..line.len());
    }
    parts
}

/// Where the first part of a text ends; `None` when all of it has room.
fn end_of_a_part(text: &str, columns: usize) -> Option<usize> {
    let (mut column, mut after_a_space) = (0, None);
    for (at, letter) in text.char_indices() {
        column += cells(letter, column);
        // One letter is there whatever the room is.
        if column > columns && at > 0 {
            return Some(after_a_space.unwrap_or(at));
        }
        if letter.is_whitespace() {
            after_a_space = Some(at + letter.len_utf8());
        }
    }
    None
}

/// The signs over a line: a dot for a space, an arrow for a tab, nothing over the others. `None` without one.
pub fn blanks(line: &str) -> Option<String> {
    if !line.contains([' ', '\t']) {
        return None;
    }
    let mut signs = String::new();
    let mut column = 0;
    for letter in line.chars() {
        let width = cells(letter, column);
        signs.push(match letter {
            ' ' => '·',
            '\t' => '→',
            _ => ' ',
        });
        signs.extend(std::iter::repeat_n(' ', width - 1));
        column += width;
    }
    signs.truncate(signs.trim_end().len());
    Some(signs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(line: &str, columns: usize) -> Vec<&str> {
        let parts = parts(line, columns).into_iter();
        parts.map(|part| &line[part]).collect()
    }

    /// GT-139: a line is cut after a space, a word longer than the side anywhere; nothing of it is lost.
    #[test]
    fn g48_gt139_a_long_line_goes_on_below_itself() {
        assert_eq!(cut("", 10), [""]);
        assert_eq!(cut("short", 10), ["short"]);
        assert_eq!(cut("0123456789", 10), ["0123456789"]);
        assert_eq!(cut("return a + b;", 10), ["return a ", "+ b;"]);
        assert_eq!(
            cut("0123456789abcdefghijklm", 10),
            ["0123456789", "abcdefghij", "klm"]
        );
        assert_eq!(cut("пример строки", 8), ["пример ", "строки"]);
        assert_eq!(cut("\t\tcall(one)", 10), ["\t\t", "call(one)"]);
        assert_eq!(cut("漢字漢字", 4), ["漢字", "漢字"]);
        assert_eq!(cut("ab", 0), ["a", "b"]);
    }

    /// GT-139: the signs stand over the spaces, a tab takes the cells to its stop.
    #[test]
    fn g48_gt139_the_spaces_have_signs() {
        assert_eq!(blanks("  a b").as_deref(), Some("·· ·"));
        assert_eq!(blanks("a\tb c").as_deref(), Some(" →   ·"));
        assert_eq!(blanks("ab"), None);
    }
}
