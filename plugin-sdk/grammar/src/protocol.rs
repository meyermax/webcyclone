//! The messages between the host and the guest, on stdin and stdout. The host has the other half in
//! `crates/plugin_host/src/grammar/protocol.rs`: a change here is a change there, and [`PROTOCOL`] grows.
//!
//! ```text
//! message   = kind:u32 length:u32 payload        (little-endian; `length` bytes of payload)
//! bytes     = length:u32 byte*
//! list<T>   = count:u32 T*
//! option<T> = 0:u32 | 1:u32 T
//!
//! requests of the host
//!   1 start   protocol:u32 highlights:bytes folds:option<bytes> structure:option<bytes> injections:option<bytes>
//!   2 parse   edits:list<edit> text:bytes
//!       edit = start-byte old-end-byte new-end-byte start-row start-column old-end-row old-end-column
//!              new-end-row new-end-column (u32 each; rows from zero, columns in bytes)
//!   3 look    (nothing: about the text of the last `parse`)
//! answers of the guest
//!   1 started        protocol:u32 captures:list<bytes>
//!   2 invalid-query  query:u32 (0 highlights, 1 folds, 2 structure, 3 injections) row:u32 column:u32 offset:u32
//!                    message:bytes
//!   3 coloured       regions:list<start:u32 end:u32> lists:list<list<u32>> runs:list<start:u32 end:u32 list:u32>
//!                    folds:option<list<start-line:u32 end-line:u32>>   (the folds of the nodes in the regions)
//!   4 failed         message:bytes
//!   5 looked         symbols:option<list<kind:bytes start:u32 end:u32 name-start:u32 name-end:u32>>
//!                    pieces:option<list<start:u32 end:u32 language:bytes>>
//! ```
//!
//! The version 1 had no `structure`, no `injections` and no `look`. A host that has neither of the two queries sends the
//! `start` of the version 1, which this guest reads too, and never asks a guest of the version 1 to `look`.

use std::io::{self, Read, Write};

/// The version of the messages: the host refuses a module that speaks another one.
pub const PROTOCOL: u32 = 2;

pub const START: u32 = 1;
pub const PARSE: u32 = 2;
pub const LOOK: u32 = 3;

pub const STARTED: u32 = 1;
pub const INVALID_QUERY: u32 = 2;
pub const COLOURED: u32 = 3;
pub const FAILED: u32 = 4;
pub const LOOKED: u32 = 5;

/// What the host asks.
pub enum Request {
    Start { protocol: u32, queries: Queries },
    Parse { edits: Vec<Edit>, text: Vec<u8> },
    Look,
}

/// The queries of the plugin: the files its contribution names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queries {
    pub highlights: String,
    pub folds: Option<String>,
    pub structure: Option<String>,
    pub injections: Option<String>,
}

/// An edit of the text, as tree-sitter takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start_byte: u32,
    pub old_end_byte: u32,
    pub new_end_byte: u32,
    pub start: (u32, u32),
    pub old_end: (u32, u32),
    pub new_end: (u32, u32),
}

/// Reads the next request; `None` when the host closed stdin: the end.
pub fn read_request(input: &mut impl Read) -> io::Result<Option<Request>> {
    let mut header = [0u8; 8];
    let mut read = 0;
    while read < header.len() {
        let n = input.read(&mut header[read..])?;
        if n == 0 {
            return match read {
                0 => Ok(None),
                _ => Err(io::ErrorKind::UnexpectedEof.into()),
            };
        }
        read += n;
    }
    let kind = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    let mut payload = vec![0; length];
    input.read_exact(&mut payload)?;
    let mut reader = Reader(&payload);
    let request = match kind {
        START => {
            let protocol = reader.u32()?;
            let highlights = reader.text()?;
            let folds = reader.option()?;
            // The `start` of the version 1 ends here.
            let (structure, injections) = match reader.0.is_empty() {
                true => (None, None),
                false => (reader.option()?, reader.option()?),
            };
            Request::Start {
                protocol,
                queries: Queries {
                    highlights,
                    folds,
                    structure,
                    injections,
                },
            }
        }
        PARSE => {
            let count = reader.u32()? as usize;
            let mut edits = Vec::with_capacity(count.min(1024));
            for _ in 0..count {
                let mut number = || reader.u32();
                edits.push(Edit {
                    start_byte: number()?,
                    old_end_byte: number()?,
                    new_end_byte: number()?,
                    start: (number()?, number()?),
                    old_end: (number()?, number()?),
                    new_end: (number()?, number()?),
                });
            }
            let text = reader.bytes()?.to_vec();
            Request::Parse { edits, text }
        }
        LOOK => Request::Look,
        _ => return Err(invalid("an unknown request")),
    };
    Ok(Some(request))
}

/// An answer, written whole: the host takes it when the guest asks for the next request.
pub fn write_answer(output: &mut impl Write, kind: u32, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len()).map_err(|_| invalid("an answer over 4 GiB"))?;
    output.write_all(&kind.to_le_bytes())?;
    output.write_all(&length.to_le_bytes())?;
    output.write_all(payload)?;
    output.flush()
}

/// The payload of an answer.
#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    /// A count or an offset: the text is less than 4 GiB, the host sends no more.
    pub fn number(&mut self, value: usize) {
        self.u32(u32::try_from(value).unwrap_or(u32::MAX));
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.number(bytes.len());
        self.0.extend_from_slice(bytes);
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn u32(&mut self) -> io::Result<u32> {
        let Some((head, rest)) = self.0.split_first_chunk::<4>() else {
            return Err(invalid("a request cut short"));
        };
        self.0 = rest;
        Ok(u32::from_le_bytes(*head))
    }

    fn bytes(&mut self) -> io::Result<&[u8]> {
        let length = self.u32()? as usize;
        if length > self.0.len() {
            return Err(invalid("a request cut short"));
        }
        let (head, rest) = self.0.split_at(length);
        self.0 = rest;
        Ok(head)
    }

    fn option(&mut self) -> io::Result<Option<String>> {
        match self.u32()? {
            0 => Ok(None),
            _ => self.text().map(Some),
        }
    }

    fn text(&mut self) -> io::Result<String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| invalid("a query that is not UTF-8"))
    }
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}
