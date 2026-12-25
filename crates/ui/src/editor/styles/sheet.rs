//! A style sheet as its blocks and its declarations (L21, docs/decisions/0208): CSS and SCSS, as far as the completion and the
//! checks need it. A sheet that is written now is read too: what is not closed goes to its end.

use std::ops::Range;

/// What is between two braces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The selectors, or the rule with its `@`.
    pub head: Range<usize>,
    pub body: Range<usize>,
    /// The block it is in.
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub block: Option<usize>,
    pub name: Range<usize>,
    pub value: Range<usize>,
}

/// What is wrong with the signs of a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// A `{` without its `}`.
    Open,
    /// A `}` without its `{`.
    Close,
    /// Another declaration begins in the value of one.
    Semicolon,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub blocks: Vec<Block>,
    pub declarations: Vec<Declaration>,
    /// What stands alone: `@include a;`, and words that are nothing yet. With the block it is in.
    pub statements: Vec<(Range<usize>, Option<usize>)>,
    pub wrong: Vec<(Range<usize>, Wrong)>,
    /// The comments, the strings and the addresses: nothing in them is a name.
    pub apart: Vec<Range<usize>>,
}

struct Reader<'a> {
    text: &'a str,
    bytes: &'a [u8],
    /// With comments of one line and `#{…}`.
    is_scss: bool,
    sheet: Sheet,
    open: Vec<usize>,
    /// Where the words begin that are read now.
    start: Option<usize>,
    /// The end of the last word of them.
    end: usize,
    colon: Option<usize>,
    /// The parentheses that are open, and the braces in the value of a name that begins with `--`.
    parentheses: usize,
    braces: usize,
}

pub fn read(text: &str, is_scss: bool) -> Sheet {
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        is_scss,
        sheet: Sheet::default(),
        open: Vec::new(),
        start: None,
        end: 0,
        colon: None,
        parentheses: 0,
        braces: 0,
    };
    reader.run();
    reader.sheet
}

impl Reader<'_> {
    fn run(&mut self) {
        let mut at = 0;
        while at < self.bytes.len() {
            at = self.step(at);
        }
        self.ends(self.bytes.len());
        while let Some(open) = self.open.pop() {
            let body = &mut self.sheet.blocks[open].body;
            body.end = self.text.len();
            let brace = body.start - 1;
            self.sheet.wrong.push((brace..brace + 1, Wrong::Open));
        }
        self.sheet.wrong.sort_by_key(|(range, _)| range.start);
    }

    fn find(&self, from: usize, wanted: &str) -> usize {
        let found = self.text.get(from..).and_then(|rest| rest.find(wanted));
        found.map_or(self.text.len(), |found| from + found + wanted.len())
    }

    /// Goes over what begins at `at`; where the next thing begins.
    fn step(&mut self, at: usize) -> usize {
        let rest = &self.bytes[at..];
        if rest.starts_with(b"/*") {
            return self.apart(at, self.find(at + 2, "*/"));
        }
        if self.is_scss && rest.starts_with(b"//") {
            return self.apart(at, self.find(at, "\n"));
        }
        let byte = rest[0];
        if byte.is_ascii_whitespace() {
            return at + 1;
        }
        if self.is_scss && rest.starts_with(b"#{") {
            return self.word(at, self.end_of_code(at + 2));
        }
        let is_outside = self.parentheses == 0 && self.braces == 0;
        match byte {
            b'"' | b'\'' => {
                let end = self.end_of_string(at);
                self.word(at, end);
                self.apart(at, end)
            }
            b'(' if self.is_an_address(at) => {
                let end = self.find(at, ")");
                self.word(at, end);
                self.apart(at + 1, end.saturating_sub(1).max(at + 1));
                end
            }
            b'(' | b'[' => {
                self.parentheses += 1;
                self.word(at, at + 1)
            }
            b')' | b']' => {
                self.parentheses = self.parentheses.saturating_sub(1);
                self.word(at, at + 1)
            }
            // `--a: { … }` has braces in its value.
            b'{' if self.is_of_a_custom_one() => {
                self.braces += 1;
                self.word(at, at + 1)
            }
            b'}' if self.braces > 0 => {
                self.braces -= 1;
                self.word(at, at + 1)
            }
            b'{' => self.begins(at),
            b'}' => self.closes(at),
            b';' if is_outside => {
                self.ends(at);
                at + 1
            }
            b':' if is_outside && self.colon.is_none() => {
                self.colon = Some(at);
                self.word(at, at + 1)
            }
            _ => {
                let length = self.text[at..].chars().next().map_or(1, char::len_utf8);
                self.word(at, at + length)
            }
        }
    }

    /// Whether the value of a property of the person's own is read.
    fn is_of_a_custom_one(&self) -> bool {
        let start = self.start.filter(|_| self.colon.is_some());
        start.is_some_and(|start| self.bytes[start..].starts_with(b"--"))
    }

    fn word(&mut self, from: usize, to: usize) -> usize {
        self.start.get_or_insert(from);
        self.end = to;
        to
    }

    fn apart(&mut self, from: usize, to: usize) -> usize {
        self.sheet.apart.push(from..to);
        to
    }

    /// The end of a string; one without its quote ends with its line.
    fn end_of_string(&self, at: usize) -> usize {
        let quote = self.bytes[at];
        let mut end = at + 1;
        while let Some(&byte) = self.bytes.get(end) {
            match byte {
                b'\\' => end += 1,
                b'\n' => return end,
                byte if byte == quote => return end + 1,
                _ => {}
            }
            end += 1;
        }
        self.text.len()
    }

    /// The end of the code of `#{…}`.
    fn end_of_code(&self, from: usize) -> usize {
        let mut depth = 1;
        for (at, byte) in self.bytes.iter().enumerate().skip(from) {
            match byte {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return at + 1;
            }
        }
        self.text.len()
    }

    /// Whether the parenthesis is the one of `url(` with an address without quotes.
    fn is_an_address(&self, at: usize) -> bool {
        let before = &self.bytes[at.saturating_sub(3)..at];
        let next = self.bytes[at + 1..].iter().find(|byte| **byte != b' ');
        before.eq_ignore_ascii_case(b"url")
            && !matches!(next, None | Some(b'"' | b'\'' | b'$' | b'#'))
    }

    fn begins(&mut self, at: usize) -> usize {
        let start = self.start.take().unwrap_or(at);
        let head = start..self.end.max(start).min(at);
        self.colon = None;
        self.parentheses = 0;
        self.sheet.blocks.push(Block {
            head,
            body: at + 1..at + 1,
            parent: self.open.last().copied(),
        });
        self.open.push(self.sheet.blocks.len() - 1);
        at + 1
    }

    fn closes(&mut self, at: usize) -> usize {
        self.ends(at);
        match self.open.pop() {
            Some(open) => self.sheet.blocks[open].body.end = at,
            None => self.sheet.wrong.push((at..at + 1, Wrong::Close)),
        }
        at + 1
    }

    /// The words that were read are over.
    fn ends(&mut self, at: usize) {
        self.parentheses = 0;
        self.braces = 0;
        let colon = self.colon.take();
        let Some(start) = self.start.take() else {
            return;
        };
        let end = self.end.min(at);
        let block = self.open.last().copied();
        let Some(colon) = colon.filter(|_| self.bytes[start] != b'@') else {
            self.sheet.statements.push((start..end, block));
            return;
        };
        let trimmed = |range: Range<usize>| {
            let words = &self.text[range.clone()];
            let from = range.start + words.len() - words.trim_start().len();
            from..from + words.trim().len()
        };
        let name = trimmed(start..colon);
        let value = trimmed(colon + 1..end.max(colon + 1));
        if let Some(missing) = self.missing(&value) {
            self.sheet.wrong.push((missing, Wrong::Semicolon));
        }
        self.sheet
            .declarations
            .push(Declaration { block, name, value });
    }

    /// Where a semicolon is missing: at the end of the line before the one that begins as another declaration.
    fn missing(&self, value: &Range<usize>) -> Option<Range<usize>> {
        let words = &self.text[value.clone()];
        let mut depth = 0_usize;
        for (at, sign) in words.char_indices() {
            match sign {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                '\n' if depth == 0 && begins_a_declaration(&words[at + 1..]) => {
                    let before = words[..at].trim_end();
                    let last = before.chars().next_back()?.len_utf8();
                    let end = value.start + before.len();
                    return Some(end - last..end);
                }
                _ => {}
            }
        }
        None
    }
}

/// Whether a line begins with the name of a property or of a variable and `:`.
fn begins_a_declaration(line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t']);
    let length = line.find(|sign: char| !is_of_a_name(sign) && sign != '$');
    let (name, rest) = line.split_at(length.unwrap_or(line.len()));
    let is_a_name = name.starts_with(['-', '$']) || super::table::is_known(name);
    is_a_name && rest.starts_with(':') && !rest.starts_with("::")
}

/// The signs of a name of a sheet.
pub fn is_of_a_name(sign: char) -> bool {
    sign.is_alphanumeric() || matches!(sign, '-' | '_')
}

/// Whether a place is in one of the ranges, which are in the order of the text.
pub fn is_apart(ranges: &[Range<usize>], at: usize) -> bool {
    let next = ranges.partition_point(|range| range.end <= at);
    ranges.get(next).is_some_and(|range| range.start <= at)
}

impl Sheet {
    /// The innermost block around a place.
    pub fn block_at(&self, at: usize) -> Option<usize> {
        let mut blocks = self.blocks.iter().enumerate().rev();
        let found = blocks.find(|(_, block)| block.body.start <= at && at <= block.body.end);
        found.map(|(index, _)| index)
    }

    pub fn is_apart(&self, at: usize) -> bool {
        is_apart(&self.apart, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, is_scss: bool) -> Vec<String> {
        let sheet = read(text, is_scss);
        let declarations = sheet.declarations.iter().map(|it| {
            let head = it
                .block
                .map(|block| &text[sheet.blocks[block].head.clone()]);
            let (name, value) = (&text[it.name.clone()], &text[it.value.clone()]);
            format!("{} > {name} = {value}", head.unwrap_or("-"))
        });
        declarations.collect()
    }

    /// L21: a sheet is its blocks with their declarations; comments, strings and addresses are no signs of it.
    #[test]
    fn l21_the_declarations_of_a_sheet() {
        let css = "/* a{b:c} */\n@media (min-width: 1px) {\n  a:hover, b::after {\n    color : red;\n    \
                   background: url(data:image/png;base64,AA) no-repeat;\n    content: \"}; x: y\"\n  }\n}\n\
                   :root { --a: { b: c }; --d:; }\n";
        assert_eq!(
            shown(css, false),
            [
                "a:hover, b::after > color = red",
                "a:hover, b::after > background = url(data:image/png;base64,AA) no-repeat",
                "a:hover, b::after > content = \"}; x: y\"",
                ":root > --a = { b: c }",
                ":root > --d = ",
            ]
        );
        let sheet = read(css, false);
        assert!(sheet.wrong.is_empty(), "{:?}", sheet.wrong);
        assert_eq!(sheet.blocks[1].parent, Some(0));
        let red = css.find("red").unwrap();
        assert_eq!(sheet.block_at(red), Some(1));
        assert_eq!(sheet.block_at(0), None);
        assert!(sheet.is_apart(3) && !sheet.is_apart(red));
    }

    /// L21: SCSS has variables, maps, rules in rules, comments of a line and code in names.
    #[test]
    fn l21_the_declarations_of_scss() {
        let scss = "$a: 1px !default; // b: c;\n$map: (\n  one: 1,\n  two: (x: y),\n);\n.a {\n  &:hover { top: $a }\n  \
                    @include big($a, $b: 2);\n  #{$side}-a: 1;\n  margin: { top: 1px; }\n}\n";
        assert_eq!(
            shown(scss, true),
            [
                "- > $a = 1px !default",
                "- > $map = (\n  one: 1,\n  two: (x: y),\n)",
                "&:hover > top = $a",
                ".a > #{$side}-a = 1",
                "margin: > top = 1px",
            ]
        );
        let sheet = read(scss, true);
        assert!(sheet.wrong.is_empty(), "{:?}", sheet.wrong);
        let statement = &scss[sheet.statements[0].0.clone()];
        assert_eq!(statement, "@include big($a, $b: 2)");
    }

    /// L21, LG-054: what is wrong with the signs, where it is.
    #[test]
    fn l21_lg054_the_signs_that_are_missing() {
        let wrong = |text: &str| -> Vec<(String, Wrong)> {
            let sheet = read(text, true);
            let wrong = sheet.wrong.into_iter();
            wrong
                .map(|(range, wrong)| (format!("{}:{}", range.start, &text[range.clone()]), wrong))
                .collect()
        };
        assert_eq!(wrong("a { b: c; }"), []);
        assert_eq!(wrong("a { b: c;"), [("2:{".into(), Wrong::Open)]);
        assert_eq!(wrong("a { } }"), [("6:}".into(), Wrong::Close)]);
        let text = "a {\n  color: red\n  top: 1px;\n}";
        assert_eq!(wrong(text), [("15:d".into(), Wrong::Semicolon)]);
        // A value of several lines is one.
        assert_eq!(
            wrong("a {\n  grid-area: a\n    b c;\n  mask: x,\n    y;\n}"),
            []
        );
        assert_eq!(wrong("a {\n  b: (\n    top: 1,\n  );\n}"), []);
    }

    /// NFR-1: a sheet without an end is read in one go.
    #[test]
    fn l21_nfr1_a_sheet_that_is_never_closed_is_read_at_once() {
        let started = std::time::Instant::now();
        for part in ["a{", "}", "(", "#{", "\"", "a:b\n", "/*", "url("] {
            read(&part.repeat(20_000), true);
        }
        assert!(started.elapsed().as_secs() < 10);
    }
}
