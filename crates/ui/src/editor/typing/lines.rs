//! The edits of whole lines (E5, E27, docs/decisions/0178): duplicate, delete, move, join, a new line from anywhere, sort.

use std::ops::Range;

use rune::Caret;

use super::{
    change::{
        Change, Edit, blocks, each_line, edited, indentation, indentation_at, line_end, line_start,
        lines_of, moved, range_of, selected,
    },
    scan::{self, Family, Kind},
};

/// Duplicate Line or Selection: a caret copies its line below and goes to the copy; a selection is copied after itself, and
/// the copy is selected.
pub fn duplicate(text: &str, carets: &[Caret]) -> Change {
    let mut edits: Vec<Edit> = Vec::new();
    for caret in carets {
        let range = range_of(caret);
        let edit = match range.is_empty() {
            true => {
                let line = lines_of(text, &range);
                (line.end..line.end, format!("\n{}", &text[line]))
            }
            false => (range.end..range.end, text[range].to_owned()),
        };
        if !edits.contains(&edit) {
            edits.push(edit);
        }
    }
    let change = Change::new(edits, None);
    let carets = carets.iter().map(|caret| {
        let range = range_of(caret);
        match range.is_empty() {
            true => {
                let line = lines_of(text, &range);
                Caret::caret(moved(&change.edits, range.start, false) + line.len() + 1)
            }
            false => {
                let start = moved(&change.edits, range.end, false);
                selected(start..start + range.len(), caret)
            }
        }
    });
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

/// Delete Line: the lines the carets touch; each caret keeps its column on the line that comes up.
pub fn delete(text: &str, carets: &[Caret]) -> Change {
    let blocks = blocks(text, carets);
    let edits: Vec<Edit> = blocks
        .iter()
        .map(|block| match block.end < text.len() {
            true => (block.start..block.end + 1, String::new()),
            // The last line: the line break before it goes.
            false => (block.start.saturating_sub(1)..block.end, String::new()),
        })
        .collect();
    let after = edited(text, &edits);
    let carets = carets.iter().map(|caret| {
        let at = range_of(caret).start;
        let column = at - line_start(text, at);
        let block = blocks
            .iter()
            .find(|block| block.start <= at && at <= block.end);
        let line = moved(&edits, block.map_or(at, |block| block.start), false);
        let line = line_start(&after, line.min(after.len()));
        let end = line_end(&after, line);
        Caret::caret(after.floor_char_boundary((line + column).min(end)))
    });
    Change {
        carets: Some(carets.collect()),
        edits,
    }
}

/// Move Line Up and Down: the lines the carets touch change places with the one above or below. Nothing moves when some of
/// them are at the edge already.
pub fn shift(text: &str, carets: &[Caret], up: bool) -> Change {
    let blocks = blocks(text, carets);
    let is_at_the_edge = |block: &Range<usize>| match up {
        true => block.start == 0,
        false => block.end == text.len(),
    };
    if blocks.iter().any(is_at_the_edge) {
        return Change::default();
    }
    // The line that is passed goes to the other side of the block; the block itself is not touched, so what is on its
    // lines — the marks of the plugins, the numbers — goes with it.
    let mut edits: Vec<Edit> = Vec::new();
    for block in &blocks {
        match up {
            true => {
                let passed = line_start(text, block.start - 1)..block.start;
                let line = &text[passed.start..passed.end - 1];
                edits.push((block.end..block.end, format!("\n{line}")));
                edits.push((passed, String::new()));
            }
            false => {
                let passed = block.end..line_end(text, block.end + 1);
                let line = &text[passed.start + 1..passed.end];
                edits.push((block.start..block.start, format!("{line}\n")));
                edits.push((passed, String::new()));
            }
        }
    }
    let change = Change::new(edits, None);
    let carets = carets.iter().map(|caret| {
        // A selection to the start of the line after the block ends where the block does.
        let in_a_block =
            |at: usize, block: &&Range<usize>| block.start <= at && at <= block.end + 1;
        let start = range_of(caret).start;
        let by = blocks
            .iter()
            .find(|block| in_a_block(start, block) && start <= block.end)
            .map_or(0, |block| {
                moved(&change.edits, block.start, !up) as isize - block.start as isize
            });
        let at = |place: usize| place.saturating_add_signed(by);
        let after = text.len();
        Caret {
            anchor: at(caret.anchor).min(after),
            focus: at(caret.focus).min(after),
        }
    });
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

/// Join Lines: the line of a caret with the one below it, or the lines of a selection. The blanks between become one, none
/// next to a bracket or before a sign that never has one; a string in two pieces becomes one, and the mark of a comment goes on
/// the second line.
pub fn join(text: &str, carets: &[Caret], family: Option<Family>) -> Change {
    let mut edits: Vec<Edit> = Vec::new();
    let mut places = Vec::new();
    for block in blocks(text, carets) {
        let code = family.map(|family| scan::around(text, block.clone(), scan::NEAR, family));
        let mut end = line_end(text, block.start);
        let last = match end < block.end {
            true => block.end,
            false => line_end(text, (end + 1).min(text.len())),
        };
        let mut is_first = true;
        while end < last {
            let start = line_start(text, end);
            let next = end + 1..line_end(text, end + 1);
            let kept = start + text[start..end].trim_end_matches([' ', '\t']).len();
            let content = next.start + indentation(&text[next.clone()]).len();
            let edit = joined(text, code.as_ref(), kept, content.min(next.end));
            if is_first {
                places.push(edit.0.start);
                is_first = false;
            }
            edits.push(edit);
            end = next.end;
        }
    }
    let change = Change::new(edits, None);
    if change.edits.is_empty() {
        return Change::default();
    }
    let places = places.into_iter();
    let carets = places.map(|at| Caret::caret(moved(&change.edits, at, false)));
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

/// What is between the end of a line, `kept`, and what is on the next one, `content`, when the two are joined.
fn joined(text: &str, code: Option<&scan::Code<'_>>, kept: usize, content: usize) -> Edit {
    let (before, after) = (&text[..kept], &text[content..]);
    let space = || (kept..content, " ".to_owned());
    if let Some(code) = code {
        let place = code.word_place(kept).map(|token| &code.tokens[token]);
        match place.map(|token| token.kind) {
            Some(Kind::LineComment) if after.starts_with("//") => {
                let words = after
                    .trim_start_matches('/')
                    .trim_start_matches([' ', '\t']);
                return (kept..text.len() - words.len(), " ".to_owned());
            }
            // A line that has only `/**` goes on without a blank of ours before the star it had.
            Some(Kind::BlockComment) if after.starts_with('*') && !after.starts_with("*/") => {
                let words = after[1..].trim_start_matches([' ', '\t']);
                return (kept..text.len() - words.len(), " ".to_owned());
            }
            Some(Kind::Template) => return (kept..content, String::new()),
            _ => {}
        }
        if let Some(pieces) = one_string(code, kept, content) {
            return (pieces, String::new());
        }
    }
    match (before.chars().next_back(), after.chars().next()) {
        (None | Some('\n'), _) | (_, None | Some('\n')) => (kept..content, String::new()),
        (_, Some(')' | ']' | '}' | ',' | ';')) | (Some('(' | '[' | '{'), _) => {
            (kept..content, String::new())
        }
        // `.then` goes on the call before it; `...rest` is a word of its own.
        (_, Some('.')) if !after.starts_with("...") => (kept..content, String::new()),
        (_, Some('?')) if after.starts_with("?.") => (kept..content, String::new()),
        _ => space(),
    }
}

/// The quotes and the plus between two pieces of a string on two lines, with the same quotes: `'a' +⏎ 'b'`.
fn one_string(code: &scan::Code<'_>, kept: usize, content: usize) -> Option<Range<usize>> {
    let next = code.first_from(content);
    let (first, second) = match code.is(next.min(code.tokens.len().checked_sub(1)?), "+") {
        // The plus is at the start of the next line.
        true => (next.checked_sub(1)?, next + 1),
        false => {
            let plus = next.checked_sub(1)?;
            code.is(plus, "+").then_some((plus.checked_sub(1)?, next))?
        }
    };
    let (first, second) = (code.tokens.get(first)?, code.tokens.get(second)?);
    let are_strings = first.kind == Kind::String && second.kind == Kind::String;
    let bytes = code.text.as_bytes();
    let is_one = are_strings
        && first.is_closed()
        && bytes[first.start] == bytes[second.start]
        && first.end <= kept
        && second.start >= content;
    is_one.then(|| first.end - 1..second.start + 1)
}

/// Whether a line opens a bracket that the lines after it are in.
fn opens(line: &str) -> bool {
    // A comment after the bracket is not in the way, one with a bracket has none.
    let code = line.rsplit_once(" //").map_or(line, |(code, _)| code);
    let ends_open = |code: &str| code.trim_end().ends_with(['{', '(', '[']);
    !line.trim_start().starts_with("//") && ends_open(code)
}

fn closes(line: &str) -> bool {
    line.trim_start().starts_with(['}', ')', ']'])
}

/// The indentation of a line after `line`, a level (`unit`) deeper after a bracket.
fn indentation_after(line: &str, unit: &str) -> String {
    let deeper = if opens(line) { unit } else { "" };
    format!("{}{deeper}", indentation(line))
}

/// Start New Line: a line under the one of every caret, with the caret on it.
pub fn new_line_after(text: &str, carets: &[Caret], unit: &str) -> Change {
    let mut edits: Vec<Edit> = Vec::new();
    let mut ends: Vec<usize> = carets
        .iter()
        .map(|caret| line_end(text, caret.focus))
        .collect();
    ends.sort_unstable();
    ends.dedup();
    for &end in &ends {
        let line = &text[line_start(text, end)..end];
        edits.push((end..end, format!("\n{}", indentation_after(line, unit))));
    }
    let places = ends
        .iter()
        .map(|&end| Caret::caret(moved(&edits, end, true)));
    Change {
        carets: Some(places.collect()),
        edits,
    }
}

/// Start New Line Before Current: a line above the one of every caret, with the caret on it. It is as deep as what it is
/// between: after a bracket a level deeper than its line.
pub fn new_line_before(text: &str, carets: &[Caret], unit: &str) -> Change {
    let mut starts: Vec<usize> = carets
        .iter()
        .map(|caret| line_start(text, caret.focus))
        .collect();
    starts.sort_unstable();
    starts.dedup();
    let edits: Vec<Edit> = starts
        .iter()
        .map(|&start| {
            let line = &text[start..line_end(text, start)];
            let above = start
                .checked_sub(1)
                .map(|end| &text[line_start(text, end)..end]);
            let deep = match above {
                Some(above) if opens(above) || closes(line) => indentation_after(above, unit),
                _ => indentation(line).to_owned(),
            };
            (start..start, format!("{deep}\n"))
        })
        .collect();
    let places = starts
        .iter()
        .map(|&start| Caret::caret(moved(&edits, start, true) - 1));
    Change {
        carets: Some(places.collect()),
        edits,
    }
}

/// Split Line: what is after every caret goes to a new line; the caret stays before it. A selection goes.
pub fn split(text: &str, carets: &[Caret], unit: &str) -> Change {
    let edits: Vec<Edit> = carets
        .iter()
        .map(|caret| {
            let range = range_of(caret);
            let after = &text[range.end..line_end(text, range.end)];
            let blanks = indentation(after).len();
            let before = &text[line_start(text, range.start)..range.start];
            let deep = match closes(after) {
                true => indentation_at(text, range.start).to_owned(),
                false => indentation_after(before, unit),
            };
            (range.start..range.end + blanks, format!("\n{deep}"))
        })
        .collect();
    let change = Change::new(edits, None);
    let carets = carets
        .iter()
        .map(|caret| Caret::caret(moved(&change.edits, range_of(caret).start, false)));
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

/// The word around a place, or the one that ends at it.
fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let is_word = |character: char| character.is_alphanumeric() || matches!(character, '_' | '$');
    let before = text[..at].trim_end_matches(is_word).len();
    let after = text.len() - text[at..].trim_start_matches(is_word).len();
    (before < after).then_some(before..after)
}

/// Toggle Case: what is in small letters becomes capital, anything else small; a caret changes the word it is in.
pub fn toggle_case(text: &str, carets: &[Caret]) -> Change {
    let mut edits: Vec<Edit> = Vec::new();
    let mut places: Vec<Caret> = Vec::new();
    for caret in carets {
        let range = match caret.is_empty() {
            true => match word_at(text, caret.focus) {
                Some(word) => word,
                None => continue,
            },
            false => range_of(caret),
        };
        if edits.iter().any(|(edit, _)| *edit == range) {
            continue;
        }
        let part = &text[range.clone()];
        let small = part.to_lowercase();
        let new = if small == part {
            part.to_uppercase()
        } else {
            small
        };
        edits.push((range.clone(), new));
        places.push(selected(range, caret));
    }
    if edits.is_empty() {
        return Change::default();
    }
    let change = Change::new(edits, None);
    // The changed words stay selected; their length may change (ß is SS).
    let carets = places.iter().map(|caret| {
        let range = range_of(caret);
        let new = change.edits.iter().find(|(edit, _)| *edit == range);
        let length = new.map_or(range.len(), |(_, new)| new.len());
        let start = moved(&change.edits, range.start, false);
        selected(start..start + length, caret)
    });
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

/// Puts the lines of every selection, or all of the text without one, in another order.
fn permuted(text: &str, carets: &[Caret], order: impl Fn(&mut Vec<&str>)) -> Change {
    let blocks = match carets.iter().all(|caret| caret.is_empty()) {
        // The empty line after the last line break stays the last.
        true => {
            let all = 0..text.strip_suffix('\n').unwrap_or(text).len();
            Vec::from([all])
        }
        false => {
            let selections: Vec<Caret> = carets
                .iter()
                .filter(|caret| !caret.is_empty())
                .copied()
                .collect();
            blocks(text, &selections)
        }
    };
    let edits: Vec<Edit> = blocks
        .into_iter()
        .filter_map(|block| {
            let mut lines: Vec<&str> = each_line(text, block.clone())
                .map(|(_, line)| line)
                .collect();
            order(&mut lines);
            let new = lines.join("\n");
            (new != text[block.clone()]).then_some((block, new))
        })
        .collect();
    match edits.is_empty() {
        true => Change::default(),
        // The text is as long as it was: the carets stay at their places.
        false => Change {
            edits,
            carets: Some(carets.to_vec()),
        },
    }
}

/// Sort Lines: by their words, capital letters or not; equal ones keep their order.
pub fn sort(text: &str, carets: &[Caret]) -> Change {
    permuted(text, carets, |lines| {
        lines.sort_by_cached_key(|line| (line.to_lowercase(), (*line).to_owned()));
    })
}

/// Reverse Lines: the last one first.
pub fn reverse(text: &str, carets: &[Caret]) -> Change {
    permuted(text, carets, |lines| lines.reverse())
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    const TS: Option<Family> = Some(Family::Script { jsx: false });

    /// E5, ED-7: a line is copied below with the caret in the copy, a selection after itself; two carets on a line copy it
    /// once.
    #[test]
    fn e5_duplicate_copies_lines_and_selections() {
        assert_eq!(
            marked::run("a\nце‸на 🚀\nb", duplicate),
            "a\nцена 🚀\nце‸на 🚀\nb"
        );
        assert_eq!(marked::run("x «ab» y", duplicate), "x ab«ab» y");
        assert_eq!(
            marked::run("о‸дин\nдва‸", duplicate),
            "один\nо‸дин\nдва\nдва‸"
        );
        assert_eq!(marked::run("a‸b‸", duplicate), "ab\na‸b‸");
    }

    /// E5: the lines go whole, the caret keeps its column on the line that comes up.
    #[test]
    fn e5_delete_takes_whole_lines() {
        assert_eq!(marked::run("one\nt‸wo\nthree", delete), "one\nt‸hree");
        assert_eq!(marked::run("one\n«two\nthr»ee\nfour", delete), "one\n‸four");
        assert_eq!(marked::run("one\ntw‸o", delete), "on‸e");
        assert_eq!(marked::run("on‸ly", delete), "‸");
        assert_eq!(marked::run("a\nabc‸\nя", delete), "a\nя‸");
        assert_eq!(
            marked::run("o‸ne\ntwo\nth‸ree\nfour", delete),
            "t‸wo\nfo‸ur"
        );
        assert_eq!(marked::run("«one\n»two", delete), "‸two");
    }

    /// E5, ED-7: lines change places with their neighbour, the selection goes along; at the edge nothing moves.
    #[test]
    fn e5_lines_move_up_and_down() {
        let up = |text: &str, carets: &[Caret]| shift(text, carets, true);
        let down = |text: &str, carets: &[Caret]| shift(text, carets, false);
        assert_eq!(marked::run("a\nб‸🚀\nc", up), "б‸🚀\na\nc");
        assert_eq!(marked::run("a\nб‸🚀\nc", down), "a\nc\nб‸🚀");
        assert_eq!(marked::run("a\n«b\nc»\nd", up), "«b\nc»\na\nd");
        assert_eq!(marked::run("a\n«b\n»c\nd", down), "a\nc\n«b\n»d");
        assert_eq!(marked::run("a\nb\n‸", up), "a\n‸\nb");
        assert_eq!(marked::run("a‸\nb", up), "a‸\nb");
        assert_eq!(marked::run("a\nb‸", down), "a\nb‸");
        assert_eq!(marked::run("1\n2‸\n3\n4‸\n5", up), "2‸\n1\n4‸\n3\n5");
        assert_eq!(marked::run("1\n2‸\n3\n4‸\n5", down), "1\n3\n2‸\n5\n4‸");
    }

    /// E5: the blanks between the lines become one, none next to a bracket nor before a point.
    #[test]
    fn e5_join_takes_out_the_blanks() {
        let join = |text: &str, carets: &[Caret]| join(text, carets, TS);
        assert_eq!(marked::run("let ‸a =  \n    1;\n", join), "let a =‸ 1;\n");
        assert_eq!(marked::run("f(‸\n  x\n)", join), "f(‸x\n)");
        assert_eq!(marked::run("f(x‸\n)", join), "f(x‸)");
        assert_eq!(marked::run("«a\n  b\n  c»\nd", join), "a‸ b c\nd");
        assert_eq!(marked::run("a‸\n  .b()", join), "a‸.b()");
        assert_eq!(marked::run("a,‸\n  ...b", join), "a,‸ ...b");
        assert_eq!(marked::run("a‸\n\nb", join), "a‸\nb");
        assert_eq!(marked::run("a‸", join), "a‸");
    }

    /// E5: the pieces of a string become one string, the second line of a comment loses its mark.
    #[test]
    fn e5_join_makes_one_string_and_one_comment() {
        let join = |text: &str, carets: &[Caret]| join(text, carets, TS);
        assert_eq!(marked::run("a = 'b ‸' +\n    'c';", join), "a = 'b ‸c';");
        assert_eq!(marked::run("a = 'b ‸'\n    + 'c';", join), "a = 'b ‸c';");
        assert_eq!(
            marked::run("a = 'b‸' +\n  \"c\";", join),
            "a = 'b' +‸ \"c\";"
        );
        assert_eq!(marked::run("a = b‸ +\n  'c';", join), "a = b +‸ 'c';");
        assert_eq!(marked::run("// a‸\n// b", join), "// a‸ b");
        assert_eq!(
            marked::run("/**\n * a‸\n * b\n */", join),
            "/**\n * a‸ b\n */"
        );
        assert_eq!(marked::run("a(); // '‸\n'b'", join), "a(); // '‸ 'b'");
    }

    /// E27: a line under the caret or above it from any place of its line, as deep as it belongs; what is split goes
    /// below.
    #[test]
    fn e27_new_lines_keep_the_indentation() {
        let after = |text: &str, carets: &[Caret]| new_line_after(text, carets, "  ");
        let before = |text: &str, carets: &[Caret]| new_line_before(text, carets, "  ");
        let split = |text: &str, carets: &[Caret]| split(text, carets, "  ");
        assert_eq!(marked::run("  a‸bc\nd", after), "  abc\n  ‸\nd");
        assert_eq!(marked::run("‸if (a) {\n}", after), "if (a) {\n  ‸\n}");
        assert_eq!(marked::run("f( // b‸", after), "f( // b\n  ‸");
        assert_eq!(marked::run("// f (‸", after), "// f (\n‸");
        assert_eq!(marked::run("a\n  b‸c\n", before), "a\n  ‸\n  bc\n");
        assert_eq!(marked::run("{\n}‸", before), "{\n  ‸\n}");
        assert_eq!(marked::run("{\n  a\n}‸", before), "{\n  a\n  ‸\n}");
        assert_eq!(marked::run("‸a", before), "‸\na");
        assert_eq!(marked::run("  ab‸  cd", split), "  ab‸\n  cd");
        assert_eq!(marked::run("{‸a}", split), "{‸\n  a}");
        assert_eq!(marked::run("{a‸}", split), "{a‸\n}");
    }

    /// E27, ED-7: small letters become capital, anything else small, in every script; the word of a caret.
    #[test]
    fn e27_toggle_case_turns_small_into_capital_and_back() {
        assert_eq!(marked::run("«привет»", toggle_case), "«ПРИВЕТ»");
        assert_eq!(marked::run("«Привет Ok»", toggle_case), "«привет ok»");
        assert_eq!(marked::run("a стр‸аса b", toggle_case), "a «СТРАСА» b");
        assert_eq!(marked::run("aBc‸ + d", toggle_case), "«abc» + d");
        assert_eq!(marked::run("«straße»", toggle_case), "«STRASSE»");
        assert_eq!(marked::run("a + ‸ b", toggle_case), "a + ‸ b");
    }

    /// E27: the lines of the selection in order or turned around, all of the text without one.
    #[test]
    fn e27_lines_are_sorted_and_turned_around() {
        assert_eq!(marked::run("z\n«b\nC\na»\n0", sort), "z\n«a\nb\nC»\n0");
        assert_eq!(marked::run("b\na‸\n", sort), "a\nb‸\n");
        assert_eq!(marked::run("«1\n2\n3\n»0", reverse), "«3\n2\n1\n»0");
        assert!(sort("a\nb", &[Caret::caret(0)]).is_nothing());
    }
}
