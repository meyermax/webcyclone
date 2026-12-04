//! The answer on stdout: fields of bytes, each `<decimal length>:<bytes>,` (a netstring), so a message or a
//! specifier can hold any character. The host reads it in `crates/plugin_typescript/src/answer.rs`; a
//! change here is a change there.
//!
//! ```text
//! answer    = "webcyclone-typescript/1" ( converted | problems )
//! converted = "converted" javascript count { kind start end specifier }
//! problems  = "problems" count { code start end message expected fix } omitted
//! ```
//!
//! `count`, `start`, `end` and `omitted` are decimal numbers; `start` and `end` are byte offsets of the
//! source. `kind` is `static`, `type` or `dynamic`. `omitted` is the number of problems past the first
//! [`MAX_PROBLEMS`].

use crate::convert::{Converted, Problem};

pub const PROTOCOL: &str = "webcyclone-typescript/1";

/// The problems of one file that the answer carries: enough to fix a file, and an answer that a file of
/// a hundred thousand errors cannot blow up.
pub const MAX_PROBLEMS: usize = 100;

struct Writer(Vec<u8>);

impl Writer {
    fn new(capacity: usize) -> Self {
        let mut writer = Self(Vec::with_capacity(capacity));
        writer.field(PROTOCOL.as_bytes());
        writer
    }

    fn field(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes.len().to_string().as_bytes());
        self.0.push(b':');
        self.0.extend_from_slice(bytes);
        self.0.push(b',');
    }

    fn text(&mut self, text: &str) {
        self.field(text.as_bytes());
    }

    fn number(&mut self, number: impl ToString) {
        self.text(&number.to_string());
    }
}

pub fn converted(converted: &Converted) -> Vec<u8> {
    let mut writer = Writer::new(converted.javascript.len() + 64 * converted.imports.len() + 64);
    writer.text("converted");
    writer.text(&converted.javascript);
    writer.number(converted.imports.len());
    for import in &converted.imports {
        writer.text(import.kind.as_str());
        writer.number(import.start);
        writer.number(import.end);
        writer.text(&import.specifier);
    }
    writer.0
}

pub fn problems(problems: &[Problem]) -> Vec<u8> {
    let shown = &problems[..problems.len().min(MAX_PROBLEMS)];
    let mut writer = Writer::new(256 * shown.len() + 64);
    writer.text("problems");
    writer.number(shown.len());
    for problem in shown {
        writer.text(problem.code);
        writer.number(problem.start);
        writer.number(problem.end);
        writer.text(&problem.message);
        writer.text(&problem.expected);
        writer.text(&problem.fix);
    }
    writer.number(problems.len() - shown.len());
    writer.0
}

#[cfg(test)]
mod tests {
    use crate::convert::convert;

    #[test]
    fn pl1_the_answer_is_fields_with_their_lengths() {
        let answer = convert("import a from 'ё';\nlet b: 1 = a;".as_bytes());
        assert_eq!(
            String::from_utf8(answer).expect("UTF-8"),
            "23:webcyclone-typescript/1,9:converted,33:import a from 'ё';\nlet b    = a;,1:1,6:static,2:14,2:18,2:ё,"
        );
    }

    #[test]
    fn pl1_problems_past_the_limit_are_counted() {
        let source = "enum A {}\n".repeat(105);
        let answer = String::from_utf8(convert(source.as_bytes())).expect("UTF-8");
        assert!(
            answer.starts_with(
                "23:webcyclone-typescript/1,8:problems,3:100,25:plugin.unsupported-syntax,1:0,1:9,"
            ),
            "{answer}"
        );
        assert!(answer.ends_with(",1:5,"), "{answer}");
    }
}
