//! Comment with Line Comment and Comment with Block Comment (E4, docs/decisions/0178): the comments come and go with the same
//! key. Which ones, the place says: a script in HTML has its own, the elements of JSX have `{/* … */}`.

use std::ops::Range;

use rune::Caret;

use super::{
    change::{
        Change, Edit, blocks, each_line, indentation, line_end, line_start, moved, range_of,
        selected,
    },
    scan::{self, Family, Kind},
};

/// How comments are written in a language: a built-in one, or one of a plugin (PL-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comments<'a> {
    pub line: Option<&'a str>,
    pub block: Option<(&'a str, &'a str)>,
}

const C_STYLE: Comments = Comments {
    line: Some("//"),
    block: Some(("/*", "*/")),
};
const CSS: Comments = Comments {
    line: None,
    block: Some(("/*", "*/")),
};
const MARKUP: Comments = Comments {
    line: None,
    block: Some(("<!--", "-->")),
};
/// Among the words of an element of JSX.
const JSX: Comments = Comments {
    line: None,
    block: Some(("{/*", "*/}")),
};
pub const NONE: Comments = Comments {
    line: None,
    block: None,
};

/// The comments of a built-in language of the contract (`documents.wit`). JSON has none, JSON with comments has those of
/// JavaScript. A language of a plugin says its own.
pub fn comments_of(language: &str) -> Comments<'static> {
    match language {
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" | "jsonc" | "scss" => {
            C_STYLE
        }
        "css" => CSS,
        "html" | "markdown" => MARKUP,
        _ => NONE,
    }
}

/// How far back the place is looked for: the tag that starts a script, the element of JSX around it.
const REACH: usize = scan::FAR;

/// The comments at a place of a document whose language has `document`: the ones of a script or a style in HTML, the ones
/// of JSX between the tags of an element.
pub fn comments_at<'a>(
    text: &str,
    language: &str,
    document: Comments<'a>,
    at: usize,
) -> Comments<'a> {
    if language == "html" {
        let from = text.floor_char_boundary(at.saturating_sub(REACH));
        let before = &text[from..at];
        let is_in = |open: &str, close: &str| {
            let opened = before.rfind(open);
            opened.is_some_and(|opened| {
                before[opened..].contains('>') && !before[opened..].contains(close)
            })
        };
        if is_in("<script", "</script") {
            return C_STYLE;
        }
        if is_in("<style", "</style") {
            return CSS;
        }
        return document;
    }
    match Family::of(language) {
        Some(family @ Family::Script { jsx: true }) if is_among_elements(text, family, at) => JSX,
        _ => document,
    }
}

/// Whether the place is between the tags of an element of JSX.
fn is_among_elements(text: &str, family: Family, at: usize) -> bool {
    let code = scan::around(text, at..at, REACH, family);
    let Some(open) = code.bracket_around(at) else {
        return false;
    };
    if code.tokens[open].kind != Kind::Open(b'<') {
        return false;
    }
    let children = code.children(Some(open), open);
    let end = children
        .iter()
        .map(|&token| &code.tokens[token])
        .find(|token| token.kind == Kind::TagEnd);
    end.is_some_and(|end| end.end <= at)
}

/// The block comment that a range is in, with its marks: read as code in a language the editor knows, by the nearest marks
/// in another one.
pub fn comment_around(
    text: &str,
    language: &str,
    comments: Comments<'_>,
    range: &Range<usize>,
) -> Option<Range<usize>> {
    let (open, close) = comments.block?;
    if let Some(family) = Family::of(language) {
        let code = scan::around(text, range.clone(), REACH, family);
        // From its first mark to its last one, the marks themselves too.
        let last = code.first_from(range.start + 1).checked_sub(1)?;
        let token = &code.tokens[last];
        let is_in = token.kind == Kind::BlockComment && token.is_closed() && range.end <= token.end;
        return is_in.then(|| {
            // The braces of JSX go with their comment.
            let (start, end) = (token.start, token.end);
            let braces = text[..start].ends_with('{')
                && text[end..].starts_with('}')
                && is_among_elements(text, family, start - 1);
            start - usize::from(braces)..end + usize::from(braces)
        });
    }
    let from = text.floor_char_boundary(range.start.saturating_sub(REACH));
    let start = from + text[from..range.start].rfind(open)?;
    let to = text.floor_char_boundary(range.end.saturating_add(REACH).min(text.len()));
    let inside = start + open.len();
    let end = inside + text[inside..to].find(close)? + close.len();
    (range.end <= end).then_some(start..end)
}

/// Comment with Line Comment: the lines are commented, or uncommented when all of them are. Where there are no line
/// comments, every line gets a block comment. The only caret goes to the next line when `goes_down`.
pub fn comment_lines<'a>(
    text: &str,
    carets: &[Caret],
    comments_at: impl Fn(usize) -> Comments<'a>,
    goes_down: bool,
) -> Change {
    let mut edits: Vec<Edit> = Vec::new();
    for block in blocks(text, carets) {
        let lines: Vec<(usize, &str)> = each_line(text, block).collect();
        let is_alone = lines.len() == 1;
        // Among other lines an empty one stays empty; alone it gets a comment to write in.
        let filled: Vec<(usize, &str)> = lines
            .into_iter()
            .filter(|(_, line)| is_alone || !line.trim().is_empty())
            .collect();
        let Some((first, line)) = filled.first() else {
            continue;
        };
        let comments = comments_at(first + indentation(line).len());
        let (open, close) = match (comments.line, comments.block) {
            (Some(line), _) => (line, None),
            (None, Some((open, close))) => (open, Some(close)),
            (None, None) => continue,
        };
        let is_commented = |line: &str| {
            let content = line.trim();
            content.starts_with(open)
                && close.is_none_or(|close| {
                    content.len() >= open.len() + close.len() && content.ends_with(close)
                })
        };
        let all = filled.iter().all(|(_, line)| is_commented(line));
        let column = filled
            .iter()
            .map(|(_, line)| indentation(line).len())
            .min()
            .unwrap_or(0);
        for (start, line) in filled {
            let content = line.trim();
            let content_start = start + indentation(line).len();
            if all {
                let after = &content[open.len()..];
                let opening = open.len() + usize::from(after.starts_with(' '));
                edits.push((content_start..content_start + opening, String::new()));
                if let Some(close) = close {
                    let end = content_start + content.len();
                    let before = &content[..content.len() - close.len()];
                    let closing = end - close.len() - usize::from(before.ends_with(' '));
                    edits.push((closing.max(content_start + opening)..end, String::new()));
                }
            } else {
                let at = start + column;
                let blank = if content.is_empty() && close.is_none() {
                    ""
                } else {
                    " "
                };
                edits.push((at..at, format!("{open}{blank}")));
                if let Some(close) = close {
                    let end = start + line.trim_end().len().max(column);
                    edits.push((end..end, format!(" {close}")));
                }
            }
        }
    }
    if edits.is_empty() {
        return Change::default();
    }
    let change = Change::new(edits, None);
    let [caret] = carets else {
        return change;
    };
    if !caret.is_empty() || !goes_down {
        return with_the_words(change, carets);
    }
    let at = caret.focus;
    let end = line_end(text, at);
    let next = match end < text.len() {
        true => {
            let below = end + 1;
            let column = at - line_start(text, at);
            let length = line_end(text, below) - below;
            let to = text.floor_char_boundary(below + column.min(length));
            moved(&change.edits, below, false) + (to - below)
        }
        false => return with_the_words(change, carets),
    };
    Change {
        carets: Some(vec![Caret::caret(next)]),
        ..change
    }
}

/// The carets stay before the words they were before: a mark that came at the place of one goes before it. The start of a
/// selection of whole lines stays before the mark.
fn with_the_words(change: Change, carets: &[Caret]) -> Change {
    let carets = carets.iter().map(|caret| {
        let range = range_of(caret);
        match range.is_empty() {
            true => {
                let opens = change.edits.iter().any(|(edit, new)| {
                    edit.start == range.start && edit.is_empty() && !new.starts_with(' ')
                });
                Caret::caret(moved(&change.edits, range.start, opens))
            }
            false => {
                let start = moved(&change.edits, range.start, false);
                selected(start..moved(&change.edits, range.end, false), caret)
            }
        }
    });
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

/// Comment with Block Comment: a selection is put into a comment, whole lines between two lines with its marks; one that is
/// a comment or is in one is taken out of it, as a caret in a comment is. A caret elsewhere gets an empty comment around it.
pub fn comment_block<'a>(
    text: &str,
    carets: &[Caret],
    comments_at: impl Fn(usize) -> Comments<'a>,
    comment_around: impl Fn(Comments<'a>, &Range<usize>) -> Option<Range<usize>>,
) -> Change {
    let mut edits: Vec<Edit> = Vec::new();
    // Where each caret is after the edits: from the start of its place, `plus` further, and as long.
    let mut places: Vec<Option<(usize, usize, usize)>> = Vec::new();
    for caret in carets {
        let range = range_of(caret);
        let part = &text[range.clone()];
        let blanks = part.len() - part.trim_start().len();
        let words = match part.trim().is_empty() {
            true => range.clone(),
            false => range.start + blanks..range.start + part.trim_end().len(),
        };
        let comments = comments_at(range.start);
        let Some((open, close)) = comments.block else {
            places.push(None);
            continue;
        };
        if let Some(comment) = comment_around(comments, &words) {
            // Of two carets in one comment the first takes it out.
            if edits.iter().any(|(edit, _)| edit.start == comment.start) {
                places.push(None);
                continue;
            }
            // The marks as they are there: in JSX with their braces or without.
            let braces = usize::from(text[comment.clone()].starts_with('{'));
            let (open, close) = match braces {
                0 => (open.trim_start_matches('{'), close.trim_end_matches('}')),
                _ => ("{/*", "*/}"),
            };
            let mut opening = comment.start..comment.start + open.len();
            let mut closing = comment.end - close.len()..comment.end;
            let are_lines = text[opening.end..].starts_with('\n')
                && text[..closing.start].ends_with('\n')
                && text[closing.end..].starts_with('\n')
                && closing.start > opening.end + 1;
            if are_lines {
                opening.end += 1;
                closing.end += 1;
            }
            let inner = opening.end..closing.start;
            let place = match range.is_empty() {
                true => (range.start.clamp(inner.start, inner.end) - inner.start, 0),
                false => (0, inner.len()),
            };
            places.push(Some((comment.start, place.0, place.1)));
            edits.push((opening, String::new()));
            edits.push((closing, String::new()));
        } else if range.is_empty() {
            edits.push((range.clone(), format!("{open}{close}")));
            places.push(Some((range.start, open.len(), 0)));
        } else {
            let are_lines = line_start(text, range.start) == range.start && part.ends_with('\n');
            let (open, close) = match are_lines {
                true => (format!("{open}\n"), format!("{close}\n")),
                false => (open.to_owned(), close.to_owned()),
            };
            places.push(Some((
                range.start,
                0,
                part.len() + open.len() + close.len(),
            )));
            edits.push((range.start..range.start, open));
            edits.push((range.end..range.end, close));
        }
    }
    if edits.is_empty() {
        return Change::default();
    }
    let change = Change::new(edits, None);
    let carets = carets.iter().zip(places).map(|(caret, place)| match place {
        None => Caret {
            anchor: moved(&change.edits, caret.anchor, false),
            focus: moved(&change.edits, caret.focus, false),
        },
        Some((from, plus, length)) => {
            let start = moved(&change.edits, from, false) + plus;
            selected(start..start + length, caret)
        }
    });
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    fn lines(language: &'static str, goes_down: bool) -> impl Fn(&str, &[Caret]) -> Change {
        move |text, carets| {
            let document = comments_of(language);
            comment_lines(
                text,
                carets,
                |at| comments_at(text, language, document, at),
                goes_down,
            )
        }
    }

    fn block(language: &'static str) -> impl Fn(&str, &[Caret]) -> Change {
        move |text, carets| {
            let document = comments_of(language);
            comment_block(
                text,
                carets,
                |at| comments_at(text, language, document, at),
                |comments, range| comment_around(text, language, comments, range),
            )
        }
    }

    /// E4: line comments where the language has them, block comments on every line where not; the same key takes them out;
    /// the mark is at the smallest indentation.
    #[test]
    fn e4_line_comments_come_and_go() {
        let ts = lines("typescript", true);
        assert_eq!(marked::run("  le‸t a;\nb", &ts), "  // let a;\nb‸");
        assert_eq!(marked::run("  // le‸t a;\nb", &ts), "  let a;\nb‸");
        assert_eq!(
            marked::run("«  a;\n\n    b;\n»c", &ts),
            "«  // a;\n\n  //   b;\n»c"
        );
        assert_eq!(
            marked::run("«  // a;\n\n  //   b;\n»c", &ts),
            "«  a;\n\n    b;\n»c"
        );
        assert_eq!(marked::run("«// a\nb»", &ts), "«// // a\n// b»");
        let css = lines("css", true);
        assert_eq!(
            marked::run("a { b: c; }‸\nx", &css),
            "/* a { b: c; } */\nx‸"
        );
        assert_eq!(
            marked::run("/* a { b: c; } */‸\nx", &css),
            "a { b: c; }\nx‸"
        );
        assert_eq!(marked::run("{‸}", lines("json", true)), "{‸}");
        assert_eq!(marked::run("  ‸\nb", &ts), "  //\nb‸");
        assert_eq!(marked::run("  //‸\nb", &ts), "  \nb‸");
    }

    /// E4: the caret goes to the same column of the next line, unless the setting is off; on the last line it stays
    /// with its words.
    #[test]
    fn e4_the_caret_goes_down_a_line_unless_told_not_to() {
        let (down, stays) = (lines("typescript", true), lines("typescript", false));
        assert_eq!(marked::run("abc‸d\nпривет", &down), "// abcd\nп‸ривет");
        assert_eq!(marked::run("abc‸d\nefgh", &stays), "// abc‸d\nefgh");
        assert_eq!(marked::run("‸abcd", &down), "// ‸abcd");
        assert_eq!(marked::run("a‸\nb‸", &down), "// a‸\n// b‸");
    }

    /// E4: a script and a style in HTML have their comments, the words of an element of JSX too.
    #[test]
    fn e4_the_comments_are_those_of_the_place() {
        let html = lines("html", false);
        assert_eq!(
            marked::run("<script>\na‸()\n</script>", &html),
            "<script>\n// a‸()\n</script>"
        );
        assert_eq!(
            marked::run("<style>\na‸ {}\n</style>", &html),
            "<style>\n/* a‸ {} */\n</style>"
        );
        assert_eq!(
            marked::run("<script></script>\n<p>‸</p>", &html),
            "<script></script>\n<!-- <p>‸</p> -->"
        );
        let tsx = lines("typescriptreact", false);
        assert_eq!(
            marked::run("x = <a>\n  <b/>‸\n</a>;", &tsx),
            "x = <a>\n  {/* <b/>‸ */}\n</a>;"
        );
        assert_eq!(
            marked::run("x = <a>\n  {/* <b/>‸ */}\n</a>;", &tsx),
            "x = <a>\n  <b/>‸\n</a>;"
        );
        assert_eq!(
            marked::run("x = <a\n  b={1}‸\n></a>;", &tsx),
            "x = <a\n  // b={1}‸\n></a>;"
        );
    }

    /// E4: a selection goes into a block comment and out of it, whole lines between two lines of marks; a caret gets an
    /// empty one or loses the one it is in.
    #[test]
    fn e4_block_comments_come_and_go() {
        let ts = block("typescript");
        assert_eq!(marked::run("f(«цена», 1)", &ts), "f(«/*цена*/», 1)");
        assert_eq!(marked::run("f(«/*цена*/», 1)", &ts), "f(«цена», 1)");
        assert_eq!(marked::run("f(/*це‸на*/, 1)", &ts), "f(це‸на, 1)");
        assert_eq!(marked::run("f(/*ц«ен»а*/, 1)", &ts), "f(«цена», 1)");
        assert_eq!(marked::run("f('/*‸*/')", &ts), "f('/*/*‸*/*/')");
        assert_eq!(marked::run("f(‸)", &ts), "f(/*‸*/)");
        assert_eq!(marked::run("«a\nb\n»c", &ts), "«/*\na\nb\n*/\n»c");
        assert_eq!(marked::run("«/*\na\nb\n*/\n»c", &ts), "«a\nb\n»c");
        assert_eq!(marked::run("/*a‸b‸*/", &ts), "a‸b‸");
        let html = block("html");
        assert_eq!(marked::run("«<b>x</b>»", &html), "«<!--<b>x</b>-->»");
        assert_eq!(marked::run("<!--<b>‸x</b>-->", &html), "<b>‸x</b>");
        assert_eq!(marked::run("<!--a-->‸b", &html), "a‸b");
        let tsx = block("typescriptreact");
        assert_eq!(marked::run("x = <a>«b»</a>", &tsx), "x = <a>«{/*b*/}»</a>");
        assert_eq!(marked::run("x = <a>{/*b‸*/}</a>", &tsx), "x = <a>b‸</a>");
        assert_eq!(marked::run("x = {/*b‸*/}", &tsx), "x = {b‸}");
    }
}
