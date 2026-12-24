//! What folds in a text (ED-4, E35, docs/decisions/0180). In `main` the grammars of tree-sitter said it; Rune gives the
//! kinds of the tokens and no tree, so the text is read here, from its start to its end, once: brackets, comments, the
//! imports, the elements of JSX and HTML, the headings of Markdown, the regions a person marks in comments. It takes no
//! state and runs on a thread of the core.
//!
//! A reader of this kind meets texts that are being typed: a bracket without a pair folds nothing and the ones around it
//! still do, a string ends with its line.

use std::{cmp::Reverse, ops::Range};

use crate::editor::text::count_line_feeds;

/// What a region is, for its placeholder and for what folds by itself when a file opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `{` to `}`.
    Block,
    /// `[` to `]`.
    List,
    Comment,
    Documentation,
    /// The imports at the start of a module, more than one.
    Imports,
    /// Between `region` and `endregion` in comments.
    Custom,
    /// An element of JSX or HTML, but its name.
    Element,
    /// What is under a heading, in a fence of Markdown or is indented more than a line.
    Section,
}

/// A part of the text that folds: it begins on one line and ends on another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub kind: Kind,
    /// The bytes the placeholder stands for.
    pub hidden: Range<usize>,
    /// The lines of the first and of the last of these bytes, from zero.
    pub first: usize,
    pub last: usize,
}

/// How a language is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Code(Code),
    Markup,
    Markdown,
    Indentation,
}

/// What a language with brackets has besides them.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Code {
    /// Regular expressions, templates and imports.
    script: bool,
    elements: bool,
    line_comments: bool,
}

const SCRIPT: Code = Code {
    script: true,
    elements: false,
    line_comments: true,
};
const SCRIPT_WITH_ELEMENTS: Code = Code {
    elements: true,
    ..SCRIPT
};
const STYLE: Code = Code {
    script: false,
    elements: false,
    line_comments: false,
};
const STYLE_WITH_LINE_COMMENTS: Code = Code {
    line_comments: true,
    ..STYLE
};

fn reading_of(language: &str) -> Option<Reading> {
    Some(match language {
        "plaintext" => return None,
        "typescript" => Reading::Code(SCRIPT),
        "typescriptreact" | "javascript" | "javascriptreact" => Reading::Code(SCRIPT_WITH_ELEMENTS),
        "json" | "jsonc" | "scss" => Reading::Code(STYLE_WITH_LINE_COMMENTS),
        "css" => Reading::Code(STYLE),
        "html" => Reading::Markup,
        "markdown" => Reading::Markdown,
        // A language of a plugin: its lines say the structure.
        _ => Reading::Indentation,
    })
}

/// What folds in a text of a language of the contract, by the place where it begins, the wider first.
pub fn regions(language: &str, text: &str) -> Vec<Region> {
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        at: 0,
        line: 0,
        found: Vec::new(),
        customs: Vec::new(),
    };
    match reading_of(language) {
        None => return Vec::new(),
        Some(Reading::Code(code)) => reader.read(text.len(), Some(code)),
        Some(Reading::Markup) => reader.read(text.len(), None),
        Some(Reading::Markdown) => reader.read_markdown(),
        Some(Reading::Indentation) => reader.read_indentation(),
    }
    let mut found = reader.found;
    found.sort_by_key(|region| (region.hidden.start, Reverse(region.hidden.end)));
    found.dedup_by(|next, kept| next.hidden == kept.hidden);
    found
}

/// The longest text of a comment that its placeholder has.
const LONGEST: usize = 80;

/// What stands for a folded region, as the reference has it.
pub fn placeholder(region: &Region, text: &str) -> String {
    let hidden = text.get(region.hidden.clone()).unwrap_or_default();
    match region.kind {
        Kind::Block => "{...}".into(),
        Kind::List => "[...]".into(),
        Kind::Comment if hidden.starts_with("<!--") => "<!--...-->".into(),
        Kind::Comment => "/*...*/".into(),
        Kind::Documentation => {
            let mut lines = hidden.trim_start_matches("/**").lines();
            let first = lines.find_map(|line| {
                let line = line.trim().trim_end_matches("*/").trim_start_matches('*');
                Some(line.trim()).filter(|line| !line.is_empty())
            });
            match first {
                Some(first) => format!("/** {} ...*/", cut(first)),
                None => "/**...*/".into(),
            }
        }
        Kind::Custom => {
            let first = hidden.lines().next().unwrap_or_default();
            match custom(first) {
                Some(Custom::Begins(name)) if !name.is_empty() => cut(name).to_owned(),
                _ => "...".into(),
            }
        }
        Kind::Imports | Kind::Element | Kind::Section => "...".into(),
    }
}

fn cut(text: &str) -> &str {
    let end = text.char_indices().nth(LONGEST);
    end.map_or(text, |(end, _)| &text[..end])
}

/// What a comment says of the regions a person marks.
#[derive(Debug, PartialEq, Eq)]
enum Custom<'a> {
    /// With its name, which may be empty.
    Begins(&'a str),
    Ends,
}

fn custom(comment: &str) -> Option<Custom<'_>> {
    let inside = ["//", "<!--", "/*"]
        .iter()
        .find_map(|start| comment.strip_prefix(start))?;
    let inside = inside.trim_end_matches("-->").trim_end_matches("*/").trim();
    let inside = inside.strip_prefix('#').unwrap_or(inside);
    if inside.starts_with("endregion") {
        return Some(Custom::Ends);
    }
    let name = inside.strip_prefix("region")?;
    let is_a_word = name.is_empty() || name.starts_with(char::is_whitespace);
    is_a_word.then(|| Custom::Begins(name.trim()))
}

/// What is open where the reader is.
#[derive(Clone, Debug)]
enum Open {
    Brace(Place),
    Bracket(Place),
    Paren,
    /// The text of a template.
    Template,
    /// Code inside a template or an element, `${` or `{` to `}`.
    Hole,
    /// The attributes of an element.
    Tag(Place, Range<usize>),
    /// What an element has inside.
    Children(Place, Range<usize>),
}

/// A byte and its line.
#[derive(Clone, Copy, Debug)]
struct Place {
    at: usize,
    line: usize,
}

/// The imports read so far that stand together.
struct Imports {
    /// After the word `import` of the first one.
    from: Place,
    /// The end of the last one.
    to: Place,
    count: usize,
}

/// The words after which a `/` begins a regular expression and a `<` an element, unlike after a name.
const BEFORE_A_VALUE: [&str; 16] = [
    "await",
    "case",
    "default",
    "delete",
    "do",
    "else",
    "extends",
    "in",
    "instanceof",
    "new",
    "of",
    "return",
    "throw",
    "typeof",
    "void",
    "yield",
];
/// The elements of HTML that have nothing inside and no end.
const VOID: [&str; 13] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];
/// How many times a `<` that looks like an element may have no end after it before no other one is looked for: each time
/// the rest of the text is read.
const NOT_ELEMENTS: usize = 32;

struct Reader<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    line: usize,
    found: Vec<Region>,
    /// The regions a person marked that did not end yet.
    customs: Vec<Place>,
}

impl Reader<'_> {
    fn place(&self) -> Place {
        Place {
            at: self.at,
            line: self.line,
        }
    }

    fn byte(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn starts_with(&self, what: &str) -> bool {
        self.bytes[self.at..].starts_with(what.as_bytes())
    }

    /// Goes to a byte further on and counts the lines on the way.
    fn go_to(&mut self, at: usize) {
        let at = at.min(self.bytes.len());
        if at > self.at {
            self.line += count_line_feeds(&self.bytes[self.at..at]);
            self.at = at;
        }
    }

    /// Where `what` is next, before `end`.
    fn find(&self, what: &str, from: usize, end: usize) -> Option<usize> {
        let found = self.text.get(from..end)?.find(what)?;
        Some(from + found)
    }

    fn line_end(&self, end: usize) -> usize {
        let rest = &self.bytes[self.at..end];
        let feed = rest.iter().position(|&byte| byte == b'\n');
        feed.map_or(end, |feed| self.at + feed)
    }

    /// A region of the bytes from a place to where the reader is.
    fn found(&mut self, kind: Kind, from: Place, to: Place) {
        if to.line > from.line {
            self.found.push(Region {
                kind,
                hidden: from.at..to.at,
                first: from.line,
                last: to.line,
            });
        }
    }

    /// The reader is behind a comment that began at `from`.
    fn comment(&mut self, from: Place) {
        let comment = &self.text[from.at..self.at];
        match custom(comment) {
            Some(Custom::Begins(_)) => self.customs.push(from),
            Some(Custom::Ends) => {
                if let Some(began) = self.customs.pop() {
                    self.found(Kind::Custom, began, self.place());
                }
            }
            None => {
                let is_documentation = comment.starts_with("/**");
                let kind = if is_documentation {
                    Kind::Documentation
                } else {
                    Kind::Comment
                };
                self.found(kind, from, self.place());
            }
        }
    }

    /// Goes over a string from its quote to its end, which is the end of the line at the latest unless `over_lines`.
    fn string(&mut self, end: usize, over_lines: bool) {
        let quote = self.byte(0);
        let mut at = self.at + 1;
        while at < end {
            match self.bytes[at] {
                byte if byte == quote => {
                    at += 1;
                    break;
                }
                // JSX and HTML have no escapes in the values of attributes.
                b'\\' if !over_lines => at += 2,
                b'\n' if !over_lines => break,
                _ => at += 1,
            }
        }
        self.go_to(at.min(end));
    }

    /// Goes over a regular expression with its flags; over the `/` alone when the line has no end of one.
    fn regular_expression(&mut self, end: usize) {
        let mut at = self.at + 1;
        let mut in_class = false;
        while at < end {
            match self.bytes[at] {
                b'\\' => at += 1,
                b'[' => in_class = true,
                b']' => in_class = false,
                b'/' if !in_class => {
                    return self.go_to(at + 1);
                }
                b'\n' => break,
                _ => {}
            }
            at += 1;
        }
        self.go_to(self.at + 1);
    }

    /// The end of the name that begins at a byte.
    fn name_end(&self, from: usize, end: usize) -> usize {
        let is_of_a_name =
            |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 0x80..);
        let rest = &self.bytes[from..end];
        let length = rest.iter().position(|byte| !is_of_a_name(byte));
        length.map_or(end, |length| from + length)
    }

    /// The end of the name of an element, such as `Menu.Item`, `my-element`, `svg:path`.
    fn element_name_end(&self, from: usize, end: usize) -> usize {
        let mut at = self.name_end(from, end);
        while at < end && matches!(self.bytes[at], b'.' | b'-' | b':') {
            let next = self.name_end(at + 1, end);
            if next == at + 1 {
                break;
            }
            at = next;
        }
        at
    }

    /// Whether only blanks stand before the reader in its line, or the end of another statement.
    fn begins_a_statement(&self) -> bool {
        let before = self.bytes[..self.at].iter().rev();
        let mut last = before.skip_while(|byte| matches!(byte, b' ' | b'\t'));
        last.next().is_none_or(|byte| matches!(byte, b'\n' | b';'))
    }

    /// Reads code, or markup when there is no code, to `end`.
    fn read(&mut self, end: usize, code: Option<Code>) {
        let mut open: Vec<Open> = Vec::new();
        // Whether what is before the reader is a value: a `/` after it divides, a `<` compares.
        let mut value = false;
        let mut imports: Option<Imports> = None;
        // The import the reader is in, and whether the name of its module was read.
        let mut import: Option<(Place, bool)> = None;
        let mut not_elements = 0;
        while self.at < end {
            let byte = self.bytes[self.at];
            match open.last() {
                Some(Open::Template) => match byte {
                    b'\\' => self.go_to(self.at + 2),
                    b'`' => {
                        open.pop();
                        value = true;
                        self.go_to(self.at + 1);
                    }
                    b'$' if self.byte(1) == b'{' => {
                        open.push(Open::Hole);
                        value = false;
                        self.go_to(self.at + 2);
                    }
                    _ => self.go_to(self.at + 1),
                },
                Some(Open::Tag(..)) => {
                    self.read_attributes(end, &mut open, code);
                    value = false;
                }
                Some(Open::Children(..)) => {
                    self.read_children(end, &mut open, code);
                    value = !matches!(open.last(), Some(Open::Hole));
                }
                None if code.is_none() => self.read_children(end, &mut open, code),
                _ => {
                    let code = code.unwrap_or(SCRIPT);
                    let at_the_top = open.is_empty();
                    let is_blank = byte.is_ascii_whitespace();
                    let is_comment = byte == b'/'
                        && (self.byte(1) == b'*' || self.byte(1) == b'/' && code.line_comments);
                    // An import ends with its `;`, or with its line once the name of the module was read.
                    if let Some((from, named)) = import
                        && at_the_top
                        && (byte == b';' || byte == b'\n' && named)
                    {
                        let mut to = self.place();
                        to.at += usize::from(byte == b';');
                        let group = imports.get_or_insert(Imports { from, to, count: 0 });
                        group.to = to;
                        group.count += 1;
                        import = None;
                        self.go_to(self.at + 1);
                        value = false;
                        continue;
                    }
                    if at_the_top && import.is_none() && !is_blank && !is_comment {
                        let is_import = code.script
                            && self.starts_with("import")
                            && self.begins_a_statement()
                            && self.is_an_import(end);
                        if is_import {
                            self.go_to(self.at + "import".len());
                            let blank = usize::from(self.byte(0) == b' ');
                            self.go_to(self.at + blank);
                            import = Some((self.place(), false));
                            value = false;
                            continue;
                        }
                        if byte != b';' {
                            self.end_imports(&mut imports);
                        }
                    }
                    match byte {
                        _ if is_blank => self.go_to(self.at + 1),
                        _ if is_comment => {
                            let from = self.place();
                            let to = match self.byte(1) {
                                b'*' => {
                                    let found = self.find("*/", self.at + 2, end);
                                    found.map_or(end, |found| found + 2)
                                }
                                _ => self.line_end(end),
                            };
                            self.go_to(to);
                            self.comment(from);
                        }
                        b'"' | b'\'' => {
                            self.string(end, false);
                            value = true;
                            if let Some((_, named)) = &mut import {
                                *named = true;
                            }
                        }
                        b'`' if code.script => {
                            open.push(Open::Template);
                            self.go_to(self.at + 1);
                        }
                        b'/' if code.script && !value => {
                            self.regular_expression(end);
                            value = true;
                        }
                        b'<' if code.elements && !value && not_elements < NOT_ELEMENTS => {
                            match self.element(end) {
                                Some(name) => {
                                    open.push(Open::Tag(self.place(), name.clone()));
                                    self.go_to(name.end.max(self.at + 1));
                                }
                                None => {
                                    not_elements += 1;
                                    self.go_to(self.at + 1);
                                }
                            }
                        }
                        b'{' | b'[' | b'(' => {
                            open.push(match byte {
                                b'{' => Open::Brace(self.place()),
                                b'[' => Open::Bracket(self.place()),
                                _ => Open::Paren,
                            });
                            self.go_to(self.at + 1);
                            value = false;
                        }
                        b'}' | b']' | b')' => {
                            self.go_to(self.at + 1);
                            self.close(byte, &mut open);
                            value = byte != b'}';
                        }
                        _ if byte.is_ascii_alphanumeric()
                            || matches!(byte, b'_' | b'$' | 0x80..) =>
                        {
                            let word = self.at..self.name_end(self.at, end);
                            self.go_to(word.end);
                            let word = self.text.get(word).unwrap_or_default();
                            value = !BEFORE_A_VALUE.contains(&word);
                            // An address without quotes: `//` in it is no comment.
                            if !code.script && word == "url" && self.byte(0) == b'(' {
                                let line_end = self.line_end(end);
                                let close = self.find(")", self.at, line_end);
                                self.go_to(close.map_or(line_end, |close| close + 1));
                            }
                        }
                        _ => {
                            self.go_to(self.at + 1);
                            value = false;
                        }
                    }
                }
            }
        }
        if let Some((from, true)) = import {
            let to = self.place();
            let group = imports.get_or_insert(Imports { from, to, count: 0 });
            group.to = to;
            group.count += 1;
        }
        self.end_imports(&mut imports);
    }

    /// Whether the word `import` where the reader is begins a declaration, not `import(…)` nor `import.meta`.
    fn is_an_import(&self, end: usize) -> bool {
        let after = self.at + "import".len();
        let rest = &self.bytes[after.min(end)..end];
        let mut next = rest.iter().skip_while(|byte| byte.is_ascii_whitespace());
        let is_a_word = rest
            .first()
            .is_some_and(|byte| byte.is_ascii_whitespace() || matches!(byte, b'{' | b'"' | b'\''));
        is_a_word && next.next().is_some_and(|byte| !matches!(byte, b'(' | b'.'))
    }

    fn end_imports(&mut self, imports: &mut Option<Imports>) {
        if let Some(group) = imports.take()
            && group.count > 1
        {
            self.found(Kind::Imports, group.from, group.to);
        }
    }

    /// A closing bracket was read: what it closes, with what was left open in it.
    fn close(&mut self, bracket: u8, open: &mut Vec<Open>) {
        let is_pair = |open: &Open| match open {
            Open::Brace(_) | Open::Hole => bracket == b'}',
            Open::Bracket(_) => bracket == b']',
            Open::Paren => bracket == b')',
            _ => false,
        };
        // Code does not close what it is inside of: a template, an element.
        let inside = open
            .iter()
            .rposition(|open| matches!(open, Open::Template | Open::Tag(..) | Open::Children(..)));
        let Some(at) = open.iter().rposition(is_pair) else {
            return;
        };
        if inside.is_some_and(|inside| inside > at) {
            return;
        }
        let closed = open.drain(at..).next();
        match closed {
            Some(Open::Brace(from)) => self.found(Kind::Block, from, self.place()),
            Some(Open::Bracket(from)) => self.found(Kind::List, from, self.place()),
            _ => {}
        }
    }

    /// The name of the element that the `<` where the reader is begins, empty for a fragment. `None`: it compares, or
    /// begins the parameters of a type.
    fn element(&self, end: usize) -> Option<Range<usize>> {
        let from = self.at + 1;
        let first = self.byte(1);
        if first == b'>' {
            return self.find("</>", from, end).map(|_| from..from);
        }
        if !(first.is_ascii_alphabetic() || first == b'_') {
            return None;
        }
        let name = from..self.element_name_end(from, end);
        let after = &self.text[name.end..end];
        if after.starts_with(',') || after.trim_start().starts_with("extends ") {
            return None;
        }
        // `<T>(value: T) => …` has no end of an element after it, and no `/>` before its `>`.
        let tag = &after[..after.find('>')?];
        let has_attributes = ["={", "=\"", "='", "{..."]
            .iter()
            .any(|of| tag.contains(of));
        let ends = tag.ends_with('/')
            || has_attributes
            || after.contains(&format!("</{}>", &self.text[name.clone()]));
        ends.then_some(name)
    }

    /// One step in the attributes of an element.
    fn read_attributes(&mut self, end: usize, open: &mut Vec<Open>, code: Option<Code>) {
        match self.byte(0) {
            b'"' | b'\'' => self.string(end, true),
            b'{' if code.is_some() => {
                open.push(Open::Hole);
                self.go_to(self.at + 1);
            }
            b'>' => {
                let closed_itself = self.bytes[self.at - 1] == b'/';
                self.go_to(self.at + 1);
                let Some(Open::Tag(from, name)) = open.pop() else {
                    return;
                };
                let word = self.text[name.clone()].to_ascii_lowercase();
                let is_markup = code.is_none();
                if closed_itself || is_markup && VOID.contains(&word.as_str()) {
                    self.element_ends(from, &name);
                    return;
                }
                let inside = match word.as_str() {
                    "script" if is_markup => Some(SCRIPT),
                    "style" if is_markup => Some(STYLE),
                    _ => None,
                };
                if let Some(inside) = inside {
                    let close = format!("</{word}");
                    let mut rest = self.bytes[self.at..end].windows(close.len());
                    let stop = rest.position(|part| part.eq_ignore_ascii_case(close.as_bytes()));
                    let stop = stop.map_or(end, |found| self.at + found);
                    self.read(stop, Some(inside));
                    self.go_to(stop);
                }
                open.push(Open::Children(from, name));
            }
            _ => self.go_to(self.at + 1),
        }
    }

    /// One step in what an element has inside.
    fn read_children(&mut self, end: usize, open: &mut Vec<Open>, code: Option<Code>) {
        match self.byte(0) {
            b'{' if code.is_some() => {
                open.push(Open::Hole);
                self.go_to(self.at + 1);
            }
            b'<' if self.starts_with("<!--") => {
                let from = self.place();
                let to = self.find("-->", self.at + 4, end);
                self.go_to(to.map_or(end, |to| to + 3));
                self.comment(from);
            }
            b'<' if self.byte(1) == b'/' => {
                let name = self.at + 2..self.element_name_end(self.at + 2, end);
                let to = self.find(">", name.end, end).map_or(end, |to| to + 1);
                self.go_to(to);
                // An element that was not closed, such as `<p>`, ends with the one around it.
                for at in (0..open.len()).rev() {
                    let Open::Children(from, opened) = &open[at] else {
                        break;
                    };
                    let same =
                        self.text[opened.clone()].eq_ignore_ascii_case(&self.text[name.clone()]);
                    if same {
                        let (from, opened) = (*from, opened.clone());
                        open.truncate(at);
                        self.element_ends(from, &opened);
                        break;
                    }
                }
            }
            b'<' if self.byte(1).is_ascii_alphabetic()
                || self.byte(1) == b'>' && code.is_some() =>
            {
                let from = self.at + 1;
                let name = from..self.element_name_end(from, end);
                open.push(Open::Tag(self.place(), name.clone()));
                self.go_to(name.end);
            }
            _ => self.go_to(self.at + 1),
        }
    }

    /// The reader is behind the last `>` of an element: all but `<name` and that `>` folds.
    fn element_ends(&mut self, from: Place, name: &Range<usize>) {
        let mut to = self.place();
        to.at -= 1;
        let from = Place {
            at: name.end,
            line: from.line,
        };
        self.found(Kind::Element, from, to);
    }

    /// The lines of the text with their numbers: where each starts and ends.
    fn lines(&self) -> impl Iterator<Item = (usize, Range<usize>)> {
        let mut start = 0;
        let lines = self.text.split('\n').map(move |line| {
            let range = start..start + line.len();
            start = range.end + 1;
            range
        });
        lines.enumerate()
    }

    /// The headings with what is under them, and the fences.
    fn read_markdown(&mut self) {
        let mut found = Vec::new();
        // The headings that did not end yet: the level and the end of the line.
        let mut headings: Vec<(usize, Place)> = Vec::new();
        let mut fence: Option<(&str, Place)> = None;
        let mut last = Place { at: 0, line: 0 };
        let mut end_from = |headings: &mut Vec<(usize, Place)>, level: usize, last: Place| {
            while let Some((_, from)) = headings.pop_if(|(of, _)| *of >= level) {
                found.push((from, last));
            }
        };
        let mut fences = Vec::new();
        for (number, line) in self.lines() {
            let content = &self.text[line.clone()];
            let here = Place {
                at: line.end,
                line: number,
            };
            let trimmed = content.trim_start();
            if let Some((mark, from)) = fence {
                if trimmed.starts_with(mark) {
                    fences.push((from, here));
                    fence = None;
                }
            } else if let Some(mark) = ["```", "~~~"]
                .into_iter()
                .find(|mark| trimmed.starts_with(mark))
            {
                fence = Some((mark, here));
            } else {
                let level = content.bytes().take_while(|&byte| byte == b'#').count();
                let after = content[level..].chars().next();
                if (1..=6).contains(&level) && after.is_none_or(char::is_whitespace) {
                    end_from(&mut headings, level, last);
                    headings.push((level, here));
                }
            }
            if !trimmed.is_empty() {
                last = here;
            }
        }
        end_from(&mut headings, 0, last);
        found.extend(fences);
        for (from, to) in found {
            self.found(Kind::Section, from, to);
        }
    }

    /// A line with the lines after it that are indented more.
    fn read_indentation(&mut self) {
        let mut found = Vec::new();
        let mut open: Vec<(usize, Place)> = Vec::new();
        let mut last = Place { at: 0, line: 0 };
        for (number, line) in self.lines() {
            let content = &self.text[line.clone()];
            let indentation = content.len() - content.trim_start().len();
            if indentation == content.len() {
                continue;
            }
            while let Some((_, from)) = open.pop_if(|(of, _)| *of >= indentation) {
                found.push((from, last));
            }
            last = Place {
                at: line.end,
                line: number,
            };
            open.push((indentation, last));
        }
        found.extend(open.into_iter().map(|(_, from)| (from, last)));
        for (from, to) in found {
            self.found(Kind::Section, from, to);
        }
    }
}

#[cfg(test)]
mod tests;
