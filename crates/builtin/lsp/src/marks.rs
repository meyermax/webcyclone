//! The marks of inheritance before the line numbers (NAV-8): which declarations are implemented or
//! overridden below and which ones implement or override a declaration above. Why this way:
//! `docs/decisions/0039-inheritance-marks.md`.
//!
//! TypeScript 7.0.2 has no type hierarchy, and its code lenses give counts, not places. What it has is
//! enough, asked once for a type and not for each of its members (a member of a widely used interface
//! costs the server up to a second):
//!
//! - below: `implementation` at the name of a type gives the types under it, at any depth, also in files
//!   that are not open. A member of ours is implemented or overridden where one of them has a member of
//!   the same name: their symbols say so;
//! - above: the names after `extends` and `implements` lead by `definition` to the bases, whose symbols
//!   have their members; level after level, at most [`MOST_LEVELS`]. The nearest level with the name is
//!   the one above.
//!
//! What was asked is kept until a document or a file of the project changes: [`Memory`].

use std::{
    collections::{HashMap, HashSet},
    ops,
    sync::Arc,
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    documents::Document,
    errors::ApiError,
    languages::{LineMark, LineMarkKind, Location},
    positions::Lines,
    text::{Position, Range},
    texts::Message,
};

use crate::{Lsp, conversation::range, sync};

/// `SymbolKind` of the protocol.
const CLASS: u64 = 5;
pub(crate) const INTERFACE: u64 = 11;
/// Method, property, field.
pub(crate) const MEMBERS: [u64; 3] = [6, 7, 8];
pub(crate) const CONSTRUCTOR: u64 = 9;
/// Property, field, variable, constant: whose value may be a class, `const Mixed = class extends Base {}`.
const VALUES: [u64; 4] = [7, 8, 13, 14];
/// How many levels of bases are looked through.
const MOST_LEVELS: usize = 10;
/// How many names a tooltip lists; the rest are counted.
const MOST_NAMES: usize = 8;
/// How many lines after the name of a type its body starts at most.
const HEAD_LINES: u32 = 50;

/// What was asked of the server for the marks. A change of a document or of a file of the project makes a
/// new generation: the types below and above may be other ones now.
#[derive(Default)]
pub(crate) struct Memory {
    generation: u64,
    /// The symbols of a file and the version of it the server had then; `None` for one that is not open.
    symbols: HashMap<String, (Option<u32>, Arc<Symbols>)>,
    /// The texts of other files, for the names after `extends` and the word `abstract`.
    texts: HashMap<String, Arc<Text>>,
    /// The types under a type, by the place of its name.
    below: HashMap<(String, Position), Arc<Vec<Found>>>,
    /// The bases of a type, level after level.
    above: HashMap<(String, Position), Arc<Vec<Vec<Found>>>>,
}

impl Memory {
    /// Another one: a document or a file of the project changed.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// A document or a file changed: what depends on all of them goes, and what is known about this one.
    /// `None`: everything.
    pub(crate) fn forget(&mut self, paths: Option<&[String]>) {
        self.generation += 1;
        self.below.clear();
        self.above.clear();
        match paths {
            Some(paths) => {
                for path in paths {
                    self.symbols.remove(path);
                    self.texts.remove(path);
                }
            }
            None => {
                self.symbols.clear();
                self.texts.clear();
            }
        }
    }
}

/// The symbols of a file, flat: each one knows the ones directly inside it.
#[derive(Debug, Default)]
pub(crate) struct Symbols {
    all: Vec<Symbol>,
    by_place: HashMap<Position, usize>,
}

#[derive(Debug)]
pub(crate) struct Symbol {
    name: String,
    kind: u64,
    /// The whole declaration, from its first modifier or decorator.
    range: Range,
    selection: Range,
    children: Vec<usize>,
}

impl Symbol {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn kind(&self) -> u64 {
        self.kind
    }

    pub(crate) fn range(&self) -> Range {
        self.range
    }

    /// The place of the name.
    pub(crate) fn selection(&self) -> Range {
        self.selection
    }

    pub(crate) fn children(&self) -> &[usize] {
        &self.children
    }
}

impl Symbols {
    pub(crate) fn all(&self) -> &[Symbol] {
        &self.all
    }

    pub(crate) fn of(answer: &Value) -> Self {
        let mut symbols = Self::default();
        for symbol in answer.as_array().map(Vec::as_slice).unwrap_or_default() {
            symbols.push_symbol(symbol);
        }
        symbols
    }

    fn push_symbol(&mut self, symbol: &Value) -> Option<usize> {
        let name = symbol["name"].as_str()?.to_owned();
        let selection =
            range(&symbol["selectionRange"]).or_else(|| range(&symbol["location"]["range"]))?;
        let whole = range(&symbol["range"]).unwrap_or(selection);
        let index = self.all.len();
        self.all.push(Symbol {
            name,
            kind: symbol["kind"].as_u64().unwrap_or(0),
            range: whole,
            selection,
            children: Vec::new(),
        });
        self.by_place.entry(selection.start).or_insert(index);
        let children = symbol["children"].as_array().map(Vec::as_slice);
        for child in children.unwrap_or_default() {
            if let Some(child) = self.push_symbol(child) {
                self.all[index].children.push(child);
            }
        }
        Some(index)
    }

    /// A class or an interface; or a variable or a property whose value is a class expression: the server
    /// says it is a variable, its members are the ones of the class.
    pub(crate) fn is_type(&self, index: usize, text: &Text) -> bool {
        let symbol = &self.all[index];
        [CLASS, INTERFACE].contains(&symbol.kind)
            || (VALUES.contains(&symbol.kind) && text.is_class_after(symbol.selection.end))
    }

    /// The type at a place that the server names: the name of a declaration; of a class expression the
    /// word `class` or the name after it, inside the variable whose value it is.
    fn type_at(&self, at: Position, text: &Text) -> Option<usize> {
        if let Some(&index) = self.by_place.get(&at) {
            return self.is_type(index, text).then_some(index);
        }
        if !text.is_class_expression_at(at) {
            return None;
        }
        let around = (0..self.all.len()).filter(|index| {
            let range = self.all[*index].range;
            range.start <= at && at < range.end && self.is_type(*index, text)
        });
        // The innermost one starts last.
        around.max_by_key(|index| self.all[*index].range.start)
    }

    /// The same, and the class of a constructor: the server leads there from `new Name()`.
    fn type_or_its_constructor_at(&self, at: Position, text: &Text) -> Option<usize> {
        self.type_at(at, text).or_else(|| {
            // Of `private constructor` TypeScript 5 and 6 name the first word, TypeScript 7 the last one.
            let is_it = |one: &Symbol| {
                one.kind == CONSTRUCTOR && [one.selection.start, one.range.start].contains(&at)
            };
            let constructor = self.all.iter().position(is_it)?;
            let mut types = 0..self.all.len();
            types.find(|index| self.all[*index].children.contains(&constructor))
        })
    }

    pub(crate) fn members(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let children = self.all[index].children.iter().copied();
        children.filter(|child| MEMBERS.contains(&self.all[*child].kind))
    }

    /// The member of a type that stands for `name`, static or not, in the marks: the last of its
    /// signatures, which of a class is the one with the body (the server names it as the implementation).
    /// Not a `#name` and not `private`: they are not overridden, and the server does not count them as
    /// implementations either.
    fn member(&self, index: usize, name: &str, is_static: bool, text: &Text) -> Option<usize> {
        let same = self.members(index).filter(|member| {
            let symbol = &self.all[*member];
            symbol.name == name && text.modifiers(symbol).is_static == is_static
        });
        let last = same.last()?;
        let symbol = &self.all[last];
        let is_private = symbol.name.starts_with('#') || text.modifiers(symbol).is_private;
        (!is_private).then_some(last)
    }

    /// Whether a member of a type gets marks: it is the one that stands for its name ([`Self::member`]).
    fn is_marked(&self, index: usize, member: usize, text: &Text) -> bool {
        let symbol = &self.all[member];
        let is_static = text.modifiers(symbol).is_static;
        self.member(index, &symbol.name, is_static, text) == Some(member)
    }
}

/// The words before the name of a declaration that the marks and the members look at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Modifiers {
    pub(crate) is_abstract: bool,
    pub(crate) is_static: bool,
    pub(crate) is_private: bool,
    pub(crate) is_protected: bool,
    pub(crate) is_override: bool,
}

/// A text and where its lines start.
pub(crate) struct Text {
    text: String,
    lines: Lines,
}

impl Text {
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn new(text: String) -> Self {
        let lines = Lines::new(&text);
        Self { text, lines }
    }

    /// The bytes of the name of a declaration. The server selects a constructor as a whole: it has no name of its own.
    fn name(&self, symbol: &Symbol) -> ops::Range<usize> {
        let selected = self.lines.offsets(&self.text, symbol.selection);
        match self.text[selected.clone()].find(&symbol.name) {
            Some(at) if symbol.kind == CONSTRUCTOR => {
                let start = selected.start + at;
                start..start + symbol.name.len()
            }
            _ => selected,
        }
    }

    /// What is after the name of a declaration, up to its end.
    pub(crate) fn after_name(&self, symbol: &Symbol) -> &str {
        let start = self.name(symbol).end;
        let end = self.lines.offset(&self.text, symbol.range.end);
        &self.text[start..end.max(start)]
    }

    /// The modifiers of a declaration.
    pub(crate) fn modifiers(&self, symbol: &Symbol) -> Modifiers {
        let mut modifiers = Modifiers::default();
        for word in self.words_before(symbol) {
            match word {
                "abstract" => modifiers.is_abstract = true,
                "static" => modifiers.is_static = true,
                "private" => modifiers.is_private = true,
                "protected" => modifiers.is_protected = true,
                "override" => modifiers.is_override = true,
                _ => {}
            }
        }
        modifiers
    }

    /// The words from the start of a declaration to its name, also on the lines before the name (`static` alone on its
    /// line). The words of decorators and comments are not.
    pub(crate) fn words_before(&self, symbol: &Symbol) -> Vec<&str> {
        let text = &self.text;
        let start = self.lines.offset(text, symbol.range.start);
        let end = self.name(symbol).start.max(start);
        let mut words = Vec::new();
        let (mut depth, mut before) = (0_i32, ' ');
        let mut characters = text[start..end].char_indices().peekable();
        while let Some((at, character)) = characters.next() {
            let next = characters.peek().map(|(_, next)| *next);
            match character {
                '/' if next == Some('/') => {
                    while characters.next_if(|(_, next)| *next != '\n').is_some() {}
                }
                '/' if next == Some('*') => {
                    characters.next();
                    let mut star = false;
                    for (_, inside) in characters.by_ref() {
                        if star && inside == '/' {
                            break;
                        }
                        star = inside == '*';
                    }
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if is_word(character) => {
                    let mut word_end = at + character.len_utf8();
                    while let Some((at, next)) = characters.next_if(|(_, next)| is_word(*next)) {
                        word_end = at + next.len_utf8();
                    }
                    // A decorator and its arguments, `@a.b(c)`, say nothing of the declaration.
                    if depth == 0 && before != '@' && before != '.' {
                        words.push(&text[start + at..start + word_end]);
                    }
                }
                _ => {}
            }
            if !character.is_whitespace() {
                before = character;
            }
        }
        words
    }

    /// Whether the value after the name of a variable or a property that ends at `name_end` is a class:
    /// `= class`, also after a type, `: typeof Base = class`.
    fn is_class_after(&self, name_end: Position) -> bool {
        let text = &self.text;
        let start = self.lines.offset(text, name_end);
        let rest = &text[start..];
        let mut depth = 0_i32;
        let mut characters = rest.char_indices().peekable();
        while let Some((at, character)) = characters.next() {
            let next = characters.peek().map(|(_, next)| *next);
            match character {
                ')' | ']' | '}' | ';' | ',' if depth == 0 => return false,
                '(' | '[' | '{' | '<' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '>' if depth > 0 => depth -= 1,
                '=' if next == Some('>') => {
                    characters.next();
                }
                '=' if depth == 0 && next != Some('=') => {
                    let value = rest[at + 1..].trim_start_matches(|character: char| {
                        character.is_whitespace() || character == '('
                    });
                    return value
                        .strip_prefix("class")
                        .is_some_and(|after| !after.starts_with(is_word));
                }
                // The end of a line ends the declaration, unless its type or its value goes on.
                '\n' if depth == 0 => {
                    let so_far = rest[..at].trim_end();
                    let goes_on = match so_far.is_empty() {
                        true => rest[at..].trim_start().starts_with(['=', ':']),
                        false => so_far.ends_with([':', '|', '&']),
                    };
                    if !goes_on {
                        return false;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Whether a place is the word `class` of a class expression or the name after that word.
    fn is_class_expression_at(&self, at: Position) -> bool {
        let text = &self.text;
        let offset = self.lines.offset(text, at);
        let word_end = text[offset..]
            .find(|character: char| !is_word(character))
            .map_or(text.len(), |end| offset + end);
        if &text[offset..word_end] == "class" {
            return true;
        }
        let before = text[..offset].trim_end();
        before
            .strip_suffix("class")
            .is_some_and(|start| !start.ends_with(is_word))
    }

    /// The names after `extends` and `implements` in the head of a type whose name ends at `after`, up to
    /// its body: of a qualified name the last part. The ones in its type parameters, comments and strings
    /// are not.
    fn heritage(&self, after: Position) -> Vec<Position> {
        let text = &self.text;
        let start = self.lines.offset(text, after);
        let last = after.line.saturating_add(HEAD_LINES);
        let mut names = Vec::new();
        let (mut depth, mut is_clause, mut expects) = (0_i32, false, false);
        let mut characters = text[start..].char_indices().peekable();
        while let Some((at, character)) = characters.next() {
            let offset = start + at;
            let next = characters.peek().map(|(_, next)| *next);
            match character {
                '\n' if self.lines.position(text, offset).line >= last => break,
                '/' if next == Some('/') => {
                    while characters.next_if(|(_, next)| *next != '\n').is_some() {}
                }
                '/' if next == Some('*') => {
                    characters.next();
                    let mut star = false;
                    for (_, inside) in characters.by_ref() {
                        if star && inside == '/' {
                            break;
                        }
                        star = inside == '*';
                    }
                }
                '"' | '\'' | '`' => {
                    let mut escaped = false;
                    for (_, inside) in characters.by_ref() {
                        if !escaped && inside == character {
                            break;
                        }
                        escaped = !escaped && inside == '\\';
                    }
                }
                '=' if next == Some('>') => {
                    characters.next();
                }
                '<' | '(' | '[' => depth += 1,
                '>' | ')' | ']' => depth -= 1,
                '{' if depth == 0 => break,
                '{' => depth += 1,
                '}' => depth -= 1,
                ';' if depth == 0 => break,
                ',' if depth == 0 && is_clause => expects = true,
                '.' if depth == 0 && !expects && names.last().is_some() => {
                    // A qualified name: its next part replaces the one before.
                    let qualified = characters.peek().is_some_and(|(_, next)| is_word(*next));
                    if qualified {
                        names.pop();
                        expects = true;
                    }
                }
                _ if depth == 0 && is_word(character) => {
                    let mut end = offset + character.len_utf8();
                    while let Some((at, next)) = characters.next_if(|(_, next)| is_word(*next)) {
                        end = start + at + next.len_utf8();
                    }
                    let word = &text[offset..end];
                    if word == "extends" || word == "implements" {
                        (is_clause, expects) = (true, true);
                    } else if expects {
                        names.push(self.lines.position(text, offset));
                        expects = false;
                    }
                }
                _ => {}
            }
        }
        names
    }
}

pub(crate) fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

/// A type found in a file, with the text of the file: its modifiers and class expressions are read there.
#[derive(Clone)]
pub(crate) struct Found {
    path: String,
    symbols: Arc<Symbols>,
    text: Arc<Text>,
    index: usize,
}

impl Found {
    /// Its name, its kind of the protocol, its file and the place of the name there.
    pub(crate) fn named(&self) -> (&str, u64, &str, Range) {
        let symbol = self.symbol();
        (&symbol.name, symbol.kind, &self.path, symbol.selection)
    }

    fn symbol(&self) -> &Symbol {
        &self.symbols.all[self.index]
    }

    #[cfg(test)]
    pub(crate) fn new(path: String, symbols: Arc<Symbols>, text: Arc<Text>, index: usize) -> Self {
        Self {
            path,
            symbols,
            text,
            index,
        }
    }

    /// The symbols of its file, and which one of them it is.
    pub(crate) fn symbols(&self) -> &Symbols {
        &self.symbols
    }

    pub(crate) fn index(&self) -> usize {
        self.index
    }

    pub(crate) fn text(&self) -> &Text {
        &self.text
    }

    /// Its member that stands for `name` in the marks ([`Symbols::member`]).
    pub(crate) fn member(&self, name: &str, is_static: bool) -> Option<usize> {
        self.symbols.member(self.index, name, is_static, &self.text)
    }

    pub(crate) fn is_same(&self, other: &Found) -> bool {
        self.path == other.path && self.index == other.index
    }
}

/// What the server is asked for: about a document, whose text of that version is here, or about files.
pub(crate) struct Asked<'a> {
    pub(crate) document: Option<(&'a Document, Arc<Text>)>,
    pub(crate) generation: u64,
}

impl Lsp {
    /// The marks of the declarations whose names start in `lines`, in the order of the lines.
    pub(crate) async fn line_marks_of(
        &self,
        document: Document,
        lines: Range,
    ) -> Result<Vec<LineMark>, ApiError> {
        // A server that is starting answers when it is there.
        self.server(false).await?;
        let path = document.path.clone();
        let asked = self.asked(Some(&document))?;
        let text = self.text_of(&asked, &path).await?;
        let symbols = self.symbols_in(&asked, &path).await?;
        let is_in = |name: &Range| lines.start <= name.start && name.start < lines.end;
        let mut marks = Vec::new();
        for index in 0..symbols.all.len() {
            if !symbols.is_type(index, &text) {
                continue;
            }
            let of_type = &symbols.all[index];
            let wanted: Vec<usize> = symbols
                .members(index)
                .filter(|member| is_in(&symbols.all[*member].selection))
                .filter(|member| symbols.is_marked(index, *member, &text))
                .collect();
            let type_is_in = is_in(&of_type.selection);
            if !type_is_in && wanted.is_empty() {
                continue;
            }
            let found = Found {
                path: path.clone(),
                symbols: symbols.clone(),
                text: text.clone(),
                index,
            };
            let is_interface = of_type.kind == INTERFACE;
            let below = self.below(&asked, &found).await?;
            if type_is_in && !below.is_empty() {
                let names = below.iter().map(|found| found.symbol().name.clone());
                let kind = match is_interface || text.modifiers(of_type).is_abstract {
                    true => LineMarkKind::Implemented,
                    false => LineMarkKind::Overridden,
                };
                marks.push(below_mark(of_type.selection, kind, true, names));
            }
            for &member in &wanted {
                let member = &symbols.all[member];
                let modifiers = text.modifiers(member);
                // The server does not name the static members under a static one as its implementations:
                // a mark below would lead its click and Go to Implementation nowhere. Above it is.
                if modifiers.is_static {
                    continue;
                }
                let mut names = below.iter().filter_map(|found| {
                    found.member(&member.name, false)?;
                    Some(found.symbol().name.clone())
                });
                let Some(first) = names.next() else {
                    continue;
                };
                let kind = match is_interface || modifiers.is_abstract {
                    true => LineMarkKind::Implemented,
                    false => LineMarkKind::Overridden,
                };
                let names = std::iter::once(first).chain(names);
                marks.push(below_mark(member.selection, kind, false, names));
            }
            if wanted.is_empty() || text.heritage(of_type.selection.end).is_empty() {
                continue;
            }
            let levels = self.above(&asked, &found).await?;
            for &member in &wanted {
                let member = &symbols.all[member];
                let is_static = text.modifiers(member).is_static;
                let mark = levels
                    .iter()
                    .find_map(|level| above_mark(level, member, is_static, is_interface));
                marks.extend(mark);
            }
        }
        marks.sort_by_key(|mark| (mark.name.start, mark.kind));
        Ok(marks)
    }

    /// A question about a document as it is now, or about files.
    pub(crate) fn asked<'a>(&self, document: Option<&'a Document>) -> Result<Asked<'a>, ApiError> {
        let generation = self.state().marks.generation;
        let document = document.map(|document| {
            let text = self.host.documents.text(document.path.clone());
            let text = text.filter(|text| text.version == document.version);
            let text = text.ok_or_else(|| self.stale(&document.path))?;
            Ok((document, Arc::new(Text::new(text.text))))
        });
        Ok(Asked {
            document: document.transpose()?,
            generation,
        })
    }

    /// The symbols of a file, of the version the server has.
    pub(crate) async fn symbols_in(
        &self,
        asked: &Asked<'_>,
        path: &str,
    ) -> Result<Arc<Symbols>, ApiError> {
        {
            let state = self.state();
            let known = state.sent.get(path).copied();
            if let Some((version, symbols)) = state.marks.symbols.get(path)
                && *version == known
            {
                return Ok(symbols.clone());
            }
        }
        let mut version = None;
        let answer = self
            .ask(
                self.about(asked, path),
                "textDocument/documentSymbol",
                |state| {
                    version = state.sent.get(path).copied();
                    json!({"textDocument": {"uri": state.uri(path)}})
                },
            )
            .await?;
        let symbols = Arc::new(Symbols::of(&answer));
        let mut state = self.state();
        if state.marks.generation == asked.generation {
            let entry = (version, symbols.clone());
            state.marks.symbols.insert(path.to_owned(), entry);
        }
        Ok(symbols)
    }

    /// The document of the question if the path is its: then the version is compared.
    fn about<'a>(&self, asked: &Asked<'a>, path: &str) -> Option<&'a Document> {
        let (document, _) = asked.document.as_ref()?;
        (document.path == path).then_some(*document)
    }

    /// The text of a file: of the document of the question, the version it is about.
    async fn text_of(&self, asked: &Asked<'_>, path: &str) -> Result<Arc<Text>, ApiError> {
        if let Some((document, text)) = &asked.document
            && document.path == path
        {
            return Ok(text.clone());
        }
        if let Some(text) = self.state().marks.texts.get(path) {
            return Ok(text.clone());
        }
        let text = Arc::new(Text::new(self.host.documents.read(path.to_owned()).await?));
        let mut state = self.state();
        if state.marks.generation == asked.generation {
            state.marks.texts.insert(path.to_owned(), text.clone());
        }
        Ok(text)
    }

    /// The places of an answer with locations: of a `LocationLink` the name, not the whole declaration.
    pub(crate) fn places(&self, answer: &Value) -> Vec<(String, Position)> {
        let found = match answer {
            Value::Array(found) => found.iter().collect(),
            Value::Object(_) => vec![answer],
            _ => Vec::new(),
        };
        let state = self.state();
        let places = found.into_iter().filter_map(|found| {
            let (uri, place) = match found.get("targetUri") {
                Some(uri) => (uri, &found["targetSelectionRange"]),
                None => (&found["uri"], &found["range"]),
            };
            Some((state.api_path(uri.as_str()?)?, range(place)?.start))
        });
        places.collect()
    }

    /// The type at a place the server names ([`Symbols::type_or_its_constructor_at`]), with the text of its file.
    pub(crate) async fn type_at(
        &self,
        asked: &Asked<'_>,
        path: String,
        at: Position,
    ) -> Result<Option<Found>, ApiError> {
        let symbols = self.symbols_in(asked, &path).await?;
        let text = self.text_of(asked, &path).await?;
        let index = symbols.type_or_its_constructor_at(at, &text);
        Ok(index.map(|index| Found {
            path,
            symbols,
            text,
            index,
        }))
    }

    /// The classes and the interfaces of a file, in the order of its symbols.
    pub(crate) async fn types_in(
        &self,
        asked: &Asked<'_>,
        path: &str,
    ) -> Result<Vec<Found>, ApiError> {
        let symbols = self.symbols_in(asked, path).await?;
        let text = self.text_of(asked, path).await?;
        let types = (0..symbols.all.len()).filter(|index| symbols.is_type(*index, &text));
        let types = types.map(|index| Found {
            path: path.to_owned(),
            symbols: symbols.clone(),
            text: text.clone(),
            index,
        });
        Ok(types.collect())
    }

    /// The types under a type of the document: classes that extend or implement it, interfaces that
    /// extend it, at any depth.
    pub(crate) async fn below(
        &self,
        asked: &Asked<'_>,
        of: &Found,
    ) -> Result<Arc<Vec<Found>>, ApiError> {
        let name = of.symbol().selection.start;
        let key = (of.path.clone(), name);
        if let Some(found) = self.state().marks.below.get(&key) {
            return Ok(found.clone());
        }
        let path = of.path.as_str();
        let answer = self
            .ask(self.about(asked, path), "textDocument/implementation", |state| {
                json!({"textDocument": {"uri": state.uri(path)}, "position": sync::position(name)})
            })
            .await?;
        let mut below = Vec::new();
        for (other, at) in self.places(&answer) {
            // A class is one of its own implementations; of a class expression the server names the word
            // `class`, not the variable.
            if other == of.path && at == name {
                continue;
            }
            let found = self.type_at(asked, other, at).await?;
            below.extend(found.filter(|found| !found.is_same(of)));
        }
        let below = Arc::new(below);
        let mut state = self.state();
        if state.marks.generation == asked.generation {
            state.marks.below.insert(key, below.clone());
        }
        Ok(below)
    }

    /// The types named after `extends` and `implements` of a type, but the ones that were seen.
    pub(crate) async fn bases(
        &self,
        asked: &Asked<'_>,
        of: &Found,
        seen: &mut HashSet<(String, Position)>,
    ) -> Result<Vec<Found>, ApiError> {
        let mut bases = Vec::new();
        let path = of.path.as_str();
        for name in of.text.heritage(of.symbol().selection.end) {
            let answer = self
                .ask(self.about(asked, path), "textDocument/definition", |state| {
                    json!({"textDocument": {"uri": state.uri(path)}, "position": sync::position(name)})
                })
                .await?;
            for (other, at) in self.places(&answer) {
                if seen.insert((other.clone(), at)) {
                    bases.extend(self.type_at(asked, other, at).await?);
                }
            }
        }
        Ok(bases)
    }

    /// The bases of a type of the document, level after level: the types named after `extends` and
    /// `implements`, then theirs. Each type once.
    pub(crate) async fn above(
        &self,
        asked: &Asked<'_>,
        of: &Found,
    ) -> Result<Arc<Vec<Vec<Found>>>, ApiError> {
        let key = (of.path.clone(), of.symbol().selection.start);
        if let Some(levels) = self.state().marks.above.get(&key) {
            return Ok(levels.clone());
        }
        let mut seen: HashSet<(String, Position)> = HashSet::from([key.clone()]);
        let mut levels: Vec<Vec<Found>> = Vec::new();
        let mut current = vec![of.clone()];
        while !current.is_empty() && levels.len() < MOST_LEVELS {
            let mut next = Vec::new();
            for found in &current {
                next.extend(self.bases(asked, found, &mut seen).await?);
            }
            if !next.is_empty() {
                levels.push(next.clone());
            }
            current = next;
        }
        let levels = Arc::new(levels);
        let mut state = self.state();
        if state.marks.generation == asked.generation {
            state.marks.above.insert(key, levels.clone());
        }
        Ok(levels)
    }
}

/// The mark of a member above, if a base of this level has a member of its name, static as it is or not.
/// It implements when every one it is found in is abstract or, for a member of a class, of an interface.
/// Its targets are the members that stand for the name there: of overloads the last signature.
fn above_mark(
    level: &[Found],
    member: &Symbol,
    is_static: bool,
    is_interface: bool,
) -> Option<LineMark> {
    let hits: Vec<(&Found, usize)> = level
        .iter()
        .filter_map(|base| Some((base, base.member(&member.name, is_static)?)))
        .collect();
    if hits.is_empty() {
        return None;
    }
    let implements = hits.iter().all(|(base, found)| {
        let of_interface = base.symbol().kind == INTERFACE && !is_interface;
        of_interface || base.text.modifiers(&base.symbols.all[*found]).is_abstract
    });
    let targets = hits.iter().map(|(base, found)| Location {
        path: base.path.clone(),
        range: base.symbols.all[*found].selection,
    });
    let names = names_of(hits.iter().map(|(base, _)| base.symbol().name.clone()));
    let (kind, key) = match implements {
        true => (LineMarkKind::Implements, "marks.implements"),
        false => (LineMarkKind::Overrides, "marks.overrides"),
    };
    Some(LineMark {
        name: member.selection,
        kind,
        tooltip: Message::new(key)
            .with("name", member.name.clone())
            .with("names", names.0),
        targets: targets.collect(),
    })
}

/// A mark of what is below: implemented by types or in them, subclassed or overridden.
fn below_mark(
    name: Range,
    kind: LineMarkKind,
    is_type: bool,
    names: impl Iterator<Item = String>,
) -> LineMark {
    let (key, more_key) = match (kind, is_type) {
        (LineMarkKind::Implemented, true) => ("marks.implemented-by", "marks.implemented-by-more"),
        (LineMarkKind::Implemented, false) => ("marks.implemented-in", "marks.implemented-in-more"),
        (_, true) => ("marks.subclassed-by", "marks.subclassed-by-more"),
        (_, false) => ("marks.overridden-in", "marks.overridden-in-more"),
    };
    let (names, more) = names_of(names);
    let tooltip = match more {
        0 => Message::new(key).with("names", names),
        more => Message::new(more_key)
            .with("names", names)
            .with("count", more.to_string()),
    };
    LineMark {
        name,
        kind,
        tooltip,
        targets: Vec::new(),
    }
}

/// The names joined with commas, each once, at most [`MOST_NAMES`]; and how many more there are.
fn names_of(names: impl Iterator<Item = String>) -> (String, usize) {
    let mut seen = HashSet::new();
    let names: Vec<String> = names.filter(|name| seen.insert(name.clone())).collect();
    let shown = names.len().min(MOST_NAMES);
    (names[..shown].join(", "), names.len() - shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heritage(text: &str, after: Position) -> Vec<Position> {
        Text::new(text.to_owned()).heritage(after)
    }

    #[test]
    fn nav8_the_names_after_extends_and_implements_are_the_bases() {
        let text =
            "export class Circle extends Base implements Shape, ns.Named {\n  area() {}\n}\n";
        // After `Circle`.
        assert_eq!(
            heritage(text, Position::new(0, 19)),
            [
                Position::new(0, 28),
                Position::new(0, 44),
                Position::new(0, 54)
            ]
        );
        // Type parameters, generic arguments, comments and strings are not bases; the head goes on over
        // lines.
        let text = "class Квадрат<T extends { a: () => void }>\n  // extends Comment\n  extends Base<Map<string, T>> /* implements Not */ implements Фигура<\"x, y\"> {}";
        assert_eq!(
            heritage(text, Position::new(0, 13)),
            [Position::new(2, 10), Position::new(2, 63)]
        );
        // Nothing after the name.
        assert_eq!(heritage("interface Lonely {\n}", Position::new(0, 16)), []);
        // A call: its name, which is no type.
        assert_eq!(
            heritage("class A extends Mixin(B) {}", Position::new(0, 7)),
            [Position::new(0, 16)]
        );
    }

    /// A symbol of a member as the server gives it: its declaration from `start`, its name at `name`.
    fn declared(start: (u32, u32), name: (u32, u32)) -> Symbol {
        let name = Position::new(name.0, name.1);
        Symbol {
            name: String::new(),
            kind: 6,
            range: Range::new(Position::new(start.0, start.1), name),
            selection: Range::at(name),
            children: Vec::new(),
        }
    }

    #[test]
    fn nav8_the_modifiers_are_the_words_from_the_start_of_a_declaration_to_its_name() {
        let text = Text::new(
            "export abstract class Base {\n  protected abstract run(): void;\n  stop(): void {}\n  @abstract keep(): void {}\n  /** static */\n  static\n  make(): void {}\n  @dec(private) private hidden = 1;\n  static /* abstract */ #count = 0;\n}"
                .to_owned(),
        );
        let of = |start, name| text.modifiers(&declared(start, name));
        let only = |is_abstract, is_static, is_private| Modifiers {
            is_abstract,
            is_static,
            is_private,
            ..Modifiers::default()
        };
        assert_eq!(of((0, 0), (0, 22)), only(true, false, false));
        let run = Modifiers {
            is_protected: true,
            ..only(true, false, false)
        };
        assert_eq!(of((1, 2), (1, 21)), run);
        assert_eq!(of((2, 2), (2, 2)), Modifiers::default());
        // A decorator is no modifier, also with the name of one.
        assert_eq!(of((3, 2), (3, 12)), Modifiers::default());
        // `static` alone on the line before the name; the comment before is not a part of it.
        assert_eq!(of((5, 2), (6, 2)), only(false, true, false));
        assert_eq!(of((7, 2), (7, 24)), only(false, false, true));
        assert_eq!(of((8, 2), (8, 24)), only(false, true, false));
    }

    #[test]
    fn nav8_a_variable_whose_value_is_a_class_is_a_type() {
        let text = Text::new(
            "export const Mixed = class extends Base {\n};\nconst Named: typeof Base = class Inside extends Base {};\nconst literal: Shape = {\n  area() { return 1; },\n};\nconst made = mixin(Base);\nlet later\nlater = class {};\nconst Split\n  = class {};\n"
                .to_owned(),
        );
        // After the name of the variable.
        assert!(text.is_class_after(Position::new(0, 18)));
        assert!(text.is_class_after(Position::new(2, 11)), "after a type");
        assert!(!text.is_class_after(Position::new(3, 13)), "an object");
        assert!(!text.is_class_after(Position::new(6, 10)), "a call");
        assert!(!text.is_class_after(Position::new(7, 9)), "no value");
        assert!(
            text.is_class_after(Position::new(9, 11)),
            "on the next line"
        );
        // The places the server names for a class expression: `class`, the name after it.
        assert!(text.is_class_expression_at(Position::new(0, 21)));
        assert!(text.is_class_expression_at(Position::new(2, 33)));
        assert!(!text.is_class_expression_at(Position::new(2, 20)), "Base");
        assert!(
            !text.is_class_expression_at(Position::new(3, 23)),
            "the object"
        );
    }

    fn symbol(name: &str, kind: u64, range: [u32; 4], at: (u32, u32), children: Value) -> Value {
        let end = (at.0, at.1 + name.chars().count() as u32);
        json!({
            "name": name, "kind": kind,
            "range": {"start": {"line": range[0], "character": range[1]}, "end": {"line": range[2], "character": range[3]}},
            "selectionRange": {"start": {"line": at.0, "character": at.1}, "end": {"line": end.0, "character": end.1}},
            "children": children,
        })
    }

    #[test]
    fn nav8_a_member_stands_for_its_name_static_or_not_once_and_not_private() {
        let text = Text::new(
            "class Base {\n  static create() {}\n  create() {}\n  #secret = 1;\n  private hidden() {}\n  go(x: string): void;\n  go(x: number): void;\n  go(x: unknown) {}\n}\n"
                .to_owned(),
        );
        let member = |name, line, at| symbol(name, 6, [line, 2, line, 20], (line, at), json!([]));
        let answer = json!([symbol(
            "Base",
            CLASS,
            [0, 0, 8, 1],
            (0, 6),
            json!([
                member("create", 1, 9),
                member("create", 2, 2),
                member("#secret", 3, 2),
                member("hidden", 4, 10),
                member("go", 5, 2),
                member("go", 6, 2),
                member("go", 7, 2),
            ])
        )]);
        let symbols = Symbols::of(&answer);
        let line_of =
            |index: Option<usize>| index.map(|index| symbols.all[index].selection.start.line);
        assert_eq!(line_of(symbols.member(0, "create", true, &text)), Some(1));
        assert_eq!(line_of(symbols.member(0, "create", false, &text)), Some(2));
        assert_eq!(line_of(symbols.member(0, "#secret", false, &text)), None);
        assert_eq!(line_of(symbols.member(0, "hidden", false, &text)), None);
        // Of overloads the last signature, the one with the body.
        assert_eq!(line_of(symbols.member(0, "go", false, &text)), Some(7));
        let marked: Vec<u32> = symbols
            .members(0)
            .filter(|member| symbols.is_marked(0, *member, &text))
            .map(|member| symbols.all[member].selection.start.line)
            .collect();
        assert_eq!(marked, [1, 2, 7]);
    }

    #[test]
    fn nav8_the_server_names_a_class_expression_by_its_word_class_and_an_object_is_no_type() {
        let text = Text::new(
            "export class Base {}\nexport const Mixed = class extends Base {\n  run() {}\n};\nexport const literal: Shape = {\n  area() { return 1; },\n};\n"
                .to_owned(),
        );
        let answer = json!([
            symbol("Base", CLASS, [0, 0, 0, 20], (0, 13), json!([])),
            symbol(
                "Mixed",
                13,
                [1, 13, 3, 1],
                (1, 13),
                json!([symbol("run", 6, [2, 2, 2, 10], (2, 2), json!([]))])
            ),
            symbol(
                "literal",
                13,
                [4, 13, 6, 1],
                (4, 13),
                json!([symbol("area", 6, [5, 2, 5, 22], (5, 2), json!([]))])
            ),
        ]);
        let symbols = Symbols::of(&answer);
        let name_of = |at: (u32, u32)| {
            let index = symbols.type_at(Position::new(at.0, at.1), &text)?;
            Some(symbols.all[index].name.clone())
        };
        assert_eq!(name_of((0, 13)).as_deref(), Some("Base"));
        assert_eq!(name_of((1, 21)).as_deref(), Some("Mixed"), "the word class");
        assert_eq!(name_of((1, 13)).as_deref(), Some("Mixed"), "the variable");
        assert_eq!(name_of((4, 30)), None, "the object");
        assert_eq!(name_of((4, 13)), None, "the variable of the object");
        assert_eq!(name_of((2, 2)), None, "a member");
    }

    /// The contract (docs/decisions/0194): from `new Name()` the server leads to the constructor, which is of its class; a
    /// method is of no type.
    #[test]
    fn api_a_constructor_leads_to_its_class() {
        let text = Text::new("class A {}\nclass B {\n  constructor() {}\n  go() {}\n}\n".into());
        let members = json!([
            symbol("constructor", CONSTRUCTOR, [2, 2, 2, 18], (2, 2), json!([])),
            symbol("go", 6, [3, 2, 3, 9], (3, 2), json!([])),
        ]);
        let symbols = Symbols::of(&json!([
            symbol("A", CLASS, [0, 0, 0, 10], (0, 6), json!([])),
            symbol("B", CLASS, [1, 0, 4, 1], (1, 6), members),
        ]));
        let name_at = |line, character| {
            let found = symbols.type_or_its_constructor_at(Position::new(line, character), &text);
            found.map(|index| symbols.all[index].name.as_str())
        };
        assert_eq!(name_at(2, 2), Some("B"));
        assert_eq!(name_at(0, 6), Some("A"));
        assert_eq!(name_at(3, 2), None);
        assert_eq!(name_at(3, 9), None);
    }

    #[test]
    fn nav8_a_tooltip_lists_eight_names_once_and_counts_the_rest() {
        let names = ["A", "B", "A"].map(str::to_owned).into_iter();
        assert_eq!(names_of(names), ("A, B".to_owned(), 0));
        let many = (0..11).map(|number| format!("T{number}"));
        assert_eq!(
            names_of(many),
            ("T0, T1, T2, T3, T4, T5, T6, T7".to_owned(), 3)
        );
        let mark = below_mark(
            Range::at(Position::new(0, 0)),
            LineMarkKind::Overridden,
            false,
            (0..9).map(|number| format!("C{number}")),
        );
        assert_eq!(mark.tooltip.key, "marks.overridden-in-more");
    }
}
