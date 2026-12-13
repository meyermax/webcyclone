//! The marks in a text (`src/marks.ts`). Only strings here, no service of the API.
//!
//! JavaScript counts in UTF-16 code units and its `RegExp` without the flag `u` looks at code units too: the finder
//! and the positions here do the same, on `Vec<u16>`, so that a mark is at the same `character` as in TypeScript.

use webcyclone_plugin_sdk::api::text::Span;

/// A word such as TODO and the rest of its line.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// The file, as the API names it: relative to the root of the project, `/` between the names.
    pub path: String,
    /// From zero, as the positions of the API count.
    pub line: u32,
    /// UTF-16 code units from the start of the line, as the positions of the API count.
    pub character: u32,
    /// The word that starts the mark.
    pub word: String,
    /// From the word to the end of the line, without the end of a block comment.
    pub text: String,
}

/// What finds any of the words as a whole word, letter case as written: `\b(?:w1|w2)\b` of JavaScript.
pub struct Finder {
    words: Vec<Vec<u16>>,
}

/// `\w` of JavaScript without the flag `u`.
fn is_word(unit: u16) -> bool {
    unit < 128 && (unit as u8).is_ascii_alphanumeric() || unit == u16::from(b'_')
}

/// `\b` at `at`: a word unit on one side only.
fn boundary(units: &[u16], at: usize) -> bool {
    let before = at > 0 && is_word(units[at - 1]);
    let after = at < units.len() && is_word(units[at]);
    before != after
}

/// `\s` of JavaScript.
pub fn is_space(unit: u16) -> bool {
    matches!(
        unit,
        0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
    )
}

/// `String.prototype.trim`.
pub fn trim(units: &[u16]) -> &[u16] {
    let start = units
        .iter()
        .position(|unit| !is_space(*unit))
        .unwrap_or(units.len());
    let end = units
        .iter()
        .rposition(|unit| !is_space(*unit))
        .map_or(start, |end| end + 1);
    &units[start..end.max(start)]
}

pub fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

pub fn string(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// `undefined` when there is no word.
pub fn finder(words: &[String]) -> Option<Finder> {
    let words: Vec<Vec<u16>> = words
        .iter()
        .map(|word| trim(&utf16(word)).to_vec())
        .filter(|word| !word.is_empty())
        .collect();
    (!words.is_empty()).then_some(Finder { words })
}

impl Finder {
    /// `RegExp.exec`: the first place where a word matches, the alternatives in their order at each place.
    fn exec(&self, line: &[u16]) -> Option<(usize, &[u16])> {
        for at in 0..=line.len() {
            for word in &self.words {
                let end = at + word.len();
                if end <= line.len()
                    && &line[at..end] == word.as_slice()
                    && boundary(line, at)
                    && boundary(line, end)
                {
                    return Some((at, word));
                }
            }
        }
        None
    }
}

/// The lines of a text: `text.split(/\r\n|\r|\n/)`.
pub fn split(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest = text;
    loop {
        match rest.find(['\r', '\n']) {
            None => {
                lines.push(rest.to_owned());
                return lines;
            }
            Some(at) => {
                lines.push(rest[..at].to_owned());
                let skip = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[at + skip..];
            }
        }
    }
}

/// The first mark of each line of a text.
pub fn marks_of(path: &str, text: &str, finder: &Finder) -> Vec<Mark> {
    let lines = split(text);
    let last = lines.len() as i64 - 1;
    marks_in_lines(path, &lines, 0, last, finder)
}

/// The first mark of each of the lines `from` to `to`: what a change of a document looks at again.
pub fn marks_in_lines(
    path: &str,
    lines: &[String],
    from: i64,
    to: i64,
    finder: &Finder,
) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut index = from;
    while index <= to && index < lines.len() as i64 {
        let line = utf16(lines.get(index as usize).map_or("", String::as_str));
        index += 1;
        let Some((at, word)) = finder.exec(&line) else {
            continue;
        };
        marks.push(Mark {
            path: path.to_owned(),
            line: (index - 1) as u32,
            character: at as u32,
            word: string(word),
            text: string(without_end(&line[at..])),
        });
    }
    marks
}

/// `.replace(/\s*(\*\/|-->)?\s*$/, "")`.
fn without_end(units: &[u16]) -> &[u16] {
    let trimmed = trim_end(units);
    for end in ["*/", "-->"] {
        let end = utf16(end);
        if trimmed.ends_with(&end) {
            return trim_end(&trimmed[..trimmed.len() - end.len()]);
        }
    }
    trimmed
}

fn trim_end(units: &[u16]) -> &[u16] {
    let end = units
        .iter()
        .rposition(|unit| !is_space(*unit))
        .map_or(0, |end| end + 1);
    &units[..end]
}

/// Where the text has the query, letter case aside: the parts of a label that Search Everywhere shows.
pub fn matches(text: &str, query: &str) -> Vec<Span> {
    let query = trim(&utf16(query)).to_vec();
    let lower_text = utf16(&string(&utf16(text)).to_lowercase());
    let lower_query = utf16(&string(&query).to_lowercase());
    let at = if lower_query.is_empty() {
        Some(0)
    } else {
        lower_text
            .windows(lower_query.len())
            .position(|window| window == lower_query.as_slice())
    };
    match at {
        None => Vec::new(),
        Some(at) => vec![Span {
            start: at as u32,
            end: (at + query.len()) as u32,
        }],
    }
}
