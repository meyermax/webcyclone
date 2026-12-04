//! Places in the stack of QuickJS. QuickJS writes `at f (src/main.ts:11:57)`: the line from one and the
//! column in bytes of UTF-8 from one (`quickjs.c`: `mark - eol`). The JavaScript of a plugin has the lines
//! and the UTF-16 columns of its TypeScript, so the place in the unit of the API, counted in the
//! JavaScript the engine ran, is the place in the source (docs/decisions/0072).

use webcyclone_plugin_api::{positions::Lines, text::Position};

/// The position of a place QuickJS reports in `javascript`; none for a line past the end of it. A column
/// past the end of its line is the end of the line, one inside of a character is the start of it.
pub fn of_engine(javascript: &str, line: u32, byte_column: u32) -> Option<Position> {
    let lines = Lines::new(javascript);
    let index = line.checked_sub(1)? as usize;
    let content = lines.line(javascript, index)?;
    let offset = content
        .start
        .saturating_add(byte_column.saturating_sub(1) as usize)
        .min(content.end);
    Some(lines.position(javascript, offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl21_a_byte_column_of_quickjs_becomes_utf16_after_cyrillic_and_emoji() {
        // ё: 2 bytes, 1 unit; 🌍: 4 bytes, 2 units. `x` is byte 7 of line 2 from one, unit 3 from zero.
        let text = "ab\r\nё🌍x\ry";
        assert_eq!(of_engine(text, 2, 7), Some(Position::new(1, 3)));
        assert_eq!(of_engine(text, 1, 1), Some(Position::new(0, 0)));
        assert_eq!(of_engine(text, 3, 1), Some(Position::new(2, 0)));
        // Inside of 🌍: its start. Past the end of the line: the end.
        assert_eq!(of_engine(text, 2, 5), Some(Position::new(1, 1)));
        assert_eq!(of_engine(text, 2, 99), Some(Position::new(1, 4)));
        assert_eq!(of_engine(text, 4, 1), None);
        assert_eq!(of_engine(text, 0, 1), None);
    }

    #[test]
    fn pl21_the_place_of_a_throw_in_the_sample_of_the_probe() {
        // samples/errors/runtime.ts, line 11: QuickJS reported the column 57 in bytes (inside of `new Error(…)`,
        // after "ё🌍"); the probe found the place 11:54 in UTF-16 from one in the TypeScript, 10:53 from zero.
        let line = "  const sign: string = \"ё🌍\"; throw new Error(sign + message);";
        let javascript = format!("{}{line}\n", "\n".repeat(10));
        assert_eq!(of_engine(&javascript, 11, 57), Some(Position::new(10, 53)));
    }
}
