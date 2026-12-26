//! YAML as a tree, also of a text that is being typed (L4, LG-063, docs/decisions/0207). A file may have several documents,
//! each is a tree of its own; the places are of the whole file. An alias has the value of its anchor, and an object has the
//! keys that `<<` brings, so the schemas see what the program that reads the file sees.
//!
//! What files of settings do not have is read as a text and not as a mistake: keys that are not words, `? ` before a key.

use std::{collections::HashMap, ops::Range};

use super::{DEEPEST, Id, Problem, Property, Tree, Value, Wrong, same_keys};

/// A file that was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Yaml {
    pub documents: Vec<Document>,
    pub problems: Vec<Problem>,
    /// `&name`, in the order of the text; the places are without the sign.
    pub anchors: Vec<Named>,
    /// `*name`.
    pub aliases: Vec<Named>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub tree: Tree,
    /// From its beginning to the beginning of the next one.
    pub range: Range<usize>,
}

/// An anchor or an alias.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub range: Range<usize>,
    /// The number of its document: an anchor is known in its own one only.
    pub document: usize,
}

impl Yaml {
    /// The document that a byte is in.
    pub fn at(&self, at: usize) -> Option<&Document> {
        let after = self
            .documents
            .partition_point(|document| document.range.start <= at);
        self.documents.get(after.checked_sub(1)?)
    }

    /// The anchor that an alias means: the last one of its name before it.
    pub fn anchor_of(&self, alias: &Named) -> Option<&Named> {
        let mut before = self.anchors.iter().rev();
        before.find(|anchor| {
            anchor.name == alias.name
                && anchor.document == alias.document
                && anchor.range.start < alias.range.start
        })
    }

    /// The anchor or the alias at a byte.
    pub fn named_at(&self, at: usize) -> Option<&Named> {
        let mut all = self.anchors.iter().chain(&self.aliases);
        // The sign before the name is a part of it for a person.
        all.find(|named| named.range.start <= at + 1 && at <= named.range.end)
    }

    /// The aliases of an anchor.
    pub fn aliases_of<'a>(&'a self, anchor: &'a Named) -> impl Iterator<Item = &'a Named> {
        let all = self.aliases.iter();
        all.filter(move |alias| self.anchor_of(alias) == Some(anchor))
    }
}

/// The address of a schema in a comment before the first key: `# yaml-language-server: $schema=…` or `# $schema: …`.
pub fn schema_in_a_comment(text: &str) -> Option<&str> {
    let lines = text.lines().map(str::trim);
    let mut comments =
        lines.take_while(|line| line.is_empty() || line.starts_with(['#', '-', '%']));
    comments.find_map(|line| {
        let rest = line.strip_prefix('#')?;
        let (before, address) = rest.split_once("$schema")?;
        let is_ours = matches!(before.trim(), "" | "yaml-language-server:");
        let address = address.trim_start().strip_prefix(['=', ':'])?.trim();
        (is_ours && !address.is_empty()).then_some(address)
    })
}

pub fn parse(text: &str) -> Yaml {
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        at: if text.starts_with('\u{feff}') { 3 } else { 0 },
        tree: Tree::default(),
        known: HashMap::new(),
        file: Yaml::default(),
    };
    loop {
        let start = reader.at;
        reader.document();
        reader.file.documents.push(Document {
            tree: std::mem::take(&mut reader.tree),
            range: start..reader.at,
        });
        reader.known.clear();
        if reader.at >= text.len() {
            break;
        }
    }
    let mut file = reader.file;
    file.problems.sort_by_key(|problem| problem.range.start);
    file
}

struct Reader<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    tree: Tree,
    /// The values of the anchors of the document.
    known: HashMap<String, Id>,
    file: Yaml,
}

/// What stands before a value: `&anchor` and `!tag`.
#[derive(Default)]
struct Marks {
    anchor: Option<String>,
    tag: Option<String>,
}

impl Reader<'_> {
    fn wrong(&mut self, range: Range<usize>, wrong: Wrong) {
        let problem = Problem { range, wrong };
        // A place may be looked at more than once.
        let last = self.file.problems.iter().rev().take(8);
        if !last.into_iter().any(|known| *known == problem) {
            self.file.problems.push(problem);
        }
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    /// A blank, the end of a line or of the text.
    fn is_blank(&self, at: usize) -> bool {
        matches!(self.byte(at), None | Some(b' ' | b'\t' | b'\n' | b'\r'))
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |end| at + end)
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |feed| feed + 1)
    }

    fn column(&self, at: usize) -> usize {
        let start = self.line_start(at);
        // The mark of UTF-8 that some editors write takes no column.
        let mark = start == 0 && self.text.starts_with('\u{feff}');
        at - start - if mark { '\u{feff}'.len_utf8() } else { 0 }
    }

    /// `---` or `...` at the beginning of a line.
    fn is_a_mark(&self, at: usize) -> bool {
        let rest = &self.text[at..];
        let is_one = rest.starts_with("---") || rest.starts_with("...");
        is_one && self.column(at) == 0 && self.is_blank(at + 3)
    }

    /// The next letter that is no blank and in no comment; the reader stays.
    fn token(&mut self) -> Option<usize> {
        let mut at = self.at;
        loop {
            match self.byte(at)? {
                b' ' | b'\n' | b'\r' => at += 1,
                b'\t' => {
                    let start = self.line_start(at);
                    let is_an_indent = self.text[start..at].trim().is_empty();
                    let end = self.line_end(at);
                    let has_text = !self.text[at..end].trim_start().is_empty();
                    if is_an_indent && has_text && start >= self.at {
                        self.wrong(at..at + 1, Wrong::Tab);
                    }
                    at += 1;
                }
                b'#' if at == 0 || self.is_blank(at - 1) => at = self.line_end(at),
                _ => return Some(at),
            }
        }
    }

    /// The same before the next document.
    fn token_of_the_document(&mut self) -> Option<usize> {
        self.token().filter(|at| !self.is_a_mark(*at))
    }

    fn document(&mut self) {
        while let Some(at) = self.token() {
            if self.bytes[at] != b'%' || self.column(at) != 0 {
                break;
            }
            self.at = self.line_end(at);
        }
        if let Some(at) = self.token().filter(|at| self.is_a_mark(*at)) {
            self.at = at + 3;
        }
        let mut is_first = true;
        while let Some(at) = self.token_of_the_document() {
            if !is_first {
                let line = at..self.end_of_text(at);
                self.wrong(line, Wrong::Indent);
            }
            is_first = false;
            self.block(None, None, 0);
            if self.at <= at {
                self.at = self.line_end(at);
            }
        }
        match self.token() {
            Some(at) if self.text[at..].starts_with("...") => self.at = at + 3,
            Some(at) => self.at = at,
            None => self.at = self.text.len(),
        }
    }

    /// Where the text of a line ends, without a comment and the blanks behind it.
    fn end_of_text(&self, from: usize) -> usize {
        let line = &self.text[from..self.line_end(from)];
        let comment = line
            .match_indices('#')
            .find(|(at, _)| *at == 0 || line.as_bytes()[at - 1].is_ascii_whitespace());
        let end = comment.map_or(line.len(), |(at, _)| at);
        from + line[..end].trim_end().len()
    }

    /// Whether nothing but a comment is left of the line.
    fn is_over(&self, at: usize) -> bool {
        self.end_of_text(at) == at || self.text[at..self.end_of_text(at)].trim().is_empty()
    }

    fn over_the_blanks_of_the_line(&mut self) {
        while matches!(self.byte(self.at), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }

    /// The colon of the key that begins at a byte; `None`: there is no key, but a text.
    fn colon_of(&self, from: usize) -> Option<usize> {
        let end = self.line_end(from);
        if let Some(quote @ (b'"' | b'\'')) = self.byte(from) {
            let mut at = from + 1;
            while at < end {
                match self.bytes[at] {
                    b'\\' if quote == b'"' => at += 1,
                    byte if byte == quote => {
                        if quote == b'\'' && self.byte(at + 1) == Some(b'\'') {
                            at += 1;
                        } else {
                            break;
                        }
                    }
                    _ => {}
                }
                at += 1;
            }
            let rest = self.text.get(at + 1..end)?;
            let colon = at + 1 + (rest.len() - rest.trim_start().len());
            return (self.byte(colon) == Some(b':') && self.is_blank(colon + 1)).then_some(colon);
        }
        let end = self.end_of_text(from);
        let mut colons = self.text[from..end]
            .match_indices(':')
            .map(|(at, _)| from + at);
        colons.find(|at| self.is_blank(at + 1))
    }

    fn is_an_item(&self, at: usize) -> bool {
        self.byte(at) == Some(b'-') && self.is_blank(at + 1)
    }

    fn nothing(&mut self, parent: Option<Id>, at: usize, value: Value) -> Id {
        self.tree.add(parent, at..at, value)
    }

    /// The value on the lines that stand deeper than `around`.
    fn block(&mut self, around: Option<usize>, parent: Option<Id>, depth: usize) -> Id {
        let Some(at) = self.token_of_the_document() else {
            return self.nothing(parent, self.at, Value::Null);
        };
        let column = self.column(at);
        if around.is_some_and(|around| column <= around) {
            return self.nothing(parent, self.at, Value::Null);
        }
        self.at = at;
        if depth >= DEEPEST {
            self.at = self.line_end(at);
            return self.nothing(parent, at, Value::Nothing);
        }
        if self.is_an_item(at) {
            return self.items(column, parent, depth);
        }
        let is_marked = matches!(self.bytes[at], b'&' | b'!');
        if !is_marked
            && !matches!(self.bytes[at], b'{' | b'[' | b'|' | b'>')
            && self.colon_of(at).is_some()
        {
            return self.object(column, parent, depth);
        }
        self.value(around, parent, depth, false)
    }

    /// The value at the place, on this line or on the ones below. `of_a_key`: it stands behind a colon, where no other key
    /// and no item of a list may begin.
    fn value(
        &mut self,
        around: Option<usize>,
        parent: Option<Id>,
        depth: usize,
        of_a_key: bool,
    ) -> Id {
        let marks = self.marks();
        if self.is_over(self.at) {
            let after = self.at;
            let id = match self.token_of_the_document() {
                // The items of a list may stand right under its key.
                Some(at) if of_a_key && Some(self.column(at)) == around && self.is_an_item(at) => {
                    self.at = at;
                    self.items(self.column(at), parent, depth)
                }
                Some(at) if around.is_none_or(|around| self.column(at) > around) => {
                    self.block(around, parent, depth)
                }
                _ => {
                    self.at = after;
                    self.nothing(parent, after, Value::Null)
                }
            };
            return self.marked(marks, id);
        }
        let from = self.at;
        let id = match self.bytes[from] {
            b'|' | b'>' => self.long_text(around, parent),
            b'{' | b'[' => {
                let id = self.flow(parent, depth);
                self.nothing_behind();
                id
            }
            b'"' | b'\'' => {
                let text = self.quoted();
                let id = self.tree.add(parent, from..self.at, Value::Text(text));
                self.nothing_behind();
                id
            }
            b'*' if !self.is_blank(from + 1) => {
                let id = self.alias(parent);
                self.nothing_behind();
                id
            }
            // An anchor or a tag before the first key of an item.
            _ if !of_a_key && self.colon_of(from).is_some() => {
                self.object(self.column(from), parent, depth)
            }
            b'-' if of_a_key && self.is_an_item(from) => {
                self.wrong(from..from + 1, Wrong::Unexpected('-'));
                self.plain(around, parent, marks.tag.as_deref())
            }
            _ => {
                if of_a_key && let Some(colon) = self.colon_of(from) {
                    self.wrong(colon..colon + 1, Wrong::Unexpected(':'));
                }
                self.plain(around, parent, marks.tag.as_deref())
            }
        };
        self.marked(marks, id)
    }

    /// Something stands on the line behind a value that is over.
    fn nothing_behind(&mut self) {
        self.over_the_blanks_of_the_line();
        let end = self.end_of_text(self.at);
        if end > self.at {
            self.wrong(self.at..end, Wrong::AfterTheEnd);
            self.at = end;
        }
    }

    fn marks(&mut self) -> Marks {
        let mut marks = Marks::default();
        loop {
            self.over_the_blanks_of_the_line();
            let from = self.at + 1;
            let rest = self.text.get(from..).unwrap_or_default();
            let length = rest.find(|sign: char| sign.is_whitespace() || ",[]{}".contains(sign));
            let name = &rest[..length.unwrap_or(rest.len())];
            match self.byte(self.at) {
                Some(b'&') if !name.is_empty() => {
                    self.file.anchors.push(Named {
                        name: name.to_owned(),
                        range: from..from + name.len(),
                        document: self.file.documents.len(),
                    });
                    marks.anchor = Some(name.to_owned());
                }
                Some(b'!') => marks.tag = Some(name.to_owned()),
                _ => return marks,
            }
            self.at = from + name.len();
        }
    }

    fn marked(&mut self, marks: Marks, id: Id) -> Id {
        if let Some(name) = marks.anchor {
            self.known.insert(name, id);
        }
        // `!reference`, `!Ref`: the program that reads the file makes something else of the value.
        if marks
            .tag
            .is_some_and(|tag| !tag.is_empty() && !tag.starts_with('!'))
        {
            self.tree.loose.push(id);
        }
        id
    }

    fn alias(&mut self, parent: Option<Id>) -> Id {
        let from = self.at + 1;
        let rest = &self.text[from..];
        let end = rest.find(|sign: char| sign.is_whitespace() || ",[]{}".contains(sign));
        let name = rest[..end.unwrap_or(rest.len())].to_owned();
        self.at = from + name.len();
        let range = from..self.at;
        let value = match self.known.get(&name) {
            Some(known) => self.tree.nodes[*known].value.clone(),
            None => {
                self.wrong(range.clone(), Wrong::UnknownAlias(name.clone()));
                Value::Nothing
            }
        };
        let document = self.file.documents.len();
        let id = self.tree.add(parent, from - 1..self.at, value);
        self.file.aliases.push(Named {
            name,
            range,
            document,
        });
        id
    }

    fn items(&mut self, column: usize, parent: Option<Id>, depth: usize) -> Id {
        let from = self.at;
        let id = self.tree.add(parent, from..from, Value::Array(Vec::new()));
        let mut items = Vec::new();
        loop {
            // Behind the dash the item may have keys of its own: they stand in the column of the first one.
            self.at += 1;
            let behind = self.at;
            let is_empty = self.is_over(behind);
            let item = match is_empty {
                true => self.value(Some(column), Some(id), depth + 1, false),
                false => self.block(Some(column), Some(id), depth + 1),
            };
            items.push(item);
            let Some(at) = self.next_of(column, depth) else {
                break;
            };
            if !self.is_an_item(at) {
                break;
            }
            self.at = at;
        }
        self.close(id, from);
        self.tree.nodes[id].value = Value::Array(items);
        id
    }

    /// The next line of a block that stands in `column`; the lines that are deeper belong to nobody.
    fn next_of(&mut self, column: usize, depth: usize) -> Option<usize> {
        loop {
            let at = self.token_of_the_document()?;
            let found = self.column(at);
            if self.line_start(at) < self.at && found > column {
                // Something behind a value on its own line, which was said already.
                self.at = self.line_end(at);
                continue;
            }
            match found {
                found if found == column => return Some(at),
                found if found < column => return None,
                _ => {
                    self.wrong(at..self.end_of_text(at), Wrong::Indent);
                    self.at = at;
                    self.block(Some(column), None, depth + 1);
                    if self.at <= at {
                        self.at = self.line_end(at);
                    }
                }
            }
        }
    }

    fn object(&mut self, column: usize, parent: Option<Id>, depth: usize) -> Id {
        let from = self.at;
        let id = self.tree.add(parent, from..from, Value::Object(Vec::new()));
        let mut properties: Vec<Property> = Vec::new();
        let mut merged: Vec<Id> = Vec::new();
        loop {
            let start = self.at;
            let colon = self.colon_of(start);
            let is_quoted = matches!(self.bytes[start], b'"' | b'\'');
            let (key, key_range) = match colon {
                _ if is_quoted => {
                    let key = self.quoted();
                    (key, start..self.at)
                }
                colon => {
                    let end = colon
                        .unwrap_or(self.line_end(start))
                        .min(self.end_of_text(start).max(start + 1));
                    let end = start + self.text[start..end].trim_end().len();
                    (self.text[start..end].to_owned(), start..end)
                }
            };
            let value = match colon {
                Some(colon) => {
                    self.at = colon + 1;
                    self.value(Some(column), Some(id), depth + 1, true)
                }
                None => {
                    self.wrong(key_range.clone(), Wrong::NoColon);
                    self.at = self.line_end(start);
                    self.nothing(Some(id), key_range.end, Value::Nothing)
                }
            };
            match key == "<<" {
                true => merged.push(value),
                false => properties.push(Property {
                    key,
                    key_range,
                    value,
                }),
            }
            let next = loop {
                match self.next_of(column, depth) {
                    // A list where a key has to be.
                    Some(at) if self.is_an_item(at) => {
                        self.wrong(at..at + 1, Wrong::Unexpected('-'));
                        self.at = at;
                        self.items(column, None, depth + 1);
                    }
                    next => break next,
                }
            };
            match next {
                Some(at) => self.at = at,
                None => break,
            }
        }
        same_keys(&properties, &mut self.file.problems);
        for of in merged {
            self.merge(of, &mut properties);
        }
        self.close(id, from);
        self.tree.nodes[id].value = Value::Object(properties);
        id
    }

    /// The keys that `<<` brings: the ones the object has itself stay.
    fn merge(&self, of: Id, properties: &mut Vec<Property>) {
        match &self.tree.nodes[of].value {
            Value::Object(others) => {
                for other in others {
                    if properties.iter().all(|own| own.key != other.key) {
                        properties.push(other.clone());
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| self.merge(*item, properties)),
            _ => {}
        }
    }

    /// The block is over: it ends with the last of its text.
    fn close(&mut self, id: Id, from: usize) {
        let end = from + self.text[from..self.at.max(from)].trim_end().len();
        self.tree.nodes[id].range = from..end;
    }

    /// `|` and `>`: the lines below that stand deeper than the key.
    fn long_text(&mut self, around: Option<usize>, parent: Option<Id>) -> Id {
        let from = self.at;
        let is_folded = self.bytes[from] == b'>';
        let header_end = self.end_of_text(from);
        let header = &self.text[from + 1..header_end];
        if !header
            .bytes()
            .all(|sign| matches!(sign, b'+' | b'-' | b'1'..=b'9'))
            || header.len() > 2
        {
            self.wrong(from..header_end, Wrong::AfterTheEnd);
        }
        let given = header.bytes().find(u8::is_ascii_digit);
        let least = around.map_or(0, |around| around + 1);
        let mut indent = given.map(|digit| least + usize::from(digit - b'1'));
        let mut lines: Vec<&str> = Vec::new();
        let mut end = header_end;
        let mut at = self.line_end(from);
        while at < self.text.len() {
            let start = at + 1;
            let line_end = self.line_end(start.min(self.text.len()));
            let line = self.text[start.min(line_end)..line_end].trim_end_matches('\r');
            let own = line.len() - line.trim_start_matches(' ').len();
            if line.trim().is_empty() {
                lines.push("");
            } else {
                if own < least || start < self.text.len() && self.is_a_mark(start) {
                    break;
                }
                let indent = *indent.get_or_insert(own);
                if own < indent {
                    self.wrong(start + own..line_end, Wrong::Indent);
                }
                lines.push(&line[own.min(indent)..]);
                end = start + line.trim_end().len();
            }
            at = line_end;
        }
        self.at = end;
        while lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }
        let text = lines.join(if is_folded { " " } else { "\n" });
        self.tree.add(parent, from..end, Value::Text(text))
    }

    /// A string in quotes from its first one to behind its last one; it may go on over lines.
    fn quoted(&mut self) -> String {
        let from = self.at;
        let quote = char::from(self.bytes[from]);
        let mut text = String::new();
        let mut signs = self.text[from + 1..].char_indices().peekable();
        while let Some((at, sign)) = signs.next() {
            let at = from + 1 + at;
            match sign {
                '\'' if quote == '\'' && signs.peek().is_some_and(|(_, next)| *next == '\'') => {
                    signs.next();
                    text.push('\'');
                }
                sign if sign == quote => {
                    self.at = at + 1;
                    return text;
                }
                '\\' if quote == '"' => match signs.next() {
                    Some((_, 'n')) => text.push('\n'),
                    Some((_, 't')) => text.push('\t'),
                    // A line that goes on.
                    Some((_, '\n')) | None => {}
                    Some((_, other)) => text.push(other),
                },
                '\n' => {
                    if self.is_a_mark(at + 1) {
                        break;
                    }
                    while text.ends_with(' ') {
                        text.pop();
                    }
                    text.push(' ');
                    while signs.peek().is_some_and(|(_, next)| next.is_whitespace()) {
                        signs.next();
                    }
                }
                sign => text.push(sign),
            }
        }
        // Without the second quote the first line is the text: the rest is read on.
        self.at = self.line_end(from);
        self.wrong(from..self.at, Wrong::NoQuote);
        self.text[from + 1..self.at].to_owned()
    }

    /// A text without quotes, with the lines below that stand deeper and are no keys.
    fn plain(&mut self, around: Option<usize>, parent: Option<Id>, tag: Option<&str>) -> Id {
        let from = self.at;
        let mut end = self.end_of_text(from).max(from);
        let mut text = self.text[from..end].to_owned();
        let mut is_long = false;
        self.at = self.line_end(from);
        // A comment ends a text.
        while end == from + self.text[from..self.at].trim_end().len() {
            let before = self.at;
            let Some(at) = self.token_of_the_document() else {
                break;
            };
            let is_deeper = around.is_none_or(|around| self.column(at) > around);
            let has_a_comment = self.text[before..at].contains('#');
            if !is_deeper || has_a_comment || self.is_an_item(at) || self.colon_of(at).is_some() {
                self.at = before;
                break;
            }
            is_long = true;
            end = self.end_of_text(at);
            text.push(' ');
            text.push_str(&self.text[at..end]);
            self.at = self.line_end(at);
        }
        self.at = end;
        let is_a_text = is_long || matches!(tag, Some("" | "!str"));
        let value = match is_a_text {
            true => Value::Text(text),
            false => scalar(&text),
        };
        self.tree.add(parent, from..end, value)
    }

    /// `{a: b}` and `[a, b]`, as in JSON; the texts need no quotes.
    fn flow(&mut self, parent: Option<Id>, depth: usize) -> Id {
        let from = self.at;
        let is_an_object = self.bytes[from] == b'{';
        let (open, close) = if is_an_object {
            ('{', b'}')
        } else {
            ('[', b']')
        };
        let empty = match is_an_object {
            true => Value::Object(Vec::new()),
            false => Value::Array(Vec::new()),
        };
        let id = self.tree.add(parent, from..from, empty);
        let mut properties = Vec::new();
        let mut items = Vec::new();
        self.at += 1;
        loop {
            let Some(at) = self.token_of_the_document().filter(|_| depth < DEEPEST) else {
                self.wrong(from..from + 1, Wrong::NotClosed(open));
                break;
            };
            self.at = at;
            match self.bytes[at] {
                byte if byte == close => {
                    self.at += 1;
                    break;
                }
                b',' => {
                    self.at += 1;
                    continue;
                }
                byte @ (b'}' | b']') => {
                    self.wrong(at..at + 1, Wrong::Unexpected(char::from(byte)));
                    self.at += 1;
                    continue;
                }
                _ => {}
            }
            // A key alone, `[a: b]`, is an object of its own.
            let holder = match is_an_object {
                true => id,
                false => self.tree.add(Some(id), at..at, Value::Nothing),
            };
            let word = self.flow_value(Some(holder), depth + 1);
            let word_range = self.tree.nodes[word].range.clone();
            let colon = self.token_of_the_document();
            let colon = colon.filter(|at| self.byte(*at) == Some(b':'));
            let has_a_key = colon.is_some() || is_an_object;
            if !has_a_key {
                // The value itself is the item.
                self.tree.nodes[holder] = self.tree.nodes[word].clone();
                self.tree.nodes[holder].parent = Some(id);
                if self.tree.loose.contains(&word) {
                    self.tree.loose.push(holder);
                }
                self.adopt(holder);
                items.push(holder);
                continue;
            }
            let key = match &self.tree.nodes[word].value {
                Value::Text(text) => text.clone(),
                _ => self.text[word_range.clone()].to_owned(),
            };
            let value = match colon {
                Some(colon) => {
                    self.at = colon + 1;
                    let next = self.token_of_the_document();
                    match next.and_then(|at| Some((at, self.byte(at)?))) {
                        None | Some((_, b',' | b'}' | b']')) => {
                            self.nothing(Some(holder), colon + 1, Value::Null)
                        }
                        Some((at, _)) => {
                            self.at = at;
                            self.flow_value(Some(holder), depth + 1)
                        }
                    }
                }
                None => self.nothing(Some(holder), word_range.end, Value::Null),
            };
            let property = Property {
                key,
                key_range: word_range,
                value,
            };
            match is_an_object {
                true => properties.push(property),
                false => {
                    self.tree.nodes[holder].range.end = self.at;
                    self.tree.nodes[holder].value = Value::Object(vec![property]);
                    items.push(holder);
                }
            }
        }
        self.tree.nodes[id].range.end = self.at;
        self.tree.nodes[id].value = match is_an_object {
            true => {
                same_keys(&properties, &mut self.file.problems);
                Value::Object(properties)
            }
            false => Value::Array(items),
        };
        id
    }

    /// What is in a value that was moved is in it still.
    fn adopt(&mut self, id: Id) {
        let own: Vec<Id> = match &self.tree.nodes[id].value {
            Value::Object(properties) => properties.iter().map(|property| property.value).collect(),
            Value::Array(items) => items.clone(),
            _ => return,
        };
        let range = self.tree.nodes[id].range.clone();
        for of in own {
            // The ones of an alias stay where its anchor is.
            if range.contains(&self.tree.nodes[of].range.start) {
                self.tree.nodes[of].parent = Some(id);
            }
        }
    }

    fn flow_value(&mut self, parent: Option<Id>, depth: usize) -> Id {
        let marks = self.marks();
        let from = self.at;
        let id = match self.byte(from) {
            Some(b'{' | b'[') if depth < DEEPEST => self.flow(parent, depth),
            Some(b'"' | b'\'') => {
                let text = self.quoted();
                self.tree.add(parent, from..self.at, Value::Text(text))
            }
            Some(b'*') if !self.is_blank(from + 1) => self.alias(parent),
            _ => {
                let end = self.end_of_text(from);
                let line = &self.text[from..end];
                let stop = line.char_indices().find(|(at, sign)| {
                    let next = line.as_bytes().get(at + 1);
                    let ends = next.is_none_or(|next| b" \t,[]{}".contains(next));
                    ",[]{}".contains(*sign) || *sign == ':' && ends
                });
                let length = stop.map_or(line.len(), |(at, _)| at);
                let text = line[..length].trim_end();
                // One sign at least, or the reader would stay here.
                let first = line.chars().next().map_or(0, char::len_utf8);
                self.at = from
                    + if text.is_empty() {
                        length.max(first)
                    } else {
                        text.len()
                    };
                let value = scalar(&self.text[from..from + text.len()]);
                self.tree.add(parent, from..from + text.len(), value)
            }
        };
        self.marked(marks, id)
    }
}

/// The value of a text without quotes: the ones of YAML 1.2, where `yes` and `on` are texts.
fn scalar(text: &str) -> Value {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Boolean(true),
        "false" | "False" | "FALSE" => return Value::Boolean(false),
        ".inf" | ".Inf" | "+.inf" => return Value::Number(f64::INFINITY),
        "-.inf" | "-.Inf" => return Value::Number(f64::NEG_INFINITY),
        _ => {}
    }
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    for (sign, base) in [("0x", 16), ("0o", 8)] {
        let number = digits.strip_prefix(sign);
        if let Some(number) = number.and_then(|rest| u64::from_str_radix(rest, base).ok()) {
            return Value::Number(number as f64);
        }
    }
    let is_a_number = digits.starts_with(|sign: char| sign.is_ascii_digit() || sign == '.')
        && digits.bytes().any(|byte| byte.is_ascii_digit())
        && digits
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b".eE+-".contains(&byte));
    let number = text.parse().ok().filter(|_| is_a_number);
    number.map_or_else(|| Value::Text(text.to_owned()), Value::Number)
}

/// A place of a file of YAML where something may be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The object whose key it is, or the value that becomes an object with it; the number of the key that is there.
    pub keys: Option<(Id, Option<usize>)>,
    /// The value it is, or becomes.
    pub values: Option<Id>,
    /// The word that is there, without its quotes.
    pub written: Range<usize>,
    pub quote: Option<char>,
    /// The column of the word: what goes on the lines below stands deeper.
    pub column: usize,
    /// The list in brackets that a new item is typed into: `needs: [a, |]`.
    pub list: Option<Id>,
}

/// A place in the brackets of a list: a word of it, or where one may begin.
fn in_brackets(text: &str, tree: &Tree, at: usize) -> Option<Place> {
    let id = tree.at(at)?;
    let node = &tree.nodes[id];
    let is_one = |id: Id| {
        let list = &tree.nodes[id];
        matches!(list.value, Value::Array(_)) && text[list.range.start..].starts_with('[')
    };
    let line = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let place = |values: Option<Id>, list: Option<Id>, written, quote| Place {
        keys: None,
        values,
        written,
        quote,
        column: at - line,
        list,
    };
    match &node.value {
        Value::Array(_) if is_one(id) && node.range.start < at => {
            let is_free = text[..at].trim_end().ends_with(['[', ',']);
            let is_inside = at < node.range.end || !text[..node.range.end].ends_with(']');
            (is_free && is_inside).then(|| place(None, Some(id), at..at, None))
        }
        Value::Object(_) | Value::Array(_) => None,
        _ if node.range.is_empty() || !node.parent.is_some_and(is_one) => None,
        _ => {
            let (written, quote) = without_quotes(text, &node.range);
            Some(place(Some(id), None, written, quote))
        }
    }
}

/// What may be written at a byte; `None`: nothing, such as in a comment.
pub fn place(text: &str, document: &Document, at: usize) -> Option<Place> {
    let tree = &document.tree;
    let line_start = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |end| at + end);
    let line = &text[line_start..line_end];
    let before = &text[line_start..at];
    if before.trim_start().starts_with('#') || before.contains(" #") {
        return None;
    }
    if let Some(place) = in_brackets(text, tree, at) {
        return Some(place);
    }
    // Over the dashes of the items that begin on the line.
    let mut start =
        line_start + (line.len() - line.trim_start_matches(' ').len()).min(before.len());
    let mut dash = None;
    while text[start..line_end].starts_with('-') && start < at {
        let behind = &text[start + 1..line_end];
        if !behind.is_empty() && !behind.starts_with(' ') {
            break;
        }
        dash = Some(start);
        let blanks = behind.len() - behind.trim_start_matches(' ').len();
        start = (start + 1 + blanks).min(at.max(start + 1));
    }
    // Right behind a dash a value needs a blank first.
    if dash.is_some_and(|dash| at == dash + 1) {
        return None;
    }
    let column = start - line_start;
    let nodes = || tree.nodes.iter().enumerate();
    // The key of this line, or the word that becomes one.
    let of_the_line = nodes().find_map(|(id, node)| {
        let Value::Object(properties) = &node.value else {
            return None;
        };
        let mut own = properties.iter();
        let own = own.position(|property| property.key_range.start == start)?;
        // The keys that `<<` brings are where their anchor is.
        node.range.contains(&start).then_some((id, own))
    });
    if let Some((object, number)) = of_the_line {
        let property = &tree.object(object)?[number];
        if at <= property.key_range.end {
            let (written, quote) = without_quotes(text, &property.key_range);
            return Some(Place {
                keys: Some((object, Some(number))),
                values: None,
                written,
                quote,
                column,
                list: None,
            });
        }
        let value = &tree.nodes[property.value];
        let is_here =
            value.range.start <= line_end && !text[property.key_range.end..at].trim().is_empty();
        let is_simple = !matches!(value.value, Value::Object(_) | Value::Array(_));
        let is_on_the_line = value.range.is_empty() || value.range.end <= line_end;
        if !is_here || !is_simple || !is_on_the_line {
            return None;
        }
        let (written, quote) = match value.range.contains(&at) || value.range.end == at {
            true if !value.range.is_empty() => without_quotes(text, &value.range),
            // Behind the value nothing may stand.
            _ if !value.range.is_empty() => return None,
            _ => (at..at, None),
        };
        return Some(Place {
            keys: None,
            values: Some(property.value),
            written,
            quote,
            column,
            list: None,
        });
    }
    // A word that is no key yet: the value of a key above it or an item, and maybe the first key of an object.
    let word = nodes().find(|(_, node)| {
        let is_simple = !matches!(node.value, Value::Object(_) | Value::Array(_));
        is_simple && node.range.start == start && !node.range.is_empty() && at <= node.range.end
    });
    if let Some((id, node)) = word {
        let (written, quote) = without_quotes(text, &node.range);
        return Some(Place {
            keys: Some((id, None)),
            values: Some(id),
            written,
            quote,
            column,
            list: None,
        });
    }
    if !text[start.min(at)..line_end].trim().is_empty() {
        return None;
    }
    let empty = |keys: Option<(Id, Option<usize>)>, values: Option<Id>, column: usize| Place {
        keys,
        values,
        written: at..at,
        quote: None,
        column,
        list: None,
    };
    if let Some(dash) = dash {
        // The value behind a dash that has none.
        let (id, _) = nodes().find(|(_, node)| {
            let is_empty = node.range.is_empty() && node.range.start > dash;
            is_empty && node.range.start <= line_end
        })?;
        return Some(empty(Some((id, None)), Some(id), at - line_start));
    }
    let column = at - line_start;
    let above = text[..line_start].trim_end().len();
    // Right under a key without a value, deeper than it.
    let waiting = nodes().find(|(_, node)| {
        let is_empty = node.range.is_empty() && matches!(node.value, Value::Null | Value::Nothing);
        is_empty
            && node.range.start <= above
            && text[node.range.start..line_start].trim().is_empty()
    });
    if let Some((id, node)) = waiting {
        let own = &text[text[..node.range.start]
            .rfind('\n')
            .map_or(0, |feed| feed + 1)..];
        let own = own.trim_start_matches([' ', '-']);
        let of_the_key = node.range.start.min(text.len() - own.len());
        let of_the_key = of_the_key - text[..of_the_key].rfind('\n').map_or(0, |feed| feed + 1);
        if column > of_the_key {
            return Some(empty(Some((id, None)), None, column));
        }
    }
    // One more key of the last object that stands in this column.
    let mut objects: Vec<(Id, usize)> = nodes()
        .filter(|(_, node)| matches!(node.value, Value::Object(_)) && node.range.start <= at)
        .map(|(id, node)| (id, node.range.start))
        .collect();
    objects.sort_by_key(|(_, start)| *start);
    let in_this_column = |start: usize| {
        let line = text[..start].rfind('\n').map_or(0, |feed| feed + 1);
        start - line == column
    };
    // An object ends where a line stands on the left of it.
    let goes_on = |start: usize| {
        let lines = text[start..line_start].split('\n').skip(1);
        let mut lines = lines.filter(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('#')
        });
        lines.all(|line| line.len() - line.trim_start_matches(' ').len() >= column)
    };
    let mut objects = objects.into_iter().rev();
    let own = objects.find(|(_, start)| in_this_column(*start) && goes_on(*start));
    match own {
        Some((id, _)) => Some(empty(Some((id, None)), None, column)),
        None => {
            // The first key of a file.
            let is_first = tree.root().is_none() && column == 0;
            is_first.then(|| empty(None, None, 0))
        }
    }
}

/// A way to a key, `a.b.c` or `a.b=c` of a file of properties, as keys in each other: what is pasted where a key begins.
/// `None`: it is another text, or another place.
pub fn expanded(text: &str, at: usize, pasted: &str) -> Option<String> {
    let line = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let before = text[line..at].trim_start_matches([' ', '-']);
    let after = text[at..].lines().next().unwrap_or_default();
    if !before.is_empty() || !after.trim().is_empty() || text[line..at].ends_with('-') {
        return None;
    }
    let pasted = pasted.trim();
    let end = pasted.find([':', '=', ' ', '\n']).unwrap_or(pasted.len());
    let (way, rest) = pasted.split_at(end);
    let is_a_key = |key: &str| {
        let is_of_it = |sign: char| sign.is_alphanumeric() || matches!(sign, '-' | '_');
        !key.is_empty() && key.chars().all(is_of_it) && !key.starts_with('-')
    };
    let keys: Vec<&str> = way.split('.').collect();
    let is_a_way = keys.len() > 1 && keys.iter().all(|key| is_a_key(key));
    // `1.2.3` is a version.
    let has_letters = keys.iter().any(|key| key.contains(char::is_alphabetic));
    let value = match rest.strip_prefix([':', '=']) {
        Some(value) if !value.starts_with('/') => value.trim(),
        None if rest.is_empty() => "",
        _ => return None,
    };
    if !is_a_way || !has_letters || pasted.contains('\n') {
        return None;
    }
    let column = at - line;
    let last = keys.len() - 1;
    let lines = keys.iter().enumerate().map(|(depth, key)| {
        let indent = if depth == 0 { 0 } else { column + 2 * depth };
        let value = if depth == last {
            format!(" {value}")
        } else {
            String::new()
        };
        format!("{}{key}:{value}", " ".repeat(indent))
    });
    Some(lines.collect::<Vec<_>>().join("\n"))
}

pub(super) fn without_quotes(text: &str, range: &Range<usize>) -> (Range<usize>, Option<char>) {
    let own = &text[range.clone()];
    let quote = own
        .chars()
        .next()
        .filter(|first| matches!(first, '"' | '\''));
    match quote {
        Some(quote) if own.len() > 1 && own.ends_with(quote) => {
            (range.start + 1..range.end - 1, Some(quote))
        }
        Some(quote) => (range.start + 1..range.end, Some(quote)),
        None => (range.clone(), None),
    }
}

#[cfg(test)]
mod tests;
