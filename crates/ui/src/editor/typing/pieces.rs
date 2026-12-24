//! Whole lines of the code that go to another place or to another depth (E7, E28, docs/decisions/0178), and the words the
//! statements of JavaScript begin with.

use std::ops::Range;

use super::change::{each_line, indentation, line_end, line_start};
use crate::editor::structure::{Context, Kind, Level, Node, Part, Separated, Structure};

/// The statements with blocks another statement goes into and out of.
pub const CONTROL: [&str; 6] = ["if", "for", "while", "do", "try", "with"];

/// The word a piece begins with; empty when it begins with a sign.
pub fn first_word(piece: &str) -> &str {
    let end = piece.find(|one: char| !one.is_alphanumeric() && one != '_' && one != '$');
    &piece[..end.unwrap_or(piece.len())]
}

/// Whether a statement has a block that belongs to the code around it, unlike the one of a function or of a class.
pub fn is_control(statement: &str) -> bool {
    CONTROL.contains(&first_word(statement)) || statement.starts_with('{')
}

/// The levels of a place. For the structure a `;` ends a statement, so the `else` of `if (a) b(); else c();` is one of its
/// own; here it is of its `if`.
pub fn levels_of(structure: &Structure, text: &str, at: usize) -> Vec<Level> {
    let mut levels = structure.levels(text, at);
    for level in &mut levels {
        if level.separated != Separated::AsStatements {
            continue;
        }
        let mut parts: Vec<Part> = Vec::with_capacity(level.parts.len());
        let mut here = 0;
        for (nth, part) in level.parts.drain(..).enumerate() {
            match parts.last_mut() {
                Some(before) if first_word(&text[part.range.clone()]) == "else" => {
                    before.range.end = part.range.end;
                }
                _ => parts.push(part),
            }
            if nth == level.at {
                here = parts.len() - 1;
            }
        }
        level.parts = parts;
        level.at = here;
    }
    levels
}

/// The lines of a part with the comments above it, when nothing else is on them but the sign behind it and a comment.
pub fn whole_lines(text: &str, part: &Part) -> Option<Range<usize>> {
    let start = line_start(text, part.from);
    let end = line_end(text, part.range.end);
    let behind = text[part.range.end..end].trim();
    let behind = behind.trim_start_matches([',', ';']).trim_start();
    let is_a_comment =
        behind.starts_with("//") || behind.starts_with("/*") && behind.ends_with("*/");
    let is_alone = text[start..part.from].trim().is_empty();
    (is_alone && (behind.is_empty() || is_a_comment)).then_some(start..end)
}

/// The blocks of statements right in a part, each on lines of its own: `if (a) {…} else {…}` has two.
pub fn blocks_of(
    structure: &Structure,
    text: &str,
    around: Option<usize>,
    part: &Range<usize>,
) -> Vec<usize> {
    let nodes = structure.nodes().iter().enumerate();
    let is_a_block = |(at, node): &(usize, &Node)| {
        node.kind == Kind::Braces
            && part.start <= node.range().start
            && node.range().end <= part.end
            && structure.parent(*at) == around
            && text[node.inside()].contains('\n')
            && structure.separated(text, Some(*at)) == Some(Separated::AsStatements)
    };
    nodes.filter(is_a_block).map(|(at, _)| at).collect()
}

/// Whole lines with another indentation.
#[derive(Debug)]
pub struct Shifted {
    pub text: String,
    /// For each line: where it was, where it is in `text`, how many blanks it had and has.
    lines: Vec<(usize, usize, usize, usize)>,
}

impl Shifted {
    /// The lines `range` with `new` in place of the indentation `old`. A line that begins in the words of a string stays:
    /// its blanks are a part of them.
    pub fn of(
        structure: &Structure,
        text: &str,
        range: Range<usize>,
        old: &str,
        new: &str,
    ) -> Self {
        let mut shifted = String::with_capacity(range.len());
        let mut lines = Vec::new();
        for (nth, (start, line)) in each_line(text, range).enumerate() {
            if nth > 0 {
                shifted.push('\n');
            }
            let is_words = nth > 0 && structure.context_at(start) == Context::String;
            let (had, has) = match line.trim().is_empty() || is_words {
                true => ("", ""),
                // A line that is not as deep as the first one gets the new depth too.
                false if line.starts_with(old) => (old, new),
                false => (indentation(line), new),
            };
            lines.push((start, shifted.len(), had.len(), has.len()));
            shifted.push_str(has);
            shifted.push_str(&line[had.len()..]);
        }
        Self {
            text: shifted,
            lines,
        }
    }

    /// Where a place of the text before is in the new lines.
    pub fn place(&self, at: usize) -> usize {
        let next = self.lines.partition_point(|(was, ..)| *was <= at);
        let Some(&(was, is, had, has)) = next.checked_sub(1).map(|line| &self.lines[line]) else {
            return 0;
        };
        let column = at - was;
        let column = match column.checked_sub(had) {
            Some(behind) => behind + has,
            None => column.min(has),
        };
        (is + column).min(self.text.len())
    }
}
