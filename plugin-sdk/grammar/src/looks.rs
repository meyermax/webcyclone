//! What a text declares and what of it is written in another language (PL-11, docs/decisions/0215): the queries that the
//! published grammars have as `tags.scm` and `injections.scm`. They are asked for once the text rests, not with every
//! edit: they go over the whole tree.

use std::ops::Range;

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
/// several matches of one node the first.
pub fn symbols(query: &Query, tree: &Tree, text: &[u8]) -> Vec<Symbol> {
    let names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), text);
    let mut symbols: Vec<Symbol> = Vec::new();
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
        symbols.push(Symbol {
            capture: whole.index,
            range: whole.node.byte_range(),
            name: name.node.byte_range(),
        });
        if symbols.len() == MOST {
            break;
        }
    }
    symbols.sort_by_key(|symbol| (symbol.range.start, std::cmp::Reverse(symbol.range.end)));
    symbols.dedup_by(|next, kept| next.range == kept.range);
    symbols
}

/// The pieces in other languages: a capture `injection.content` whose language is said by the text of a capture
/// `injection.language` or by `(#set! injection.language "sql")`. In the order of the text and apart: the first of several
/// that lie on each other.
pub fn pieces(query: &Query, tree: &Tree, text: &[u8]) -> Vec<Piece> {
    let names = query.capture_names();
    let is = |index: u32, wanted: &str| names.get(index as usize) == Some(&wanted);
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), text);
    let mut pieces: Vec<Piece> = Vec::new();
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
        pieces.extend(contents.map(|capture| Piece {
            range: capture.node.byte_range(),
            language: language.to_owned(),
        }));
        if pieces.len() >= MOST {
            break;
        }
    }
    pieces.retain(|piece| !piece.range.is_empty());
    pieces.sort_by_key(|piece| (piece.range.start, std::cmp::Reverse(piece.range.end)));
    pieces.dedup_by(|next, kept| next.range.start < kept.range.end);
    pieces
}
