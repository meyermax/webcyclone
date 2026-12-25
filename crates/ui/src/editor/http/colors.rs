//! The colors of a file of requests: no lexer of Rune knows it, so what the reader found is colored with the kinds of the
//! code. Only the requests in sight are looked at.

use std::ops::Range;

use rune::{Color, TextHighlight};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use webcyclone_core::http::{Body, HttpFile, places};

use crate::{
    editor::{Tab, code, words},
    window::State,
};

/// What each part of the text is, in no particular order.
fn parts(text: &str, file: &HttpFile, sight: &Range<usize>) -> Vec<(Range<usize>, Syntax)> {
    let is_seen = |range: &Range<usize>| range.start < sight.end && sight.start < range.end;
    let mut parts = Vec::new();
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
        for part in &request.body {
            if let Body::File { path, .. } = part {
                parts.push((path.range.clone(), Syntax::String));
            }
        }
        if let Some((path, _)) = &request.saves_to {
            parts.push((path.range.clone(), Syntax::String));
        }
    }
    // The comments, and the variables over everything else.
    let start = text[..sight.start].rfind('\n').map_or(0, |at| at + 1);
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
}
