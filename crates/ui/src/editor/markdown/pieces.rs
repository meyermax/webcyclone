//! Where the blocks that the view of rune-kit shows — a heading, a paragraph, a list, a table — begin in the text: what
//! the text and its preview are scrolled together by. The view does not tell where a block begins, but it tells the place
//! of every word it shows, in the order of the text ([`Rendered`]), and the words are the ones of the blocks it parsed.

use rune_kit::markdown::{Block, Dialect, InputTransform, Rendered, parse_cached_with_transform};

use super::html;
use crate::seen::said;

/// The blocks of a preview in the lines of its text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pieces {
    /// The line each block begins on, from zero.
    starts: Vec<f32>,
    /// How many lines the text has.
    lines: f32,
    /// The names of the headings as a link has them after `#`, each with its block.
    headings: Vec<(String, usize)>,
}

impl Pieces {
    /// Of a text whose `body` is shown, after `before` lines that are not.
    pub fn of(body: &str, before: usize, transform: &InputTransform) -> Self {
        let blocks = parse_cached_with_transform(body, Dialect::new(), transform);
        let rendered = Rendered::new_with_transform(body, Dialect::new(), transform);
        let shown: Vec<&str> = rendered.texts().collect();
        let mut next = 0;
        // The place of the first word of each block; a line across the page and a picture may have none.
        let mut firsts: Vec<Option<usize>> = Vec::with_capacity(blocks.len());
        for block in blocks.iter() {
            let mut words = Vec::new();
            words_of(std::slice::from_ref(block), &mut words);
            let mut first = None;
            for words in words {
                if shown.get(next).is_some_and(|shown| is_same(shown, words)) {
                    first = first.or(Some(next));
                    next += 1;
                }
            }
            firsts.push(first.and_then(|at| {
                let length = shown[at].chars().next().map_or(1, char::len_utf8);
                let places = rendered.source_ranges(body, at, 0..length);
                places.first().map(|place| place.start)
            }));
        }
        let lines = Lines::of(body);
        let known = blocks.iter().zip(&firsts).map(|(block, first)| {
            let line = lines.of_byte((*first)?);
            let is_code = matches!(block, Block::Code(_) | Block::Diff(_) | Block::Mermaid(_));
            let has_fence = is_code && line > 0 && is_fence(lines.text(line - 1));
            Some((line - usize::from(has_fence)) as f32)
        });
        let count = lines.starts.len();
        let starts = between(known.collect(), count as f32);
        let before = before as f32;
        Self {
            starts: starts.into_iter().map(|line| line + before).collect(),
            lines: count as f32 + before,
            headings: headings(&blocks),
        }
    }

    pub fn count(&self) -> usize {
        self.starts.len()
    }

    fn end_of(&self, block: usize) -> f32 {
        let next = self.starts.get(block + 1);
        next.copied().unwrap_or(self.lines)
    }

    /// The block a line is in and how much of the block is before it; `None` when there are no blocks. The empty lines
    /// after a block are of it.
    pub fn at(&self, line: f32) -> Option<(usize, f32)> {
        let last = self.starts.len().checked_sub(1)?;
        let next = self.starts.partition_point(|start| *start <= line);
        let block = next.saturating_sub(1).min(last);
        let (start, end) = (self.starts[block], self.end_of(block));
        let share = (line - start) / (end - start).max(f32::EPSILON);
        Some((block, share.clamp(0., 1.)))
    }

    /// The line at a place of a block.
    pub fn line_of(&self, block: usize, share: f32) -> Option<f32> {
        let start = self.starts.get(block)?;
        Some(start + share.clamp(0., 1.) * (self.end_of(block) - start))
    }

    /// The block of a heading by the name a link has after `#`.
    pub fn heading(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        let mut headings = self.headings.iter();
        headings.find(|(of, _)| *of == name).map(|(_, at)| *at)
    }
}

/// The lines of a text by its bytes.
struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn of(text: &'a str) -> Self {
        let breaks = text.match_indices('\n').map(|(at, _)| at + 1);
        Self {
            text,
            starts: std::iter::once(0).chain(breaks).collect(),
        }
    }

    fn of_byte(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at) - 1
    }

    fn text(&self, line: usize) -> &'a str {
        let end = self.starts.get(line + 1).copied();
        &self.text[self.starts[line]..end.unwrap_or(self.text.len())]
    }
}

fn is_fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("```") || line.starts_with("~~~")
}

/// The texts of some blocks, in the order they are shown.
fn words_of<'a>(blocks: &'a [Block], words: &mut Vec<&'a str>) {
    for block in blocks {
        match block {
            Block::Para(inline) | Block::Heading(_, inline) => words.push(&inline.text),
            Block::Code(code) | Block::Diff(code) | Block::Mermaid(code) => words.push(code),
            Block::Image { alt, .. } => words.push(alt),
            Block::Table(table) => {
                let cells = table.head.iter().chain(table.rows.iter().flatten());
                words.extend(cells.map(|cell| cell.text.as_str()));
            }
            Block::Quote(inner) => words_of(inner, words),
            Block::List { items, .. } => items.iter().for_each(|item| words_of(item, words)),
            Block::Rule => {}
        }
    }
}

/// Whether the words that are shown are the ones of a block. The view adds thin spaces around the code in a line, which
/// have no place in the text: only the letters count.
fn is_same(shown: &str, of_the_block: &str) -> bool {
    if shown == of_the_block {
        return true;
    }
    let letters = |text: &str| -> Vec<char> {
        let letters = text.chars().filter(|letter| letter.is_alphanumeric());
        letters.collect()
    };
    let shown = letters(shown);
    !shown.is_empty() && shown == letters(of_the_block)
}

/// The blocks whose lines are not known stand evenly between the ones that are; no block begins before another one that
/// is above it.
fn between(known: Vec<Option<f32>>, end: f32) -> Vec<f32> {
    let mut starts = Vec::with_capacity(known.len());
    let mut last = 0_f32;
    let mut at = 0;
    while at < known.len() {
        if let Some(line) = known[at] {
            last = last.max(line);
            starts.push(last);
            at += 1;
            continue;
        }
        let next = known[at..].iter().position(Option::is_some);
        let count = next.unwrap_or(known.len() - at);
        let to = known.get(at + count).copied().flatten().unwrap_or(end);
        // The first block of a text begins where the text does.
        let (parts, first) = match at {
            0 => (count, 0),
            _ => (count + 1, 1),
        };
        let step = (to.max(last) - last) / parts as f32;
        starts.extend((0..count).map(|part| last + step * (part + first) as f32));
        last = starts.last().copied().unwrap_or(last);
        at += count;
    }
    starts
}

/// A heading of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// From one.
    pub level: u8,
    pub words: String,
    /// What a link has after `#`.
    pub name: String,
}

/// The headings of a whole text, from its top.
pub fn outline(text: &str) -> Vec<Heading> {
    let body = &text[html::settings_before(text)..];
    let blocks = parse_cached_with_transform(body, Dialect::new(), &html::transform());
    let named = headings(&blocks).into_iter();
    let headings = named.filter_map(|(name, at)| match &blocks[at] {
        Block::Heading(level, inline) => Some(Heading {
            level: *level,
            words: said(&inline.text),
            name,
        }),
        _ => None,
    });
    headings.collect()
}

/// The line of a heading of a whole text, by the name a link has after `#`; from zero.
pub fn line_of(text: &str, name: &str) -> Option<u32> {
    let start = html::settings_before(text);
    let before = text[..start].matches('\n').count();
    let pieces = Pieces::of(&text[start..], before, &html::transform());
    let line = pieces.line_of(pieces.heading(name)?, 0.)?;
    Some(line as u32)
}

/// The headings of the text by the names GitHub gives them: small letters, `-` for a space, no other signs, and a number
/// after a name that was there before.
fn headings(blocks: &[Block]) -> Vec<(String, usize)> {
    let mut headings: Vec<(String, usize)> = Vec::new();
    for (at, block) in blocks.iter().enumerate() {
        let Block::Heading(_, inline) = block else {
            continue;
        };
        let name = name_of(&inline.text);
        let is_free = |name: &str| headings.iter().all(|(of, _)| of != name);
        let numbered = (1..).map(|number| format!("{name}-{number}"));
        let name = std::iter::once(name.clone())
            .chain(numbered)
            .find(|name| is_free(name));
        headings.extend(name.map(|name| (name, at)));
    }
    headings
}

/// The name of a heading.
pub fn name_of(heading: &str) -> String {
    let heading = heading.trim().to_lowercase();
    let signs = heading.chars().filter_map(|sign| match sign {
        ' ' => Some('-'),
        '-' | '_' => Some(sign),
        _ => sign.is_alphanumeric().then_some(sign),
    });
    signs.collect()
}

#[cfg(test)]
mod tests {
    use super::super::html;
    use super::*;

    fn of(text: &str) -> Pieces {
        Pieces::of(text, 0, &html::transform())
    }

    /// L5, LG-077: each block begins on its line: a list on its first item, a code on its fence, a table on its head, a
    /// line across the page and a picture between their neighbors.
    #[test]
    fn l5_lg077_the_blocks_begin_on_their_lines() {
        let text = "# One\n\nsome `code` in\na paragraph\n\n- a\n- b\n  - c\n\n```rust\nlet a = 1;\n```\n\n---\n\n\
                    | a | b |\n|---|---|\n| 1 | 2 |\n\n> said\n\n![](a.png)\n\nend\n";
        let pieces = of(text);
        assert_eq!(
            pieces.starts,
            [0., 2., 5., 9., 12., 15., 19., 21., 23.],
            "{pieces:?}"
        );
        assert_eq!(pieces.count(), 9);
        assert_eq!(pieces.at(0.), Some((0, 0.)));
        assert_eq!(pieces.at(3.), Some((1, 1. / 3.)));
        assert_eq!(pieces.line_of(1, 1. / 3.), Some(3.));
        // Under the last line, and in a text without blocks.
        assert_eq!(pieces.at(100.), Some((8, 1.)));
        assert_eq!(of("").at(0.), None);
        // The lines that are not shown are counted.
        let later = Pieces::of(text, 3, &html::transform());
        assert_eq!(later.at(3.), Some((0, 0.)));
        assert_eq!(later.at(12.), Some((3, 0.)));
    }

    /// L5: every block of a text of any kind has a line, and they go down the text.
    #[test]
    fn l5_the_lines_of_the_blocks_go_down() {
        let text = "![a](b.png)\n\n---\n\n***\n\n1. one\n\n   two\n\n   ```\n   code\n   ```\n\n[link]\n\n[link]: https://a.b\n\n\
                    <div>\n\nin a div\n\n</div>\n\nA heading\n===\n\n    indented\n\n**`a`** — *b*\n";
        let pieces = of(text);
        let blocks = parse_cached_with_transform(text, Dialect::new(), &html::transform());
        assert_eq!(pieces.count(), blocks.len());
        assert!(
            pieces.starts.windows(2).all(|pair| pair[0] <= pair[1]),
            "{pieces:?}"
        );
        let last = pieces.starts.last().unwrap();
        assert_eq!(*last, 29., "{pieces:?}");
        for block in 0..pieces.count() {
            let line = pieces.line_of(block, 0.).unwrap();
            assert!((0. ..31.).contains(&line), "{block}: {line}");
        }
    }

    /// L5: a link to a heading has its name as GitHub makes it.
    #[test]
    fn l5_a_heading_is_found_by_its_name() {
        let pieces = of("# What's New?\n\n## Установка и запуск\n\na\n\n## Usage\n\n## `Usage`\n");
        assert_eq!(pieces.heading("whats-new"), Some(0));
        assert_eq!(pieces.heading("Установка-и-запуск"), Some(1));
        assert_eq!(pieces.heading("usage"), Some(3));
        assert_eq!(pieces.heading("usage-1"), Some(4));
        assert_eq!(pieces.heading("nothing"), None);
    }
}
