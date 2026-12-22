//! The documentation of a provider in a popup (NAV-2): the part of Markdown that language servers write — paragraphs,
//! headings, blocks of code with the colors of the editor, lists, `code`, **strong**, *emphasis*, links by their text.
//! Everything else stays as it is written.
//!
//! rune-kit has a whole Markdown view behind its feature `markdown`, which brings one more crate of Rune into the
//! program: whether to take it is a question to the owner (docs/decisions/0162).

use std::ops::Range as Offsets;

use rune::{Color, El, Span, TextStyle, col, rich};
use rune_kit::syntax::Highlighter;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::super::code;

/// A part of the documentation, from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph(Line),
    Heading(Line),
    /// An item of a list with what stands before it: `•`, `1.`.
    Item(String, Line),
    Code {
        language: Option<String>,
        text: String,
    },
}

/// Text without the marks of Markdown, and what they said about its parts, in bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub marks: Vec<(Offsets<usize>, Mark)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Strong,
    Emphasis,
    Code,
    Link,
}

/// The blocks of a text in Markdown.
pub fn blocks(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph = String::new();
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(fence) = fence(trimmed) {
            end(&mut paragraph, &mut blocks);
            let language = trimmed[fence.len()..].split_whitespace().next();
            let mut text = String::new();
            for line in lines.by_ref() {
                if line.trim() == fence {
                    break;
                }
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(line);
            }
            if !text.trim().is_empty() {
                blocks.push(Block::Code {
                    language: language.map(str::to_owned),
                    text,
                });
            }
        } else if trimmed.is_empty() || is_rule(trimmed) {
            end(&mut paragraph, &mut blocks);
        } else if let Some(heading) = heading(trimmed) {
            end(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading(inline(heading)));
        } else if let Some((marker, item)) = item(trimmed) {
            end(&mut paragraph, &mut blocks);
            blocks.push(Block::Item(marker, inline(item)));
        } else {
            // A line goes on the paragraph; two spaces or a backslash at its end are a break.
            let breaks = line.ends_with("  ") || line.ends_with('\\');
            paragraph.push_str(trimmed.trim_end_matches('\\'));
            paragraph.push(if breaks { '\n' } else { ' ' });
        }
    }
    end(&mut paragraph, &mut blocks);
    blocks
}

fn end(paragraph: &mut String, blocks: &mut Vec<Block>) {
    let text = std::mem::take(paragraph);
    if !text.trim().is_empty() {
        blocks.push(Block::Paragraph(inline(text.trim())));
    }
}

fn fence(line: &str) -> Option<&'static str> {
    ["```", "~~~"]
        .into_iter()
        .find(|fence| line.starts_with(fence))
}

/// A line between parts: three or more of one mark.
fn is_rule(line: &str) -> bool {
    line.len() >= 3
        && ['-', '*', '_']
            .iter()
            .any(|mark| line.chars().all(|character| character == *mark))
}

fn heading(line: &str) -> Option<&str> {
    let text = line.trim_start_matches('#');
    let level = line.len() - text.len();
    ((1..=6).contains(&level) && text.starts_with(' ')).then(|| text.trim())
}

fn item(line: &str) -> Option<(String, &str)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(text) = line.strip_prefix(bullet) {
            return Some(("•".into(), text.trim()));
        }
    }
    let (number, text) = line.split_once(". ")?;
    let is_number = !number.is_empty() && number.chars().all(|digit| digit.is_ascii_digit());
    is_number.then(|| (format!("{number}."), text.trim()))
}

/// The text of a line without its marks. A mark without its pair stays as text.
fn inline(source: &str) -> Line {
    let mut line = Line::default();
    push(source, &mut line);
    line
}

fn push(source: &str, line: &mut Line) {
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        if let Some((inner, mark, after)) = marked(rest, line.text.chars().next_back()) {
            let start = line.text.len();
            match mark {
                Mark::Code => line.text.push_str(inner),
                _ => push(inner, line),
            }
            line.marks.push((start..line.text.len(), mark));
            rest = after;
            continue;
        }
        let mut taken = first.len_utf8();
        if first == '\\'
            && let Some(escaped) = rest[1..].chars().next()
            && escaped.is_ascii_punctuation()
        {
            line.text.push(escaped);
            taken += 1;
        } else {
            line.text.push(first);
        }
        rest = &rest[taken..];
    }
}

/// What a mark at the start of `rest` has inside, and what goes after it; `before` is the character before it.
fn marked(rest: &str, before: Option<char>) -> Option<(&str, Mark, &str)> {
    if rest.starts_with('`') {
        let ticks = &rest[..rest.len() - rest.trim_start_matches('`').len()];
        let inner = &rest[ticks.len()..];
        let end = inner.find(ticks)?;
        return Some((inner[..end].trim(), Mark::Code, &inner[end + ticks.len()..]));
    }
    if let Some(link) = rest.strip_prefix('[') {
        let (label, after) = link.split_once("](")?;
        let end = after.find(')')?;
        return (!label.contains('\n')).then_some((label, Mark::Link, &after[end + 1..]));
    }
    for (mark, kind) in [
        ("**", Mark::Strong),
        ("__", Mark::Strong),
        ("*", Mark::Emphasis),
        ("_", Mark::Emphasis),
    ] {
        let Some(inner) = rest.strip_prefix(mark) else {
            continue;
        };
        // `snake_case` is a name, and `2 * 3` a product.
        let inside_a_word = mark.starts_with('_') && before.is_some_and(char::is_alphanumeric);
        if inside_a_word || inner.starts_with(char::is_whitespace) {
            return None;
        }
        let end = inner.find(mark).filter(|end| *end > 0)?;
        return Some((&inner[..end], kind, &inner[end + mark.len()..]));
    }
    None
}

/// The documentation as a column of its blocks; what does not fit in a line goes on the next one.
pub fn view(markdown: &str, look: &Look) -> El {
    let mut column = col().gap(6.);
    for block in blocks(markdown) {
        column = column.child(block_view(&block, look));
    }
    column
}

fn block_view(block: &Block, look: &Look) -> El {
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    match block {
        Block::Paragraph(line) => line_view(line, style, look),
        Block::Heading(line) => line_view(line, TextStyle::new(UI_TEXT_SIZE, 650.), look),
        Block::Item(marker, line) => {
            let prefix = format!("{marker} ");
            let shift = prefix.len();
            let marks = line.marks.iter();
            let shifted = Line {
                text: prefix + &line.text,
                marks: marks
                    .map(|(range, mark)| (range.start + shift..range.end + shift, *mark))
                    .collect(),
            };
            line_view(&shifted, style, look)
        }
        Block::Code { language, text } => {
            let highlights = Highlighter::default().highlight(language.as_deref(), text);
            let spans = code::syntax_theme(look).spans(&highlights, 0);
            rich(text.clone(), spans)
                .font(TextStyle::new(look.code_size.min(UI_TEXT_SIZE), 400.).mono())
                .color(look.text())
                .wrap()
        }
    }
}

fn line_view(line: &Line, style: TextStyle, look: &Look) -> El {
    let spans = line.marks.iter().map(|(range, mark)| {
        let span = Span::new(range.start, range.end);
        match mark {
            Mark::Strong => span.weight(650.),
            Mark::Emphasis => span.italic(),
            Mark::Code => span.mono().bg(muted_ground(look), 2.),
            Mark::Link => span.color(look.color(ColorRole::Link)),
        }
    });
    rich(line.text.clone(), spans.collect())
        .font(style)
        .color(look.text())
        .wrap()
}

fn muted_ground(look: &Look) -> Color {
    look.color(ColorRole::MutedBackground)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of a mark in its line.
    fn marked_texts(line: &Line) -> Vec<(&str, Mark)> {
        let marks = line.marks.iter();
        marks
            .map(|(range, mark)| (&line.text[range.clone()], *mark))
            .collect()
    }

    /// NAV-2: what a server writes about a name — its declaration as code, a paragraph, its parameters.
    #[test]
    fn rs1_nav2_the_documentation_is_read_as_its_blocks() {
        let blocks = blocks(
            "```typescript\nfunction greet(name: string): void\n```\n\nSays **hello** to\nsomeone.\n\n*@param* `name` — who  \n*@returns* nothing\n\n---\n## See\n- [the guide](https://example.com/a)\n2. two",
        );
        let [
            Block::Code { language, text },
            Block::Paragraph(says),
            Block::Paragraph(tags),
            Block::Heading(see),
            Block::Item(bullet, guide),
            Block::Item(number, two),
        ] = &blocks[..]
        else {
            panic!("{blocks:#?}");
        };
        assert_eq!(language.as_deref(), Some("typescript"));
        assert_eq!(text, "function greet(name: string): void");
        assert_eq!(says.text, "Says hello to someone.", "a line goes on");
        assert_eq!(marked_texts(says), [("hello", Mark::Strong)]);
        assert_eq!(tags.text, "@param name — who\n@returns nothing");
        assert_eq!(
            marked_texts(tags),
            [
                ("@param", Mark::Emphasis),
                ("name", Mark::Code),
                ("@returns", Mark::Emphasis)
            ]
        );
        assert_eq!(see.text, "See");
        assert_eq!((bullet.as_str(), guide.text.as_str()), ("•", "the guide"));
        assert_eq!(marked_texts(guide), [("the guide", Mark::Link)]);
        assert_eq!((number.as_str(), two.text.as_str()), ("2.", "two"));
    }

    /// A mark without its pair, a name with `_`, a product and an escaped mark are text; code keeps its marks.
    #[test]
    fn rs1_nav2_marks_that_are_text_stay() {
        for (source, text) in [
            ("a * b * c", "a * b * c"),
            ("snake_case_name", "snake_case_name"),
            ("one `two", "one `two"),
            ("\\*not\\* so", "*not* so"),
            ("[no link]", "[no link]"),
            ("дом_и_сад", "дом_и_сад"),
        ] {
            let line = inline(source);
            assert_eq!(line.text, text, "{source}");
            assert_eq!(line.marks, [], "{source}");
        }
        let line = inline("`a **b** c`");
        assert_eq!(marked_texts(&line), [("a **b** c", Mark::Code)]);
    }
}
