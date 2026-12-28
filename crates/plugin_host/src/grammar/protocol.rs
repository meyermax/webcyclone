//! The messages between the host and the module of a grammar: the other half of
//! `plugin-sdk/grammar/src/protocol.rs`, where the format is described. The module is third-party code: what it
//! answers is checked here before anything else sees it, and an answer that is not by the format is an error of
//! the grammar, not a panic (REL-1).

use std::ops::Range;

/// The version of the messages this host speaks. It takes the modules of the version 1 too: they colour and fold, and have
/// no queries of the structure and of the pieces in other languages.
pub(crate) const PROTOCOL: u32 = 2;

const START: u32 = 1;
const PARSE: u32 = 2;
const LOOK: u32 = 3;

const STARTED: u32 = 1;
const INVALID_QUERY: u32 = 2;
const COLOURED: u32 = 3;
const FAILED: u32 = 4;
const LOOKED: u32 = 5;

/// An edit of a text, as tree-sitter takes it: byte offsets, rows from zero and columns in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrammarEdit {
    pub start_byte: usize,
    pub old_end_byte: usize,
    pub new_end_byte: usize,
    pub start: (usize, usize),
    pub old_end: (usize, usize),
    pub new_end: (usize, usize),
}

/// The queries of a grammar: the files its contribution names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Queries {
    pub highlights: String,
    pub folds: Option<String>,
    pub structure: Option<String>,
    pub injections: Option<String>,
}

impl Queries {
    /// Whether the module is asked to look at a text: one of the version 1 cannot.
    pub(crate) fn look(&self) -> bool {
        self.structure.is_some() || self.injections.is_some()
    }
}

/// Whether the host understands a module by the version it says. One of the version 1 colours and folds as before, and cannot
/// look.
pub(crate) fn speaks(version: u32, looks: bool) -> Result<(), String> {
    let least = if looks { 2 } else { 1 };
    if (least..=PROTOCOL).contains(&version) {
        return Ok(());
    }
    Err(match version < least {
        true => format!(
            "the module was built with an older SDK (version {version} of the protocol): the queries `structure` and \
             `injections` need version {least}. Build the module again with the SDK of this WebCyclone"
        ),
        false => format!(
            "the module speaks version {version} of the protocol of the grammars, this WebCyclone version {PROTOCOL}. \
             Build the module again with its SDK"
        ),
    })
}

pub(crate) fn start(queries: &Queries) -> Vec<u8> {
    let mut payload = Vec::with_capacity(queries.highlights.len() + 16);
    let option = |payload: &mut Vec<u8>, query: &Option<String>| match query {
        None => put(payload, 0),
        Some(query) => {
            put(payload, 1);
            put_bytes(payload, query.as_bytes());
        }
    };
    // A module of the version 1 reads the message as it knows it when there is nothing new in it.
    put(&mut payload, if queries.look() { PROTOCOL } else { 1 });
    put_bytes(&mut payload, queries.highlights.as_bytes());
    option(&mut payload, &queries.folds);
    if queries.look() {
        option(&mut payload, &queries.structure);
        option(&mut payload, &queries.injections);
    }
    message(START, payload)
}

pub(crate) fn look() -> Vec<u8> {
    message(LOOK, Vec::new())
}

pub(crate) fn parse(edits: &[GrammarEdit], text: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(text.len() + edits.len() * 36 + 8);
    put(&mut payload, number(edits.len()));
    for edit in edits {
        for value in [
            edit.start_byte,
            edit.old_end_byte,
            edit.new_end_byte,
            edit.start.0,
            edit.start.1,
            edit.old_end.0,
            edit.old_end.1,
            edit.new_end.0,
            edit.new_end.1,
        ] {
            put(&mut payload, number(value));
        }
    }
    put_bytes(&mut payload, text);
    message(PARSE, payload)
}

fn message(kind: u32, payload: Vec<u8>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(payload.len() + 8);
    put(&mut bytes, kind);
    put(&mut bytes, number(payload.len()));
    bytes.extend_from_slice(&payload);
    bytes
}

fn put(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn put_bytes(bytes: &mut Vec<u8>, value: &[u8]) {
    put(bytes, number(value.len()));
    bytes.extend_from_slice(value);
}

/// The host sends less than 4 GiB: the text has a limit far below it.
fn number(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// What the module answered.
#[derive(Debug, PartialEq)]
pub(crate) enum Answer {
    Started {
        protocol: u32,
        captures: Vec<String>,
    },
    InvalidQuery {
        /// 0: the highlights, 1: the folds, 2: the structure, 3: the pieces in other languages.
        query: u32,
        row: usize,
        column: usize,
        message: String,
    },
    Coloured(Coloured),
    Failed(String),
    Looked(Look),
}

/// What a text declares and what of it is written in other languages. `None`: the grammar has no query for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// In the order of the text, the wider first.
    pub symbols: Option<Vec<Symbol>>,
    /// In the order of the text and apart.
    pub pieces: Option<Vec<Piece>>,
}

/// A declaration: the capture that says what it is (`definition.function`), all of it, its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub kind: String,
    pub range: Range<usize>,
    pub name: Range<usize>,
}

/// A piece of a text in another language, by the name the grammar gives it: `sql`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub range: Range<usize>,
    pub language: String,
}

/// The colours of a text as the module gives them, checked: regions in order and apart inside the text, runs
/// in order and apart inside the regions, lists of captures the query has.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Coloured {
    pub regions: Vec<Range<usize>>,
    pub lists: Vec<Vec<u32>>,
    pub runs: Vec<(usize, usize, u32)>,
    pub folds: Option<Vec<(usize, usize)>>,
}

/// Reads one whole answer: `bytes` is everything the module wrote since the request.
pub(crate) fn answer(bytes: &[u8], captures: usize, text: usize) -> Result<Answer, String> {
    let mut reader = Reader(bytes);
    let kind = reader.u32()?;
    let length = reader.u32()? as usize;
    if reader.0.len() != length {
        return Err(format!(
            "an answer of {length} bytes with {} bytes after its header",
            reader.0.len()
        ));
    }
    let answer = match kind {
        STARTED => {
            let protocol = reader.u32()?;
            let count = reader.count(4)?;
            let mut names = Vec::with_capacity(count);
            for _ in 0..count {
                let name = reader.bytes()?;
                let name = String::from_utf8(name.to_vec())
                    .map_err(|_| "a name of a capture that is not UTF-8".to_owned())?;
                names.push(name);
            }
            Answer::Started {
                protocol,
                captures: names,
            }
        }
        INVALID_QUERY => Answer::InvalidQuery {
            query: reader.u32()?,
            row: reader.u32()? as usize,
            column: reader.u32()? as usize,
            message: {
                // The offset: the row and the column say the same.
                reader.u32()?;
                String::from_utf8_lossy(reader.bytes()?).into_owned()
            },
        },
        COLOURED => Answer::Coloured(coloured(&mut reader, captures, text)?),
        FAILED => Answer::Failed(String::from_utf8_lossy(reader.bytes()?).into_owned()),
        LOOKED => Answer::Looked(looked(&mut reader, text)?),
        other => return Err(format!("an answer of an unknown kind {other}")),
    };
    if !reader.0.is_empty() {
        return Err(format!("{} bytes after the answer", reader.0.len()));
    }
    Ok(answer)
}

fn coloured(reader: &mut Reader<'_>, captures: usize, text: usize) -> Result<Coloured, String> {
    let mut coloured = Coloured::default();
    let mut end = 0;
    for _ in 0..reader.count(8)? {
        let region = reader.u32()? as usize..reader.u32()? as usize;
        if region.start < end || region.end < region.start || region.end > text {
            return Err(format!(
                "a region {region:?} out of order or outside the text"
            ));
        }
        end = region.end;
        coloured.regions.push(region);
    }
    for _ in 0..reader.count(4)? {
        let count = reader.count(4)?;
        if count == 0 {
            return Err("an empty list of captures".to_owned());
        }
        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            let capture = reader.u32()?;
            if capture as usize >= captures {
                return Err(format!("a capture {capture} the query does not have"));
            }
            list.push(capture);
        }
        coloured.lists.push(list);
    }
    let mut regions = coloured.regions.iter().peekable();
    let mut end = 0;
    for _ in 0..reader.count(12)? {
        let (start, stop, list) = (
            reader.u32()? as usize,
            reader.u32()? as usize,
            reader.u32()?,
        );
        while regions.peek().is_some_and(|region| region.end < stop) {
            regions.next();
        }
        let inside = regions.peek().is_some_and(|region| region.start <= start);
        if start < end || stop <= start || !inside || list as usize >= coloured.lists.len() {
            return Err(format!(
                "a run {start}..{stop} out of order, outside its region or of no list"
            ));
        }
        end = stop;
        coloured.runs.push((start, stop, list));
    }
    coloured.folds = match reader.u32()? {
        0 => None,
        1 => {
            let count = reader.count(8)?;
            let mut folds = Vec::with_capacity(count);
            for _ in 0..count {
                let fold = (reader.u32()? as usize, reader.u32()? as usize);
                if fold.1 < fold.0 {
                    return Err(format!("a fold {fold:?} that ends before it starts"));
                }
                folds.push(fold);
            }
            Some(folds)
        }
        other => return Err(format!("folds marked {other}")),
    };
    Ok(coloured)
}

fn looked(reader: &mut Reader<'_>, text: usize) -> Result<Look, String> {
    let inside =
        |range: Range<usize>, what: &str| match range.start <= range.end && range.end <= text {
            true => Ok(range),
            false => Err(format!("{what} {range:?} outside the text")),
        };
    let mut look = Look::default();
    if reader.is_there()? {
        let count = reader.count(20)?;
        let mut symbols: Vec<Symbol> = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = String::from_utf8_lossy(reader.bytes()?).into_owned();
            let range = inside(reader.range()?, "a declaration")?;
            let name = inside(reader.range()?, "the name of a declaration")?;
            if symbols
                .last()
                .is_some_and(|last| range.start < last.range.start)
            {
                return Err(format!("a declaration {range:?} out of order"));
            }
            symbols.push(Symbol { kind, range, name });
        }
        look.symbols = Some(symbols);
    }
    if reader.is_there()? {
        let count = reader.count(12)?;
        let mut pieces: Vec<Piece> = Vec::with_capacity(count);
        for _ in 0..count {
            let range = inside(reader.range()?, "a piece")?;
            let language = String::from_utf8_lossy(reader.bytes()?).into_owned();
            if pieces
                .last()
                .is_some_and(|last| range.start < last.range.end)
            {
                return Err(format!("a piece {range:?} out of order"));
            }
            pieces.push(Piece { range, language });
        }
        look.pieces = Some(pieces);
    }
    Ok(look)
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    /// Whether an optional part follows.
    fn is_there(&mut self) -> Result<bool, String> {
        match self.u32()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(format!("an optional part marked {other}")),
        }
    }

    fn range(&mut self) -> Result<Range<usize>, String> {
        Ok(self.u32()? as usize..self.u32()? as usize)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let Some((head, rest)) = self.0.split_first_chunk::<4>() else {
            return Err("an answer cut short".to_owned());
        };
        self.0 = rest;
        Ok(u32::from_le_bytes(*head))
    }

    /// A count of items of at least `size` bytes each: no more than the bytes that are left can hold.
    fn count(&mut self, size: usize) -> Result<usize, String> {
        let count = self.u32()? as usize;
        if count.saturating_mul(size) > self.0.len() {
            return Err(format!("{count} items in {} bytes", self.0.len()));
        }
        Ok(count)
    }

    fn bytes(&mut self) -> Result<&[u8], String> {
        let length = self.u32()? as usize;
        if length > self.0.len() {
            return Err("an answer cut short".to_owned());
        }
        let (head, rest) = self.0.split_at(length);
        self.0 = rest;
        Ok(head)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coloured(payload: Vec<u32>) -> Vec<u8> {
        let mut bytes = Vec::new();
        put(&mut bytes, COLOURED);
        put(&mut bytes, number(payload.len() * 4));
        for value in payload {
            put(&mut bytes, value);
        }
        bytes
    }

    /// PL-11: a module that an older SDK built colours and folds as before: it is spoken to in its own version, and only the
    /// new queries ask for another one.
    #[test]
    fn pl11_a_module_of_the_version_1_works_without_the_new_queries() {
        let mut queries = Queries {
            highlights: "(a) @b".into(),
            folds: Some("(a) @fold".into()),
            structure: None,
            injections: None,
        };
        // After the kind and the length of the message.
        let version = |queries: &Queries| start(queries)[8..12].to_vec();
        assert_eq!(version(&queries), 1_u32.to_le_bytes());
        assert!(speaks(1, queries.look()).is_ok());
        assert!(speaks(PROTOCOL, queries.look()).is_ok());
        assert!(speaks(PROTOCOL + 1, queries.look()).is_err());
        queries.structure = Some("(a) @definition".into());
        assert_eq!(version(&queries), PROTOCOL.to_le_bytes());
        let refused = speaks(1, queries.look()).expect_err("it cannot look");
        assert!(refused.contains("Build the module again"), "{refused}");
        assert!(speaks(PROTOCOL, queries.look()).is_ok());
    }

    /// REL-1: what a module of a grammar answers is checked; a broken answer is an error, never a panic.
    #[test]
    fn rel1_a_broken_answer_is_an_error() {
        // regions: 0..10; lists: [0]; runs: 2..4 of list 0; no folds
        let good = vec![1, 0, 10, 1, 1, 0, 1, 2, 4, 0, 0];
        let parsed = answer(&coloured(good.clone()), 1, 10).unwrap();
        let Answer::Coloured(colours) = parsed else {
            panic!("{parsed:?}")
        };
        assert_eq!(colours.runs, [(2, 4, 0)]);

        let broken = |change: &dyn Fn(&mut Vec<u32>)| {
            let mut payload = good.clone();
            change(&mut payload);
            super::answer(&coloured(payload), 1, 10)
        };
        assert!(broken(&|p| p[2] = 11).is_err(), "a region outside the text");
        assert!(
            broken(&|p| p[5] = 3).is_err(),
            "a capture the query does not have"
        );
        assert!(broken(&|p| p[9] = 1).is_err(), "a list that is not there");
        assert!(broken(&|p| p[8] = 11).is_err(), "a run outside its region");
        assert!(
            broken(&|p| p[0] = 1_000_000).is_err(),
            "more regions than bytes"
        );
        assert!(broken(&|p| p[10] = 7).is_err(), "folds marked 7");
        assert!(broken(&|p| p.truncate(5)).is_err(), "cut short");
        assert!(answer(&[1, 2, 3], 1, 10).is_err());
        let mut longer = coloured(good.clone());
        longer.push(0);
        assert!(answer(&longer, 1, 10).is_err(), "bytes after the answer");
    }
}
