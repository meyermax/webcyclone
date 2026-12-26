//! The tags of HTML and JSX come in pairs (L20, LG-035, ED-49, docs/decisions/0208): `>` at the end of a tag and `</` write
//! the closing one, `=` after an attribute its quotes, Enter between two tags opens a line between them, and a name that
//! is changed in one tag is changed in the other.
//!
//! JSX is read by [`super::scan`]; HTML here, since a page is mostly tags. Whether a closing tag is missing, the count says:
//! it is written only when fewer tags are without a pair with it.

use std::ops::Range;

use rune::Caret;

use crate::editor::data::markup;

use super::{
    change::{Change, Edit, indentation_at, line_start, moved, range_of},
    scan::{self, Code, Family, Place},
};

/// The ones whose words are not read for tags.
const RAW: [&str; 4] = ["script", "style", "textarea", "title"];
/// What is in them is not moved to the right, as in the reference.
const NOT_INDENTED: [&str; 5] = ["html", "body", "thead", "tbody", "tfoot"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Opening,
    Closing,
    /// `<br>` and `<a />`.
    Whole,
}

/// A tag that has its `>`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tag {
    kind: Kind,
    range: Range<usize>,
    /// Empty in `<>` and `</>`.
    name: Range<usize>,
}

/// How the tags at a place are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Written {
    /// HTML, XML and the components of Vue, Svelte and Astro, with the language of the document.
    Markup(&'static str),
    Jsx,
}

/// The size of the letters of a name says nothing in it.
const HTML: Written = Written::Markup("html");

fn known_markup(language: &str) -> Option<&'static str> {
    ["html", "xml", "vue", "svelte", "astro"]
        .into_iter()
        .find(|known| *known == language)
}

fn written(text: &str, language: &str, at: usize) -> Option<Written> {
    let language = Place::of(text, language, at).language;
    match Family::of(language) {
        _ if markup::is_markup(language) => known_markup(language).map(Written::Markup),
        Some(Family::Script { jsx: true }) => Some(Written::Jsx),
        _ => None,
    }
}

/// Whether the language of a document has tags at all: the first thing that is asked about a key.
pub fn has_tags(language: &str) -> bool {
    markup::is_markup(language) || Family::of(language) == Some(Family::Script { jsx: true })
}

fn is_of_a_name(sign: char) -> bool {
    sign.is_alphanumeric() || matches!(sign, '-' | '_' | '.' | ':' | '$')
}

/// The end of the name that begins at `from`.
fn end_of_name(text: &str, from: usize) -> usize {
    let rest = &text[from..];
    let length = rest.find(|sign: char| !is_of_a_name(sign));
    from + length.unwrap_or(rest.len())
}

/// The tags around a place, in the order of the text.
fn tags(text: &str, written: Written, at: usize) -> Vec<Tag> {
    match written {
        Written::Markup(language) => of_markup(text, language, at),
        Written::Jsx => {
            let family = Family::Script { jsx: true };
            of_jsx(&scan::around(text, at..at, scan::NEAR, family))
        }
    }
}

fn of_jsx(code: &Code<'_>) -> Vec<Tag> {
    let mut tags: Vec<Tag> = Vec::new();
    // Where the opening tags of the tokens are among the tags. One that never ends is no tag.
    let mut opened = vec![None; code.tokens.len()];
    for (index, token) in code.tokens.iter().enumerate() {
        match token.kind {
            scan::Kind::Open(b'<') => {
                opened[index] = Some(tags.len());
                tags.push(Tag {
                    kind: Kind::Opening,
                    range: token.start..token.start,
                    name: token.end..end_of_name(code.text, token.end),
                });
            }
            scan::Kind::TagEnd => {
                let open = token.parent().and_then(|open| opened[open]);
                if let Some(open) = open {
                    tags[open].range.end = token.end;
                }
            }
            scan::Kind::Close(b'<') if code.text[token.range()].starts_with("</") => {
                let name = token.start + 2;
                tags.push(Tag {
                    kind: Kind::Closing,
                    range: token.range(),
                    name: name..end_of_name(code.text, name),
                });
            }
            scan::Kind::Close(b'<') => {
                if let Some(open) = token.mate().and_then(|open| opened[open]) {
                    tags[open].range.end = token.end;
                    tags[open].kind = Kind::Whole;
                }
            }
            _ => {}
        }
    }
    tags.retain(|tag| !tag.range.is_empty());
    tags
}

/// How much of a page is read before and after the place.
const REACH: usize = scan::FAR;

fn of_markup(text: &str, language: &str, at: usize) -> Vec<Tag> {
    let from = text.floor_char_boundary(at.saturating_sub(REACH));
    let to = text.floor_char_boundary(at.saturating_add(REACH).min(text.len()));
    let mut tags = Vec::new();
    let mut next = from;
    while let Some(found) = text[next..to].find('<') {
        let start = next + found;
        let rest = &text[start..to];
        if rest.starts_with("<!--") {
            next = rest.find("-->").map_or(to, |end| start + end + 3);
            continue;
        }
        let is_closing = rest.starts_with("</");
        let name = start + 1 + usize::from(is_closing);
        let name = name..end_of_name(&text[..to], name);
        let first = text[name.start..to].chars().next();
        let is_a_tag = first.is_some_and(|sign| sign.is_ascii_alphabetic() || sign == '>');
        let end = is_a_tag
            .then(|| end_of_tag(&text[..to], name.end))
            .flatten();
        let Some(end) = end else {
            next = start + 1;
            continue;
        };
        next = end;
        let of = text[name.clone()].to_ascii_lowercase();
        let is_whole =
            markup::is_empty(language, &text[name.clone()]) || text[..end].ends_with("/>");
        let kind = match (is_closing, is_whole) {
            (true, _) => Kind::Closing,
            (false, true) => Kind::Whole,
            (false, false) => Kind::Opening,
        };
        if kind == Kind::Opening && language != "xml" && RAW.contains(&of.as_str()) {
            let words = &text[end..to];
            let closing = words.match_indices("</").find(|(at, _)| {
                let name = words[at + 2..].get(..of.len());
                name.is_some_and(|name| name.eq_ignore_ascii_case(&of))
            });
            next = closing.map_or(to, |(at, _)| end + at);
        }
        tags.push(Tag {
            kind,
            range: start..end,
            name,
        });
    }
    tags
}

/// The end of a tag whose name ends at `at`; `None` when another tag begins before it.
fn end_of_tag(text: &str, at: usize) -> Option<usize> {
    let mut quote = None;
    let mut before = ' ';
    for (from, sign) in text[at..].char_indices() {
        match (quote, sign) {
            (Some(open), _) if open == sign => quote = None,
            (Some(_), _) => {}
            // An apostrophe among the words is no quote.
            (None, '"' | '\'') if before == '=' => quote = Some(sign),
            (None, '>') => return Some(at + from + 1),
            (None, '<') => return None,
            _ => {}
        }
        if !sign.is_whitespace() {
            before = sign;
        }
    }
    None
}

/// The pairs of tags — the places of the opening one and of the closing one — and how many are left without one. A closing
/// tag closes the nearest one of its name; the ones in between have no pair.
fn pairs(names: &[&str], tags: &[Tag]) -> (Vec<(usize, usize)>, usize) {
    let mut open: Vec<usize> = Vec::new();
    let mut pairs = Vec::new();
    let mut alone = 0;
    for (at, tag) in tags.iter().enumerate() {
        match tag.kind {
            Kind::Whole => {}
            Kind::Opening => open.push(at),
            Kind::Closing => match open.iter().rposition(|open| names[*open] == names[at]) {
                Some(found) => {
                    alone += open.len() - found - 1;
                    pairs.push((open[found], at));
                    open.truncate(found);
                }
                None => alone += 1,
            },
        }
    }
    (pairs, alone + open.len())
}

/// The names of the tags as they are compared: in HTML the size of the letters says nothing.
fn names<'a>(text: &'a str, tags: &[Tag], written: Written, small: &'a mut String) -> Vec<&'a str> {
    if written == HTML {
        *small = text.to_ascii_lowercase();
    }
    let text: &'a str = if written == HTML { small } else { text };
    tags.iter().map(|tag| &text[tag.name.clone()]).collect()
}

/// How many tags around a place have no pair.
fn alone(text: &str, written: Written, at: usize) -> usize {
    let tags = tags(text, written, at);
    let mut small = String::new();
    pairs(&names(text, &tags, written, &mut small), &tags).1
}

/// `>` ends an opening tag: the closing one is written after the caret.
pub fn ends_a_tag(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    let at = caret.focus;
    if !caret.is_empty() {
        return None;
    }
    let start = text[..at].rfind('<')?;
    let written = written(text, language, start)?;
    let ended = format!("{}>{}", &text[..at], &text[at..]);
    let found = tags(&ended, written, at);
    let own = found
        .iter()
        .find(|tag| tag.kind == Kind::Opening && tag.range.end == at + 1)?;
    // `<>` is a tag of JSX only.
    if own.name.is_empty() && written != Written::Jsx {
        return None;
    }
    let closing = format!("</{}>", &ended[own.name.clone()]);
    let whole = format!("{}{closing}{}", &ended[..=at], &text[at..]);
    let is_missing = alone(&whole, written, at) < alone(&ended, written, at);
    is_missing.then(|| Change::one(at..at, format!(">{closing}"), at + 1))
}

/// `/` after `<`: the closing tag of the element the caret is in, on a line of its own under the opening one. One that is
/// there already is passed.
pub fn closes(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    let at = caret.focus;
    if !caret.is_empty() || !text[..at].ends_with('<') {
        return None;
    }
    let start = at - 1;
    let written = written(text, language, start)?;
    let has_end = text[at..].starts_with('>');
    let after = &text[at + usize::from(has_end)..];
    let without = format!("{}{after}", &text[..start]);
    let found = tags(&without, written, start);
    let before = found
        .iter()
        .take_while(|tag| tag.range.end <= start)
        .count();
    let before = &found[..before];
    let mut small = String::new();
    let names = names(&without, before, written, &mut small);
    let mut is_closed = vec![false; before.len()];
    for (open, close) in pairs(&names, before).0 {
        // What is between them is over too.
        is_closed[open..=close].fill(true);
    }
    let open = (0..before.len())
        .rev()
        .find(|tag| before[*tag].kind == Kind::Opening && !is_closed[*tag])
        .map(|tag| &before[tag])?;
    let closing = format!("</{}>", &without[open.name.clone()]);
    if text[at..].starts_with(&closing) {
        // The one that came with the opening tag is typed over.
        return Some(Change::one(start..at, "", start + closing.len()));
    }
    let whole = format!("{}{closing}{after}", &text[..start]);
    if alone(&whole, written, start) >= alone(&without, written, start) {
        return None;
    }
    let own = line_start(text, start);
    let is_first = |at: usize| text[line_start(text, at)..at].trim().is_empty();
    let (from, indent) = match is_first(start) && is_first(open.range.start) {
        true => (own, indentation_at(text, open.range.start)),
        false => (start, ""),
    };
    let new = format!("{indent}{closing}");
    let caret = from + new.len();
    Some(Change::one(from..at + usize::from(has_end), new, caret))
}

/// Whether the caret is after the name of an attribute of a tag.
fn is_after_an_attribute(text: &str, at: usize, written: Written) -> bool {
    let name = text[..at].rfind(|sign: char| !is_of_a_name(sign) && sign != '@');
    let Some(name) = name.filter(|name| name + 1 < at) else {
        return false;
    };
    if !text[name..].starts_with(char::is_whitespace) {
        return false;
    }
    match written {
        Written::Jsx => {
            let family = Family::Script { jsx: true };
            let code = scan::around(text, at..at, scan::NEAR, family);
            let is_code = code.word_place(at).is_none() && !code.is_among_elements(at);
            let around = code.bracket_around(at);
            is_code && around.is_some_and(|open| code.tokens[open].kind == scan::Kind::Open(b'<'))
        }
        Written::Markup(_) => {
            let Some(start) = text[..name].rfind('<') else {
                return false;
            };
            let starts_a_name =
                text[start + 1..].starts_with(|sign: char| sign.is_ascii_alphabetic());
            // With an end at the caret it is a tag, so the caret is not in a value.
            let ended = format!("{}>", &text[start..at]);
            let end = end_of_tag(&ended, end_of_name(&ended, 1));
            starts_a_name && end == Some(ended.len())
        }
    }
}

/// `=` after the name of an attribute: the quotes of its value.
pub fn gives_a_value(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    let at = caret.focus;
    let next = text[at..].chars().next();
    let is_free = next.is_none_or(|next| next.is_whitespace() || matches!(next, '>' | '/'));
    if !caret.is_empty() || !is_free {
        return None;
    }
    let written = written(text, language, text[..at].rfind('<')?)?;
    is_after_an_attribute(text, at, written).then(|| Change::one(at..at, "=\"\"", at + 2))
}

/// `{` between the empty quotes of an attribute of JSX: the value is code.
pub fn gives_a_code(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    let at = caret.focus;
    let is_empty = text[..at].ends_with("=\"") && text[at..].starts_with('"');
    if !caret.is_empty() || !is_empty {
        return None;
    }
    let written = written(text, language, text[..at].rfind('<')?)?;
    let is_a_value = written == Written::Jsx && is_after_an_attribute(text, at - 2, written);
    is_a_value.then(|| Change::one(at - 1..at + 1, "{}", at))
}

/// Enter after an opening tag: the next line is inside of the element, and its closing tag goes on a line of its own.
pub fn enter(text: &str, caret: &Caret, language: &str, unit: &str) -> Option<Change> {
    let at = caret.focus;
    if !caret.is_empty() || !text[..at].ends_with('>') {
        return None;
    }
    let written = written(text, language, text[..at].rfind('<')?)?;
    let found = tags(text, written, at);
    let own = found
        .iter()
        .position(|tag| tag.kind == Kind::Opening && tag.range.end == at)?;
    let mut small = String::new();
    let names = names(text, &found, written, &mut small);
    let indent = indentation_at(text, found[own].range.start);
    let unit = match written == HTML && NOT_INDENTED.contains(&names[own]) {
        true => "",
        false => unit,
    };
    let is_split = pairs(&names, &found)
        .0
        .iter()
        .any(|(open, close)| *open == own && found[*close].range.start == at);
    let mut new = format!("\n{indent}{unit}");
    let caret = at + new.len();
    if is_split {
        new.push('\n');
        new.push_str(indent);
    }
    Some(Change::one(at..at, new, caret))
}

/// A key that changes the name of a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Typed(char),
    Backspace,
    Delete,
}

/// A key in the name of a tag: the other tag of the pair gets the same name.
pub fn renames(text: &str, caret: &Caret, language: &str, key: Key) -> Option<Change> {
    if matches!(key, Key::Typed(sign) if !is_of_a_name(sign)) {
        return None;
    }
    let chosen = range_of(caret);
    let before = text[..chosen.start].trim_end_matches(is_of_a_name);
    let start = before.len();
    let is_a_tag = before.ends_with('<') || before.ends_with("</");
    if !is_a_tag || !text[chosen.clone()].chars().all(is_of_a_name) {
        return None;
    }
    let name = start..end_of_name(text, chosen.end);
    let gone = match key {
        Key::Typed(_) => chosen,
        _ if !chosen.is_empty() => chosen,
        Key::Backspace if chosen.start > name.start => {
            rune::edit::prev_backspace(text, chosen.start)..chosen.start
        }
        Key::Delete if chosen.start < name.end => {
            let next = text[chosen.start..].chars().next()?;
            chosen.start..chosen.start + next.len_utf8()
        }
        Key::Backspace | Key::Delete => return None,
    };
    let written = written(text, language, start.saturating_sub(2))?;
    // A name that was taken away has its place still: a tag is one that has a name.
    let is_nameless = name.is_empty();
    let marked;
    let read = match is_nameless {
        true => {
            marked = format!("{}x{}", &text[..start], &text[start..]);
            marked.as_str()
        }
        false => text,
    };
    let found = tags(read, written, start);
    let own = found.iter().position(|tag| tag.name.start == start)?;
    let mut small = String::new();
    let mut names = names(read, &found, written, &mut small);
    if is_nameless {
        names[own] = "";
    }
    let (pairs, _) = pairs(&names, &found);
    let (open, close) = pairs
        .into_iter()
        .find(|(open, close)| [*open, *close].contains(&own))?;
    let other = if own == open { close } else { open };
    let other = found[other].name.start;
    let other = other - usize::from(is_nameless && other > start);
    let new = match key {
        Key::Typed(sign) => sign.to_string(),
        Key::Backspace | Key::Delete => String::new(),
    };
    let there = other + gone.start - start..other + gone.end - start;
    let edits: Vec<Edit> = vec![(gone.clone(), new.clone()), (there, new.clone())];
    let change = Change::new(edits, None);
    let caret = moved(&change.edits, gone.start, false) + new.len();
    Some(Change {
        carets: Some(vec![Caret::caret(caret)]),
        edits: change.edits,
    })
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    type Rule = fn(&str, &Caret, &str) -> Option<Change>;

    /// The text after a rule, with the mark of the caret; `None`: the rule has nothing to say.
    fn after(rule: impl Fn(&str, &Caret) -> Option<Change>, text: &str) -> Option<String> {
        let (text, carets) = marked::read(text);
        let change = rule(&text, &carets[0])?;
        let new = super::super::change::edited(&text, &change.edits);
        let carets = change.carets_after(&carets);
        let mut shown = new;
        shown.insert(carets[0].focus, '‸');
        Some(shown)
    }

    fn check(rule: Rule, language: &str, cases: &[(&str, Option<&str>)]) {
        for (text, expected) in cases {
            let found = after(|text, caret| rule(text, caret, language), text);
            assert_eq!(found.as_deref(), *expected, "{language}: {text}");
        }
    }

    /// L1: the components of Vue and XML are written in tags too. `<Link>` is a component, `<link>` is an element without
    /// an end, and in XML every one has an end.
    #[test]
    fn l1_the_tags_of_components_and_of_xml_are_closed() {
        for (language, text, expected) in [
            ("vue", "<Link‸", Some("<Link>‸</Link>")),
            ("vue", "<link‸", None),
            ("svelte", "<Input‸", Some("<Input>‸</Input>")),
            ("astro", "<p‸", Some("<p>‸</p>")),
            ("xml", "<link‸", Some("<link>‸</link>")),
            ("xml", "<Note></note‸", None),
            ("yaml", "<p‸", None),
        ] {
            check(ends_a_tag, language, &[(text, expected)]);
        }
        check(closes, "xml", &[("<a><br><‸", Some("<a><br></br>‸"))]);
    }

    /// L20, LG-035, ED-49: `>` writes the closing tag where one is missing.
    #[test]
    fn l20_lg035_ed49_the_closing_tag_comes_with_the_end_of_the_opening_one() {
        check(
            ends_a_tag,
            "html",
            &[
                ("<div‸", Some("<div>‸</div>")),
                (
                    "<DIV class=\"a>b\"‸ text",
                    Some("<DIV class=\"a>b\">‸</DIV> text"),
                ),
                ("<div><div‸</div>", Some("<div><div>‸</div></div>")),
                ("<my-tag‸", Some("<my-tag>‸</my-tag>")),
                ("<script‸", Some("<script>‸</script>")),
                // It is there already, it needs none, it is no tag.
                ("<div‸</div>", None),
                ("<br‸", None),
                ("<‸", None),
                ("<div /‸", None),
                ("<div/‸", None),
                ("</‸", None),
                ("</div‸", None),
                ("a ‸ b", None),
                ("<!-- <div‸ -->", None),
                ("<a title=\"a ‸\">b</a>", None),
            ],
        );
        check(
            ends_a_tag,
            "typescriptreact",
            &[
                (
                    "const a = <Menu.Item key={1}‸;",
                    Some("const a = <Menu.Item key={1}>‸</Menu.Item>;"),
                ),
                ("const a = <‸;", Some("const a = <>‸</>;")),
                ("return <b><i‸</b>", Some("return <b><i>‸</i></b>")),
                // The slash is the one of a comment.
                ("a = <b /* c */‸;", Some("a = <b /* c */>‸</b>;")),
                ("const a = <b onClick={() =‸}>c</b>;", None),
                ("if (a ‸ b) {}", None),
                ("const a: Array<string‸ = [];", None),
                ("const a = (b) =‸ c;", None),
                ("const a = <img /‸;", None),
            ],
        );
        check(ends_a_tag, "typescript", &[("const a = <b‸;", None)]);
        check(ends_a_tag, "css", &[("a <b‸", None)]);
    }

    /// L20: a script of a page is code: `<` compares there; a tag of the page after it is a tag.
    #[test]
    fn l20_a_script_of_a_page_is_code() {
        check(
            ends_a_tag,
            "html",
            &[
                ("<script>\nif (a < b‸) {}\n</script>", None),
                (
                    "<script>\nif (a < b) {}\n</script><p‸",
                    Some("<script>\nif (a < b) {}\n</script><p>‸</p>"),
                ),
            ],
        );
    }

    /// L20, LG-035: `</` closes the element the caret is in, under its opening tag.
    #[test]
    fn l20_lg035_a_slash_closes_the_element() {
        check(
            closes,
            "html",
            &[
                (
                    "<ul>\n  <li>a</li>\n  <‸",
                    Some("<ul>\n  <li>a</li>\n</ul>‸"),
                ),
                ("<ul><li>a<‸", Some("<ul><li>a</li>‸")),
                ("<ul><li>a<‸></ul>", Some("<ul><li>a</li>‸</ul>")),
                ("<ul><li>a<‸</li></ul>", Some("<ul><li>a</li>‸</ul>")),
                ("<ul><li>a<‸ b</li></ul>", None),
                ("a <‸", None),
            ],
        );
        check(
            closes,
            "typescriptreact",
            &[
                (
                    "a = (\n    <Menu a={b}>\n        {c && <i />}\n        <‸\n);",
                    Some("a = (\n    <Menu a={b}>\n        {c && <i />}\n    </Menu>‸\n);"),
                ),
                ("a = <>b<‸;", Some("a = <>b</>‸;")),
                ("a = b <‸ c", None),
            ],
        );
    }

    /// L20, LG-035: `=` comes with the quotes of the value, in JSX `{` makes them the braces of a code.
    #[test]
    fn l20_lg035_an_attribute_gets_its_quotes() {
        check(
            gives_a_value,
            "html",
            &[
                ("<div class‸>", Some("<div class=\"‸\">")),
                ("<a b=\"c\" data-d‸ e>", Some("<a b=\"c\" data-d=\"‸\" e>")),
                ("<div‸>", None),
                ("<a b=\"c d‸\">", None),
                ("<a>b c‸</a>", None),
                ("<a b‸\"c\">", None),
                ("a b‸", None),
            ],
        );
        check(
            gives_a_value,
            "typescriptreact",
            &[
                ("a = <b className‸ />;", Some("a = <b className=\"‸\" />;")),
                ("a = <b>c d‸ </b>;", None),
                ("a = <b c={d e‸ } />;", None),
                ("let a‸ ;", None),
            ],
        );
        check(
            gives_a_code,
            "typescriptreact",
            &[
                ("a = <b c=\"‸\" />;", Some("a = <b c={‸} />;")),
                ("a = b + \"c=\" + \"‸\";", None),
                ("a =\"‸\";", None),
            ],
        );
        check(gives_a_code, "html", &[("<b c=\"‸\">", None)]);
    }

    /// L20: Enter between two tags opens a line between them, after one alone it goes inside.
    #[test]
    fn l20_enter_goes_inside_of_an_element() {
        let entered = |language: &'static str, text: &str| {
            after(|text, caret| enter(text, caret, language, "    "), text)
        };
        let html = |text: &str| entered("html", text);
        assert_eq!(
            html("  <div>‸</div>").as_deref(),
            Some("  <div>\n      ‸\n  </div>")
        );
        assert_eq!(
            html("<div a\n  b>‸text</div>").as_deref(),
            Some("<div a\n  b>\n    ‸text</div>")
        );
        assert_eq!(
            html("<body>‸</body>").as_deref(),
            Some("<body>\n‸\n</body>")
        );
        assert_eq!(html("<br>‸"), None);
        assert_eq!(html("</div>‸"), None);
        assert_eq!(
            entered("typescriptreact", "a = <>‸</>;").as_deref(),
            Some("a = <>\n    ‸\n</>;")
        );
        assert_eq!(entered("typescriptreact", "a = (b) =>‸"), None);
    }

    /// L20, LG-035, ED-49: a name is the one of both tags, whichever is changed.
    #[test]
    fn l20_lg035_ed49_the_name_of_one_tag_is_the_name_of_the_other() {
        let renamed = |language: &'static str, text: &str, key: Key| {
            after(|text, caret| renames(text, caret, language, key), text)
        };
        let html = |text: &str, key: Key| renamed("html", text, key);
        assert_eq!(
            html("<h1‸ a>b</h1>", Key::Backspace).as_deref(),
            Some("<h‸ a>b</h>")
        );
        assert_eq!(
            html("<h‸ a>b</h>", Key::Typed('2')).as_deref(),
            Some("<h2‸ a>b</h2>")
        );
        assert_eq!(
            html("<ul><li>a</li><‸li>b</li></ul>", Key::Delete).as_deref(),
            Some("<ul><li>a</li><‸i>b</i></ul>")
        );
        // From the closing one, and over a selection.
        assert_eq!(
            html("<b>a<b>c</b></b‸>", Key::Typed('r')).as_deref(),
            Some("<br>a<b>c</b></br‸>")
        );
        assert_eq!(
            html("<«section»>a</section>", Key::Typed('p')).as_deref(),
            Some("<p‸>a</p>")
        );
        // The name was taken away, and another one is written.
        let nameless = html("<b‸ c=\"d\">a</b>", Key::Backspace);
        assert_eq!(nameless.as_deref(), Some("<‸ c=\"d\">a</>"));
        assert_eq!(
            html("<‸ c=\"d\">a</>", Key::Typed('i')).as_deref(),
            Some("<i‸ c=\"d\">a</i>")
        );
        assert_eq!(
            renamed(
                "typescriptreact",
                "a = <Me‸nu>{b < c}</Menu>;",
                Key::Typed('x')
            )
            .as_deref(),
            Some("a = <Mex‸nu>{b < c}</Mexnu>;")
        );
        // Nothing to change with it: no pair, no name, another place.
        for (text, key) in [
            ("<b‸ a", Key::Typed('r')),
            ("<br‸>", Key::Backspace),
            ("<b‸>a</i>", Key::Typed('r')),
            ("<‸b>a</b>", Key::Backspace),
            ("<b‸>a</b>", Key::Delete),
            ("<b‸>a</b>", Key::Typed(' ')),
            ("<b a‸>c</b>", Key::Typed('r')),
            ("a‸ <b>c</b>", Key::Typed('r')),
        ] {
            assert_eq!(html(text, key), None, "{text}");
        }
        assert_eq!(
            renamed("typescriptreact", "if (a <b‸ && c) {}", Key::Typed('r')),
            None
        );
    }

    /// NFR-1: a page without closing tags is read in one go at a key.
    #[test]
    fn l20_nfr1_a_page_of_open_tags_is_read_at_once() {
        let text = format!("{}<p", "<div>\n".repeat(40_000));
        let started = std::time::Instant::now();
        let caret = Caret::caret(text.len());
        assert!(ends_a_tag(&text, &caret, "html").is_some());
        assert!(started.elapsed().as_secs() < 5);
    }
}
