//! The answer of the guest on its stdout (`guest/src/output.rs` writes it): fields `<length>:<bytes>,`.
//!
//! The guest is ours, but it runs on hostile input: an answer that does not follow the format is a
//! failure of the converter, never a panic of the host.

/// A specifier of an import as the guest found it, with byte offsets of its string literal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Import {
    pub kind: ImportKind,
    pub start: usize,
    pub end: usize,
    pub specifier: String,
}

/// How a file imports another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImportKind {
    /// `import … from`, `import "…"`, `export … from`: the module is loaded.
    Static,
    /// `import type`, `export type … from`: erased, nothing is loaded.
    Type,
    /// `import("…")` with a string: loaded when the code runs.
    Dynamic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GuestProblem {
    pub code: String,
    pub start: usize,
    pub end: usize,
    pub message: String,
    pub expected: String,
    pub fix: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Converted {
        javascript: String,
        imports: Vec<Import>,
    },
    Problems {
        problems: Vec<GuestProblem>,
        omitted: usize,
    },
}

pub(crate) const PROTOCOL: &str = "webcyclone-typescript/1";

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn field(&mut self) -> Result<&'a [u8], String> {
        let colon = self
            .bytes
            .iter()
            .take(20)
            .position(|byte| *byte == b':')
            .ok_or("a field without its length")?;
        let length: usize = std::str::from_utf8(&self.bytes[..colon])
            .ok()
            .and_then(|length| length.parse().ok())
            .ok_or("a field with a length that is not a number")?;
        let start = colon + 1;
        let end = start
            .checked_add(length)
            .ok_or("a field longer than the answer")?;
        if self.bytes.get(end) != Some(&b',') {
            return Err("a field longer than the answer or without its `,`".to_owned());
        }
        let field = &self.bytes[start..end];
        self.bytes = &self.bytes[end + 1..];
        Ok(field)
    }

    fn text(&mut self) -> Result<String, String> {
        let field = self.field()?;
        String::from_utf8(field.to_vec()).map_err(|_| "a field that is not UTF-8".to_owned())
    }

    fn number(&mut self) -> Result<usize, String> {
        let text = self.text()?;
        text.parse()
            .map_err(|_| format!("`{text}` is not a number"))
    }

    /// A count of records, each at least `record` bytes long: no count can make the host reserve more
    /// than the answer holds.
    fn count(&mut self, record: usize) -> Result<usize, String> {
        let count = self.number()?;
        if count.saturating_mul(record) > self.bytes.len() {
            return Err(format!("{count} records in {} bytes", self.bytes.len()));
        }
        Ok(count)
    }
}

/// The answer, or what is wrong with it.
pub(crate) fn read(bytes: &[u8]) -> Result<Answer, String> {
    let mut reader = Reader { bytes };
    if reader.field()? != PROTOCOL.as_bytes() {
        return Err(format!("the answer does not start with `{PROTOCOL}`"));
    }
    let answer = match reader.text()?.as_str() {
        "converted" => {
            let javascript = reader.text()?;
            // Four fields of at least three bytes each.
            let count = reader.count(12)?;
            let mut imports = Vec::with_capacity(count);
            for _ in 0..count {
                let kind = match reader.text()?.as_str() {
                    "static" => ImportKind::Static,
                    "type" => ImportKind::Type,
                    "dynamic" => ImportKind::Dynamic,
                    other => return Err(format!("an import of the kind `{other}`")),
                };
                imports.push(Import {
                    kind,
                    start: reader.number()?,
                    end: reader.number()?,
                    specifier: reader.text()?,
                });
            }
            Answer::Converted {
                javascript,
                imports,
            }
        }
        "problems" => {
            let count = reader.count(18)?;
            let mut problems = Vec::with_capacity(count);
            for _ in 0..count {
                problems.push(GuestProblem {
                    code: reader.text()?,
                    start: reader.number()?,
                    end: reader.number()?,
                    message: reader.text()?,
                    expected: reader.text()?,
                    fix: reader.text()?,
                });
            }
            Answer::Problems {
                problems,
                omitted: reader.number()?,
            }
        }
        other => return Err(format!("an answer of the kind `{other}`")),
    };
    if !reader.bytes.is_empty() {
        return Err(format!("{} bytes after the answer", reader.bytes.len()));
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl16_the_answer_of_the_guest_is_read() {
        let bytes = "23:webcyclone-typescript/1,9:converted,33:import a from 'ё';\nlet b    = a;,1:1,6:static,2:14,2:18,2:ё,";
        assert_eq!(
            read(bytes.as_bytes()),
            Ok(Answer::Converted {
                javascript: "import a from 'ё';\nlet b    = a;".to_owned(),
                imports: vec![Import {
                    kind: ImportKind::Static,
                    start: 14,
                    end: 18,
                    specifier: "ё".to_owned()
                }],
            })
        );
    }

    #[test]
    fn pl16_a_broken_answer_is_an_error_not_a_panic() {
        let good = "23:webcyclone-typescript/1,8:problems,1:1,17:typescript.syntax,1:0,1:1,1:m,1:e,1:f,1:0,";
        assert!(read(good.as_bytes()).is_ok());
        for cut in 0..good.len() {
            assert!(read(&good.as_bytes()[..cut]).is_err(), "{cut}");
        }
        for bad in [
            "23:webcyclone-typescript/2,",
            "23:webcyclone-typescript/1,8:problems,20:99999999999999999999,",
            "23:webcyclone-typescript/1,9:converted,1:x,1:1,4:what,1:0,1:0,1:x,",
            "99999999999999999999999:x,",
            // A count the answer cannot hold: no reservation of terabytes.
            "23:webcyclone-typescript/1,8:problems,13:1000000000000,",
            "23:webcyclone-typescript/1,9:converted,1:x,1:0,junk",
        ] {
            assert!(read(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
