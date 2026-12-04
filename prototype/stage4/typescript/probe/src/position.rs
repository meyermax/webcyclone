//! Places in a text in the unit of the plugin API: a line and UTF-16 code units, both from zero
//! (`crates/plugin_api/wit/text.wit`). Parsers give byte offsets, QuickJS gives a line and a byte
//! column from one; both end up here.

/// A line and a column in UTF-16 code units, both from zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

impl std::fmt::Display for Position {
    /// As people read it: from one.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.line + 1, self.character + 1)
    }
}

/// Byte offsets where the lines of a text start. A line ends with `\n`, `\r\n` or a lone `\r`.
pub fn line_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut starts = vec![0];
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => starts.push(i + 1),
            b'\r' if bytes.get(i + 1) != Some(&b'\n') => starts.push(i + 1),
            _ => {}
        }
        i += 1;
    }
    starts
}

/// The position of a byte offset.
pub fn of_offset(text: &str, offset: usize) -> Position {
    let offset = offset.min(text.len());
    let starts = line_starts(text);
    let line = match starts.binary_search(&offset) {
        Ok(line) => line,
        Err(next) => next - 1,
    };
    let start = starts[line];
    let character = utf16_len(&text[start..floor_char_boundary(text, offset)]);
    Position {
        line: line as u32,
        character: character as u32,
    }
}

/// QuickJS reports `file:line:column`, both from one, the column in bytes of UTF-8 from the start of
/// the line (`quickjs.c`: `mark - eol`). This is the same place in the unit of the API, counted in
/// the text QuickJS ran.
pub fn of_engine(text: &str, line: u32, byte_column: u32) -> Option<Position> {
    let starts = line_starts(text);
    let line = line.checked_sub(1)? as usize;
    let start = *starts.get(line)?;
    let end = starts.get(line + 1).copied().unwrap_or(text.len());
    let offset = (start + byte_column.saturating_sub(1) as usize).min(end);
    Some(of_offset(text, offset))
}

/// The byte offset of a position, for maps that count in UTF-16.
pub fn to_offset(text: &str, position: Position) -> usize {
    let starts = line_starts(text);
    let Some(&start) = starts.get(position.line as usize) else {
        return text.len();
    };
    let mut units = 0u32;
    for (index, c) in text[start..].char_indices() {
        if units >= position.character || c == '\n' || c == '\r' {
            return start + index;
        }
        units += c.len_utf16() as u32;
    }
    text.len()
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

fn floor_char_boundary(text: &str, mut offset: usize) -> usize {
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_after_non_ascii_text() {
        let text = "ab\r\nё🌍x\ry";
        assert_eq!(of_offset(text, 0), Position { line: 0, character: 0 });
        let x = text.find('x').unwrap();
        assert_eq!(of_offset(text, x), Position { line: 1, character: 3 });
        let y = text.find('y').unwrap();
        assert_eq!(of_offset(text, y), Position { line: 2, character: 0 });
        // QuickJS: line 2, byte column 7 (ё is 2 bytes, 🌍 is 4) is `x`.
        assert_eq!(of_engine(text, 2, 7), Some(Position { line: 1, character: 3 }));
        assert_eq!(to_offset(text, Position { line: 1, character: 3 }), x);
    }
}
