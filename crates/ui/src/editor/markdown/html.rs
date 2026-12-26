//! The HTML of a Markdown text. The view of rune-kit draws none, and what is inside of it is lost: a page of a project often
//! begins with its logo and its badges in `<p align="center">`. So the tags a page is written with are rewritten as the
//! Markdown that means the same before the text is read ([`transform`]); a tag nobody knows here goes, a script goes
//! with its text. Nothing of it runs (SEC-1).

use std::{collections::HashSet, ops::Range};

use rune_kit::markdown::{InputEdit, InputTransform};

/// The longest tag that is read.
const LONGEST: usize = 1024;

/// The tags that stand on lines of their own: what is after them is another paragraph.
const BLOCKS: [&str; 22] = [
    "address",
    "article",
    "aside",
    "center",
    "details",
    "div",
    "dl",
    "figcaption",
    "figure",
    "footer",
    "header",
    "main",
    "nav",
    "ol",
    "p",
    "section",
    "summary",
    "table",
    "tbody",
    "thead",
    "tr",
    "ul",
];
/// The ones that only change how the words in them look, or say nothing a preview can show.
const PLAIN: [&str; 16] = [
    "abbr", "big", "dd", "dt", "font", "ins", "picture", "q", "small", "source", "span", "sub",
    "sup", "td", "th", "u",
];
/// The ones with signs of Markdown around their words.
const SIGNS: [(&str, &str); 11] = [
    ("b", "**"),
    ("code", "`"),
    ("del", "~~"),
    ("em", "*"),
    ("i", "*"),
    ("kbd", "`"),
    ("s", "~~"),
    ("samp", "`"),
    ("strike", "~~"),
    ("strong", "**"),
    ("tt", "`"),
];

/// What the preview, and whoever counts its blocks, reads a text with.
pub fn transform() -> InputTransform {
    InputTransform::new(edits)
}

/// How long the settings at the start of a text are, between two lines `---`: they are not a part of the page.
pub fn settings_before(text: &str) -> usize {
    /// More lines than that nobody writes there.
    const MOST: usize = 200;
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
        return 0;
    };
    let mut length = first.len();
    for (at, line) in lines.take(MOST).enumerate() {
        length += line.len();
        let words = line.trim_end();
        if words == "---" || words == "..." {
            return if at == 0 { 0 } else { length };
        }
        // A line across the page has words after it, not names with values.
        let goes_on = line.starts_with([' ', '\t', '-', '#']) || words.is_empty();
        if !goes_on && !words.contains(':') {
            return 0;
        }
    }
    0
}

/// A tag of a text.
struct Tag<'a> {
    range: Range<usize>,
    name: String,
    is_end: bool,
    /// What is between the name and `>`.
    rest: &'a str,
}

impl Tag<'_> {
    /// The value of an attribute, with the entities HTML has for the signs of its own.
    fn value(&self, name: &str) -> Option<String> {
        let mut rest = self.rest;
        loop {
            rest = rest.trim_start_matches(|sign: char| sign.is_whitespace() || sign == '/');
            let end = rest.find(|sign: char| sign.is_whitespace() || sign == '=');
            let end = end.unwrap_or(rest.len());
            if end == 0 && rest.is_empty() {
                return None;
            }
            // A sign that is no name: go over it.
            let end = end.max(rest.chars().next().map_or(1, char::len_utf8));
            let (found, after) = rest.split_at(end);
            let after = after.trim_start();
            let Some(value) = after.strip_prefix('=') else {
                rest = after;
                continue;
            };
            let value = value.trim_start();
            let (value, after) = match value.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let inside = &value[1..];
                    let end = inside.find(quote).unwrap_or(inside.len());
                    (&inside[..end], inside.get(end + 1..).unwrap_or(""))
                }
                _ => {
                    let end = value.find(char::is_whitespace).unwrap_or(value.len());
                    value.split_at(end)
                }
            };
            if found.eq_ignore_ascii_case(name) {
                let value = value.replace("&quot;", "\"").replace("&#39;", "'");
                let value = value.replace("&lt;", "<").replace("&gt;", ">");
                return Some(value.replace("&amp;", "&"));
            }
            rest = after;
        }
    }
}

/// The tag that begins at `at`, where the text has `<`.
fn tag_at(text: &str, at: usize) -> Option<Tag<'_>> {
    let inside = &text[at + 1..];
    let is_end = inside.starts_with('/');
    let names = &inside[usize::from(is_end)..];
    let length = names
        .find(|sign: char| !sign.is_ascii_alphanumeric())
        .unwrap_or(names.len());
    let (name, rest) = names.split_at(length);
    if !name.starts_with(|sign: char| sign.is_ascii_alphabetic())
        || !rest.starts_with(|sign: char| sign.is_whitespace() || sign == '/' || sign == '>')
    {
        return None;
    }
    let mut quote = None;
    for (from, sign) in rest.char_indices().take(LONGEST) {
        match (quote, sign) {
            (Some(open), _) if open == sign => quote = None,
            (None, '"' | '\'') => quote = Some(sign),
            (None, '>') => {
                let end = at + 1 + usize::from(is_end) + length + from + 1;
                return Some(Tag {
                    range: at..end,
                    name: name.to_ascii_lowercase(),
                    is_end,
                    rest: &rest[..from],
                });
            }
            _ => {}
        }
    }
    None
}

/// The tags of a text that are not in a code or in a comment.
fn tags(text: &str) -> Vec<Tag<'_>> {
    let mut tags = Vec::new();
    let mut fence: Option<&str> = None;
    // How far a comment, a code in a line or a tag that was read goes.
    let mut skipped = 0;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        let words = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|it| words.starts_with(it));
        // Signs of a code in the line itself.
        let mark =
            mark.filter(|mark| *mark == "~~~" || !words.trim_start_matches('`').contains('`'));
        match (fence, mark) {
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, Some(mark)) if skipped <= start => fence = Some(mark),
            (None, None) => {
                let mut at = start.max(skipped);
                while let Some(found) = text.get(at..end).and_then(|it| it.find(['<', '`'])) {
                    let from = at + found;
                    let rest = &text[from..];
                    if rest.starts_with('`') {
                        let length = rest.bytes().take_while(|sign| *sign == b'`').count();
                        let ticks = &rest[..length];
                        let closing = text[from + length..end].find(ticks);
                        at = from + length + closing.map_or(0, |closing| closing + length);
                    } else if rest.starts_with("<!--") {
                        let closing = rest.find("-->").map_or(rest.len(), |closing| closing + 3);
                        at = from + closing;
                    } else if let Some(tag) = tag_at(text, from) {
                        at = tag.range.end;
                        tags.push(tag);
                    } else {
                        at = from + 1;
                    }
                    skipped = skipped.max(at);
                }
            }
            _ => {}
        }
        start = end;
    }
    tags
}

/// What is written instead of the tags. The edits are in the order of the text and do not overlap.
fn edits(text: &str) -> Vec<InputEdit> {
    if !text.contains('<') {
        return Vec::new();
    }
    let tags = tags(text);
    let mut edits: Vec<InputEdit> = Vec::new();
    // The tags whose pair was written with them.
    let mut done = vec![false; tags.len()];
    for at in 0..tags.len() {
        let tag = &tags[at];
        if done[at] {
            continue;
        }
        let name = tag.name.as_str();
        let written = if name == "img" {
            picture(tag)
        } else if name == "br" {
            // At the end of a paragraph the spaces are nothing.
            let has_break = text[tag.range.end..].starts_with(['\n', '\r']);
            Some(if has_break { "  " } else { "  \n" }.to_owned())
        } else if name == "hr" {
            Some("\n\n---\n\n".to_owned())
        } else if name == "li" {
            Some(if tag.is_end { "\n" } else { "\n- " }.to_owned())
        } else if let Some(level) = level_of(name) {
            Some(match tag.is_end {
                true => "\n\n".to_owned(),
                false => format!("\n\n{} ", "#".repeat(level)),
            })
        } else if BLOCKS.contains(&name) {
            Some(if tag.is_end { "\n\n" } else { "" }.to_owned())
        } else if PLAIN.contains(&name) {
            Some(String::new())
        } else if name == "a" || SIGNS.iter().any(|(of, _)| *of == name) {
            let pair = tags[at + 1..]
                .iter()
                .position(|other| other.name == name)
                .map(|next| at + 1 + next)
                .filter(|pair| !tag.is_end && tags[*pair].is_end);
            let around = pair.and_then(|pair| {
                let inside = tag.range.end..tags[pair].range.start;
                let has_picture = tags[at + 1..pair].iter().any(|tag| {
                    tag.name == "img" && tag.value("src").is_some_and(|src| !is_far(&src))
                });
                around(tag, &text[inside], has_picture)
            });
            if let (Some(pair), Some((_, after))) = (pair, &around) {
                done[pair] = true;
                edits.push(InputEdit::new(tags[pair].range.clone(), after.clone()));
            }
            Some(around.map(|(before, _)| before).unwrap_or_default())
        } else {
            None
        };
        if let Some(written) = written {
            edits.push(InputEdit::new(tag.range.clone(), written));
        }
    }
    let written = edits.iter().map(|edit| edit.range.start).collect();
    edits.extend(indents(text, &tags, &written));
    edits.sort_by_key(|edit| edit.range.start);
    edits
}

fn level_of(name: &str) -> Option<usize> {
    let level = name.strip_prefix('h')?.parse().ok()?;
    (1..=6).contains(&level).then_some(level)
}

fn is_far(address: &str) -> bool {
    address.contains("://") || address.starts_with("//")
}

/// A picture as Markdown has it.
fn picture(tag: &Tag<'_>) -> Option<String> {
    let src = tag.value("src")?;
    if src.contains(['<', '>', '\n']) {
        return None;
    }
    let alt = tag.value("alt").unwrap_or_default();
    let alt = alt.replace(['[', ']', '\n', '\r', '\\'], " ");
    Some(format!("![{}](<{src}>)", alt.trim()))
}

/// The signs around the words of a tag: `None` where Markdown would show them as they are. A picture of the project is shown
/// itself and not as a link with its name: the view has no picture that is a link.
fn around(tag: &Tag<'_>, words: &str, has_picture: bool) -> Option<(String, String)> {
    let is_one_paragraph = !words.contains("\n\n") && !words.contains("\n\r\n");
    if words.trim().is_empty() || !is_one_paragraph {
        return None;
    }
    if tag.name == "a" {
        let address = tag.value("href")?;
        let is_whole = !address.contains(['<', '>', '\n']);
        let written = ("[".to_owned(), format!("](<{address}>)"));
        return (is_whole && !has_picture).then_some(written);
    }
    let has_edges = words.starts_with(char::is_whitespace) || words.ends_with(char::is_whitespace);
    let (_, sign) = SIGNS.iter().find(|(name, _)| *name == tag.name)?;
    let is_code = *sign == "`";
    if has_edges || is_code && (words.contains('`') || words.contains('<')) {
        return None;
    }
    Some(((*sign).to_owned(), (*sign).to_owned()))
}

/// The lines after a tag, up to an empty one, are moved to the left: what HTML has four spaces before would be a code
/// without the tag. `written`: where the tags begin that are not there any more.
fn indents(text: &str, tags: &[Tag<'_>], written: &HashSet<usize>) -> Vec<InputEdit> {
    const CODE: usize = 4;
    let mut tags = tags.iter().peekable();
    let mut moved = Vec::new();
    let mut is_inside = false;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        let words = line.trim_start_matches([' ', '\t']);
        let first = start + line.len() - words.len();
        let blanks = text[start..first].bytes();
        let indent: usize = blanks
            .map(|sign| if sign == b'\t' { CODE } else { 1 })
            .sum();
        if is_inside && indent >= CODE && !words.trim_end().is_empty() {
            moved.push(InputEdit::delete(start..first));
        }
        let mut begins = false;
        while let Some(tag) = tags.next_if(|tag| tag.range.start < end) {
            let is_first = tag.range.start == first && indent < CODE;
            begins |= is_first && written.contains(&first) && !is_in_a_line(&tag.name);
        }
        is_inside = !words.trim_end().is_empty() && (is_inside || begins);
        start = end;
    }
    moved
}

/// Whether the tag is one of the words of a line: the line it begins is a paragraph as any other.
fn is_in_a_line(name: &str) -> bool {
    name == "br" || SIGNS.iter().any(|(of, _)| *of == name)
}

#[cfg(test)]
mod tests {
    use rune_kit::markdown::{Block, Dialect, parse_with_transform};

    use super::*;

    /// The text as it is read.
    fn read(text: &str) -> String {
        let mut read = String::new();
        let mut at = 0;
        for edit in edits(text) {
            assert!(edit.range.start >= at, "{edit:?} in {text:?}");
            read.push_str(&text[at..edit.range.start]);
            read.push_str(&edit.replacement);
            at = edit.range.end;
        }
        read + &text[at..]
    }

    fn blocks(text: &str) -> Vec<Block> {
        parse_with_transform(text, Dialect::new(), &transform())
    }

    /// L5, LG-077: the head of a page of a project: the logo in the middle, the name, the badges, a line.
    #[test]
    fn l5_the_head_of_a_page_is_shown() {
        let head = "<p align=\"center\">\n    <img src=\"docs/logo.png\" alt=\"The logo\" width=\"200\">\n</p>\n\n\
                    <h1 align=\"center\">Name</h1>\n\n<div align=\"center\">\n  <a href=\"https://a.b/c?d=1&amp;e\">\
                    <img src='https://a.b/badge.svg' alt=build></a>\n  <b>fast</b><br/>and small\n</div>\n";
        let blocks = blocks(head);
        let is_logo = matches!(&blocks[0], Block::Image { src, alt, .. } if src == "docs/logo.png" && alt == "The logo");
        assert!(is_logo, "{blocks:#?}");
        assert!(
            matches!(&blocks[1], Block::Heading(1, name) if name.text == "Name"),
            "{blocks:#?}"
        );
        let Block::Para(words) = &blocks[2] else {
            panic!("{blocks:#?}");
        };
        assert_eq!(words.text, "build fast\nand small");
        assert_eq!(words.links[0].2, "https://a.b/c?d=1&e");
        assert_eq!(blocks.len(), 3, "{blocks:#?}");
    }

    /// L5: a picture of the project in a link is shown itself; a link around several paragraphs, and signs around nothing,
    /// are only their words.
    #[test]
    fn l5_a_pair_of_tags_is_written_where_markdown_reads_it() {
        for (html, markdown) in [
            ("<a href=\"b\"><img src=\"a.png\"></a>", "![](<a.png>)"),
            ("<a href=\"b\">c</a>", "[c](<b>)"),
            ("<a name=\"here\"></a>words", "words"),
            ("<a href=\"b\">c\n\nd</a>", "c\n\nd"),
            ("<b>c </b>", "c "),
            ("<kbd>⌘</kbd>", "`⌘`"),
            ("<code>a`b</code>", "a`b"),
            ("a</b>", "a"),
            ("<summary>More</summary>", "More\n\n"),
            ("<img alt=\"no file\">", "<img alt=\"no file\">"),
            ("<my-tag>a</my-tag>", "<my-tag>a</my-tag>"),
            ("<div>\n    a\n  b\n\n    c</div>", "\na\n  b\n\n    c\n\n"),
            ("1. a\n\n    <p>\n    b", "1. a\n\n    \n    b"),
            ("```<p>``` <u>a</u>", "```<p>``` a"),
        ] {
            assert_eq!(read(html), markdown, "{html}");
        }
    }

    /// L5, SEC-1: what is in a code or in a comment is left alone, and no script is shown or run.
    #[test]
    fn l5_sec1_a_code_a_comment_and_a_script() {
        for text in [
            "`<b>` and ``a ` <b>``",
            "```html\n<p>\n```",
            "~~~\n<img src=\"a\">\n~~~",
            "<!-- <img src=\"a.png\">\n<p> -->",
            "a < b, c <d and <3",
            // It is inside of the item.
            "- a\n\n    <my-tag>\n    b",
            "<https://a.b>",
        ] {
            assert_eq!(read(text), text);
        }
        assert_eq!(read("<!-- a -->\n<p>b</p>"), "<!-- a -->\nb\n\n");
        assert!(blocks("<script>\nalert(1)\n</script>").is_empty());
        assert!(blocks("<div>\n<style>\na {}\n</style>\n</div>").is_empty());
    }

    /// L5: the settings of a page before its text are not shown; a line across the page is.
    #[test]
    fn l5_the_settings_before_the_text() {
        let text = "---\ntitle: One\ntags:\n  - a\n---\n# One\n";
        assert_eq!(&text[settings_before(text)..], "# One\n");
        for text in [
            "# One\n",
            "---\n\nwords\n\n---\n",
            "---\n---\n",
            "---\ntitle: One\n",
            "",
        ] {
            assert_eq!(settings_before(text), 0, "{text:?}");
        }
    }

    /// NFR-1: a text of signs that begin a tag and never end one is read in one go.
    #[test]
    fn l5_nfr1_a_text_of_open_tags_is_read_at_once() {
        let started = std::time::Instant::now();
        assert!(edits(&"<a ".repeat(20_000)).is_empty());
        assert_eq!(edits(&"<b>".repeat(20_000)).len(), 20_000);
        assert!(edits(&"<!--".repeat(20_000)).is_empty());
        assert!(started.elapsed().as_secs() < 5);
    }
}
