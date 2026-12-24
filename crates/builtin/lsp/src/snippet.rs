//! A snippet of LSP (`insertTextFormat` 2): the text that goes in and the places a person fills in (docs/decisions/0194).
//! `$1` and `${1}` are places, `${1:name}` one with a text, `${1|a,b|}` one with the first of its texts; a number that is
//! written again has the same text. A variable such as `$TM_FILENAME` stays as it is written, one with a text of its own
//! is that text.

use std::collections::{BTreeMap, BTreeSet};

use webcyclone_plugin_api::{code_insight::TabStop, positions::utf16_len, text::Span};

/// How deep a text may be in the text of another place, and how long the whole may become by the texts that are written
/// again: a server does not make the client run out of its stack or its memory.
const DEEPEST: usize = 16;
const LONGEST: usize = 1 << 16;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Snippet {
    pub(crate) text: String,
    /// In the order of the text. One inside of the text of another one is not there: the places do not overlap.
    pub(crate) stops: Vec<TabStop>,
}

impl Snippet {
    pub(crate) fn read(source: &str) -> Self {
        // A number may be written before the place with its text: the first reading finds the texts.
        let first = Reader::read(source, BTreeMap::new());
        Reader::read(source, first.texts).out
    }
}

struct Reader<'a> {
    rest: &'a str,
    texts: BTreeMap<u32, String>,
    /// The numbers whose place with a text was written.
    written: BTreeSet<u32>,
    /// The places that are written now, one in another.
    open: Vec<u32>,
    depth: usize,
    /// The length of the text, in UTF-16 code units.
    units: u32,
    out: Snippet,
}

impl<'a> Reader<'a> {
    fn read(source: &'a str, texts: BTreeMap<u32, String>) -> Self {
        let mut reader = Self {
            rest: source,
            texts,
            written: BTreeSet::new(),
            open: Vec::new(),
            depth: 0,
            units: 0,
            out: Snippet::default(),
        };
        reader.go_on(false);
        reader
    }

    fn next(&mut self) -> Option<char> {
        let next = self.rest.chars().next()?;
        self.rest = &self.rest[next.len_utf8()..];
        Some(next)
    }

    fn write(&mut self, text: &str) {
        self.out.text.push_str(text);
        self.units = self.units.saturating_add(utf16_len(text));
    }

    /// To the end, or to the brace that ends the text of a place.
    fn go_on(&mut self, is_of_a_place: bool) {
        while let Some(next) = self.next() {
            match next {
                '\\' if self.rest.starts_with(['$', '}', '\\']) => {
                    let escaped = self.next().unwrap_or_default();
                    self.write(escaped.encode_utf8(&mut [0; 4]));
                }
                '}' if is_of_a_place => return,
                '$' => self.dollar(),
                _ => self.write(next.encode_utf8(&mut [0; 4])),
            }
        }
    }

    /// What is after a dollar.
    fn dollar(&mut self) {
        if let Some(number) = self.number() {
            return self.place(number);
        }
        let as_it_is = self.rest;
        if self.rest.starts_with('{') && self.depth < DEEPEST {
            self.next();
            self.depth += 1;
            let is_known = match self.number() {
                Some(number) => self.in_braces(number),
                None => self.variable(),
            };
            self.depth -= 1;
            if is_known {
                return;
            }
        }
        self.rest = as_it_is;
        self.write("$");
    }

    fn number(&mut self) -> Option<u32> {
        let end = self.rest.find(|next: char| !next.is_ascii_digit());
        let (digits, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        self.rest = rest;
        (!digits.is_empty()).then(|| digits.parse().unwrap_or(u32::MAX))
    }

    /// `${1` was read. `false`: what follows is not of a place.
    fn in_braces(&mut self, number: u32) -> bool {
        let kind = self.next();
        if kind == Some('}') {
            self.place(number);
            return true;
        }
        if !matches!(kind, Some(':' | '|')) {
            return false;
        }
        let is_again = !self.written.insert(number);
        let (length, units, stops) = (self.out.text.len(), self.units, self.out.stops.len());
        self.stop(number, |reader| match kind {
            Some('|') => reader.first_choice(),
            _ => reader.go_on(true),
        });
        if is_again {
            // Its text is the one of the first place.
            self.out.text.truncate(length);
            self.units = units;
            self.out.stops.truncate(stops);
            self.place(number);
        } else {
            let text = self.out.text[length..].to_owned();
            self.texts.insert(number, text);
        }
        true
    }

    /// The first of the texts of a choice; the others are read over, to `|}`.
    fn first_choice(&mut self) {
        let mut is_first = true;
        while let Some(next) = self.next() {
            let text = match next {
                '\\' if self.rest.starts_with([',', '|', '\\', '$', '}']) => self.next(),
                '|' => {
                    self.rest = self.rest.strip_prefix('}').unwrap_or(self.rest);
                    return;
                }
                ',' => {
                    is_first = false;
                    None
                }
                _ => Some(next),
            };
            if let Some(text) = text.filter(|_| is_first) {
                self.write(text.encode_utf8(&mut [0; 4]));
            }
        }
    }

    /// `${` was read and no number. `false`: it stays as it is written.
    fn variable(&mut self) -> bool {
        let end = self
            .rest
            .find(|next: char| !next.is_ascii_alphanumeric() && next != '_');
        let (name, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        if name.is_empty() {
            return false;
        }
        if let Some(rest) = rest.strip_prefix(':') {
            self.rest = rest;
            self.go_on(true);
            return true;
        }
        let Some(rest) = rest.strip_prefix('}') else {
            return false;
        };
        self.rest = rest;
        self.write(&format!("${{{name}}}"));
        true
    }

    /// A place with the text that its number has.
    fn place(&mut self, number: u32) {
        if self.open.contains(&number) {
            return; // in its own text
        }
        let text = self.texts.get(&number).cloned().unwrap_or_default();
        let fits = self.out.text.len() + text.len() <= LONGEST;
        self.stop(number, |reader| {
            if fits {
                reader.write(&text);
            }
        });
    }

    fn stop(&mut self, number: u32, write: impl FnOnce(&mut Self)) {
        let start = self.units;
        // The stops of the text of another place are not places of their own.
        self.open.push(number);
        write(self);
        self.open.pop();
        if self.open.is_empty() {
            let place = Span {
                start,
                end: self.units,
            };
            self.out.stops.push(TabStop { number, place });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with the places in brackets, `[1:name]`.
    fn read(source: &str) -> String {
        let Snippet { text, stops } = Snippet::read(source);
        let units: Vec<u16> = text.encode_utf16().collect();
        let of = |range: std::ops::Range<u32>| {
            let part = &units[range.start as usize..range.end as usize];
            String::from_utf16(part).expect("no half of a character")
        };
        let (mut out, mut at) = (String::new(), 0);
        for TabStop { number, place } in stops {
            let (before, inside) = (of(at..place.start), of(place.start..place.end));
            out += &format!("{before}[{number}:{inside}]");
            at = place.end;
        }
        out + &of(at..units.len() as u32)
    }

    /// The places of a snippet, with their texts; what is no place stays (`$TM_FILENAME`), a backslash only before a
    /// character that it takes the meaning from.
    #[test]
    fn api_a_snippet_is_its_text_and_its_places() {
        for (source, expected) in [
            ("version = \"${1:0.1.0}\"$0", "version = \"[1:0.1.0]\"[0:]"),
            ("\"license\": $1,", "\"license\": [1:],"),
            ("${1|a,b|} \\$x ${2:{nested\\}}", "[1:a] $x [2:{nested}]"),
            ("${1|a\\,b,c|}${2}", "[1:a,b][2:]"),
            ("$TM_FILENAME ${TM_FILENAME}", "$TM_FILENAME ${TM_FILENAME}"),
            ("${TM_SELECTED_TEXT:some $1}!", "some [1:]!"),
            ("\\d \\\\ \\} }", "\\d \\ } }"),
            ("a$", "a$"),
            ("${", "${"),
            ("${1", "${1"),
            ("${1/a/b/}", "${1/a/b/}"),
            ("${1:a", "[1:a]"),
            ("${12:😀}é$3", "[12:😀]é[3:]"),
        ] {
            assert_eq!(read(source), expected, "{source}");
        }
    }

    /// A number that is written again, before its text or after it, has the same text.
    #[test]
    fn api_a_number_has_one_text() {
        for (source, expected) in [
            ("<${1:div}>$0</$1>", "<[1:div]>[0:]</[1:div]>"),
            ("$1 = ${1:a}", "[1:a] = [1:a]"),
            ("${1:a} ${1:b}", "[1:a] [1:a]"),
            ("${1|a,b|} ${1}", "[1:a] [1:a]"),
            ("${1:f(${2:x})} $2", "[1:f(x)] [2:x]"),
            ("${1:a$1}", "[1:a]"),
        ] {
            assert_eq!(read(source), expected, "{source}");
        }
    }

    /// A snippet that is made to grow, or to be deep, ends.
    #[test]
    fn api_a_snippet_has_bounds() {
        let grows: String = (1..64)
            .map(|number| format!("${{{number}:${0}${0}ab}}", number - 1))
            .collect();
        assert!(Snippet::read(&grows).text.len() < 2 * LONGEST);
        let deep: String = (1..100_000).map(|number| format!("${{{number}:")).collect();
        let read = Snippet::read(&deep);
        assert_eq!(read.stops.len(), 1);
        assert!(read.text.starts_with("${17:"), "the rest is a text");
    }
}
