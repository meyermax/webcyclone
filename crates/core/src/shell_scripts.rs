//! What ShellCheck says of a script (L25, LG-072, RN-21, docs/decisions/0208): its answer `json1`, whose lines and columns
//! count from one, in characters.

use std::{cmp::Reverse, ops::Range};

use serde_json::Value;

/// How bad it is, by the names of ShellCheck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Info,
    Style,
}

/// Something ShellCheck found, by the bytes of the script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub range: Range<usize>,
    pub level: Level,
    /// `2086`; people write it with `SC` before it.
    pub code: u64,
    pub message: String,
    /// What mends it, in the order of the text; empty: ShellCheck does not know.
    pub fix: Vec<(Range<usize>, String)>,
}

/// The places of a script by the bytes of its lines.
struct Places<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Places<'a> {
    fn of(text: &'a str) -> Self {
        let feeds = text.match_indices('\n').map(|(at, _)| at + 1);
        Self {
            text,
            starts: std::iter::once(0).chain(feeds).collect(),
        }
    }

    fn at(&self, line: u64, column: u64) -> Option<usize> {
        let index = usize::try_from(line.checked_sub(1)?).ok()?;
        let start = *self.starts.get(index)?;
        let rest = &self.text[start..];
        let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
        let skipped = usize::try_from(column.checked_sub(1)?).ok()?;
        let place = line.char_indices().nth(skipped);
        Some(start + place.map_or(line.len(), |(at, _)| at))
    }

    /// The place that `line`, `column`, `endLine` and `endColumn` of a value name.
    fn range(&self, value: &Value) -> Option<Range<usize>> {
        let number = |name: &str| value.get(name)?.as_u64();
        let start = self.at(number("line")?, number("column")?)?;
        let end = self.at(number("endLine")?, number("endColumn")?)?;
        (start <= end).then_some(start..end)
    }
}

/// The comments of an answer about a script, in the order of the text; `None`: it is no such answer.
pub fn read(answer: &str, script: &str) -> Option<Vec<Comment>> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let places = Places::of(script);
    let comments = answer.get("comments")?.as_array()?.iter();
    let comments = comments.filter_map(|comment| {
        Some(Comment {
            range: places.range(comment)?,
            level: match comment.get("level")?.as_str()? {
                "error" => Level::Error,
                "warning" => Level::Warning,
                "info" => Level::Info,
                _ => Level::Style,
            },
            code: comment.get("code")?.as_u64()?,
            message: comment.get("message")?.as_str()?.to_owned(),
            fix: fix_of(comment, &places).unwrap_or_default(),
        })
    });
    let mut comments: Vec<Comment> = comments.collect();
    comments.sort_by_key(|comment| (comment.range.start, comment.range.end));
    Some(comments)
}

/// The order of what a fix writes at one place, from the left.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Order {
    Before(Reverse<(i64, usize)>),
    After((i64, usize)),
}

fn fix_of(comment: &Value, places: &Places<'_>) -> Option<Vec<(Range<usize>, String)>> {
    let replacements = comment.get("fix")?.get("replacements")?.as_array()?;
    let mut parts = Vec::with_capacity(replacements.len());
    for replacement in replacements {
        let range = places.range(replacement)?;
        let new = replacement.get("replacement")?.as_str()?.to_owned();
        // ShellCheck puts them in one after another, the highest precedence first. At one place the next one goes after
        // the ones with `beforeStart` and before the ones with `afterEnd`; of two with one precedence the later is first.
        let precedence = replacement.get("precedence").and_then(Value::as_i64);
        let turn = (precedence.unwrap_or_default(), parts.len());
        let order = match replacement.get("insertionPoint").and_then(Value::as_str) {
            Some("beforeStart") => Order::Before(Reverse(turn)),
            _ => Order::After(turn),
        };
        parts.push((range, order, new));
    }
    parts.sort_by_key(|(range, order, _)| (range.start, range.end, *order));
    let apart = parts
        .windows(2)
        .all(|pair| pair[0].0.end <= pair[1].0.start);
    apart.then(|| {
        parts
            .into_iter()
            .map(|(range, _, new)| (range, new))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "#!/bin/sh\necho \"привет\" $1\n\tcd x\n";
    const ANSWER: &str = r#"{"comments":[
        {"file":"-","line":3,"endLine":3,"column":2,"endColumn":6,"level":"warning","code":2164,
         "message":"Use 'cd ... || exit'","fix":null},
        {"file":"-","line":2,"endLine":2,"column":15,"endColumn":17,"level":"info","code":2086,
         "message":"Double quote","fix":{"replacements":[
            {"line":2,"endLine":2,"precedence":2,"insertionPoint":"afterEnd","column":15,"replacement":"\"","endColumn":15},
            {"line":2,"endLine":2,"precedence":2,"insertionPoint":"beforeStart","column":17,"replacement":"\"","endColumn":17}
         ]}},
        {"line":90,"endLine":90,"column":1,"endColumn":1,"level":"error","code":1,"message":"nowhere"}
    ]}"#;

    /// L25, LG-072: the places are bytes, also after letters that take more than one; the fix is in the order of the text.
    #[test]
    fn l25_lg072_the_answer_of_shellcheck() {
        let comments = read(ANSWER, SCRIPT).expect("an answer");
        let said: Vec<_> = comments
            .iter()
            .map(|it| (&SCRIPT[it.range.clone()], it.level, it.code))
            .collect();
        assert_eq!(
            said,
            [("$1", Level::Info, 2086), ("cd x", Level::Warning, 2164)]
        );
        let dollar = SCRIPT.find("$1").unwrap();
        assert_eq!(
            comments[0].fix,
            [
                (dollar..dollar, "\"".to_owned()),
                (dollar + 2..dollar + 2, "\"".to_owned())
            ]
        );
        assert_eq!(comments[1].fix, []);
        assert_eq!(read("{\"comments\":[]}", SCRIPT), Some(Vec::new()));
        for no in ["", "[]", "ShellCheck: no such file"] {
            assert_eq!(read(no, SCRIPT), None, "{no}");
        }
    }

    /// L25: what a fix writes at one place is in the order of ShellCheck itself: the examples of its own tests
    /// (`prop_anchors…` of its `Fixer.hs`).
    #[test]
    fn l25_what_a_fix_writes_at_one_place() {
        let written = |parts: [(&str, i64, &str); 2]| {
            let parts = parts.map(|(new, precedence, point)| {
                serde_json::json!({
                    "line": 1, "endLine": 1, "column": 4, "endColumn": 4,
                    "replacement": new, "precedence": precedence, "insertionPoint": point,
                })
            });
            let comment = serde_json::json!({
                "line": 1, "endLine": 1, "column": 1, "endColumn": 2,
                "level": "info", "code": 1, "message": "", "fix": { "replacements": parts },
            });
            let answer = serde_json::json!({ "comments": [comment] }).to_string();
            let fix = read(&answer, "--><--").unwrap().remove(0).fix;
            assert!(fix.iter().all(|(range, _)| *range == (3..3)));
            fix.into_iter().map(|(_, new)| new).collect::<String>()
        };
        let (before, after) = ("beforeStart", "afterEnd");
        for parts in [
            [("foo", 1, after), ("bar", 2, after)],
            [("bar", 1, before), ("foo", 2, before)],
            [("bar", 2, after), ("foo", 1, before)],
            [("foo", 2, before), ("bar", 1, after)],
            // The precedence counts, not the place in the answer.
            [("bar", 2, after), ("foo", 1, after)],
            [("foo", 2, before), ("bar", 1, before)],
            // Of one precedence.
            [("foo", 1, after), ("bar", 1, after)],
            [("bar", 1, before), ("foo", 1, before)],
        ] {
            assert_eq!(written(parts), "foobar", "{parts:?}");
        }
    }
}
