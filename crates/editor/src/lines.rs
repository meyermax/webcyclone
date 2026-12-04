//! What the actions of lines and comments change (ED-2): edits of the text and the selections after them,
//! for every selection. [`crate::actions`] applies them with `apply_edits`: one step of undo.
//!
//! Lines of the editor end with `\n`; the layer of documents keeps `\r\n` on the disk.

use std::ops::{Range, RangeInclusive};

use gpui_kit::component::{
    highlighter::SyntaxHighlighter,
    input::{Rope, RopeExt as _},
};

use crate::selection::{Selected, word_at};

/// Edits of the text, and the selections in the text after them, the active one first. No selections: they
/// stay on their text as `apply_edits` moves them.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Change {
    pub edits: Vec<(Range<usize>, String)>,
    pub selections: Option<Vec<Selected>>,
}

/// How comments are written in a language: a built-in one, or one of a plugin (PL-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Comments<'a> {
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
pub(crate) const NONE: Comments = Comments {
    line: None,
    block: None,
};

/// The comments of a built-in language of the contract (`documents.wit`). JSON has none; JSON with comments
/// has those of JavaScript. A language of a plugin says its own (`languages.language`).
pub(crate) fn comments_of(language: &str) -> Comments<'static> {
    match language {
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" | "jsonc" | "scss" => {
            C_STYLE
        }
        "css" => CSS,
        "html" | "markdown" => MARKUP,
        _ => NONE,
    }
}

/// The comments where `offset` is: of a language embedded there, such as a script or a style in HTML, or
/// else the ones of the document.
pub(crate) fn comments_at<'a>(
    highlighter: Option<&SyntaxHighlighter>,
    document: Comments<'a>,
    offset: usize,
) -> Comments<'a> {
    let embedded = highlighter.and_then(|highlighter| {
        let trees: Vec<_> = highlighter.trees_at(offset).collect();
        (trees.len() > 1).then(|| trees[trees.len() - 1].root_node().kind().to_owned())
    });
    match embedded.as_deref() {
        Some("program") => C_STYLE,
        Some("stylesheet") => CSS,
        Some("document" | "fragment") => MARKUP,
        _ => document,
    }
}

/// The lines a selection touches. A selection that ends at the start of a line does not touch it.
pub(crate) fn rows(text: &Rope, range: &Range<usize>) -> RangeInclusive<usize> {
    let first = text.offset_to_point(range.start).row;
    let end = text.offset_to_point(range.end);
    let last = match end.column == 0 && end.row > first {
        true => end.row - 1,
        false => end.row,
    };
    first..=last
}

fn line(text: &Rope, row: usize) -> String {
    text.slice_line(row).to_string()
}

fn indentation(line: &str) -> &str {
    let content = line.trim_start_matches([' ', '\t']);
    &line[..line.len() - content.len()]
}

/// The blocks of lines that the selections touch, joined where they touch or overlap, in order.
fn blocks(text: &Rope, selections: &[Selected]) -> Vec<RangeInclusive<usize>> {
    let mut blocks: Vec<RangeInclusive<usize>> = selections
        .iter()
        .map(|(range, _)| rows(text, range))
        .collect();
    blocks.sort_by_key(|rows| *rows.start());
    let mut joined: Vec<RangeInclusive<usize>> = Vec::new();
    for block in blocks {
        match joined.last_mut() {
            Some(last) if *block.start() <= last.end() + 1 => {
                *last = *last.start()..=(*last.end()).max(*block.end());
            }
            _ => joined.push(block),
        }
    }
    joined
}

/// Where an offset of the text before `edits` is after them. Edits are sorted and do not overlap; text
/// inserted at the offset goes after it.
fn moved(edits: &[(Range<usize>, String)], offset: usize) -> usize {
    let mut moved = offset;
    for (range, new) in edits {
        if range.end <= offset && !(range.is_empty() && range.start == offset) {
            moved = moved + new.len() - range.len();
        } else if range.start < offset {
            // Inside a replaced range: its start.
            moved -= offset - range.start;
            break;
        } else {
            break;
        }
    }
    moved
}

fn sorted(mut edits: Vec<(Range<usize>, String)>) -> Vec<(Range<usize>, String)> {
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    edits
}

/// Duplicate Line or Selection: an empty selection copies its line below, with the caret in the copy; a
/// selection is copied after itself, and the copy is selected.
pub(crate) fn duplicate(text: &Rope, selections: &[Selected]) -> Change {
    let mut edits = Vec::new();
    let mut done_rows = Vec::new();
    for (range, _) in selections {
        if range.is_empty() {
            let row = text.offset_to_point(range.start).row;
            if !done_rows.contains(&row) {
                done_rows.push(row);
                let end = text.line_end_offset(row);
                edits.push((end..end, format!("\n{}", line(text, row))));
            }
        } else {
            let copy = text.slice(range.clone()).to_string();
            edits.push((range.end..range.end, copy));
        }
    }
    let edits = sorted(edits);
    let selections = selections.iter().map(|(range, reversed)| {
        if range.is_empty() {
            let row = text.offset_to_point(range.start).row;
            let length = line(text, row).len() + 1;
            let at = moved(&edits, range.start) + length;
            (at..at, false)
        } else {
            let start = moved(&edits, range.end);
            (start..start + range.len(), *reversed)
        }
    });
    Change {
        selections: Some(selections.collect()),
        edits,
    }
}

/// Delete Line: the lines the selections touch; the caret keeps its column on the line that comes up.
pub(crate) fn delete_lines(text: &Rope, selections: &[Selected]) -> Change {
    let last_row = text.lines_len().saturating_sub(1);
    let blocks = blocks(text, selections);
    let edits: Vec<_> = blocks
        .iter()
        .map(|rows| {
            let start = text.line_start_offset(*rows.start());
            match *rows.end() < last_row {
                true => (start..text.line_start_offset(rows.end() + 1), String::new()),
                // The last line: the line break before it goes.
                false => {
                    let start = start.saturating_sub(usize::from(*rows.start() > 0));
                    (start..text.len(), String::new())
                }
            }
        })
        .collect();
    let mut after = text.clone();
    for (range, new) in edits.iter().rev() {
        after.replace(range.clone(), new);
    }
    let last_after = after.lines_len().saturating_sub(1);
    let selections = selections.iter().map(|(range, _)| {
        let point = text.offset_to_point(range.start);
        let gone_before: usize = blocks
            .iter()
            .filter(|rows| *rows.end() < point.row)
            .map(|rows| rows.end() - rows.start() + 1)
            .sum();
        let first = blocks
            .iter()
            .find(|rows| rows.contains(&point.row))
            .map_or(point.row, |rows| *rows.start());
        let row = (first - gone_before).min(last_after);
        let at = after.line_start_offset(row) + point.column.min(after.line_len(row));
        (at..at, false)
    });
    Change {
        selections: Some(selections.collect()),
        edits,
    }
}

/// Move Line Up and Down: the lines the selections touch change places with the line above or below.
/// Nothing moves when one of them is at the edge already.
pub(crate) fn move_lines(text: &Rope, selections: &[Selected], up: bool) -> Change {
    let last_row = text.lines_len().saturating_sub(1);
    let blocks = blocks(text, selections);
    let at_edge = blocks.iter().any(|rows| match up {
        true => *rows.start() == 0,
        false => *rows.end() >= last_row,
    });
    if blocks.is_empty() || at_edge {
        return Change::default();
    }
    let mut edits = Vec::new();
    let mut shifts = Vec::new();
    for rows in &blocks {
        let (first, last) = (*rows.start(), *rows.end());
        let other = if up { first - 1 } else { last + 1 };
        let region = first.min(other)..=last.max(other);
        let start = text.line_start_offset(*region.start());
        let end = text.line_end_offset(*region.end());
        let moving = text
            .slice(text.line_start_offset(first)..text.line_end_offset(last))
            .to_string();
        let staying = line(text, other);
        let new = match up {
            true => format!("{moving}\n{staying}"),
            false => format!("{staying}\n{moving}"),
        };
        let shift = staying.len() as isize + 1;
        shifts.push((
            text.line_start_offset(first)..text.line_end_offset(last) + 1,
            if up { -shift } else { shift },
        ));
        edits.push((start..end, new));
    }
    let selections = selections.iter().map(|(range, reversed)| {
        let shift = shifts
            .iter()
            .find(|(block, _)| block.contains(&range.start))
            .map_or(0, |(_, shift)| *shift);
        let at = |offset: usize| offset.saturating_add_signed(shift);
        (at(range.start)..at(range.end), *reversed)
    });
    Change {
        selections: Some(selections.collect()),
        edits: sorted(edits),
    }
}

/// The smallest node at `offset` that has whole lines to itself, and its sibling above or below that has
/// whole lines too: a statement, a member of a class, a property of an object, an element. No sibling: the
/// first or the last one of its parent, which moves nowhere.
fn statement_and_sibling(
    highlighter: &SyntaxHighlighter,
    text: &Rope,
    offset: usize,
    up: bool,
) -> Option<(RangeInclusive<usize>, Option<RangeInclusive<usize>>)> {
    let whole_lines = |range: Range<usize>| -> Option<RangeInclusive<usize>> {
        let first = text.offset_to_point(range.start).row;
        let last = text.offset_to_point(range.end).row;
        let before = text
            .slice(text.line_start_offset(first)..range.start)
            .to_string();
        let after = text
            .slice(range.end..text.line_end_offset(last))
            .to_string();
        let after = after.trim_end().trim_end_matches([';', ',']);
        (before.trim().is_empty() && after.trim().is_empty()).then_some(first..=last)
    };
    let trees: Vec<_> = highlighter.trees_at(offset).collect();
    for tree in trees.into_iter().rev() {
        let Some(mut node) = tree.root_node().descendant_for_byte_range(offset, offset) else {
            continue;
        };
        while let Some(parent) = node.parent() {
            if node.is_named()
                && let Some(lines) = whole_lines(node.byte_range())
            {
                let mut sibling = match up {
                    true => node.prev_named_sibling(),
                    false => node.next_named_sibling(),
                };
                while let Some(found) = sibling {
                    if let Some(other) = whole_lines(found.byte_range()) {
                        let apart = match up {
                            true => other.end() < lines.start(),
                            false => other.start() > lines.end(),
                        };
                        if apart {
                            return Some((lines, Some(other)));
                        }
                    }
                    sibling = match up {
                        true => found.prev_named_sibling(),
                        false => found.next_named_sibling(),
                    };
                }
                return Some((lines, None));
            }
            node = parent;
        }
    }
    None
}

/// Move Statement Up and Down: the statement at the active caret changes places with its sibling. Without a
/// tree or a statement, the lines move.
pub(crate) fn move_statement(
    highlighter: Option<&SyntaxHighlighter>,
    text: &Rope,
    selections: &[Selected],
    up: bool,
) -> Change {
    let Some((active, _)) = selections.first() else {
        return Change::default();
    };
    let found = highlighter.and_then(|highlighter| {
        let at = text.line_start_offset(text.offset_to_point(active.start).row);
        let at = at + indentation(&line(text, text.offset_to_point(active.start).row)).len();
        statement_and_sibling(highlighter, text, at, up)
    });
    let (moving, other) = match found {
        Some((moving, Some(other))) => (moving, other),
        Some((_, None)) => return Change::default(),
        None => return move_lines(text, selections, up),
    };
    let (top, bottom) = match up {
        true => (other.clone(), moving.clone()),
        false => (moving.clone(), other.clone()),
    };
    let lines_of = |rows: &RangeInclusive<usize>| {
        text.slice(text.line_start_offset(*rows.start())..text.line_end_offset(*rows.end()))
            .to_string()
    };
    let (top_text, bottom_text) = (lines_of(&top), lines_of(&bottom));
    let between = text
        .slice(text.line_end_offset(*top.end())..text.line_start_offset(*bottom.start()))
        .to_string();
    let start = text.line_start_offset(*top.start());
    let end = text.line_end_offset(*bottom.end());
    let new = format!("{bottom_text}{between}{top_text}");
    let moving_start = text.line_start_offset(*moving.start());
    let new_start = match up {
        true => start,
        false => start + bottom_text.len() + between.len(),
    };
    let shift = new_start as isize - moving_start as isize;
    let moving_range = moving_start..text.line_end_offset(*moving.end()) + 1;
    let selections = selections.iter().map(|(range, reversed)| {
        let shift = if moving_range.contains(&range.start) {
            shift
        } else {
            0
        };
        let at = |offset: usize| offset.saturating_add_signed(shift);
        (at(range.start)..at(range.end), *reversed)
    });
    Change {
        edits: vec![(start..end, new)],
        selections: Some(selections.collect()),
    }
}

/// Join Lines: the line of every caret with the one below it, or the lines of a selection; the line breaks
/// and the indentation after them become one space, none before a closing bracket or after an opening one.
pub(crate) fn join_lines(text: &Rope, selections: &[Selected]) -> Change {
    let last_row = text.lines_len().saturating_sub(1);
    let mut edits = Vec::new();
    let mut carets = Vec::new();
    for rows in blocks(text, selections) {
        let (first, last) = (*rows.start(), (*rows.end()).max(rows.start() + 1));
        let last = last.min(last_row);
        for row in first..last {
            let current = line(text, row);
            let next = line(text, row + 1);
            let kept = current.trim_end_matches([' ', '\t']);
            let content = next.trim_start_matches([' ', '\t']);
            let start = text.line_start_offset(row) + kept.len();
            let end = text.line_start_offset(row + 1) + (next.len() - content.len());
            let glue = match (kept.chars().last(), content.chars().next()) {
                (None, _) | (_, None) => "",
                (_, Some(')' | ']' | '}')) | (Some('(' | '[' | '{'), _) => "",
                _ => " ",
            };
            if row == first {
                carets.push(start);
            }
            edits.push((start..end, glue.to_owned()));
        }
    }
    let edits = sorted(edits);
    let selections = carets.into_iter().map(|at| {
        let at = moved(&edits, at);
        (at..at, false)
    });
    Change {
        selections: Some(selections.collect()),
        edits,
    }
}

/// Toggle Case: a selection that has a lower case letter becomes upper case, else lower case; an empty
/// selection changes the word around it.
pub(crate) fn toggle_case(text: &Rope, selections: &[Selected]) -> Change {
    let ranges: Vec<Selected> = selections
        .iter()
        .filter_map(|(range, reversed)| match range.is_empty() {
            true => word_at(text, range.start).map(|word| (word, false)),
            false => Some((range.clone(), *reversed)),
        })
        .collect();
    let mut edits = Vec::new();
    for (range, _) in &ranges {
        let part = text.slice(range.clone()).to_string();
        let has_lower = part.chars().any(char::is_lowercase);
        let changed = match has_lower {
            true => part.to_uppercase(),
            false => part.to_lowercase(),
        };
        edits.push((range.clone(), changed));
    }
    let edits = sorted(edits);
    // The changed text stays selected: its length may change (ß is SS).
    let selections = ranges.iter().map(|(range, reversed)| {
        let start = moved(&edits, range.start);
        let new = edits.iter().find(|(edited, _)| edited == range);
        let length = new.map_or(range.len(), |(_, new)| new.len());
        (start..start + length, *reversed)
    });
    Change {
        selections: Some(selections.collect()),
        edits,
    }
}

/// Comment with Line Comment: the lines are commented, or uncommented when all of them are. A language
/// without line comments gets a block comment on every line. A single caret goes to the next line.
pub(crate) fn comment_lines<'a>(
    text: &Rope,
    selections: &[Selected],
    comments_at: impl Fn(usize) -> Comments<'a>,
) -> Change {
    let mut edits = Vec::new();
    for rows in blocks(text, selections) {
        let start = text.line_start_offset(*rows.start());
        let comments = comments_at(start + indentation(&line(text, *rows.start())).len());
        let lines: Vec<(usize, String)> = rows.map(|row| (row, line(text, row))).collect();
        let filled: Vec<&(usize, String)> = lines
            .iter()
            .filter(|(_, line)| !line.trim().is_empty())
            .collect();
        if filled.is_empty() {
            continue;
        }
        let (open, close) = match (comments.line, comments.block) {
            (Some(line), _) => (line, None),
            (None, Some((open, close))) => (open, Some(close)),
            (None, None) => continue,
        };
        let is_commented = |content: &str| {
            content.starts_with(open) && close.is_none_or(|close| content.ends_with(close))
        };
        let all = filled
            .iter()
            .all(|(_, line)| is_commented(line.trim_start_matches([' ', '\t']).trim_end()));
        let column = filled
            .iter()
            .map(|(_, line)| indentation(line).len())
            .min()
            .unwrap_or(0);
        for (row, line) in filled {
            let begin = text.line_start_offset(*row);
            let content = line.trim_start_matches([' ', '\t']);
            let content_start = begin + (line.len() - content.len());
            if all {
                let content = content.trim_end();
                let open_length = open.len() + usize::from(content[open.len()..].starts_with(' '));
                edits.push((content_start..content_start + open_length, String::new()));
                if let Some(close) = close {
                    let end = content_start + content.len();
                    let spaced = content[..content.len() - close.len()].ends_with(' ');
                    let close_start = end - close.len() - usize::from(spaced);
                    edits.push((
                        close_start.max(content_start + open_length)..end,
                        String::new(),
                    ));
                }
            } else {
                let at = begin + column;
                edits.push((at..at, format!("{open} ")));
                if let Some(close) = close {
                    let end = begin + line.trim_end().len();
                    edits.push((end..end, format!(" {close}")));
                }
            }
        }
    }
    let edits = sorted(edits);
    if edits.is_empty() {
        return Change::default();
    }
    let single_caret = selections.len() == 1 && selections[0].0.is_empty();
    if !single_caret {
        return Change {
            edits,
            selections: None,
        };
    }
    // The caret goes down a line, as in the other editors.
    let caret = selections[0].0.start;
    let point = text.offset_to_point(caret);
    let next_row = (point.row + 1).min(text.lines_len().saturating_sub(1));
    let next = match next_row == point.row {
        true => moved(&edits, caret),
        false => {
            let start = moved(&edits, text.line_start_offset(next_row));
            start + point.column.min(line(text, next_row).len())
        }
    };
    Change {
        edits,
        selections: Some(vec![(next..next, false)]),
    }
}

/// Comment with Block Comment: a selection is put into a block comment, or taken out of the one it is; an
/// empty selection inside a block comment takes it out, elsewhere gets an empty comment with the caret in it.
pub(crate) fn comment_block<'a>(
    highlighter: Option<&SyntaxHighlighter>,
    text: &Rope,
    selections: &[Selected],
    comments_at: impl Fn(usize) -> Comments<'a>,
) -> Change {
    let mut edits = Vec::new();
    let mut carets = Vec::new();
    for (range, reversed) in selections {
        let Some((open, close)) = comments_at(range.start).block else {
            carets.push(None);
            continue;
        };
        let part = text.slice(range.clone()).to_string();
        let comment = match range.is_empty() {
            true => highlighter.and_then(|highlighter| {
                let tree = highlighter.trees_at(range.start).last()?;
                let node = tree
                    .root_node()
                    .descendant_for_byte_range(range.start, range.start)?;
                let node = std::iter::successors(Some(node), |node| node.parent())
                    .find(|node| node.kind().contains("comment"))?;
                let comment = text.slice(node.byte_range()).to_string();
                (comment.starts_with(open) && comment.ends_with(close)).then(|| node.byte_range())
            }),
            false => {
                let trimmed = part.trim();
                (trimmed.starts_with(open)
                    && trimmed.ends_with(close)
                    && trimmed.len() >= open.len() + close.len())
                .then(|| {
                    let start = range.start + (part.len() - part.trim_start().len());
                    start..start + trimmed.len()
                })
            }
        };
        match comment {
            Some(comment) => {
                let inner = text.slice(comment.clone()).to_string();
                let inner = &inner[open.len()..inner.len() - close.len()];
                edits.push((comment.clone(), inner.to_owned()));
                carets.push(Some((
                    comment.start,
                    0,
                    inner.len(),
                    *reversed,
                    range.is_empty(),
                )));
            }
            None if range.is_empty() => {
                edits.push((range.clone(), format!("{open}{close}")));
                carets.push(Some((range.start, open.len(), 0, false, true)));
            }
            None => {
                edits.push((range.start..range.start, open.to_owned()));
                edits.push((range.end..range.end, close.to_owned()));
                carets.push(Some((
                    range.start,
                    0,
                    part.len() + open.len() + close.len(),
                    *reversed,
                    false,
                )));
            }
        }
    }
    let edits = sorted(edits);
    let selections = selections
        .iter()
        .zip(carets)
        .map(|((range, reversed), caret)| match caret {
            None => {
                let at = moved(&edits, range.start);
                (at..moved(&edits, range.end).max(at), *reversed)
            }
            Some((anchor, plus, length, reversed, is_caret)) => {
                let start = moved(&edits, anchor) + plus;
                match is_caret {
                    true => (start..start, false),
                    false => (start..start + length, reversed),
                }
            }
        });
    Change {
        selections: Some(selections.collect()),
        edits,
    }
}

/// Start New Line Before Current: an empty line with the indentation of the line of every caret, above it,
/// with the caret on it.
pub(crate) fn new_line_before(text: &Rope, selections: &[Selected]) -> Change {
    let mut rows: Vec<usize> = selections
        .iter()
        .map(|(range, _)| text.offset_to_point(range.start).row)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    let edits: Vec<_> = rows
        .iter()
        .map(|row| {
            let start = text.line_start_offset(*row);
            (
                start..start,
                format!("{}\n", indentation(&line(text, *row))),
            )
        })
        .collect();
    let selections = rows.iter().map(|row| {
        let start = text.line_start_offset(*row);
        let at = moved(&edits, start) + indentation(&line(text, *row)).len();
        (at..at, false)
    });
    Change {
        selections: Some(selections.collect()),
        edits,
    }
}

/// Split Line: a line break with the indentation of the line where every selection ends; the caret stays
/// before it.
pub(crate) fn split_lines(text: &Rope, selections: &[Selected]) -> Change {
    let edits = selections
        .iter()
        .map(|(range, _)| {
            let row = text.offset_to_point(range.end).row;
            let indent = indentation(&line(text, row)).to_owned();
            (range.end..range.end, format!("\n{indent}"))
        })
        .collect();
    // `apply_edits` keeps a caret before what is inserted at its place.
    Change {
        edits: sorted(edits),
        selections: None,
    }
}

/// Indent Line or Selection and its unindent: a level of indentation more or less on every line the
/// selections touch. A level is `unit`; a line with less than a level of spaces loses what it has, a tab is
/// a level.
pub(crate) fn indent_lines(
    text: &Rope,
    selections: &[Selected],
    unit: &str,
    outdent: bool,
) -> Change {
    let mut edits = Vec::new();
    for rows in blocks(text, selections) {
        for row in rows {
            let line = line(text, row);
            let start = text.line_start_offset(row);
            match outdent {
                false if line.trim().is_empty() => {}
                false => edits.push((start..start, unit.to_owned())),
                true => {
                    let gone = match line.starts_with('\t') {
                        true => 1,
                        false => indentation(&line).chars().take_while(|c| *c == ' ').count(),
                    };
                    let gone = gone.min(unit.len().max(1));
                    if gone > 0 {
                        edits.push((start..start + gone, String::new()));
                    }
                }
            }
        }
    }
    if edits.is_empty() {
        return Change::default();
    }
    // A caret at the start of a line goes with its text.
    let moved_with_text = |offset: usize| -> usize {
        let mut moved = offset;
        for (range, new) in &edits {
            if range.start > offset {
                break;
            }
            match new.is_empty() {
                false => moved += new.len(),
                true => moved -= range.len().min(offset - range.start),
            }
        }
        moved
    };
    let selections = selections.iter().map(|(range, reversed)| {
        let start = moved_with_text(range.start);
        (start..moved_with_text(range.end).max(start), *reversed)
    });
    Change {
        selections: Some(selections.collect()),
        edits,
    }
}

const BRACKETS: [(&str, &str); 3] = [("(", ")"), ("[", "]"), ("{", "}")];

/// Move Caret to Matching Brace: from before an opening bracket to after its closing one and back; from
/// elsewhere to before the opening bracket of the pair around the caret.
pub(crate) fn matching_brace(highlighter: &SyntaxHighlighter, offset: usize) -> Option<usize> {
    let is_open = |kind: &str| BRACKETS.iter().any(|(open, _)| *open == kind);
    let is_close = |kind: &str| BRACKETS.iter().any(|(_, close)| *close == kind);
    let trees: Vec<_> = highlighter.trees_at(offset).collect();
    for tree in trees.into_iter().rev() {
        let root = tree.root_node();
        // The bracket right after the caret, then the one right before it.
        let after = root.descendant_for_byte_range(offset, offset + 1);
        if let Some(bracket) =
            after.filter(|node| node.start_byte() == offset && is_open(node.kind()))
            && let Some(close) = bracket
                .parent()
                .and_then(|pair| pair.child(pair.child_count() as u32 - 1))
            && is_close(close.kind())
        {
            return Some(close.end_byte());
        }
        let before = offset
            .checked_sub(1)
            .and_then(|start| root.descendant_for_byte_range(start, offset));
        if let Some(bracket) =
            before.filter(|node| node.end_byte() == offset && is_close(node.kind()))
            && let Some(open) = bracket.parent().and_then(|pair| pair.child(0))
            && is_open(open.kind())
        {
            return Some(open.start_byte());
        }
        let mut node = root.descendant_for_byte_range(offset, offset)?;
        loop {
            let count = node.child_count();
            if count >= 2 {
                let first = node.child(0)?;
                let last = node.child(count as u32 - 1)?;
                let is_pair = BRACKETS
                    .iter()
                    .any(|(open, close)| first.kind() == *open && last.kind() == *close);
                if is_pair && first.end_byte() <= offset && offset <= last.start_byte() {
                    return Some(first.start_byte());
                }
            }
            match node.parent() {
                Some(parent) => node = parent,
                None => break,
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies a change and shows the selections with `[` and `]` around them, `|` for a caret.
    fn apply(text: &str, change: &Change) -> String {
        let mut rope = Rope::from(text);
        for (range, new) in change.edits.iter().rev() {
            rope.replace(range.clone(), new);
        }
        let mut shown = rope.to_string();
        let mut selections: Vec<_> = change.selections.clone().unwrap_or_default();
        selections.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        for (range, _) in selections {
            match range.is_empty() {
                true => shown.insert(range.start, '|'),
                false => {
                    shown.insert(range.end, ']');
                    shown.insert(range.start, '[');
                }
            }
        }
        shown
    }

    /// The text without the marks and the selections they make: `|` a caret, `[…]` a selection.
    fn marked(marked: &str) -> (String, Vec<Selected>) {
        let mut text = String::new();
        let mut selections = Vec::new();
        let mut start = None;
        for character in marked.chars() {
            match character {
                '|' => selections.push((text.len()..text.len(), false)),
                '[' => start = Some(text.len()),
                ']' => selections.push((start.take().unwrap()..text.len(), false)),
                other => text.push(other),
            }
        }
        (text, selections)
    }

    fn run(marked_text: &str, f: impl Fn(&Rope, &[Selected]) -> Change) -> String {
        let (text, selections) = marked(marked_text);
        apply(&text, &f(&Rope::from(text.as_str()), &selections))
    }

    /// ED-2, ED-7: a line is duplicated below with the caret in the copy, a selection after itself.
    #[test]
    fn ed2_duplicate_copies_lines_and_selections() {
        assert_eq!(run("a\nце|на 🚀\nb", duplicate), "a\nцена 🚀\nце|на 🚀\nb");
        assert_eq!(run("x [ab] y", duplicate), "x ab[ab] y");
        assert_eq!(run("о|дин\nдва|", duplicate), "один\nо|дин\nдва\nдва|");
    }

    /// ED-2: lines go, the caret keeps its column on the line that comes up.
    #[test]
    fn ed2_delete_line_takes_the_lines_of_the_selections() {
        assert_eq!(run("one\nt|wo\nthree", delete_lines), "one\nt|hree");
        assert_eq!(run("one\n[two\nthr]ee\nfour", delete_lines), "one\n|four");
        assert_eq!(run("one\ntw|o", delete_lines), "on|e");
        assert_eq!(run("on|ly", delete_lines), "|");
    }

    /// ED-2, ED-7: a line changes place with its neighbour, the selection goes with it.
    #[test]
    fn ed2_lines_move_up_and_down() {
        let up = |text: &Rope, selections: &[Selected]| move_lines(text, selections, true);
        let down = |text: &Rope, selections: &[Selected]| move_lines(text, selections, false);
        assert_eq!(run("a\nб|🚀\nc", up), "б|🚀\na\nc");
        assert_eq!(run("a\nб|🚀\nc", down), "a\nc\nб|🚀");
        assert_eq!(run("a\n[b\nc]\nd", up), "[b\nc]\na\nd");
        assert_eq!(run("a|\nb", up), "a\nb");
        assert_eq!(run("a\nb|", down), "a\nb");
    }

    /// ED-2: the line breaks become one space, none next to a bracket.
    #[test]
    fn ed2_join_lines_glues_the_next_line() {
        assert_eq!(run("let |a =\n    1;\n", join_lines), "let a =| 1;\n");
        assert_eq!(run("f(|\n  x\n)", join_lines), "f(|x\n)");
        assert_eq!(run("[a\n  b\n  c]\nd", join_lines), "a| b c\nd");
    }

    /// ED-2, ED-7: case changes in every script; the word around a caret.
    #[test]
    fn ed2_toggle_case_turns_lower_into_upper_and_back() {
        assert_eq!(run("[привет Ok]", toggle_case), "[ПРИВЕТ OK]");
        assert_eq!(run("[ПРИВЕТ]", toggle_case), "[привет]");
        assert_eq!(run("a стр|аса b", toggle_case), "a [СТРАСА] b");
        assert_eq!(run("[straße]", toggle_case), "[STRASSE]");
    }

    /// ED-2: line comments where the language has them, block comments on every line where not.
    #[test]
    fn ed2_line_comments_come_and_go() {
        let typescript = |text: &Rope, selections: &[Selected]| {
            comment_lines(text, selections, |_| comments_of("typescript"))
        };
        assert_eq!(run("  le|t a;\nb", typescript), "  // let a;\nb|");
        assert_eq!(run("  // le|t a;\nb", typescript), "  let a;\nb|");
        assert_eq!(
            run("[  a;\n    b;\n]c", typescript),
            "  // a;\n  //   b;\nc"
        );
        let css = |text: &Rope, selections: &[Selected]| {
            comment_lines(text, selections, |_| comments_of("css"))
        };
        assert_eq!(run("a { b: c; }|\nx", css), "/* a { b: c; } */\nx|");
        assert_eq!(run("/* a { b: c; } */|\nx", css), "a { b: c; }\nx|");
        let json = |text: &Rope, selections: &[Selected]| {
            comment_lines(text, selections, |_| comments_of("json"))
        };
        assert_eq!(run("{|}", json), "{}");
    }

    /// ED-2: a selection goes into a block comment and out of it; an empty one gets an empty comment.
    #[test]
    fn ed2_block_comments_wrap_the_selection() {
        let typescript = |text: &Rope, selections: &[Selected]| {
            comment_block(None, text, selections, |_| comments_of("typescript"))
        };
        assert_eq!(run("f([цена], 1)", typescript), "f([/*цена*/], 1)");
        assert_eq!(run("f([/*цена*/], 1)", typescript), "f([цена], 1)");
        assert_eq!(run("f(|)", typescript), "f(/*|*/)");
        let html = |text: &Rope, selections: &[Selected]| {
            comment_block(None, text, selections, |_| comments_of("html"))
        };
        assert_eq!(run("[<b>x</b>]", html), "[<!--<b>x</b>-->]");
    }

    /// ED-2, ED-4: a level more or less, with spaces or a tab; the selection goes with its text.
    #[test]
    fn ed2_lines_are_indented_and_unindented_by_a_level() {
        let indent =
            |text: &Rope, selections: &[Selected]| indent_lines(text, selections, "    ", false);
        let unindent =
            |text: &Rope, selections: &[Selected]| indent_lines(text, selections, "    ", true);
        let tab =
            |text: &Rope, selections: &[Selected]| indent_lines(text, selections, "\t", false);
        let untab =
            |text: &Rope, selections: &[Selected]| indent_lines(text, selections, "\t", true);
        assert_eq!(run("[a\n\n  b]", indent), "    [a\n\n      b]");
        assert_eq!(run("      |цена\n  b", unindent), "  |цена\n  b");
        assert_eq!(run("  |a", unindent), "|a");
        assert_eq!(run("|a", tab), "\t|a");
        assert_eq!(run("\t\t[a]", untab), "\t[a]");
        assert_eq!(run("|a", unindent), "a");
    }

    /// ED-2: new lines above and splits keep the indentation.
    #[test]
    fn ed2_new_lines_keep_the_indentation() {
        assert_eq!(run("a\n  b|c\n", new_line_before), "a\n  |\n  bc\n");
        assert_eq!(run("  ab|cd", split_lines), "  ab\n  cd");
    }
}
