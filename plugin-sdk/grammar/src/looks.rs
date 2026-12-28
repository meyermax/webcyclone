//! What a text declares and what of it is written in another language (PL-11, docs/decisions/0215): the queries that the
//! published grammars have as `tags.scm` and `injections.scm`. They are asked for once the text rests, not with every
//! edit: they go over the whole tree.

use std::{cmp::Reverse, ops::Range};

use tree_sitter::{Query, QueryCursor, StreamingIterator as _, Tree};

/// More of them nobody reads.
const MOST: usize = 20_000;

/// A declaration: the capture that says what it is, all of it, its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub capture: u32,
    pub range: Range<usize>,
    pub name: Range<usize>,
}

/// A piece in another language, by the name the query gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub range: Range<usize>,
    pub language: String,
}

/// The declarations: a match with a capture `definition.*` and one `name`. In the order of the text, the wider first; of
/// several patterns that match one node the one that stands first in the query.
pub fn symbols(query: &Query, tree: &Tree, text: &[u8]) -> Vec<Symbol> {
    let names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), text);
    let mut symbols: Vec<(usize, Symbol)> = Vec::new();
    while let Some(found) = matches.next() {
        let is_named = |index: u32, wanted: &dyn Fn(&str) -> bool| {
            names.get(index as usize).is_some_and(|name| wanted(name))
        };
        let of = |wanted: &dyn Fn(&str) -> bool| {
            let mut captures = found.captures.iter();
            captures.find(|capture| is_named(capture.index, wanted))
        };
        let whole = of(&|name| name == "definition" || name.starts_with("definition."));
        let (Some(whole), Some(name)) = (whole, of(&|name| name == "name")) else {
            continue;
        };
        let symbol = Symbol {
            capture: whole.index,
            range: whole.node.byte_range(),
            name: name.node.byte_range(),
        };
        symbols.push((found.pattern_index, symbol));
        if symbols.len() == MOST {
            break;
        }
    }
    // The cursor gives the pattern that is matched sooner first, not the one that is written first.
    symbols.sort_by_key(|(pattern, symbol)| place(&symbol.range, *pattern));
    symbols.dedup_by(|(_, next), (_, kept)| next.range == kept.range);
    symbols.into_iter().map(|(_, symbol)| symbol).collect()
}

/// The order of the text, the wider first, then the order of the query.
fn place(range: &Range<usize>, pattern: usize) -> (usize, Reverse<usize>, usize) {
    (range.start, Reverse(range.end), pattern)
}

/// The pieces in other languages: a capture `injection.content` whose language is said by the text of a capture
/// `injection.language` or by `(#set! injection.language "sql")`. In the order of the text and apart: of several that lie on
/// each other the widest, and of equal ones the one whose pattern stands first in the query.
pub fn pieces(query: &Query, tree: &Tree, text: &[u8]) -> Vec<Piece> {
    let names = query.capture_names();
    let is = |index: u32, wanted: &str| names.get(index as usize) == Some(&wanted);
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), text);
    let mut pieces: Vec<(usize, Piece)> = Vec::new();
    while let Some(found) = matches.next() {
        let captures = || found.captures.iter();
        let settings = query.property_settings(found.pattern_index).iter();
        let mut settings = settings.filter(|property| &*property.key == "injection.language");
        let set = settings.find_map(|property| property.value.as_deref());
        let said = captures().find(|capture| is(capture.index, "injection.language"));
        let said = said.and_then(|capture| {
            let word = text.get(capture.node.byte_range())?;
            std::str::from_utf8(word).ok()
        });
        let Some(language) = said.or(set).map(str::trim).filter(|word| !word.is_empty()) else {
            continue;
        };
        let contents = captures().filter(|capture| is(capture.index, "injection.content"));
        pieces.extend(contents.map(|capture| {
            let piece = Piece {
                range: capture.node.byte_range(),
                language: language.to_owned(),
            };
            (found.pattern_index, piece)
        }));
        if pieces.len() >= MOST {
            break;
        }
    }
    pieces.retain(|(_, piece)| !piece.range.is_empty());
    pieces.sort_by_key(|(pattern, piece)| place(&piece.range, *pattern));
    pieces.dedup_by(|(_, next), (_, kept)| next.range.start < kept.range.end);
    pieces.into_iter().map(|(_, piece)| piece).collect()
}
