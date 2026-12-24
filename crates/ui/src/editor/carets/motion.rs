//! Where the caret goes in the code (ED-2, E32): the start of the code of a line and then of the line, the parts of a name
//! written in camel case, and what Backspace takes among the blanks a line begins with. Offsets of the text, without a
//! window.

use std::ops::Range;

use webcyclone_core::api::documents::Indentation;

use crate::editor::language::completion::is_part_of_a_name;

fn line_start(text: &str, caret: usize) -> usize {
    text[..caret].rfind('\n').map_or(0, |feed| feed + 1)
}

fn is_blank(character: char) -> bool {
    character == ' ' || character == '\t'
}

/// The bytes of the blanks at the start of a text.
fn blanks(text: &str) -> usize {
    text.len() - text.trim_start_matches(is_blank).len()
}

/// The start of a line for the caret (Smart Home): the start of its code; from there, and from among the blanks before it,
/// the start of the line; from the start of the line, its code again.
pub fn home(text: &str, caret: usize) -> usize {
    let start = line_start(text, caret);
    let rest = &text[start..];
    let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
    let code = start + blanks(line);
    match caret {
        // A line of blanks only has no code.
        _ if line.trim().is_empty() => start,
        _ if caret == start || caret > code => code,
        _ => start,
    }
}

/// The part of a name in camel case that a character begins: after a small letter or a digit a capital one, after several
/// capitals the last of them, when a small letter follows, and the first one after `_` or `$`.
fn begins_a_part(before: Option<char>, character: char, after: Option<char>) -> bool {
    let is_separator = |character: char| character == '_' || character == '$';
    let Some(before) = before else {
        return true;
    };
    is_separator(before) != is_separator(character)
        || character.is_uppercase()
            && (!before.is_uppercase() || after.is_some_and(char::is_lowercase))
}

/// What a caret goes over at once.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blank,
    Break,
    Name,
    Separator,
    Mark,
}

fn kind(character: char) -> Kind {
    match character {
        '\n' | '\r' => Kind::Break,
        '_' | '$' => Kind::Separator,
        _ if character.is_whitespace() => Kind::Blank,
        _ if is_part_of_a_name(character) => Kind::Name,
        _ => Kind::Mark,
    }
}

/// The end of the part of a name after the caret, or of the run of signs: a word forward with CamelHumps words.
pub fn next_part(text: &str, caret: usize) -> usize {
    let mut at = caret;
    let mut characters = text[caret..].chars().peekable();
    // The blanks, the ends of lines and `_` before a part are gone over with it.
    let first = loop {
        let Some(character) = characters.next() else {
            return at;
        };
        at += character.len_utf8();
        match kind(character) {
            Kind::Name | Kind::Mark => break character,
            _ => {}
        }
    };
    let mut before = first;
    while let Some(&character) = characters.peek() {
        if kind(character) != kind(first) {
            break;
        }
        characters.next();
        if kind(first) == Kind::Name
            && begins_a_part(Some(before), character, characters.peek().copied())
        {
            break;
        }
        at += character.len_utf8();
        before = character;
    }
    at
}

/// The start of the part of a name before the caret, or of the run of signs: a word back with CamelHumps words.
pub fn previous_part(text: &str, caret: usize) -> usize {
    let mut at = caret;
    let mut characters = text[..caret].chars().rev().peekable();
    let first = loop {
        let Some(character) = characters.next() else {
            return at;
        };
        at -= character.len_utf8();
        match kind(character) {
            Kind::Name | Kind::Mark => break character,
            _ => {}
        }
    };
    let mut after = text[at + first.len_utf8()..caret].chars().next();
    let mut character = first;
    while let Some(&before) = characters.peek() {
        if kind(before) != kind(first)
            || kind(first) == Kind::Name && begins_a_part(Some(before), character, after)
        {
            break;
        }
        characters.next();
        at -= before.len_utf8();
        (after, character) = (Some(character), before);
    }
    at
}

/// The parts of the word `word` of the text that hold the caret: the smallest selection with CamelHumps words.
pub fn part_at(text: &str, word: &Range<usize>, caret: usize) -> Range<usize> {
    let end = match caret < word.end {
        true => next_part(text, caret).min(word.end),
        false => word.end,
    };
    let start = previous_part(text, end).max(word.start);
    start..end
}

/// The columns of the blanks a line begins with.
fn columns(blanks: &str, tab_size: usize) -> usize {
    let mut column = 0;
    for blank in blanks.chars() {
        column += match blank {
            '\t' => tab_size - column % tab_size,
            _ => 1,
        };
    }
    column
}

/// The blanks of an indentation `columns` wide.
pub fn indentation_of(columns: usize, style: Indentation) -> String {
    let size = style.size.max(1) as usize;
    match style.tabs {
        true => "\t".repeat(columns / size) + &" ".repeat(columns % size),
        false => " ".repeat(columns),
    }
}

/// How far the code of a line should stand: as the last line with code before it, one level more after an opening
/// bracket, one less for a closing one.
fn proper_columns(before: &str, line: &str, style: Indentation) -> usize {
    let size = style.size.max(1) as usize;
    let Some(last) = before.lines().rev().find(|line| !line.trim().is_empty()) else {
        return 0;
    };
    let mut proper = columns(&last[..blanks(last)], size);
    if last.trim_end().ends_with(['{', '(', '[']) {
        proper += size;
    }
    if line.trim_start().starts_with(['}', ')', ']']) {
        proper = proper.saturating_sub(size);
    }
    proper
}

/// Backspace among the blanks a line begins with, as in the reference: a line that stands too far goes to its place; one
/// that stands there or before it goes up to the line before, or takes the place of an empty one. What is replaced and by
/// what; `None` when there is something else before the caret, or at the start of the text.
pub fn backspace(text: &str, caret: usize, style: Indentation) -> Option<(Range<usize>, String)> {
    let start = line_start(text, caret);
    if start == 0 || !text[start..caret].chars().all(is_blank) {
        return None;
    }
    let rest = &text[start..];
    let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
    let code = start + blanks(line);
    let size = style.size.max(1) as usize;
    let proper = proper_columns(&text[..start], line, style);
    if columns(&text[start..code], size) > proper {
        return Some((start..code, indentation_of(proper, style)));
    }
    let before = text[..start - 1].trim_end_matches(is_blank);
    if before.is_empty() || before.ends_with('\n') {
        // The line before is empty: this one takes its place.
        return Some((before.len()..code, indentation_of(proper, style)));
    }
    let after = line.trim_start();
    let is_joined_without_a_blank = after.is_empty()
        || before.ends_with(['(', '[', '.'])
        || after.starts_with([')', ']', ',', ';', '.']);
    let between = if is_joined_without_a_blank { "" } else { " " };
    Some((before.len()..code, between.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACES: Indentation = Indentation {
        size: 2,
        tabs: false,
    };

    /// The offset of `|` in a text, and the text without it.
    fn marked(marked: &str) -> (String, usize) {
        (marked.replace('|', ""), marked.find('|').unwrap())
    }

    /// E32, ED-45: Home goes to the code of the line first, then to its start and back.
    #[test]
    fn e32_home_goes_to_the_code_then_to_the_line() {
        for (from, to) in [
            ("a\n  let| b;\n", "a\n  |let b;\n"),
            ("a\n  |let b;\n", "a\n|  let b;\n"),
            ("a\n|  let b;\n", "a\n  |let b;\n"),
            ("a\n | let b;\n", "a\n|  let b;\n"),
            ("a\n  let b;|", "a\n  |let b;"),
            ("l|et", "|let"),
            ("|let", "|let"),
            ("a\n  |  \nb", "a\n|    \nb"),
            ("a\n|\nb", "a\n|\nb"),
            ("\t\tцен|а", "\t\t|цена"),
        ] {
            let (text, caret) = marked(from);
            assert_eq!(home(&text, caret), marked(to).1, "{from:?}");
        }
    }

    /// Every place a caret stops at from the start of a text on, and from its end back.
    fn stops(text: &str) -> (Vec<usize>, Vec<usize>) {
        let (mut forward, mut back) = (vec![0], vec![text.len()]);
        while *forward.last().unwrap() < text.len() {
            forward.push(next_part(text, *forward.last().unwrap()));
        }
        while *back.last().unwrap() > 0 {
            back.push(previous_part(text, *back.last().unwrap()));
        }
        (forward, back)
    }

    fn shown(text: &str, stops: &[usize]) -> String {
        let mut stops = stops.to_vec();
        stops.sort_unstable();
        let mut shown = text.to_owned();
        for stop in stops.iter().rev() {
            shown.insert(*stop, '|');
        }
        shown
    }

    /// E32, ED-45: with CamelHumps words the caret stops at the parts of a name: at their ends on its way forward, at
    /// their starts on its way back.
    #[test]
    fn e32_the_caret_stops_at_the_parts_of_a_name() {
        for (text, forward, back) in [
            ("getUserName", "|get|User|Name|", "|get|User|Name|"),
            ("parseHTTPUrl", "|parse|HTTP|Url|", "|parse|HTTP|Url|"),
            ("MAX_ITEMS", "|MAX|_ITEMS|", "|MAX_|ITEMS|"),
            ("x2Big", "|x2|Big|", "|x2|Big|"),
            ("ценаТовара", "|цена|Товара|", "|цена|Товара|"),
            ("a.bC(1)", "|a|.|b|C|(|1|)|", "|a|.|b|C|(|1|)|"),
            ("let  a\n  b", "|let|  a|\n  b|", "|let  |a\n  |b|"),
        ] {
            let (ahead, behind) = stops(text);
            assert_eq!(shown(text, &ahead), forward, "forward");
            assert_eq!(shown(text, &behind), back, "back");
        }
        assert_eq!(next_part("a  ", 1), 3, "blanks at the end");
        assert_eq!(previous_part("  a", 2), 0, "blanks at the start");
        // From inside of a part.
        assert_eq!(next_part("getUserName", 5), 7);
        assert_eq!(previous_part("getUserName", 5), 3);
    }

    /// E32: the part of a name at the caret is the smallest selection.
    #[test]
    fn e32_the_part_at_the_caret() {
        let text = "a getUserName b";
        let word = 2..13;
        for (caret, part) in [
            (2, "get"),
            (4, "get"),
            (5, "User"),
            (7, "User"),
            (13, "Name"),
        ] {
            assert_eq!(&text[part_at(text, &word, caret)], part, "{caret}");
        }
    }

    /// E32, ED-46: Backspace among the blanks before the code puts the line where it should stand; from there the line goes
    /// up.
    #[test]
    fn e32_backspace_puts_the_line_in_its_place_then_joins_it() {
        for (from, to) in [
            // Too far: to its place, whatever is under the caret.
            ("a {\n      |b\n}", "a {\n  |b\n}"),
            ("a {\n   |   b\n}", "a {\n  |b\n}"),
            ("a;\n    |b;", "a;\n|b;"),
            ("a {\n    |}", "a {\n|}"),
            // In its place: up to the line before.
            ("a {\n  |b\n}", "a { |b\n}"),
            ("f(\n  |b)", "f(|b)"),
            ("a;\n|b;", "a; |b;"),
            ("a;  \n|", "a;|"),
            // Over an empty line.
            ("a {\n\n  |b\n}", "a {\n  |b\n}"),
            ("a;\n   \n|b;", "a;\n|b;"),
            ("\n|b", "|b"),
        ] {
            let (mut text, caret) = marked(from);
            let (range, new) = backspace(&text, caret, SPACES).expect(from);
            let after = range.start + new.len();
            text.replace_range(range, &new);
            text.insert(after, '|');
            assert_eq!(text, to, "{from:?}");
        }
        for from in ["|a", "  |a", "a\nb|", "a\n  b |c"] {
            let (text, caret) = marked(from);
            assert_eq!(backspace(&text, caret, SPACES), None, "{from:?}");
        }
        let tabs = Indentation {
            size: 4,
            tabs: true,
        };
        let (text, caret) = marked("a {\n\t\t\t|b");
        assert_eq!(backspace(&text, caret, tabs), Some((4..7, "\t".into())));
    }
}
