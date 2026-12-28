//! The reader of the structure: from the start of the text to its end, once. A bracket without a pair is no node, a string
//! ends with its line.

use std::{cmp::Reverse, ops::Range};

use super::{
    Code, Kind, NO_PARENT, Node, Reading, SCRIPT, STYLE, STYLE_WITH_LINE_COMMENTS, Structure,
    rules::{self, Rules},
};
use crate::editor::data::markup;

pub(super) fn read(language: &str, text: &str) -> Structure {
    let reading = Reading::of(language);
    if reading == Reading::Prose
        && let Some(rules) = rules::of(language)
    {
        return by_the_rules(language, text, &rules, None);
    }
    let mut reader = Reader {
        language,
        text,
        bytes: text.as_bytes(),
        at: 0,
        nodes: Vec::new(),
        embedded: Vec::new(),
        imports: Vec::new(),
        customs: Vec::new(),
        began: Vec::new(),
    };
    // The places are kept in four bytes; a text of four gigabytes is not opened.
    if u32::try_from(text.len()).is_ok() {
        match reading {
            Reading::Code(code) => reader.read(text.len(), Some(code)),
            Reading::Markup => {
                if let Some(code) = markup::code_first(language, text) {
                    reader.go_to(code.start);
                    reader.embedded.push((code.clone(), SCRIPT));
                    reader.read(code.end, Some(SCRIPT));
                    // Behind the line that ends it.
                    reader.go_to(code.end + 3);
                }
                reader.read(text.len(), None);
            }
            Reading::Prose => {}
        }
    }
    Structure {
        reading,
        language: language.to_owned(),
        nodes: nested(reader.nodes),
        embedded: reader.embedded,
        imports: reader.imports,
        customs: reader.customs,
        is_by_a_grammar: false,
    }
}

/// The structure of a text in a language that says itself what its signs are.
pub(super) fn by_the_rules(
    language: &str,
    text: &str,
    rules: &Rules,
    known: Option<&[rules::Known]>,
) -> Structure {
    let nodes = match u32::try_from(text.len()) {
        Ok(_) => rules::read(rules, text, known),
        Err(_) => Vec::new(),
    };
    Structure {
        reading: Reading::Prose,
        language: language.to_owned(),
        nodes: nested(nodes),
        embedded: Vec::new(),
        imports: Vec::new(),
        customs: Vec::new(),
        is_by_a_grammar: known.is_some(),
    }
}

/// The nodes in the order of their beginnings, each with the one around it.
fn nested(mut nodes: Vec<Node>) -> Vec<Node> {
    nodes.sort_by_key(|node| (node.start, Reverse(node.end)));
    let mut around: Vec<u32> = Vec::new();
    for at in 0..nodes.len() {
        let start = nodes[at].start;
        while around
            .pop_if(|outer| nodes[*outer as usize].end <= start)
            .is_some()
        {}
        nodes[at].parent = around.last().copied().unwrap_or(NO_PARENT);
        around.push(at as u32);
    }
    nodes
}

/// What a comment says of the regions a person marks.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::editor) enum Custom<'a> {
    /// With its name, which may be empty.
    Begins(&'a str),
    Ends,
}

pub(in crate::editor) fn custom(comment: &str) -> Option<Custom<'_>> {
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

/// What is open where the reader is, with the byte where it began.
#[derive(Clone, Debug)]
enum Open {
    Brace(usize),
    Bracket(usize),
    Parenthesis(usize),
    /// The text of a template.
    Template(usize),
    /// Code inside a template or an element, with how many bytes began it.
    Hole(usize, usize),
    /// The attributes of an element; its name.
    Tag(usize, Range<usize>),
    /// What an element has inside; its name and the end of its tag.
    Children(usize, Range<usize>, usize),
}

/// The imports read so far that stand together.
struct Imports {
    range: Range<usize>,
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
/// How many times a `<` that looks like an element may have no end after it before no other one is looked for: each time
/// the rest of the text is read.
const NOT_ELEMENTS: usize = 32;

/// Whether a byte is one of a name; the ones of the letters past ASCII are.
pub(super) fn is_of_a_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 0x80..)
}

struct Reader<'a> {
    language: &'a str,
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    nodes: Vec<Node>,
    embedded: Vec<(Range<usize>, Code)>,
    imports: Vec<Range<usize>>,
    customs: Vec<Range<usize>>,
    /// Where the regions a person marked began that did not end yet.
    began: Vec<usize>,
}

impl Reader<'_> {
    fn byte(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn starts_with(&self, what: &str) -> bool {
        self.bytes[self.at..].starts_with(what.as_bytes())
    }

    fn go_to(&mut self, at: usize) {
        self.at = at.min(self.bytes.len());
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

    /// A node from a byte to where the reader is, with how many bytes its beginning and its end take.
    fn node(&mut self, kind: Kind, from: usize, open: usize, close: usize) {
        self.nodes.push(Node {
            kind,
            start: from as u32,
            end: self.at as u32,
            open: open as u32,
            close: close as u32,
            parent: NO_PARENT,
        });
    }

    /// The reader is behind a comment that began at `from`.
    fn comment(&mut self, from: usize) {
        let comment = &self.text[from..self.at];
        let (kind, open, close) = if comment.starts_with("//") {
            (Kind::LineComment, 2, 0)
        } else if let Some(inside) = comment.strip_prefix("<!--") {
            (
                Kind::BlockComment,
                4,
                3 * usize::from(inside.ends_with("-->")),
            )
        } else {
            let ends = comment.len() >= 4 && comment.ends_with("*/");
            (Kind::BlockComment, 2, 2 * usize::from(ends))
        };
        match custom(comment) {
            Some(Custom::Begins(_)) => self.began.push(from),
            Some(Custom::Ends) => {
                let began = self.began.pop();
                self.customs.extend(began.map(|began| began..self.at));
            }
            None => {}
        }
        self.node(kind, from, open, close);
    }

    /// Goes over a string from its quote to its end, which is the end of the line at the latest unless `over_lines`.
    fn string(&mut self, end: usize, over_lines: bool) {
        let from = self.at;
        let quote = self.byte(0);
        let mut at = self.at + 1;
        let mut close = 0;
        while at < end {
            match self.bytes[at] {
                byte if byte == quote => {
                    at += 1;
                    close = 1;
                    break;
                }
                // JSX and HTML have no escapes in the values of attributes.
                b'\\' if !over_lines => at += 2,
                b'\n' if !over_lines => break,
                _ => at += 1,
            }
        }
        self.go_to(at.min(end));
        self.node(Kind::String, from, 1, close);
    }

    /// Goes over a regular expression with its flags; over the `/` alone when the line has no end of one.
    fn regular_expression(&mut self, end: usize) {
        let from = self.at;
        let mut at = self.at + 1;
        let mut in_class = false;
        while at < end {
            match self.bytes[at] {
                b'\\' => at += 1,
                b'[' => in_class = true,
                b']' => in_class = false,
                b'/' if !in_class => {
                    let flags = self.name_end(at + 1, end);
                    self.go_to(flags);
                    return self.node(Kind::RegularExpression, from, 1, flags - at);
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
        let rest = &self.bytes[from.min(end)..end];
        let length = rest.iter().position(|&byte| !is_of_a_name(byte));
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
        // Where the import the reader is in began, and whether the name of its module was read.
        let mut import: Option<(usize, bool)> = None;
        let mut not_elements = 0;
        while self.at < end {
            let byte = self.bytes[self.at];
            match open.last() {
                Some(&Open::Template(from)) => match byte {
                    b'\\' => self.go_to(self.at + 2),
                    b'`' => {
                        open.pop();
                        value = true;
                        self.go_to(self.at + 1);
                        self.node(Kind::Template, from, 1, 1);
                    }
                    b'$' if self.byte(1) == b'{' => {
                        open.push(Open::Hole(self.at, 2));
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
                    value = !matches!(open.last(), Some(Open::Hole(..)));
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
                        let to = self.at + usize::from(byte == b';');
                        end_import(&mut imports, from, to);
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
                            import = Some((self.at, false));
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
                            let from = self.at;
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
                            open.push(Open::Template(self.at));
                            self.go_to(self.at + 1);
                        }
                        b'/' if code.script && !value => {
                            self.regular_expression(end);
                            value = true;
                        }
                        b'<' if code.elements && !value && not_elements < NOT_ELEMENTS => {
                            match self.element(end) {
                                Some(name) => {
                                    open.push(Open::Tag(self.at, name.clone()));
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
                                b'{' => Open::Brace(self.at),
                                b'[' => Open::Bracket(self.at),
                                _ => Open::Parenthesis(self.at),
                            });
                            self.go_to(self.at + 1);
                            value = false;
                        }
                        b'}' | b']' | b')' => {
                            self.go_to(self.at + 1);
                            self.close(byte, &mut open);
                            value = byte != b'}';
                        }
                        _ if is_of_a_name(byte) => {
                            let word = self.at..self.name_end(self.at, end);
                            self.go_to(word.end);
                            let word = self.text.get(word).unwrap_or_default();
                            value = !BEFORE_A_VALUE.contains(&word);
                            // An address without quotes: `//` in it is no comment.
                            if !code.script && word == "url" && self.byte(0) == b'(' {
                                let from = self.at;
                                let line_end = self.line_end(end);
                                if let Some(close) = self.find(")", self.at, line_end) {
                                    self.go_to(close + 1);
                                    self.node(Kind::Parentheses, from, 1, 1);
                                }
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
            end_import(&mut imports, from, self.at);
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
        let group = imports.take().filter(|group| group.count > 1);
        self.imports.extend(group.map(|group| group.range));
    }

    /// The reader is behind a closing bracket: what it closes; what was left open in that has no end.
    fn close(&mut self, bracket: u8, open: &mut Vec<Open>) {
        let is_pair = |open: &Open| match open {
            Open::Brace(_) | Open::Hole(..) => bracket == b'}',
            Open::Bracket(_) => bracket == b']',
            Open::Parenthesis(_) => bracket == b')',
            _ => false,
        };
        // Code does not close what it is inside of: a template, an element.
        let inside = open.iter().rposition(|open| {
            matches!(open, Open::Template(_) | Open::Tag(..) | Open::Children(..))
        });
        let Some(at) = open.iter().rposition(is_pair) else {
            return;
        };
        if inside.is_some_and(|inside| inside > at) {
            return;
        }
        match open.drain(at..).next() {
            Some(Open::Brace(from)) => self.node(Kind::Braces, from, 1, 1),
            Some(Open::Bracket(from)) => self.node(Kind::Brackets, from, 1, 1),
            Some(Open::Parenthesis(from)) => self.node(Kind::Parentheses, from, 1, 1),
            Some(Open::Hole(from, open)) => self.node(Kind::Hole, from, open, 1),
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
                open.push(Open::Hole(self.at, 1));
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
                let is_empty = || markup::is_empty(self.language, &self.text[name.clone()]);
                let is_alone = closed_itself || is_markup && is_empty();
                // Before its tag, which may be all of it: the one around comes first.
                if is_alone {
                    self.node(Kind::Element, from, self.at - from, 0);
                }
                let close = 1 + usize::from(closed_itself);
                self.node(Kind::Tag, from, name.end - from, close);
                if is_alone {
                    return;
                }
                let inside = is_markup.then(|| markup::language_in(&self.text[from..self.at]));
                let inside = inside.flatten().map(|language| match language {
                    "css" => STYLE,
                    "scss" | "less" => STYLE_WITH_LINE_COMMENTS,
                    _ => SCRIPT,
                });
                let tag_end = self.at;
                if let Some(inside) = inside {
                    let close = format!("</{word}");
                    let mut rest = self.bytes[self.at..end].windows(close.len());
                    let stop = rest.position(|part| part.eq_ignore_ascii_case(close.as_bytes()));
                    let stop = stop.map_or(end, |found| self.at + found);
                    self.embedded.push((self.at..stop, inside));
                    self.read(stop, Some(inside));
                    self.go_to(stop);
                }
                open.push(Open::Children(from, name, tag_end));
            }
            _ => self.go_to(self.at + 1),
        }
    }

    /// One step in what an element has inside.
    fn read_children(&mut self, end: usize, open: &mut Vec<Open>, code: Option<Code>) {
        match self.byte(0) {
            b'{' if code.is_some() => {
                open.push(Open::Hole(self.at, 1));
                self.go_to(self.at + 1);
            }
            b'<' if self.starts_with("<!--") => {
                let from = self.at;
                let to = self.find("-->", self.at + 4, end);
                self.go_to(to.map_or(end, |to| to + 3));
                self.comment(from);
            }
            b'<' if self.byte(1) == b'/' => {
                let tag = self.at;
                let name = tag + 2..self.element_name_end(tag + 2, end);
                let to = self.find(">", name.end, end).map_or(end, |to| to + 1);
                self.go_to(to);
                // An element that was not closed, such as `<p>`, ends with the one around it.
                for at in (0..open.len()).rev() {
                    let Open::Children(from, opened, tag_end) = &open[at] else {
                        break;
                    };
                    let (from, tag_end) = (*from, *tag_end);
                    if self.text[opened.clone()].eq_ignore_ascii_case(&self.text[name.clone()]) {
                        open.truncate(at);
                        self.node(Kind::Element, from, tag_end - from, self.at - tag);
                        break;
                    }
                }
            }
            b'<' if self.byte(1).is_ascii_alphabetic()
                || self.byte(1) == b'>' && code.is_some() =>
            {
                let from = self.at + 1;
                let name = from..self.element_name_end(from, end);
                open.push(Open::Tag(self.at, name.clone()));
                self.go_to(name.end);
            }
            _ => self.go_to(self.at + 1),
        }
    }
}

fn end_import(imports: &mut Option<Imports>, from: usize, to: usize) {
    let group = imports.get_or_insert(Imports {
        range: from..to,
        count: 0,
    });
    group.range.end = to;
    group.count += 1;
}
