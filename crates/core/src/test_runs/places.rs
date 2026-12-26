//! The places of the code in what a run writes (R14, docs/decisions/0204): `at fn (/p/a.ts:12:5)`, `file:///p/a.mjs:3:1`,
//! `❯ src/a.test.ts:7:3`.

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

/// A place of a file, from one as the programs write it, and where in the line it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub line: u32,
    pub column: Option<u32>,
    pub range: Range<usize>,
}

/// The first place of a line.
pub fn place_in(text: &str) -> Option<Place> {
    let colons = text.match_indices(':').map(|(at, _)| at);
    let mut places = colons.filter_map(|colon| place_at(text, colon));
    places.next()
}

/// The place whose line stands after the colon.
fn place_at(text: &str, colon: usize) -> Option<Place> {
    let (line, mut end) = number(text, colon + 1)?;
    let mut column = None;
    if text[end..].starts_with(':')
        && let Some((number, after)) = number(text, end + 1)
    {
        (column, end) = (Some(number), after);
    }
    let before = &text[..colon];
    let start = start_of_path(before)?;
    let written = &before[start..];
    let path = match written.strip_prefix("file://") {
        Some(url) => without_percents(url),
        None => written.to_owned(),
    };
    let name = path.rsplit(['/', '\\']).next()?;
    let (stem, extension) = name.rsplit_once('.')?;
    let is_a_file = !stem.is_empty()
        && !extension.is_empty()
        && extension
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric())
        && extension.chars().any(|letter| letter.is_ascii_alphabetic());
    (is_a_file && line > 0 && !path.contains("://")).then(|| Place {
        path: PathBuf::from(path),
        line,
        column,
        range: start..end,
    })
}

fn number(text: &str, at: usize) -> Option<(u32, usize)> {
    let rest = text.get(at..)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    Some((rest[..digits].parse().ok()?, at + digits))
}

/// Where the path begins that ends with `before`: after the bracket of a frame, where it may have spaces, else after the
/// last space.
fn start_of_path(before: &str) -> Option<usize> {
    if let Some(at) = before.rfind("file://") {
        return Some(at);
    }
    let after_the_bracket = before.rfind('(').map(|at| at + 1);
    let is_whole = |at: &usize| before[*at..].starts_with('/');
    if let Some(at) = after_the_bracket.filter(is_whole) {
        return Some(at);
    }
    // `at /a b/c.ts` of a function without a name.
    let after_at = before.find("at /").map(|at| at + 3);
    if let Some(at) = after_at.filter(|at| before[..*at].trim() == "at") {
        return Some(at);
    }
    let last = before
        .char_indices()
        .rfind(|(_, letter)| letter.is_whitespace() || "('\"`".contains(*letter));
    let start = last.map_or(0, |(at, letter)| at + letter.len_utf8());
    (start < before.len()).then_some(start)
}

/// The path of an address of a file.
fn without_percents(url: &str) -> String {
    let mut bytes = Vec::with_capacity(url.len());
    let mut rest = url.as_bytes();
    while let [byte, after @ ..] = rest {
        let code = (*byte == b'%').then(|| url_code(after)).flatten();
        match code {
            Some(code) => {
                bytes.push(code);
                rest = &after[2..];
            }
            None => {
                bytes.push(*byte);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn url_code(digits: &[u8]) -> Option<u8> {
    let digits = std::str::from_utf8(digits.get(..2)?).ok()?;
    u8::from_str_radix(digits, 16).ok()
}

/// The place where the code of the person failed: the first frame of a stack in the project that is not of a library.
pub fn own_place(stack: &str, root: &Path) -> Option<Place> {
    let places = stack.lines().filter_map(place_in);
    let mut own = places.filter(|place| {
        let is_in_the_project = place.path.is_relative() || place.path.starts_with(root);
        let mut parts = place.path.components();
        is_in_the_project && !parts.any(|part| part.as_os_str() == "node_modules")
    });
    own.next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Option<(String, u32, Option<u32>)> {
        let place = place_in(line)?;
        assert!(line[place.range.clone()].contains(':'), "{line}");
        let path = place.path.to_string_lossy().into_owned();
        Some((path, place.line, place.column))
    }

    /// RN-75: the frames of Node.js, of Vitest and of a message, also with spaces in the path and with an address; the time,
    /// a port and the code of Node.js itself are no places.
    #[test]
    fn r14_rn75_the_places_of_a_stack() {
        let place = |path: &str, line, column| Some((path.to_owned(), line, column));
        for (line, expected) in [
            (
                "    at Object.<anonymous> (/p/a b/x.test.ts:12:5)",
                place("/p/a b/x.test.ts", 12, Some(5)),
            ),
            ("    at /p/a b/x.js:3:1", place("/p/a b/x.js", 3, Some(1))),
            // A step of Playwright, as its reporter here says it (R24).
            (
                "    at step locator.click(getByRole('button')) (/p/cart.ts:7:9)",
                place("/p/cart.ts", 7, Some(9)),
            ),
            (
                "    at async file:///p/a%20b/x.mjs:7:30",
                place("/p/a b/x.mjs", 7, Some(30)),
            ),
            (" ❯ src/x.test.ts:7:3", place("src/x.test.ts", 7, Some(3))),
            ("src/x.ts:9 - error", place("src/x.ts", 9, None)),
            ("see 'test/x.ts:4'", place("test/x.ts", 4, None)),
            (
                "    at Test.run (node:internal/test_runner/test:1125:12)",
                None,
            ),
            ("at 12:30 http://localhost:3000/a.b:1", None),
            ("Time: 1.5 s: 20", None),
            ("", None),
        ] {
            assert_eq!(read(line), expected, "{line}");
        }
    }

    /// RN-75: where the code of the person failed, not the library that threw.
    #[test]
    fn r14_rn75_the_own_place_of_a_stack() {
        let stack = "Error: no\n    at expect (/p/node_modules/x/i.js:1:1)\n    at read (/other/b.js:2:1)\n    \
                     at Object.<anonymous> (/p/src/a.test.ts:5:7)\n    at main (/p/src/b.ts:1:1)";
        let place = own_place(stack, Path::new("/p")).unwrap();
        assert_eq!(
            (place.path.as_path(), place.line),
            (Path::new("/p/src/a.test.ts"), 5)
        );
        assert_eq!(own_place("Error: no", Path::new("/p")), None);
    }
}
