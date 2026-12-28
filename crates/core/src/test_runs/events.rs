//! What the reporters say of a run (R14, docs/decisions/0204): an object of JSON a line (`reporters/said.cjs`).

use std::path::PathBuf;

use serde_json::Value;

/// How a test, a suite or a file goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Running,
    Passed,
    Failed,
    Skipped,
    /// A test that is yet to be written.
    Todo,
    /// The run was over before the test was.
    Stopped,
}

impl State {
    fn by_word(word: &str) -> Option<Self> {
        Some(match word {
            "running" => Self::Running,
            "passed" => Self::Passed,
            "failed" => Self::Failed,
            "skipped" => Self::Skipped,
            "todo" => Self::Todo,
            _ => return None,
        })
    }

    /// Whether nothing was run: the person left it out, or it is not written.
    pub fn is_ignored(self) -> bool {
        matches!(self, Self::Skipped | Self::Todo)
    }
}

/// Why something failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub stack: String,
    /// What the test wanted and what it got, when it compared two values.
    pub values: Option<Values>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Values {
    pub expected: String,
    pub actual: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    File,
    Suite,
    Test,
    /// The whole run: it is over.
    End,
}

/// A file that a test leaves behind (R24): a trace of Playwright, a picture of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub path: PathBuf,
}

impl Attachment {
    /// Whether it is a trace, which only Playwright shows.
    pub fn is_trace(&self) -> bool {
        self.name == "trace" && self.path.extension().is_some_and(|it| it == "zip")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub about: About,
    pub file: PathBuf,
    /// From the outermost suite down to the test.
    pub names: Vec<String>,
    pub state: State,
    pub milliseconds: Option<f64>,
    /// From one.
    pub line: Option<u32>,
    pub failures: Vec<Failure>,
    pub output: String,
    pub attachments: Vec<Attachment>,
    /// So many snapshots are not what the test made.
    pub snapshots: u32,
    /// The test is tried again, after it failed.
    pub is_again: bool,
}

/// A line of the events; `None`: it is not one of them.
pub fn read(line: &str) -> Option<Event> {
    let value: Value = serde_json::from_str(line).ok()?;
    let text = |of: &Value, name: &str| {
        let text = of.get(name).and_then(Value::as_str);
        text.map(without_escapes)
    };
    let about = match value.get("is")?.as_str()? {
        "file" => About::File,
        "suite" => About::Suite,
        "test" => About::Test,
        "end" => About::End,
        _ => return None,
    };
    let state = value.get("state").and_then(Value::as_str);
    let state = match about {
        About::End => State::Stopped,
        _ => State::by_word(state?)?,
    };
    let list = |name: &str| value.get(name).and_then(Value::as_array).cloned();
    let names = list("names").unwrap_or_default();
    let names = names.iter().filter_map(Value::as_str).map(str::to_owned);
    let failures = list("failures").unwrap_or_default();
    let failures = failures.iter().map(|failure| Failure {
        message: text(failure, "message").unwrap_or_default(),
        stack: text(failure, "stack").unwrap_or_default(),
        values: text(failure, "expected")
            .zip(text(failure, "actual"))
            .map(|(expected, actual)| Values { expected, actual }),
    });
    let attachments = list("attachments").unwrap_or_default();
    let attachments = attachments.iter().filter_map(|attachment| {
        Some(Attachment {
            name: text(attachment, "name")?,
            path: attachment.get("path")?.as_str()?.into(),
        })
    });
    let number = |name: &str| {
        let number = value.get(name).and_then(Value::as_u64);
        number.and_then(|number| u32::try_from(number).ok())
    };
    Some(Event {
        about,
        file: PathBuf::from(value.get("file").and_then(Value::as_str).unwrap_or("")),
        names: names.collect(),
        state,
        milliseconds: value.get("ms").and_then(Value::as_f64),
        line: number("line").filter(|line| *line > 0),
        failures: failures.collect(),
        output: text(&value, "output").unwrap_or_default(),
        attachments: attachments.collect(),
        snapshots: number("snapshots").unwrap_or(0),
        is_again: value.get("again").and_then(Value::as_bool) == Some(true),
    })
}

/// A text of a program without what it tells a terminal: the colors and the moves of the cursor.
pub fn without_escapes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{1b}' => match letters.next() {
                // `ESC [ … letter`.
                Some('[') => {
                    letters.find(|letter| ('@'..='~').contains(letter));
                }
                // `ESC ] … BEL`, or up to `ESC \`.
                Some(']') => {
                    while let Some(letter) = letters.next() {
                        if letter == '\u{7}' {
                            break;
                        }
                        if letter == '\u{1b}' {
                            letters.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            // The line is written over: what stands is the last one.
            '\r' if letters.peek() == Some(&'\n') => {}
            '\r' => {
                let line = plain.rfind('\n').map_or(0, |at| at + 1);
                plain.truncate(line);
            }
            '\n' | '\t' => plain.push(letter),
            letter if letter.is_control() => {}
            letter => plain.push(letter),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-73, RN-76: a line of the reporter with the values that were compared; what is no event is passed over.
    #[test]
    fn r14_rn73_a_line_of_the_reporter() {
        let line = r#"{"is":"test","file":"/p/a.test.ts","names":["Shop","adds"],"state":"failed","ms":1.5,
            "line":7,"failures":[{"message":"\u001b[31mno\u001b[39m","stack":"Error: no\n    at a.ts:7:1",
            "expected":"1","actual":"2"},{"message":"other"}],"snapshots":2}"#;
        let event = read(line).unwrap();
        assert_eq!((event.about, event.state), (About::Test, State::Failed));
        assert_eq!(event.names, ["Shop", "adds"]);
        assert_eq!((event.milliseconds, event.line), (Some(1.5), Some(7)));
        assert_eq!(event.failures[0].message, "no");
        let values = event.failures[0].values.clone().unwrap();
        assert_eq!(
            (values.expected.as_str(), values.actual.as_str()),
            ("1", "2")
        );
        assert_eq!(event.failures[1].values, None);
        assert_eq!((event.snapshots, event.is_again), (2, false));
        assert_eq!(read(r#"{"is":"end"}"#).unwrap().about, About::End);
        // The lines are from one: a test of nowhere says zero.
        let nowhere =
            r#"{"is":"test","file":"/p/a.test.ts","names":["adds"],"state":"passed","line":0}"#;
        assert_eq!(read(nowhere).unwrap().line, None);
        for line in [
            "",
            "{",
            "[]",
            r#"{"is":"test"}"#,
            r#"{"is":"x","state":"passed"}"#,
        ] {
            assert_eq!(read(line), None, "{line}");
        }
    }

    /// SEC-5: a program tells the window nothing with its colors, its links and its moves of the cursor.
    #[test]
    fn r14_sec5_the_output_without_its_escapes() {
        let plain = |text: &str| without_escapes(text);
        assert_eq!(
            plain("\u{1b}[1;32m✓\u{1b}[0m done\r\n\tx\u{8}"),
            "✓ done\n\tx"
        );
        assert_eq!(
            plain("a\u{1b}]8;;http://x\u{7}link\u{1b}]8;;\u{1b}\\b"),
            "alinkb"
        );
        assert_eq!(plain("first\n1 of 9\r2 of 9"), "first\n2 of 9");
        assert_eq!(plain("\u{1b}["), "");
    }
    /// RN-71: the files that a test left behind are read by their names; only the archive of a trace is one.
    #[test]
    fn r24_rn71_the_files_of_a_test() {
        let line = r#"{"is":"test","file":"/a","names":["a"],"state":"failed","attachments":[{"name":"trace","path":"/r/trace.zip"},{"name":"video","path":"/r/v.webm"},{"name":"no path"}]}"#;
        let files = read(line).unwrap().attachments;
        let of: Vec<_> = files
            .iter()
            .map(|file| (file.name.as_str(), file.is_trace()))
            .collect();
        assert_eq!(of, [("trace", true), ("video", false)]);
        assert_eq!(files[0].path, PathBuf::from("/r/trace.zip"));
        let text = Attachment {
            name: "trace".into(),
            path: "/r/trace.txt".into(),
        };
        assert!(!text.is_trace());
    }
}
