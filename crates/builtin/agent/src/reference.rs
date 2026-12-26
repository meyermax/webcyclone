//! A place in the code as Claude Code reads it in a prompt (L10, LG-134): `@src/auth.ts#L1-99`.

use webcyclone_plugin_api::text::{Position, Range};

/// The file and its selected lines, from one, with a space after them for what the person writes next. Without a selection
/// it is the file alone.
pub fn reference(path: &str, selection: Range) -> String {
    let path = match path.contains(char::is_whitespace) {
        true => format!("\"{path}\""),
        false => path.to_owned(),
    };
    match lines(selection) {
        None => format!("@{path} "),
        Some((first, last)) if first == last => format!("@{path}#L{first} "),
        Some((first, last)) => format!("@{path}#L{first}-{last} "),
    }
}

/// The selected lines, from one: the one where only its start is selected is not among them.
fn lines(selection: Range) -> Option<(u32, u32)> {
    let Range { start, end } = selection;
    if start == end {
        return None;
    }
    let is_before = matches!(end, Position { character: 0, .. }) && end.line > start.line;
    let last = if is_before { end.line } else { end.line + 1 };
    Some((start.line + 1, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l10_lg134_a_reference_to_the_code() {
        let selected = |start: (u32, u32), end: (u32, u32)| {
            let range = Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1));
            reference("src/auth.ts", range)
        };
        assert_eq!(selected((4, 2), (4, 2)), "@src/auth.ts ");
        assert_eq!(selected((0, 0), (98, 5)), "@src/auth.ts#L1-99 ");
        assert_eq!(selected((4, 0), (4, 7)), "@src/auth.ts#L5 ");
        // Whole lines: the caret is at the start of the one after them.
        assert_eq!(selected((4, 0), (5, 0)), "@src/auth.ts#L5 ");
        assert_eq!(selected((4, 0), (7, 0)), "@src/auth.ts#L5-7 ");
        let none = Range::at(Position::new(0, 0));
        assert_eq!(reference("my files/a.ts", none), "@\"my files/a.ts\" ");
    }
}
