//! What folds in a text (ED-4, E35, docs/decisions/0180): the brackets, the comments, the imports, the elements of JSX and
//! HTML and the regions a person marks in comments, by the structure of the code ([`Structure`]); the headings and the
//! fences of Markdown; the indented lines of another language. It takes no state and runs on a thread of the core.

use std::{cmp::Reverse, ops::Range};

use crate::editor::structure::{self, Custom, Structure, custom};

/// What a region is, for its placeholder and for what folds by itself when a file opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `{` to `}`.
    Block,
    /// The block of a function or of a method.
    Body,
    /// `[` to `]`.
    List,
    Comment,
    Documentation,
    /// The imports at the start of a module, more than one.
    Imports,
    /// Between `region` and `endregion` in comments.
    Custom,
    /// An element of JSX or HTML, but its name.
    Element,
    /// What is under a heading, in a fence of Markdown or is indented more than a line.
    Section,
}

/// A part of the text that folds: it begins on one line and ends on another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub kind: Kind,
    /// The bytes the placeholder stands for.
    pub hidden: Range<usize>,
    /// The lines of the first and of the last of these bytes, from zero.
    pub first: usize,
    pub last: usize,
}

/// What folds in a text of a language of the contract, by the place where it begins, the wider first.
pub fn regions(language: &str, text: &str) -> Vec<Region> {
    regions_of(&Structure::of(language, text), language, text)
}

/// [`regions`] of a text whose structure was read already.
pub fn regions_of(structure: &Structure, language: &str, text: &str) -> Vec<Region> {
    let lines = Lines::of(text);
    let mut found = match language {
        "plaintext" => return Vec::new(),
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" | "json" | "jsonc"
        | "css" | "scss" | "less" | "postcss" | "html" | "vue" | "svelte" | "astro" | "xml" => {
            of_the_code(structure, text)
        }
        "markdown" => of_markdown(text),
        // A language of a plugin: its lines say the structure.
        _ => of_the_indentation(text),
    };
    found.sort_by_key(|(_, hidden)| (hidden.start, Reverse(hidden.end)));
    found.dedup_by(|(_, next), (_, kept)| next == kept);
    let regions = found.into_iter();
    let regions = regions.filter_map(|(kind, hidden)| {
        let (first, last) = lines.of_range(&hidden)?;
        Some(Region {
            kind,
            hidden,
            first,
            last,
        })
    });
    regions.collect()
}

/// What the grammar of a plugin says folds in a text of its language, by the lines (PL-11): from the end of the first line to
/// the end of the last one, or to the closing bracket that the last one begins with, which is seen behind the placeholder.
pub fn of_the_grammar(text: &str, folds: &[(usize, usize)], closing: &[String]) -> Vec<Region> {
    let lines = Lines::of(text);
    let whole = |line: usize| {
        let start = *lines.0.get(line)?;
        let end = lines.0.get(line + 1).map_or(text.len(), |next| next - 1);
        Some(start..end)
    };
    let regions = folds.iter().filter_map(|(first, last)| {
        let (from, to) = (whole(*first)?.end, whole(*last)?);
        let content = text[to.clone()].trim_start();
        let is_closed = closing
            .iter()
            .any(|close| content.starts_with(close.as_str()));
        let end = match is_closed {
            true => to.end - content.len(),
            false => to.end,
        };
        (first < last).then_some(Region {
            kind: Kind::Section,
            hidden: from..end,
            first: *first,
            last: *last,
        })
    });
    regions.collect()
}

/// Where the lines of a text begin.
struct Lines(Vec<usize>);

impl Lines {
    fn of(text: &str) -> Self {
        let feeds = text.bytes().enumerate();
        let feeds = feeds.filter(|(_, byte)| *byte == b'\n');
        Self(
            std::iter::once(0)
                .chain(feeds.map(|(at, _)| at + 1))
                .collect(),
        )
    }

    /// The line of a byte.
    fn at(&self, at: usize) -> usize {
        self.0.partition_point(|start| *start <= at) - 1
    }

    /// The lines where a range begins and ends; `None` for one line.
    fn of_range(&self, range: &Range<usize>) -> Option<(usize, usize)> {
        let first = self.at(range.start);
        let next = self.0.get(first + 1)?;
        (*next <= range.end).then(|| (first, self.at(range.end)))
    }
}

/// The parts of a code that fold.
fn of_the_code(structure: &Structure, text: &str) -> Vec<(Kind, Range<usize>)> {
    let mut found = Vec::new();
    for (at, node) in structure.nodes().iter().enumerate() {
        let range = node.range();
        match node.kind {
            structure::Kind::Braces => {
                let kind = match structure.is_a_function(text, at) {
                    true => Kind::Body,
                    false => Kind::Block,
                };
                found.push((kind, range));
            }
            structure::Kind::Brackets => found.push((Kind::List, range)),
            // One that nothing ends yet is being typed: the rest of the text is no comment.
            structure::Kind::BlockComment if is_open(text, &range) => {}
            structure::Kind::BlockComment => {
                let is_documentation = text[range.clone()].starts_with("/**");
                let kind = match is_documentation {
                    true => Kind::Documentation,
                    false => Kind::Comment,
                };
                found.push((kind, range));
            }
            // All but `<name` and the last `>`; the tag is right behind its element.
            structure::Kind::Element => {
                let tag = structure.nodes().get(at + 1);
                let name = tag.map_or(range.start, |tag| tag.opening().end);
                found.push((Kind::Element, name..range.end - 1));
            }
            _ => {}
        }
    }
    let imports = structure.imports.iter().cloned();
    found.extend(imports.map(|range| (Kind::Imports, range)));
    let customs = structure.customs.iter().cloned();
    found.extend(customs.map(|range| (Kind::Custom, range)));
    found
}

/// Whether a comment goes on to the end of the text because nothing ends it.
fn is_open(text: &str, comment: &Range<usize>) -> bool {
    let inside = &text[comment.clone()];
    let ends = |start: &str, end: &str| {
        let inside = inside.strip_prefix(start);
        inside.is_some_and(|inside| inside.ends_with(end))
    };
    comment.end == text.len() && !ends("/*", "*/") && !ends("<!--", "-->")
}

/// The longest text of a comment that its placeholder has.
const LONGEST: usize = 80;

/// What stands for a folded region, as the reference has it.
pub fn placeholder(region: &Region, text: &str) -> String {
    let hidden = text.get(region.hidden.clone()).unwrap_or_default();
    match region.kind {
        Kind::Block | Kind::Body => "{...}".into(),
        Kind::List => "[...]".into(),
        Kind::Comment if hidden.starts_with("<!--") => "<!--...-->".into(),
        Kind::Comment => "/*...*/".into(),
        Kind::Documentation => {
            let mut lines = hidden.trim_start_matches("/**").lines();
            let first = lines.find_map(|line| {
                let line = line.trim().trim_end_matches("*/").trim_start_matches('*');
                Some(line.trim()).filter(|line| !line.is_empty())
            });
            match first {
                Some(first) => format!("/** {} ...*/", cut(first)),
                None => "/**...*/".into(),
            }
        }
        Kind::Custom => {
            let first = hidden.lines().next().unwrap_or_default();
            match custom(first) {
                Some(Custom::Begins(name)) if !name.is_empty() => cut(name).to_owned(),
                _ => "...".into(),
            }
        }
        Kind::Imports | Kind::Element | Kind::Section => "...".into(),
    }
}

fn cut(text: &str) -> &str {
    let end = text.char_indices().nth(LONGEST);
    end.map_or(text, |(end, _)| &text[..end])
}

/// The lines of a text: where each starts and ends.
fn lines(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut start = 0;
    text.split('\n').map(move |line| {
        let range = start..start + line.len();
        start = range.end + 1;
        range
    })
}

/// The headings with what is under them, and the fences.
fn of_markdown(text: &str) -> Vec<(Kind, Range<usize>)> {
    let mut found = Vec::new();
    // The headings that did not end yet: the level and the end of the line.
    let mut headings: Vec<(usize, usize)> = Vec::new();
    let mut fence: Option<(&str, usize)> = None;
    let mut last = 0;
    for line in lines(text) {
        let content = &text[line.clone()];
        let trimmed = content.trim_start();
        let mut marks = ["```", "~~~"].into_iter();
        if let Some((mark, from)) = fence {
            if trimmed.starts_with(mark) {
                found.push(from..line.end);
                fence = None;
            }
        } else if let Some(mark) = marks.find(|mark| trimmed.starts_with(mark)) {
            fence = Some((mark, line.end));
        } else {
            let level = content.bytes().take_while(|&byte| byte == b'#').count();
            let after = content[level..].chars().next();
            if (1..=6).contains(&level) && after.is_none_or(char::is_whitespace) {
                while let Some((_, from)) = headings.pop_if(|(of, _)| *of >= level) {
                    found.push(from..last);
                }
                headings.push((level, line.end));
            }
        }
        if !trimmed.is_empty() {
            last = line.end;
        }
    }
    found.extend(headings.into_iter().map(|(_, from)| from..last));
    let found = found.into_iter().filter(|range| !range.is_empty());
    found.map(|range| (Kind::Section, range)).collect()
}

/// A line with the lines after it that are indented more.
fn of_the_indentation(text: &str) -> Vec<(Kind, Range<usize>)> {
    let mut found = Vec::new();
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut last = 0;
    for line in lines(text) {
        let content = &text[line.clone()];
        let indentation = content.len() - content.trim_start().len();
        if indentation == content.len() {
            continue;
        }
        while let Some((_, from)) = open.pop_if(|(of, _)| *of >= indentation) {
            found.push(from..last);
        }
        last = line.end;
        open.push((indentation, last));
    }
    found.extend(open.into_iter().map(|(_, from)| from..last));
    let found = found.into_iter().filter(|range| !range.is_empty());
    found.map(|range| (Kind::Section, range)).collect()
}

#[cfg(test)]
mod tests;
