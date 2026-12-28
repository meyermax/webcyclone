//! The colors of a file of requests: no lexer of Rune knows it, so what the reader found is colored with the kinds of the
//! code. Only the requests in sight are looked at.

use std::ops::Range;

use rune::{Color, TextHighlight};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use webcyclone_core::http::{Body, HttpFile, Request, places};

use crate::{
    editor::{Tab, code, words},
    window::State,
};

/// Whether what a request sends is JSON: its header says so, or it looks like it and no header says what it is.
fn sends_json(request: &Request) -> bool {
    let mut headers = request.headers.iter();
    let kind = headers.find(|header| header.name.text.eq_ignore_ascii_case("content-type"));
    if let Some(kind) = kind {
        return kind.value.text.to_ascii_lowercase().contains("json");
    }
    let Some(Body::Text(first)) = request.body.first() else {
        return false;
    };
    let first = first.text.trim_start();
    first.starts_with(['{', '[']) && !first.starts_with("{{")
}

/// The parts of a piece of JSON that begins at `at`. The piece need not be whole or right: it is colored while it is
/// written, and a variable may stand where a value does.
fn json(text: &str, at: usize) -> Vec<(Range<usize>, Syntax)> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut here = 0;
    while let Some(&byte) = bytes.get(here) {
        let start = here;
        here += 1;
        let rest = |from: usize, is_in: fn(u8) -> bool| {
            let mut rest = bytes[from..].iter();
            rest.position(|byte| !is_in(*byte))
                .map_or(bytes.len(), |end| from + end)
        };
        let kind = match byte {
            b'"' => {
                // No string goes on in the next line.
                while let Some(&byte) = bytes.get(here).filter(|byte| **byte != b'\n') {
                    here += 1;
                    match byte {
                        b'"' => break,
                        b'\\' if bytes.get(here).is_some_and(|next| *next != b'\n') => here += 1,
                        _ => {}
                    }
                }
                let is_a_key = text
                    .get(here..)
                    .is_some_and(|rest| rest.trim_start().starts_with(':'));
                match is_a_key {
                    true => Syntax::Property,
                    false => Syntax::String,
                }
            }
            b'-' | b'0'..=b'9' => {
                here = rest(here, |byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-')
                });
                Syntax::Number
            }
            byte if byte.is_ascii_alphabetic() || byte == b'_' => {
                here = rest(here, |byte| byte.is_ascii_alphanumeric() || byte == b'_');
                match &text[start..here] {
                    "true" | "false" | "null" => Syntax::Number,
                    _ => continue,
                }
            }
            _ => continue,
        };
        parts.push((at + start..at + here, kind));
    }
    parts
}

/// What each part of the text is, in no particular order.
fn parts(text: &str, file: &HttpFile, sight: &Range<usize>) -> Vec<(Range<usize>, Syntax)> {
    let is_seen = |range: &Range<usize>| range.start < sight.end && sight.start < range.end;
    let mut parts = Vec::new();
    let start = text[..sight.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[sight.end..].find('\n');
    let end = end.map_or(text.len(), |at| sight.end + at);
    for variable in &file.variables {
        parts.push((variable.name.range.clone(), Syntax::Property));
        parts.push((variable.value.range.clone(), Syntax::String));
    }
    let requests = file.requests.iter();
    for request in requests.filter(|request| is_seen(&request.range)) {
        parts.push((request.method.range.clone(), Syntax::Keyword));
        parts.push((request.address.range.clone(), Syntax::Function));
        for header in &request.headers {
            parts.push((header.name.range.clone(), Syntax::Property));
            parts.push((header.value.range.clone(), Syntax::String));
        }
        let is_json = sends_json(request);
        for part in &request.body {
            match part {
                Body::File { path, .. } => parts.push((path.range.clone(), Syntax::String)),
                Body::Text(body) if is_json => {
                    // Only the lines in sight, whole: a string of JSON is in one line, and what is after it says whether
                    // it is a key.
                    let from = body.range.start.max(start);
                    let to = body.range.end.min(end);
                    if let Some(seen) = text.get(from..to) {
                        parts.extend(json(seen, from));
                    }
                }
                Body::Text(_) => {}
            }
        }
        if let Some((path, _)) = &request.saves_to {
            parts.push((path.range.clone(), Syntax::String));
        }
    }
    // The comments, and the variables over everything else.
    let mut at = start;
    for line in text[start..].split_inclusive('\n') {
        if at >= sight.end {
            break;
        }
        let said = line.trim_end();
        let is_of_a_body = file.at(at).is_some_and(|request| {
            let mut texts = request.body.iter();
            texts.any(|part| matches!(part, Body::Text(text) if text.range.contains(&at)))
        });
        let is_a_comment = said.starts_with('#') || said.starts_with("//");
        if is_a_comment && (!is_of_a_body || said.starts_with("###")) {
            parts.push((at..at + said.len(), Syntax::Comment));
        } else {
            let places = places(said).into_iter();
            parts.extend(places.map(|it| (at + it.start..at + it.end, Syntax::Number)));
        }
        at += line.len();
    }
    parts.retain(|(range, _)| !range.is_empty() && is_seen(range));
    parts
}

pub fn of(s: &State, tab: &Tab, file: &HttpFile) -> Vec<TextHighlight> {
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points_of(tab.id);
    let in_sight = words::in_sight(tab, &tab.rows(), line, height);
    let theme: SyntaxTheme = code::syntax_theme(&s.look, &tab.language);
    let colored = in_sight.iter().flat_map(|sight| {
        let parts = parts(&tab.snapshot, file, sight).into_iter();
        parts.map(|(range, kind)| {
            TextHighlight::new(range, Color::TRANSPARENT)
                .color(theme.color(kind))
                .pad(0.)
                .vpad(0.)
        })
    });
    colored.collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::http::parse;

    use super::*;

    /// R27, RN-96: the parts of a request have the kinds of the code; a comment in a body is a part of the body, and what is
    /// out of sight has no color.
    #[test]
    fn r27_rn96_the_colors_of_a_request() {
        let text = "@id = 5\n### one\nPOST http://a/{{id}}\nAccept: b\n\n# body {{id}}\n< a.txt\n";
        let file = parse(text);
        let kinds = |sight: Range<usize>| -> Vec<(&str, Syntax)> {
            let mut parts = parts(text, &file, &sight);
            parts.sort_by_key(|(range, _)| (range.start, range.end));
            parts
                .into_iter()
                .map(|(range, kind)| (&text[range], kind))
                .collect()
        };
        let all = [
            ("id", Syntax::Property),
            ("5", Syntax::String),
            ("### one", Syntax::Comment),
            ("POST", Syntax::Keyword),
            ("http://a/{{id}}", Syntax::Function),
            ("{{id}}", Syntax::Number),
            ("Accept", Syntax::Property),
            ("b", Syntax::String),
            ("{{id}}", Syntax::Number),
            ("a.txt", Syntax::String),
        ];
        assert_eq!(kinds(0..text.len()), all);
        assert_eq!(kinds(0..7), all[..2]);
    }

    /// RN-96: a body in JSON has the colors of JSON, whole or not: keys, strings, numbers and words; a variable is seen
    /// in it, and a body of another kind has none.
    #[test]
    fn r27_rn96_the_colors_of_a_body_in_json() {
        let kinds = |text: &str| -> Vec<(String, Syntax)> {
            let file = parse(text);
            let mut parts = parts(text, &file, &(0..text.len()));
            let of_the_body = text.find("\n\n").expect("a body");
            parts.retain(|(range, _)| range.start > of_the_body);
            parts.sort_by_key(|(range, _)| (range.start, range.end));
            let parts = parts.into_iter();
            parts
                .map(|(range, kind)| (text[range].to_owned(), kind))
                .collect()
        };
        let of = |parts: &[(&str, Syntax)]| -> Vec<(String, Syntax)> {
            let parts = parts.iter();
            parts
                .map(|(text, kind)| ((*text).to_owned(), *kind))
                .collect()
        };
        let head = "POST http://a\nContent-Type: application/json\n\n";
        let body = "{\n  \"имя\" : \"\\\"a\\\": b\", \"n\": -1.5e3,\n  \"on\": [true, null, {{id}}, name]\n}\n";
        let expected = of(&[
            ("\"имя\"", Syntax::Property),
            ("\"\\\"a\\\": b\"", Syntax::String),
            ("\"n\"", Syntax::Property),
            ("-1.5e3", Syntax::Number),
            ("\"on\"", Syntax::Property),
            ("true", Syntax::Number),
            ("null", Syntax::Number),
            ("{{id}}", Syntax::Number),
        ]);
        assert_eq!(kinds(&format!("{head}{body}")), expected);
        // Without a header it is known by how it begins.
        assert_eq!(kinds(&format!("POST http://a\n\n{body}")), expected);
        // What is not finished: the string ends with its line, also after a sign of its own.
        let cut = kinds(&format!("{head}{{\"a\": \"б\\\n\"c\": 1"));
        let expected = of(&[
            ("\"a\"", Syntax::Property),
            ("\"б\\", Syntax::String),
            ("\"c\"", Syntax::Property),
            ("1", Syntax::Number),
        ]);
        assert_eq!(cut, expected);
        for other in [
            "POST http://a\nContent-Type: text/plain\n\n{\"a\": 1}\n",
            "POST http://a\n\na=1\n",
        ] {
            assert!(kinds(other).is_empty(), "{other}");
        }
    }

    /// RN-96: only what is in sight of a long body is looked at.
    #[test]
    fn r27_rn96_a_long_body_is_colored_where_it_is_seen() {
        let head = "POST http://a\n\n[\n";
        let text = format!("{head}{}]\n", "  \"line\",\n".repeat(1000));
        let file = parse(&text);
        let first = head.len();
        let seen = parts(&text, &file, &(first + 3..first + 25));
        assert_eq!(seen.len(), 3, "{seen:?}");
    }
}
