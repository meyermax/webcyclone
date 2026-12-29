//! The guest of a grammar of a third-party plugin (PL-11, SEC-1, AR-5, docs/decisions/0080).
//!
//! A grammar of tree-sitter is code: the parser and the scanner of its author, in C. It runs only inside WASM:
//! the author builds one module of `wasm32-wasip1` from the grammar, the runtime of tree-sitter and this guest
//! with `plugin-sdk/build-grammar.sh`, the host of plugins runs it with its limits of time, memory and stack,
//! and the editor gets the colours as data.
//!
//! The module is a WASI command that serves the host until stdin ends: a request comes on stdin, its answer
//! goes to stdout ([`protocol`]). The host gives the five functions of WASI that this needs and nothing else:
//! no files, no clock, no network. The queries are the files of the plugin, sent by the host; they are
//! compiled here, so their regular expressions run in WASM too. The predicates of the queries (`#match?`,
//! `#eq?`, `#any-of?` and their negations) are the ones of the Rust binding of tree-sitter: its C API does not
//! check them.
//!
//! The module of a grammar has one line of its own, the call of [`serve`] with the language of the grammar:
//!
//! ```ignore
//! fn main() -> std::process::ExitCode {
//!     webcyclone_grammar_guest::serve(grammar::LANGUAGE.into())
//! }
//! ```

mod colours;
mod looks;
pub mod protocol;

use std::{
    io::{self, Write as _},
    ops::Range,
    process::ExitCode,
};

use tree_sitter::{InputEdit, Language, Parser, Point, Query, Tree};

use colours::Colours;
use protocol::{Edit, Queries, Request, Writer};

/// Answers the host until it closes stdin.
pub fn serve(language: Language) -> ExitCode {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut grammar = Grammar::new(language);
    loop {
        let request = match protocol::read_request(&mut input) {
            Ok(Some(request)) => request,
            Ok(None) => return ExitCode::SUCCESS,
            Err(error) => {
                let _ = writeln!(io::stderr(), "the request: {error}");
                return ExitCode::FAILURE;
            }
        };
        let (kind, payload) = grammar.answer(request);
        if protocol::write_answer(&mut output, kind, &payload).is_err() {
            return ExitCode::FAILURE;
        }
    }
}

/// The grammar with its queries and the tree of the last text.
struct Grammar {
    language: Language,
    parser: Option<Parser>,
    highlights: Option<Query>,
    folds: Option<Query>,
    structure: Option<Query>,
    injections: Option<Query>,
    tree: Option<Tree>,
    /// The text of the tree, while a query looks at it after the parse.
    text: Vec<u8>,
}

impl Grammar {
    fn new(language: Language) -> Self {
        Self {
            language,
            parser: None,
            highlights: None,
            folds: None,
            structure: None,
            injections: None,
            tree: None,
            text: Vec::new(),
        }
    }

    fn answer(&mut self, request: Request) -> (u32, Vec<u8>) {
        match request {
            Request::Start {
                protocol: _,
                queries,
            } => self.start(&queries),
            Request::Parse { edits, text } => {
                let answer = self.parse(&edits, &text);
                if self.structure.is_some() || self.injections.is_some() {
                    self.text = text;
                }
                answer
            }
            Request::Look => self.look(),
        }
    }

    /// The parser and the queries. The answer names the captures, in the order of their indices.
    fn start(&mut self, queries: &Queries) -> (u32, Vec<u8>) {
        let mut parser = Parser::new();
        if let Err(error) = parser.set_language(&self.language) {
            return failed(&format!("the language of the grammar: {error}"));
        }
        let highlights = match Query::new(&self.language, &queries.highlights) {
            Ok(query) => query,
            Err(error) => return invalid_query(0, &error),
        };
        let others = [&queries.folds, &queries.structure, &queries.injections];
        let mut read: [Option<Query>; 3] = [None, None, None];
        for (at, query) in others.into_iter().enumerate() {
            read[at] = match query
                .as_ref()
                .map(|query| Query::new(&self.language, query))
            {
                None => None,
                Some(Ok(query)) => Some(query),
                Some(Err(error)) => return invalid_query(at as u32 + 1, &error),
            };
        }
        let mut writer = Writer::default();
        writer.u32(protocol::PROTOCOL);
        writer.number(highlights.capture_names().len());
        for name in highlights.capture_names() {
            writer.bytes(name.as_bytes());
        }
        self.parser = Some(parser);
        self.highlights = Some(highlights);
        [self.folds, self.structure, self.injections] = read;
        self.tree = None;
        self.text = Vec::new();
        (protocol::STARTED, writer.0)
    }

    /// The text after the edits: parsed with the tree of the text before them, coloured where its structure
    /// or its text changed. Without edits the text is a new one, coloured whole.
    fn parse(&mut self, edits: &[Edit], text: &[u8]) -> (u32, Vec<u8>) {
        let (Some(parser), Some(highlights)) = (&mut self.parser, &self.highlights) else {
            return failed("a text before the queries");
        };
        let mut old = match edits.is_empty() {
            true => None,
            false => self.tree.take(),
        };
        let mut edited = Vec::new();
        if let Some(old) = &mut old {
            for edit in edits {
                let edit = input_edit(edit);
                old.edit(&edit);
                edited = moved(edited, &edit);
                edited.push(edit.start_byte..edit.new_end_byte);
            }
        }
        let Some(tree) = parser.parse(text, old.as_ref()) else {
            return failed("the parser gave no tree");
        };
        let regions = match &old {
            None => std::iter::once(0..text.len()).collect(),
            Some(old) => {
                let changed = old
                    .changed_ranges(&tree)
                    .map(|range| range.start_byte..range.end_byte);
                lines(changed.chain(edited).collect(), text)
            }
        };
        let colours = Colours::of(highlights, &tree, text, regions);
        let folds = self
            .folds
            .as_ref()
            .map(|query| colours::folds(query, &tree, text, &colours.regions));
        self.tree = Some(tree);

        let mut writer = Writer::default();
        writer.number(colours.regions.len());
        for region in &colours.regions {
            writer.number(region.start);
            writer.number(region.end);
        }
        writer.number(colours.lists.len());
        for list in &colours.lists {
            writer.number(list.len());
            for capture in list {
                writer.u32(*capture);
            }
        }
        writer.number(colours.runs.len());
        for (start, end, list) in &colours.runs {
            writer.number(*start);
            writer.number(*end);
            writer.u32(*list);
        }
        match folds {
            None => writer.u32(0),
            Some(folds) => {
                writer.u32(1);
                writer.number(folds.len());
                for (start, end) in folds {
                    writer.number(start);
                    writer.number(end);
                }
            }
        }
        (protocol::COLOURED, writer.0)
    }

    /// What the text of the last parse declares, and its pieces in other languages.
    fn look(&self) -> (u32, Vec<u8>) {
        let Some(tree) = &self.tree else {
            return failed("a look before a text");
        };
        let mut writer = Writer::default();
        match &self.structure {
            None => writer.u32(0),
            Some(query) => {
                let symbols = looks::symbols(query, tree, &self.text);
                writer.u32(1);
                writer.number(symbols.len());
                for symbol in symbols {
                    let names = query.capture_names();
                    let kind = names.get(symbol.capture as usize).copied();
                    writer.bytes(kind.unwrap_or_default().as_bytes());
                    for range in [symbol.range, symbol.name] {
                        writer.number(range.start);
                        writer.number(range.end);
                    }
                }
            }
        }
        match &self.injections {
            None => writer.u32(0),
            Some(query) => {
                let pieces = looks::pieces(query, tree, &self.text);
                writer.u32(1);
                writer.number(pieces.len());
                for piece in pieces {
                    writer.number(piece.range.start);
                    writer.number(piece.range.end);
                    writer.bytes(piece.language.as_bytes());
                }
            }
        }
        (protocol::LOOKED, writer.0)
    }
}

fn input_edit(edit: &Edit) -> InputEdit {
    let point = |(row, column): (u32, u32)| Point::new(row as usize, column as usize);
    InputEdit {
        start_byte: edit.start_byte as usize,
        old_end_byte: edit.old_end_byte as usize,
        new_end_byte: edit.new_end_byte as usize,
        start_position: point(edit.start),
        old_end_position: point(edit.old_end),
        new_end_position: point(edit.new_end),
    }
}

/// Ranges of the text before an edit, in the text after it.
fn moved(ranges: Vec<Range<usize>>, edit: &InputEdit) -> Vec<Range<usize>> {
    let at = |offset: usize, is_end: bool| {
        if offset < edit.start_byte {
            offset
        } else if offset >= edit.old_end_byte {
            offset - edit.old_end_byte + edit.new_end_byte
        } else if is_end {
            edit.new_end_byte
        } else {
            edit.start_byte
        }
    };
    let ranges = ranges.into_iter();
    ranges
        .map(|range| at(range.start, false)..at(range.end, true))
        .collect()
}

/// The ranges grown to whole lines, in order and apart.
fn lines(mut ranges: Vec<Range<usize>>, text: &[u8]) -> Vec<Range<usize>> {
    for range in &mut ranges {
        let end = range.end.min(text.len());
        let start = range.start.min(end);
        let line_start = text[..start].iter().rposition(|&byte| byte == b'\n');
        let line_end = text[end..].iter().position(|&byte| byte == b'\n');
        *range = line_start.map_or(0, |at| at + 1)..line_end.map_or(text.len(), |at| end + at + 1);
    }
    ranges.sort_by_key(|range| range.start);
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

fn invalid_query(which: u32, error: &tree_sitter::QueryError) -> (u32, Vec<u8>) {
    let mut writer = Writer::default();
    writer.u32(which);
    writer.number(error.row);
    writer.number(error.column);
    writer.number(error.offset);
    writer.bytes(format!("{:?}: {}", error.kind, error.message).as_bytes());
    (protocol::INVALID_QUERY, writer.0)
}

fn failed(message: &str) -> (u32, Vec<u8>) {
    let mut writer = Writer::default();
    writer.bytes(message.as_bytes());
    (protocol::FAILED, writer.0)
}

#[cfg(test)]
mod tests;
