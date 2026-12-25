//! What a piece of code is made of, as far as the edits of the person need it (docs/decisions/0178): the brackets with
//! their pairs, the strings, the templates, the comments, the regular expressions, the elements of JSX. A reading of our own,
//! since the program has no syntax tree on Rune: the lexers of Rune give colors of whole lines, not pairs of brackets.
//!
//! It reads a window around the caret, not the document ([`window`]): the cost of a key does not follow from the length of
//! the file. A window that starts in the middle of a template or of a comment is read wrong until its end; it starts at a
//! line that begins with a word, which such a line seldom does.

use std::ops::Range;

use crate::editor::data::markup;

/// How the languages are written that the edits know more of than their lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// TypeScript and JavaScript; `jsx`: with elements.
    Script {
        jsx: bool,
    },
    Json,
    /// Style sheets; `line_comments`: with `//`, as SCSS and Less.
    Css {
        line_comments: bool,
    },
}

impl Family {
    /// The family of a language of the contract (`documents.wit`), or of the files beside the code (`editor::data`).
    pub fn of(language: &str) -> Option<Self> {
        Some(match language {
            "typescript" => Self::Script { jsx: false },
            "typescriptreact" | "javascript" | "javascriptreact" => Self::Script { jsx: true },
            "json" | "jsonc" => Self::Json,
            "css" | "postcss" => Self::Css {
                line_comments: false,
            },
            "scss" | "less" => Self::Css {
                line_comments: true,
            },
            _ => return None,
        })
    }

    pub fn is_script(self) -> bool {
        matches!(self, Self::Script { .. })
    }
}

/// What a place of a document is written in: HTML and the components of Vue, Svelte and Astro have scripts and styles in
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place<'a> {
    pub language: &'a str,
    /// Where the text in this language starts.
    from: usize,
}

impl<'a> Place<'a> {
    pub fn of(text: &str, language: &'a str, at: usize) -> Self {
        let document = Self { language, from: 0 };
        if !markup::is_markup(language) {
            return document;
        }
        if let Some(code) = markup::code_first(language, text)
            && code.contains(&at)
        {
            return Self {
                language: "typescript",
                from: code.start,
            };
        }
        let first = text.floor_char_boundary(at.saturating_sub(FAR));
        let before = &text[first..at];
        let inside = |open: &str, close: &str| {
            let opened = before.rfind(open)?;
            let tag = opened + before[opened..].find('>')? + 1;
            let language = markup::language_in(&before[opened..tag])?;
            (!before[tag..].contains(close)).then_some(Self {
                language,
                from: first + tag,
            })
        };
        let found = inside("<script", "</script").or_else(|| inside("<style", "</style"));
        found.unwrap_or(document)
    }

    /// The code around a range at the place; `None` in a language that is not read.
    pub fn code<'t>(&self, text: &'t str, at: Range<usize>, reach: usize) -> Option<Code<'t>> {
        let family = Family::of(self.language)?;
        let window = window(text, at, reach);
        Some(scan(text, window.start.max(self.from)..window.end, family))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Word,
    Number,
    /// An operator or a separator, one character or one of [`PAIRED_SIGNS`].
    Sign,
    /// With its quotes. One that does not end on its line ends with the line.
    String,
    /// A piece of the text of a template, with the quote it starts or ends with; the code of `${…}` is between two.
    Template,
    Regex,
    LineComment,
    BlockComment,
    /// `(`, `[`, `{`, `${` as `{`, and the `<` of an element of JSX.
    Open(u8),
    /// The other end: `)`, `]`, `}`; `/>` or the whole `</name>` of an element.
    Close(u8),
    /// The `>` between the attributes of an element and what is in it.
    TagEnd,
    /// The words between the elements of JSX, without the blanks around them.
    Text,
}

/// The signs of two characters that mean something else than the two of them.
const PAIRED_SIGNS: [&str; 3] = ["=>", "++", "--"];

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    /// How many bytes of the token are its quote or its mark, at each end; an end that is missing has none.
    opening: u8,
    closing: u8,
    parent: u32,
    mate: u32,
    before: u32,
}

fn known(index: u32) -> Option<usize> {
    (index != NONE).then_some(index as usize)
}

impl Token {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    pub fn is_comment(&self) -> bool {
        matches!(self.kind, Kind::LineComment | Kind::BlockComment)
    }

    /// Whether the token has its end: a string its second quote, a comment its `*/`.
    pub fn is_closed(&self) -> bool {
        self.closing > 0
    }

    /// What is between the quotes or the marks.
    pub fn inside(&self) -> Range<usize> {
        self.start + usize::from(self.opening)..self.end - usize::from(self.closing)
    }

    /// The bracket this token is in; `None`: in none of the window.
    pub fn parent(&self) -> Option<usize> {
        known(self.parent)
    }

    /// The other bracket of the pair.
    pub fn mate(&self) -> Option<usize> {
        known(self.mate)
    }

    /// The token before this one in the same bracket; of a pair of brackets the opening one.
    pub fn before(&self) -> Option<usize> {
        known(self.before)
    }
}

/// The tokens of a window of a text, in order.
pub struct Code<'a> {
    pub text: &'a str,
    pub family: Family,
    pub tokens: Vec<Token>,
    pub window: Range<usize>,
}

/// The part of a text to read for an edit at `at`: `reach` bytes before and after it, from a line that begins with a word to
/// the end of a line.
pub fn window(text: &str, at: Range<usize>, reach: usize) -> Range<usize> {
    let mut start = 0;
    let here = text[..at.start].rfind('\n').map_or(0, |found| found + 1);
    if at.start > reach {
        start = here;
        let mut from = text.floor_char_boundary(at.start - reach);
        while let Some(found) = text[from..here].find('\n') {
            from += found + 1;
            if from < here && text.as_bytes()[from].is_ascii_alphabetic() {
                start = from;
                break;
            }
        }
    }
    let far = text.floor_char_boundary(at.end.saturating_add(reach).min(text.len()));
    let end = text[far..]
        .find('\n')
        .map_or(text.len(), |found| far + found);
    start..end
}

/// What the edits of whole statements read around the caret.
pub const FAR: usize = 256 * 1024;
/// What a key reads around the caret.
pub const NEAR: usize = 32 * 1024;

/// Reads the code around a place.
pub fn around(text: &str, at: Range<usize>, reach: usize, family: Family) -> Code<'_> {
    scan(text, window(text, at, reach), family)
}

pub fn scan(text: &str, window: Range<usize>, family: Family) -> Code<'_> {
    let mut scanner = Scanner {
        bytes: &text.as_bytes()[..window.end],
        text,
        family,
        at: window.start,
        tokens: Vec::new(),
        levels: Vec::new(),
        last_outside: NONE,
        piece: window.start,
    };
    scanner.run();
    Code {
        text,
        family,
        tokens: scanner.tokens,
        window,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// In brackets.
    Code,
    /// Among the words of a template.
    Template,
    /// Among the attributes of an element.
    Tag,
    /// Between the tags of an element.
    Children,
}

struct Level {
    mode: Mode,
    /// The opening bracket; none for a template.
    open: u32,
    /// The last token right in it.
    last: u32,
}

struct Scanner<'a> {
    /// The text to the end of the window.
    bytes: &'a [u8],
    text: &'a str,
    family: Family,
    at: usize,
    tokens: Vec<Token>,
    levels: Vec<Level>,
    last_outside: u32,
    /// Where the piece of a template that is read started.
    piece: usize,
}

/// The words after which an expression starts, not an operator: `return /a/`.
const BEFORE_AN_EXPRESSION: [&str; 16] = [
    "return",
    "typeof",
    "case",
    "in",
    "of",
    "delete",
    "void",
    "throw",
    "new",
    "else",
    "do",
    "yield",
    "await",
    "default",
    "instanceof",
    "extends",
];

impl Scanner<'_> {
    fn run(&mut self) {
        while self.at < self.bytes.len() {
            match self.levels.last().map(|level| level.mode) {
                Some(Mode::Template) => self.template(),
                Some(Mode::Children) => self.children(),
                _ => self.code(),
            }
        }
    }

    fn peek(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(0)
    }

    /// The nearest level that is a bracket.
    fn bracket(&self) -> Option<usize> {
        self.levels.iter().rposition(|level| level.open != NONE)
    }

    fn push(&mut self, kind: Kind, start: usize, end: usize, opening: u8, closing: u8) -> u32 {
        let index = self.tokens.len() as u32;
        let bracket = self.bracket();
        let (parent, last) = match bracket {
            Some(level) => {
                let level = &mut self.levels[level];
                (level.open, &mut level.last)
            }
            None => (NONE, &mut self.last_outside),
        };
        self.tokens.push(Token {
            kind,
            start,
            end,
            opening,
            closing,
            parent,
            mate: NONE,
            before: *last,
        });
        *last = index;
        self.at = end;
        index
    }

    fn open(&mut self, bracket: u8, length: usize, mode: Mode) {
        let open = self.push(Kind::Open(bracket), self.at, self.at + length, 0, 0);
        self.levels.push(Level {
            mode,
            open,
            last: NONE,
        });
    }

    /// The closing bracket at the place, to `end`. One that closes a bracket further out closes the ones in between; one
    /// without a pair is a token like another.
    fn close(&mut self, bracket: u8, end: usize) {
        let is_its = |level: &Level| {
            known(level.open).is_some_and(|open| self.tokens[open].kind == Kind::Open(bracket))
        };
        let Some(level) = self.levels.iter().rposition(is_its) else {
            self.push(Kind::Close(bracket), self.at, end, 0, 0);
            return;
        };
        let open = self.levels[level].open;
        self.levels.truncate(level);
        let index = self.tokens.len() as u32;
        let parent = self.tokens[open as usize].parent;
        self.tokens.push(Token {
            kind: Kind::Close(bracket),
            start: self.at,
            end,
            opening: 0,
            closing: 0,
            parent,
            mate: open,
            before: open,
        });
        self.tokens[open as usize].mate = index;
        self.at = end;
        // The words of a template go on after its code.
        self.piece = end;
    }

    fn is_word(&self, at: usize) -> bool {
        let in_a_name_of_tags = !self.family.is_script()
            || self
                .levels
                .last()
                .is_some_and(|level| level.mode == Mode::Tag);
        self.bytes.get(at).is_some_and(|&byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'_'
                || byte == b'$'
                || byte >= 0x80
                || byte == b'-' && in_a_name_of_tags
        })
    }

    /// Whether an expression may start here: a `/` starts a regular expression then, a `<` an element.
    fn expects_an_expression(&self) -> bool {
        let last = self.tokens.iter().rev().find(|token| !token.is_comment());
        let Some(last) = last else {
            return true;
        };
        let text = &self.text[last.range()];
        match last.kind {
            Kind::Sign => !matches!(text, "++" | "--"),
            Kind::Open(_) => true,
            Kind::Word => BEFORE_AN_EXPRESSION.contains(&text),
            _ => false,
        }
    }

    fn find(&self, wanted: &[u8]) -> Option<usize> {
        let rest = &self.bytes[self.at..];
        let found = rest.windows(wanted.len()).position(|part| part == wanted)?;
        Some(self.at + found)
    }

    fn code(&mut self) {
        let start = self.at;
        let in_a_tag = self
            .levels
            .last()
            .is_some_and(|level| level.mode == Mode::Tag);
        let is_script = self.family.is_script();
        match self.peek(0) {
            b' ' | b'\t' | b'\n' | b'\r' => self.at += 1,
            quote @ (b'"' | b'\'') => self.string(quote, in_a_tag),
            b'`' if is_script => {
                self.levels.push(Level {
                    mode: Mode::Template,
                    open: NONE,
                    last: NONE,
                });
                self.piece = start;
                self.at += 1;
            }
            b'/' if in_a_tag && self.peek(1) == b'>' => self.close(b'<', start + 2),
            b'/' => self.slash(),
            open @ (b'(' | b'[' | b'{') => self.open(open, 1, Mode::Code),
            b')' => self.close(b'(', start + 1),
            b']' => self.close(b'[', start + 1),
            b'}' => self.close(b'{', start + 1),
            b'>' if in_a_tag => {
                self.push(Kind::TagEnd, start, start + 1, 0, 0);
                if let Some(level) = self.levels.last_mut() {
                    level.mode = Mode::Children;
                }
            }
            b'<' if self.starts_an_element() => self.open(b'<', 1, Mode::Tag),
            b'0'..=b'9' => {
                let mut end = start;
                while self.is_word(end) || self.bytes.get(end) == Some(&b'.') {
                    end += 1;
                }
                self.push(Kind::Number, start, end, 0, 0);
            }
            b'#' if is_script && self.is_word(start + 1) => self.word(start + 1),
            _ if self.is_word(start) => self.word(start),
            _ => {
                let two = self.bytes.get(start..start + 2);
                let is_paired = PAIRED_SIGNS.iter().any(|sign| two == Some(sign.as_bytes()));
                self.push(Kind::Sign, start, start + 1 + usize::from(is_paired), 0, 0);
            }
        }
    }

    fn word(&mut self, from: usize) {
        let mut end = from;
        while self.is_word(end) {
            end += 1;
        }
        self.push(Kind::Word, self.at, end, 0, 0);
    }

    fn string(&mut self, quote: u8, over_lines: bool) {
        let mut end = self.at + 1;
        while let Some(&byte) = self.bytes.get(end) {
            match byte {
                b'\\' if !over_lines => end += 1,
                b'\n' if !over_lines => break,
                byte if byte == quote => {
                    self.push(Kind::String, self.at, end + 1, 1, 1);
                    return;
                }
                _ => {}
            }
            end += 1;
        }
        let end = self.text.ceil_char_boundary(end.min(self.bytes.len()));
        self.push(Kind::String, self.at, end, 1, 0);
    }

    fn slash(&mut self) {
        let start = self.at;
        let has_line_comments = self.family
            != Family::Css {
                line_comments: false,
            };
        if self.peek(1) == b'/' && has_line_comments {
            let end = self.find(b"\n").unwrap_or(self.bytes.len());
            self.push(Kind::LineComment, start, end, 2, 0);
            return;
        }
        if self.peek(1) == b'*' {
            self.at += 2;
            let end = self.find(b"*/");
            self.at = start;
            match end {
                Some(end) => self.push(Kind::BlockComment, start, end + 2, 2, 2),
                None => self.push(Kind::BlockComment, start, self.bytes.len(), 2, 0),
            };
            return;
        }
        let regex = (self.family.is_script() && self.expects_an_expression())
            .then(|| self.end_of_regex())
            .flatten();
        match regex {
            Some(end) => self.push(Kind::Regex, start, end, 1, 1),
            None => self.push(Kind::Sign, start, start + 1, 0, 0),
        };
    }

    /// The end of the regular expression at the place, with its flags; `None` when its line has no second slash.
    fn end_of_regex(&self) -> Option<usize> {
        let mut at = self.at + 1;
        let mut in_a_class = false;
        loop {
            match self.bytes.get(at)? {
                b'\n' => return None,
                b'\\' => at += 1,
                b'[' => in_a_class = true,
                b']' => in_a_class = false,
                b'/' if !in_a_class => break,
                _ => {}
            }
            at += 1;
        }
        at += 1;
        while self.is_word(at) {
            at += 1;
        }
        Some(at)
    }

    /// Whether the `<` at the place starts an element of JSX, not a comparison nor the parameters of a type.
    fn starts_an_element(&self) -> bool {
        if self.family != (Family::Script { jsx: true }) || !self.expects_an_expression() {
            return false;
        }
        let next = self.peek(1);
        if next == b'>' {
            return true;
        }
        if !next.is_ascii_alphabetic() && next != b'_' {
            return false;
        }
        let mut end = self.at + 1;
        while self.is_word(end) {
            end += 1;
        }
        // `<T,>(a: T) => a` and `<T extends U>(a: T) => a`.
        let rest = self.text[end..self.bytes.len()].trim_start();
        !rest.starts_with(',') && !rest.starts_with("extends ")
    }

    fn template(&mut self) {
        let opening = |piece: usize| u8::from(piece < self.at && self.bytes[piece] == b'`');
        // The quote that starts the template is the first byte of its first piece.
        let first = match self.tokens.last() {
            Some(last) => last.end != self.piece || last.kind != Kind::Close(b'{'),
            None => true,
        };
        let opening = if first { opening(self.piece) } else { 0 };
        while self.at < self.bytes.len() {
            match self.peek(0) {
                b'\\' => self.at += 1,
                b'`' => {
                    let end = self.at + 1;
                    self.levels.pop();
                    self.push(Kind::Template, self.piece, end, opening, 1);
                    return;
                }
                b'$' if self.peek(1) == b'{' => {
                    let end = self.at;
                    self.push(Kind::Template, self.piece, end, opening, 0);
                    self.open(b'{', 2, Mode::Code);
                    return;
                }
                _ => {}
            }
            self.at += 1;
        }
        let end = self.bytes.len();
        self.push(Kind::Template, self.piece, end, opening, 0);
    }

    fn children(&mut self) {
        let start = self.at;
        let ends = |at: usize| match self.bytes[at] {
            b'{' => true,
            b'<' => {
                let next = self.bytes.get(at + 1).copied().unwrap_or(0);
                next.is_ascii_alphabetic() || matches!(next, b'/' | b'>' | b'_')
            }
            _ => false,
        };
        let end = (start..self.bytes.len())
            .find(|&at| ends(at))
            .unwrap_or(self.bytes.len());
        let words = &self.text[start..end];
        let trimmed = words.trim();
        if !trimmed.is_empty() {
            let from = start + (words.len() - words.trim_start().len());
            self.push(Kind::Text, from, from + trimmed.len(), 0, 0);
        }
        self.at = end;
        match self.peek(0) {
            b'{' => self.open(b'{', 1, Mode::Code),
            b'<' if self.peek(1) == b'/' => {
                let end = self.find(b">").map_or(self.bytes.len(), |at| at + 1);
                self.close(b'<', end);
            }
            b'<' => self.open(b'<', 1, Mode::Tag),
            _ => {}
        }
    }
}

impl<'a> Code<'a> {
    pub fn text_of(&self, token: usize) -> &'a str {
        &self.text[self.tokens[token].range()]
    }

    /// Whether the token is this word or sign.
    pub fn is(&self, token: usize, text: &str) -> bool {
        matches!(self.tokens[token].kind, Kind::Word | Kind::Sign) && self.text_of(token) == text
    }

    /// The token before `token` in the same bracket that is not a comment.
    pub fn before(&self, token: usize) -> Option<usize> {
        let mut before = self.tokens[token].before();
        while let Some(found) = before {
            if !self.tokens[found].is_comment() {
                return Some(found);
            }
            before = self.tokens[found].before();
        }
        None
    }

    /// Where what starts with `token` ends: a pair of brackets with its closing one, or with the window.
    pub fn end_of(&self, token: usize) -> usize {
        let found = &self.tokens[token];
        match (found.kind, found.mate()) {
            (Kind::Open(_), Some(mate)) => self.tokens[mate].end,
            (Kind::Open(_), None) => self.window.end,
            _ => found.end,
        }
    }

    /// The first token that starts at `at` or after it.
    pub fn first_from(&self, at: usize) -> usize {
        self.tokens.partition_point(|token| token.start < at)
    }

    /// The string, the piece of a template, the comment or the regular expression whose words the place is among: not
    /// before its quote or its mark nor after the last one.
    pub fn word_place(&self, at: usize) -> Option<usize> {
        let after = self.tokens.partition_point(|token| token.start <= at);
        // An empty piece of a template starts where the bracket after it does.
        (after.saturating_sub(3)..after).rev().find(|&index| {
            let token = &self.tokens[index];
            let has_words = matches!(
                token.kind,
                Kind::String
                    | Kind::Template
                    | Kind::LineComment
                    | Kind::BlockComment
                    | Kind::Regex
            );
            let inside = token.inside();
            has_words && inside.start <= at && at <= inside.end
        })
    }

    /// The bracket that `at` is in, between its two ends.
    pub fn bracket_around(&self, at: usize) -> Option<usize> {
        let after = self.first_from(at);
        let last = after.checked_sub(1)?;
        let token = &self.tokens[last];
        let mut around = match token.kind {
            Kind::Open(_) if token.end <= at => Some(last),
            _ => token.parent(),
        };
        while let Some(open) = around {
            let mate = self.tokens[open].mate();
            if mate.is_none_or(|mate| self.tokens[mate].start >= at) {
                return Some(open);
            }
            around = self.tokens[open].parent();
        }
        None
    }

    /// Whether the place is between the tags of an element of JSX, not in one of them.
    pub fn is_among_elements(&self, at: usize) -> bool {
        let Some(open) = self.bracket_around(at) else {
            return false;
        };
        let is_an_element = self.tokens[open].kind == Kind::Open(b'<');
        is_an_element
            && self.children(Some(open), open).iter().any(|&token| {
                let token = &self.tokens[token];
                token.kind == Kind::TagEnd && token.end <= at
            })
    }

    /// The tokens right in a bracket — of a pair of brackets the opening one —, or outside of every one around `near`.
    pub fn children(&self, open: Option<usize>, near: usize) -> Vec<usize> {
        let (first, last) = match open {
            Some(open) => {
                let mate = self.tokens[open].mate();
                (open + 1, mate.unwrap_or(self.tokens.len()))
            }
            None => {
                // A closing bracket without its pair ends what the window started in the middle of.
                let is_edge =
                    |token: &Token| matches!(token.kind, Kind::Close(_)) && token.mate().is_none();
                let before = self.tokens[..near].iter().rposition(is_edge);
                let after = self.tokens[near..].iter().position(is_edge);
                (
                    before.map_or(0, |at| at + 1),
                    after.map_or(self.tokens.len(), |at| near + at),
                )
            }
        };
        let mut found = Vec::new();
        let mut at = first;
        while at < last {
            found.push(at);
            let token = &self.tokens[at];
            at = match (token.kind, token.mate()) {
                (Kind::Open(_), Some(mate)) => mate + 1,
                (Kind::Open(_), None) => last,
                _ => at + 1,
            };
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TS: Family = Family::Script { jsx: false };
    const TSX: Family = Family::Script { jsx: true };

    fn read(text: &str, family: Family) -> Code<'_> {
        scan(text, 0..text.len(), family)
    }

    /// The tokens as `kind:text`, for the ones that are not words, numbers or signs.
    fn shown(text: &str, family: Family) -> Vec<String> {
        let code = read(text, family);
        let tokens = code
            .tokens
            .iter()
            .filter(|token| !matches!(token.kind, Kind::Word | Kind::Number | Kind::Sign));
        tokens
            .map(|token| {
                let kind = match token.kind {
                    Kind::Open(_) => "open".into(),
                    Kind::Close(_) => "close".into(),
                    kind => format!("{kind:?}").to_lowercase(),
                };
                format!("{kind}:{}", &text[token.range()])
            })
            .collect()
    }

    /// 0178: strings, templates with code in them, comments and regular expressions are told apart; a bracket in them is
    /// not a bracket.
    #[test]
    fn e7_the_words_of_the_code_are_told_from_its_brackets() {
        let text = "class A { #a = b.#c + 1.5 }";
        let code = read(text, TS);
        let of = |kind: Kind| {
            let tokens = code.tokens.iter().filter(move |token| token.kind == kind);
            tokens.map(|token| &text[token.range()]).collect::<Vec<_>>()
        };
        assert_eq!(of(Kind::Word), ["class", "A", "#a", "b", "#c"]);
        assert_eq!(of(Kind::Number), ["1.5"]);
        assert_eq!(
            shown("a('(', \"\\\")\", /[/)]/g) // )\n/* } */ b / c / d", TS),
            [
                "open:(",
                "string:'('",
                "string:\"\\\")\"",
                "regex:/[/)]/g",
                "close:)",
                "linecomment:// )",
                "blockcomment:/* } */"
            ]
        );
        assert_eq!(
            shown("`a${b(`c`)}${d}`", TS),
            [
                "template:`a",
                "open:${",
                "open:(",
                "template:`c`",
                "close:)",
                "close:}",
                "template:",
                "open:${",
                "close:}",
                "template:`"
            ]
        );
        // A string that does not end takes its line only.
        assert_eq!(
            shown("a = 'it\nb('", TS),
            ["string:'it", "open:(", "string:'"]
        );
        assert_eq!(
            shown("a { b: 'c' } // d", Family::of("css").unwrap()).len(),
            3
        );
        assert_eq!(shown("a {} // d", Family::of("scss").unwrap()).len(), 3);
    }

    /// 0178: an element of JSX is a pair of brackets with its attributes and what is in it; a comparison and the parameters
    /// of a type are not elements, nor is anything of TypeScript without JSX.
    #[test]
    fn e7_an_element_of_jsx_is_a_pair_of_brackets() {
        let text = "x = <a b='1' c={d}>it's {e}<br/></a>; f";
        assert_eq!(
            shown(text, TSX),
            [
                "open:<",
                "string:'1'",
                "open:{",
                "close:}",
                "tagend:>",
                "text:it's",
                "open:{",
                "close:}",
                "open:<",
                "close:/>",
                "close:</a>"
            ]
        );
        let code = read(text, TSX);
        let last = code.tokens.len() - 1;
        assert_eq!(code.text_of(last), "f");
        assert_eq!(code.tokens[last].parent(), None, "the element ended");
        for text in [
            "a < b > c",
            "const f = <T,>(a: T) => a",
            "f<T>(a)",
            "<T extends U>(a) => a",
        ] {
            assert!(!shown(text, TSX).contains(&"open:<".to_owned()), "{text}");
        }
        assert!(!shown("x = <a>b</a>", TS).contains(&"open:<".to_owned()));
        assert!(shown("return <><b/></>", TSX).contains(&"close:</>".to_owned()));
    }

    /// 0178: each bracket knows its pair and what is right in it; one without a pair does not take the others along.
    #[test]
    fn e7_brackets_have_their_pairs() {
        // The window starts in a bracket whose opening one is above it.
        let below = read("a } b c", TS);
        let children = below.children(None, 2).into_iter();
        let shown: Vec<_> = children.map(|index| below.text_of(index)).collect();
        assert_eq!(shown, ["b", "c"]);
        let text = "a { b(c, [d]) } e }";
        let code = read(text, TS);
        let at = |wanted: &str| {
            let found = (0..code.tokens.len()).find(|&index| code.text_of(index) == wanted);
            found.unwrap()
        };
        let brace = at("{");
        assert_eq!(code.end_of(brace), text.find(" e").unwrap());
        let right_in = |open| {
            let children = code.children(open, at("e"));
            let shown = children.into_iter().map(|index| code.text_of(index));
            shown.collect::<Vec<_>>()
        };
        assert_eq!(right_in(Some(brace)), ["b", "("]);
        assert_eq!(right_in(Some(at("("))), ["c", ",", "["]);
        assert_eq!(
            right_in(None),
            ["a", "{", "e"],
            "to the bracket without a pair"
        );
        assert_eq!(code.bracket_around(text.find('d').unwrap()), Some(at("[")));
        assert_eq!(
            code.bracket_around(text.find(") }").unwrap()),
            Some(at("("))
        );
        assert_eq!(code.bracket_around(text.find('e').unwrap()), None);
        assert_eq!(code.before(at("e")), Some(brace));
        // One that is not closed goes to the end.
        let open = read("f(a, {b", TS);
        assert_eq!(open.bracket_around(7), Some(4));
        assert_eq!(open.end_of(1), 7);
    }

    /// 0178: a place is among the words of a string, a template or a comment, not at its quotes from outside.
    #[test]
    fn e8_a_place_is_among_the_words_or_not() {
        let html = "<script>a</script><style>b</style>";
        let place = |at: usize| {
            let place = Place::of(html, "html", at);
            (place.language, place.from)
        };
        assert_eq!(place(9), ("javascript", 8), "after the tag");
        assert_eq!(place(26), ("css", 25));
        assert_eq!(place(html.len()), ("html", 0));
        // The components of Vue and Astro say the language of a part themselves.
        let vue = "<script setup lang=\"ts\">a</script><style lang=\"scss\">b</style>";
        let of_vue = |what: &str| Place::of(vue, "vue", vue.find(what).unwrap()).language;
        assert_eq!(of_vue("a<"), "typescript");
        assert_eq!(of_vue("b<"), "scss");
        let astro = "---\nlet a;\n---\n<p>b</p>";
        let of_astro = |what: &str| Place::of(astro, "astro", astro.find(what).unwrap()).language;
        assert_eq!((of_astro("let"), of_astro("b<")), ("typescript", "astro"));
        let text = "a 'b' `c${d}` // e\n/* f */ 'g";
        let code = read(text, TS);
        let inside: Vec<usize> = (0..=text.len())
            .filter(|&at| code.word_place(at).is_some())
            .collect();
        let expected: Vec<usize> = [3..=4, 7..=8, 12..=12, 16..=18, 21..=24, 28..=29]
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(inside, expected);
        let last = code.tokens.last().unwrap();
        assert!(!last.is_closed());
        assert_eq!(&text[last.inside()], "g");
    }

    /// NFR-1, 0178: a key reads the text around it, not the whole file, from a line that begins with a word.
    #[test]
    fn e7_a_window_starts_at_a_line_of_a_word_and_ends_with_a_line() {
        let line = "    return 1;\n}\nfunction f() {\n";
        let text = line.repeat(1000);
        let at = text.len() / 2;
        let found = window(&text, at..at, 100);
        assert!(text[found.clone()].starts_with("function f"), "{found:?}");
        assert!(found.start < at && at - found.start <= 100);
        assert!(found.end > at + 100 && found.end < at + 100 + line.len());
        assert_eq!(text.as_bytes()[found.end], b'\n');
        assert_eq!(window(&text, 50..50, 100).start, 0);
        assert_eq!(window(&text, at..at, usize::MAX), 0..text.len());
        // No such line there: the line itself.
        let deep = "  a\n".repeat(100);
        assert_eq!(window(&deep, 202..202, 40).start, 200);
    }
}
