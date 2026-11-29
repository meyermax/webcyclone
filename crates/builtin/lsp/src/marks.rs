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
const INTERFACE: u64 = 11;
/// Method, property, field.
const MEMBERS: [u64; 3] = [6, 7, 8];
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
struct Symbol {
    name: String,
    kind: u64,
    selection: Range,
    children: Vec<usize>,
}

impl Symbols {
    fn of(answer: &Value) -> Self {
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
        let index = self.all.len();
        self.all.push(Symbol {
            name,
            kind: symbol["kind"].as_u64().unwrap_or(0),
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

    fn is_type(&self, index: usize) -> bool {
        [CLASS, INTERFACE].contains(&self.all[index].kind)
    }

    fn members(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let children = self.all[index].children.iter().copied();
        children.filter(|child| MEMBERS.contains(&self.all[*child].kind))
    }

    fn member(&self, index: usize, name: &str) -> Option<usize> {
        self.members(index)
            .find(|member| self.all[*member].name == name)
    }
}

/// A text and where its lines start.
pub(crate) struct Text {
    text: String,
    lines: Lines,
}

impl Text {
    fn new(text: String) -> Self {
        let lines = Lines::new(&text);
        Self { text, lines }
    }

    /// Whether the word `abstract` is before `name` on its line.
    fn is_abstract(&self, name: Position) -> bool {
        let Some(line) = self.lines.line(&self.text, name.line as usize) else {
            return false;
        };
        let end = self
            .lines
            .offset(&self.text, name)
            .clamp(line.start, line.end);
        let before = &self.text[line.start..end];
        before
            .split(|character: char| !is_word(character))
            .any(|word| word == "abstract")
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

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

/// A type found in a file.
#[derive(Clone)]
struct Found {
    path: String,
    symbols: Arc<Symbols>,
    index: usize,
}

impl Found {
    fn symbol(&self) -> &Symbol {
        &self.symbols.all[self.index]
    }
}

/// The question about the lines of a document.
struct Asked<'a> {
    document: &'a Document,
    generation: u64,
}

impl Lsp {
    /// The marks of the declarations whose names start in `lines`, in the order of the lines.
    pub(crate) async fn line_marks_of(
        &self,
        document: Document,
        lines: Range,
    ) -> Result<Vec<LineMark>, ApiError> {
        // A server that is starting answers when it is there.
        self.server().await?;
        let generation = self.state().marks.generation;
        let asked = Asked {
            document: &document,
            generation,
        };
        let path = document.path.clone();
        let text = self.host.documents.text(path.clone());
        let text = text.filter(|text| text.version == document.version);
        let text = Text::new(text.ok_or_else(|| crate::stale(&path))?.text);
        let symbols = self.symbols_in(&asked, &path).await?;
        let is_in = |name: &Range| lines.start <= name.start && name.start < lines.end;
        let mut marks = Vec::new();
        for index in 0..symbols.all.len() {
            if !symbols.is_type(index) {
                continue;
            }
            let of_type = &symbols.all[index];
            let wanted: Vec<usize> = symbols
                .members(index)
                .filter(|member| is_in(&symbols.all[*member].selection))
                .collect();
            let type_is_in = is_in(&of_type.selection);
            if !type_is_in && wanted.is_empty() {
                continue;
            }
            let found = Found {
                path: path.clone(),
                symbols: symbols.clone(),
                index,
            };
            let is_interface = of_type.kind == INTERFACE;
            let below = self.below(&asked, &found).await?;
            if type_is_in && !below.is_empty() {
                let names = below.iter().map(|found| found.symbol().name.clone());
                let kind = match is_interface || text.is_abstract(of_type.selection.start) {
                    true => LineMarkKind::Implemented,
                    false => LineMarkKind::Overridden,
                };
                marks.push(below_mark(of_type.selection, kind, true, names));
            }
            for &member in &wanted {
                let member = &symbols.all[member];
                let mut names = below.iter().filter_map(|found| {
                    found.symbols.member(found.index, &member.name)?;
                    Some(found.symbol().name.clone())
                });
                let Some(first) = names.next() else {
                    continue;
                };
                let kind = match is_interface || text.is_abstract(member.selection.start) {
                    true => LineMarkKind::Implemented,
                    false => LineMarkKind::Overridden,
                };
                let names = std::iter::once(first).chain(names);
                marks.push(below_mark(member.selection, kind, false, names));
            }
            if wanted.is_empty() || text.heritage(of_type.selection.end).is_empty() {
                continue;
            }
            let levels = self.above(&asked, &found, &text).await?;
            for &member in &wanted {
                let member = &symbols.all[member];
                let mark = levels
                    .iter()
                    .find_map(|level| self.above_mark(level, member, is_interface, (&path, &text)));
                marks.extend(mark);
            }
        }
        marks.sort_by_key(|mark| (mark.name.start, mark.kind));
        Ok(marks)
    }

    /// The mark of a member above, if a base of this level has a member of its name. It implements when
    /// every one it is found in is abstract or, for a member of a class, of an interface.
    fn above_mark(
        &self,
        level: &[Found],
        member: &Symbol,
        is_interface: bool,
        (path, text): (&str, &Text),
    ) -> Option<LineMark> {
        let hits: Vec<(&Found, usize)> = level
            .iter()
            .filter_map(|base| Some((base, base.symbols.member(base.index, &member.name)?)))
            .collect();
        if hits.is_empty() {
            return None;
        }
        let implements = hits.iter().all(|(base, found)| {
            let of_interface = base.symbol().kind == INTERFACE && !is_interface;
            let name = base.symbols.all[*found].selection.start;
            of_interface
                || match base.path == path {
                    true => text.is_abstract(name),
                    false => self.is_abstract_in(&base.path, name),
                }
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

    /// Whether `abstract` is before the name, in a text that was read for the bases.
    fn is_abstract_in(&self, path: &str, name: Position) -> bool {
        let state = self.state();
        let text = state.marks.texts.get(path);
        text.is_some_and(|text| text.is_abstract(name))
    }

    /// The symbols of a file, of the version the server has.
    async fn symbols_in(&self, asked: &Asked<'_>, path: &str) -> Result<Arc<Symbols>, ApiError> {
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
        (asked.document.path == path).then_some(asked.document)
    }

    /// The text of a file other than the one of the question.
    async fn text_of(&self, asked: &Asked<'_>, path: &str) -> Result<Arc<Text>, ApiError> {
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
    fn places(&self, answer: &Value) -> Vec<(String, Position)> {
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

    /// The type whose name is at a place.
    async fn type_at(
        &self,
        asked: &Asked<'_>,
        path: String,
        at: Position,
    ) -> Result<Option<Found>, ApiError> {
        let symbols = self.symbols_in(asked, &path).await?;
        let index = symbols.by_place.get(&at).copied();
        let index = index.filter(|index| symbols.is_type(*index));
        Ok(index.map(|index| Found {
            path,
            symbols,
            index,
        }))
    }

    /// The types under a type of the document: classes that extend or implement it, interfaces that
    /// extend it, at any depth.
    async fn below(&self, asked: &Asked<'_>, of: &Found) -> Result<Arc<Vec<Found>>, ApiError> {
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
            // A class is one of its own implementations.
            if other == of.path && at == name {
                continue;
            }
            below.extend(self.type_at(asked, other, at).await?);
        }
        let below = Arc::new(below);
        let mut state = self.state();
        if state.marks.generation == asked.generation {
            state.marks.below.insert(key, below.clone());
        }
        Ok(below)
    }

    /// The bases of a type of the document, level after level: the types named after `extends` and
    /// `implements`, then theirs. Each type once.
    async fn above(
        &self,
        asked: &Asked<'_>,
        of: &Found,
        text: &Text,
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
                let names = match found.path == of.path && found.index == of.index {
                    true => text.heritage(found.symbol().selection.end),
                    false => {
                        let other = self.text_of(asked, &found.path).await?;
                        other.heritage(found.symbol().selection.end)
                    }
                };
                for name in names {
                    let path = found.path.as_str();
                    let answer = self
                        .ask(self.about(asked, path), "textDocument/definition", |state| {
                            json!({"textDocument": {"uri": state.uri(path)}, "position": sync::position(name)})
                        })
                        .await?;
                    for (other, at) in self.places(&answer) {
                        if !seen.insert((other.clone(), at)) {
                            continue;
                        }
                        let Some(base) = self.type_at(asked, other, at).await? else {
                            continue;
                        };
                        // Its text tells `abstract` of its members.
                        if base.path != asked.document.path {
                            self.text_of(asked, &base.path).await?;
                        }
                        next.push(base);
                    }
                }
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

    #[test]
    fn nav8_abstract_is_a_word_before_the_name() {
        let text = Text::new(
            "export abstract class Base {\n  protected abstract run(): void;\n  stop(): void {}\n  @abstracted keep(): void {}\n}"
                .to_owned(),
        );
        assert!(text.is_abstract(Position::new(0, 22)));
        assert!(text.is_abstract(Position::new(1, 21)));
        assert!(!text.is_abstract(Position::new(2, 2)));
        assert!(!text.is_abstract(Position::new(3, 14)));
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
