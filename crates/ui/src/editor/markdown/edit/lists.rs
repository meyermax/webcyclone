//! The lists of a Markdown text (L27, LG-078, ED-146): Enter goes on with the next item, an empty item ends the list, Tab at
//! the start of an item puts it into the one before, and the numbers follow by themselves.
//!
//! A rule writes the lines of the list anew with a sign where the caret is; then the numbers are put right in all of them,
//! and the sign gives its place to the caret. A number that got a digit more moves what is under its item to the right:
//! Markdown would take it out of the item.

use std::ops::Range;

use rune::Caret;

use super::fences::{Fences, is_in_a_code};
use crate::editor::typing::change::{Change, line_end, line_start, lines_of, range_of, selected};

/// Where the caret is in lines that are written anew: a sign nobody types.
const HERE: char = '\u{e000}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bullets,
    Numbers,
    Tasks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    Bullet(char),
    /// With `.` or `)` after it.
    Number(u32, char),
}

/// An item of a list, by the bytes of its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Item {
    /// The blanks and the `>` of the quotes before the sign.
    before: usize,
    sign: Sign,
    /// Where the sign ends, before its blank.
    sign_end: usize,
    /// Its box, `[ ]`; whether it is checked.
    task: Option<bool>,
    /// Where the words begin.
    words: usize,
}

/// The blanks and the quotes a line begins with.
fn quotes(line: &str) -> usize {
    let mut at = 0;
    loop {
        let blanks = line[at..].len() - line[at..].trim_start_matches([' ', '\t']).len();
        match line[at + blanks..].strip_prefix('>') {
            Some(rest) => at += blanks + 1 + usize::from(rest.starts_with(' ')),
            None => return at + blanks,
        }
    }
}

fn item_of(line: &str) -> Option<Item> {
    let line = line.trim_end_matches(['\n', '\r']);
    let before = quotes(line);
    let rest = &line[before..];
    let first = rest.chars().next()?;
    let digits = rest.len()
        - rest
            .trim_start_matches(|sign: char| sign.is_ascii_digit())
            .len();
    let (sign, length) = match first {
        '-' | '*' | '+' => (Sign::Bullet(first), 1),
        _ if (1..=9).contains(&digits) => {
            let end = rest[digits..].chars().next()?;
            let is_it = matches!(end, '.' | ')');
            let number = rest[..digits].parse().ok()?;
            is_it.then_some((Sign::Number(number, end), digits + 1))?
        }
        _ => return None,
    };
    let sign_end = before + length;
    let after = &line[sign_end..];
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return None;
    }
    let mut words = sign_end + usize::from(!after.is_empty());
    let mut task = None;
    for (mark, is_checked) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
        if let Some(rest) = line[words..].strip_prefix(mark)
            && (rest.is_empty() || rest.starts_with(' '))
        {
            task = Some(is_checked);
            words += mark.len() + usize::from(!rest.is_empty());
        }
    }
    Some(Item {
        before,
        sign,
        sign_end,
        task,
        words,
    })
}

/// Where the words of a line begin, after its quotes, the sign of its list or of its heading.
pub fn prefix_of(line: &str) -> usize {
    if let Some(item) = item_of(line) {
        return item.words;
    }
    let level = level_of(line, 0);
    quotes(line) + if level > 0 { level + 1 } else { 0 }
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// Whether a line belongs to a list: an item, or words under one.
fn is_of_a_list(line: &str) -> bool {
    item_of(line).is_some() || !is_blank(line) && line.starts_with([' ', '\t'])
}

/// The lines of the list around a line, with the empty ones between its items.
fn list_around(text: &str, at: usize) -> Range<usize> {
    let mut start = line_start(text, at);
    loop {
        let before = text[..start].trim_end_matches([' ', '\t', '\n', '\r']);
        // Empty lines between two items do not end a list, however many there are.
        let previous = line_start(text, before.len());
        if start == 0 || !is_of_a_list(&text[previous..start]) {
            break;
        }
        start = previous;
    }
    let mut end = line_end(text, at);
    while let Some(rest) = text[end..].strip_prefix('\n') {
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t', '\n', '\r']).len();
        let next = line_start(text, end + 1 + blanks);
        if next <= end || !is_of_a_list(&text[next..line_end(text, next)]) {
            break;
        }
        end = line_end(text, next);
    }
    start..end
}

/// How far the words of a line are moved to the right: a tab is four.
fn indent_of(line: &str) -> usize {
    let blanks = line[..quotes(line)].chars();
    blanks.map(|sign| if sign == '\t' { 4 } else { 1 }).sum()
}

/// A level of a list whose items have numbers.
struct Level {
    depth: usize,
    /// The number of the last item.
    last: u32,
    /// How much more the next one has: nothing in a list whose first two have the same number. It is written so on
    /// purpose, Markdown counts itself.
    step: Option<u32>,
    /// How wide the sign of the last item was, and how wide it is now.
    was: usize,
    is: usize,
    /// How many blanks more what is under the item has for it.
    grown: usize,
}

/// The items of each level get the numbers after the one of its first item.
fn renumbered(lines: &str) -> String {
    let mut written = String::with_capacity(lines.len());
    let mut levels: Vec<Level> = Vec::new();
    let mut fences = Fences::default();
    for line in lines.split_inclusive('\n') {
        let depth = indent_of(line);
        // What looks like an item in a code is none.
        let is_code = fences.is_open();
        fences.has(line.trim_end_matches(['\n', '\r']));
        let item = item_of(line).filter(|_| !is_code);
        // The line of the caret after its sign is gone is no end of the list.
        let is_words = item.is_none() && !is_blank(line) && !is_code && !line.contains(HERE);
        if is_words && depth == 0 {
            levels.clear();
        }
        let mut more = 0;
        for level in levels.iter_mut().filter(|level| level.depth < depth) {
            let (was, is) = (level.depth + level.was + 1, level.depth + level.is + 1);
            if depth >= was {
                level.grown = level.grown.max(is.saturating_sub(depth));
                more += level.grown;
            }
        }
        let before = quotes(line);
        if !is_blank(line) {
            written.push_str(&line[..before]);
            written.push_str(&" ".repeat(more));
        }
        let Some(item) = item else {
            written.push_str(if is_blank(line) {
                line
            } else {
                &line[before..]
            });
            continue;
        };
        levels.retain(|level| level.depth <= depth);
        let Sign::Number(own, end) = item.sign else {
            levels.retain(|level| level.depth < depth);
            written.push_str(&line[before..]);
            continue;
        };
        if levels.last().is_none_or(|level| level.depth != depth) {
            levels.push(Level {
                depth,
                last: own,
                step: None,
                was: 0,
                is: 0,
                grown: 0,
            });
        } else if let Some(level) = levels.last_mut() {
            let step = *level.step.get_or_insert(u32::from(own != level.last));
            level.last = level.last.saturating_add(step);
        }
        let number = levels.last().map_or(own, |level| level.last);
        let sign = format!("{number}{end}");
        if let Some(level) = levels.last_mut() {
            level.was = item.sign_end - item.before;
            level.is = sign.len();
            level.grown = 0;
        }
        written.push_str(&sign);
        written.push_str(&line[item.sign_end..]);
    }
    written
}

/// A text whose lists have their numbers in order.
pub fn numbered(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    let mut fences = Fences::default();
    let mut start = 0;
    while start < text.len() {
        let end = line_end(text, start);
        let line = &text[start..end];
        let is_a_list = !fences.is_open() && item_of(line).is_some();
        fences.has(line);
        let end = match is_a_list {
            true => start.max(list_around(text, start).end),
            false => end,
        };
        if is_a_list {
            written.push_str(&renumbered(&text[start..end]));
            // A code in an item may go on after its last line.
            for line in text[start..end].split('\n').skip(1) {
                fences.has(line);
            }
        } else {
            written.push_str(line);
        }
        if end < text.len() {
            written.push('\n');
        }
        start = end + 1;
    }
    written
}

/// The lines of a list written anew: only what differs is replaced.
fn change(text: &str, lines: Range<usize>, new: &str) -> Option<Change> {
    let new = renumbered(new);
    let caret = new.find(HERE)?;
    let new = new.replacen(HERE, "", 1);
    let old = &text[lines.clone()];
    let same = |left: std::str::Chars<'_>, right: std::str::Chars<'_>| -> usize {
        let pairs = left.zip(right).take_while(|(one, other)| one == other);
        pairs.map(|(sign, _)| sign.len_utf8()).sum()
    };
    let first = same(old.chars(), new.chars());
    let (rest, new_rest) = (&old[first..], &new[first..]);
    let ends = rest.chars().rev().zip(new_rest.chars().rev());
    let last: usize = ends
        .take_while(|(one, other)| one == other)
        .map(|(sign, _)| sign.len_utf8())
        .sum();
    let range = lines.start + first..lines.end - last;
    let inserted = &new_rest[..new_rest.len() - last];
    let caret = Caret::caret(lines.start + caret);
    let edits = match range.is_empty() && inserted.is_empty() {
        true => Vec::new(),
        false => vec![(range, inserted.to_owned())],
    };
    Some(Change {
        edits,
        carets: Some(vec![caret]),
    })
}

/// The line of a caret that has nothing chosen, when the rules may change it.
fn line_of(text: &str, caret: &Caret) -> Option<Range<usize>> {
    let at = caret.focus;
    let line = line_start(text, at)..line_end(text, at);
    (caret.is_empty() && !is_in_a_code(text, at)).then_some(line)
}

/// The list with other words in the place of some of its bytes.
fn with(text: &str, list: &Range<usize>, gone: Range<usize>, new: &str) -> String {
    format!(
        "{}{new}{}",
        &text[list.start..gone.start],
        &text[gone.end..list.end]
    )
}

/// The item above a line that it is under, or that is at its side: the nearest one that is not deeper than `depth`.
fn item_above(lines: &str, depth: usize) -> Option<(&str, Item)> {
    let above = lines.lines().rev();
    let mut items = above.filter_map(|line| Some((line, item_of(line)?)));
    items.find(|(line, _)| indent_of(line) <= depth)
}

/// Enter in an item: the next one begins, with a box if this one has a box. In an empty item the list ends, or goes on one
/// level higher. In a quote the quote goes on.
pub fn enter(text: &str, caret: &Caret) -> Option<Change> {
    let line = line_of(text, caret)?;
    let words = &text[line.clone()];
    let at = caret.focus - line.start;
    let Some(item) = item_of(words) else {
        let quotes = quotes(words);
        if !words[..quotes].contains('>') || at < quotes {
            return None;
        }
        return Some(match is_blank(&words[quotes..]) {
            true => Change::one(line.clone(), "", line.start),
            false => {
                let new = format!("\n{}", &words[..quotes]);
                let after = caret.focus + new.len();
                Change::one(caret.focus..caret.focus, new, after)
            }
        });
    };
    if at < item.words {
        return None;
    }
    let list = list_around(text, caret.focus);
    let depth = indent_of(words);
    if is_blank(&words[item.words..]) {
        let outer = depth
            .checked_sub(1)
            .and_then(|depth| item_above(&text[list.start..line.start], depth));
        let new = match outer {
            Some((other, outer)) => {
                let task = outer.task.map_or("", |_| "[ ] ");
                format!("{} {task}{HERE}", next_sign(other, &outer))
            }
            // The quote it is in goes on.
            None => match words[..item.before].rfind('>') {
                Some(sign) => format!("{} {HERE}", &words[..=sign]),
                None => HERE.to_string(),
            },
        };
        return change(text, list.clone(), &with(text, &list, line, &new));
    }
    let rest = &text[caret.focus..line.end];
    let blanks = rest.len() - rest.trim_start().len();
    let task = item.task.map_or("", |_| "[ ] ");
    // Where the item after it has the same number, all of them do.
    let below = text[line.end..list.end].lines();
    let next = below
        .filter_map(|line| Some((line, item_of(line)?)))
        .find(|(line, _)| indent_of(line) <= depth);
    let is_as_the_next = next.is_some_and(|(line, next)| {
        indent_of(line) == depth && matches!(item.sign, Sign::Number(..)) && next.sign == item.sign
    });
    let sign = match is_as_the_next {
        true => words[..item.sign_end].to_owned(),
        false => next_sign(words, &item),
    };
    let gone = caret.focus..caret.focus + blanks;
    let new = format!("\n{sign} {task}{HERE}");
    change(text, list.clone(), &with(text, &list, gone, &new))
}

/// The beginning of a line with the sign of its item, for the item after it.
fn next_sign(line: &str, item: &Item) -> String {
    match item.sign {
        Sign::Bullet(_) => line[..item.sign_end].to_owned(),
        Sign::Number(number, end) => {
            format!("{}{}{end}", &line[..item.before], number.saturating_add(1))
        }
    }
}

/// What goes with an item when it is moved: the lines under it that are deeper, up to `end`.
fn under(text: &str, line: &Range<usize>, depth: usize, end: usize) -> Range<usize> {
    let mut last = line.end;
    let mut start = line.end + 1;
    while start < end {
        let line_end = line_end(text, start);
        let line = &text[start..line_end];
        match (is_blank(line), indent_of(line) > depth) {
            (true, _) => {}
            (false, true) => last = line_end,
            (false, false) => break,
        }
        start = line_end + 1;
    }
    line.end..last
}

/// Writes the item of the caret with another beginning, and what is under it as far from it as it was.
fn put(
    text: &str,
    caret: &Caret,
    line: Range<usize>,
    item: &Item,
    before: &str,
    sign: &str,
) -> Option<Change> {
    let words = &text[line.clone()];
    let list = list_around(text, caret.focus);
    let under = under(text, &line, indent_of(words), list.end);
    let old = &words[..item.before];
    let wider = " ".repeat(sign.len().saturating_sub(item.sign_end - item.before));
    let moved = text[under.clone()]
        .split('\n')
        .map(|line| match line.strip_prefix(old) {
            Some(rest) if !is_blank(line) => format!("{before}{wider}{rest}"),
            _ => line.to_owned(),
        });
    let moved: Vec<String> = moved.collect();
    let at = (caret.focus - line.start).max(item.sign_end);
    let (after_the_sign, rest) = (&words[item.sign_end..at], &words[at..]);
    let new = format!(
        "{before}{sign}{after_the_sign}{HERE}{rest}{}",
        moved.join("\n")
    );
    change(
        text,
        list.clone(),
        &with(text, &list, line.start..under.end, &new),
    )
}

/// The item whose sign or first word the caret is at.
fn at_the_start<'a>(text: &'a str, caret: &Caret) -> Option<(Range<usize>, &'a str, Item)> {
    let line = line_of(text, caret)?;
    let words = &text[line.clone()];
    let item = item_of(words)?;
    let at = caret.focus - line.start;
    (item.before..=item.words)
        .contains(&at)
        .then_some((line, words, item))
}

/// Tab where the words of an item begin: the item goes into the one before it, whose words it stands under.
pub fn tab(text: &str, caret: &Caret) -> Option<Change> {
    let (line, words, item) = at_the_start(text, caret)?;
    let above = &text[list_around(text, caret.focus).start..line.start];
    let depth = indent_of(words);
    // The first one of its level has nothing to go into.
    let (other, outer) = item_above(above, depth).filter(|(other, _)| indent_of(other) == depth)?;
    // What is in that item already, from the caret up.
    let inside = above.lines().rev().map_while(|line| match item_of(line) {
        Some(_) if indent_of(line) <= depth => None,
        item => Some(item.map(|item| (line, item))),
    });
    let inside: Vec<(&str, Item)> = inside.flatten().collect();
    let first = inside.last();
    let before = match first {
        Some((line, item)) => line[..item.before].to_owned(),
        None => {
            let blanks = " ".repeat(outer.sign_end + 1 - outer.before);
            format!("{}{blanks}", &other[..outer.before])
        }
    };
    let last = first.and_then(|(first, _)| {
        let mut items = inside.iter();
        items.find(|(line, _)| indent_of(line) == indent_of(first))
    });
    let sign = match (item.sign, last) {
        (Sign::Bullet(sign), _) => sign.to_string(),
        (Sign::Number(..), Some((line, last))) if matches!(last.sign, Sign::Number(..)) => {
            next_sign(line, last).split_off(last.before)
        }
        (Sign::Number(_, end), _) => format!("1{end}"),
    };
    put(text, caret, line, &item, &before, &sign)
}

/// Shift+Tab there: the item leaves the one it is in, and comes after it.
pub fn back(text: &str, caret: &Caret) -> Option<Change> {
    let (line, words, item) = at_the_start(text, caret)?;
    let above = &text[list_around(text, caret.focus).start..line.start];
    let (other, outer) = item_above(above, indent_of(words).checked_sub(1)?)?;
    let sign = next_sign(other, &outer).split_off(outer.before);
    put(text, caret, line, &item, &other[..outer.before], &sign)
}

/// Backspace where the words of an item begin: its sign goes, the words stay.
pub fn backspace(text: &str, caret: &Caret) -> Option<Change> {
    let line = line_of(text, caret)?;
    let words = &text[line.clone()];
    let item = item_of(words)?;
    if caret.focus - line.start != item.words {
        return None;
    }
    let list = list_around(text, caret.focus);
    let new = format!("{}{HERE}{}", &words[..item.before], &words[item.words..]);
    change(text, list.clone(), &with(text, &list, line, &new))
}

/// Makes a list of the lines that are chosen, another one of a list, or plain lines of a list of this kind.
pub fn toggle(text: &str, carets: &[Caret], kind: Kind) -> Option<Change> {
    let caret = carets.first()?;
    let chosen = range_of(caret);
    let lines = lines_of(text, &chosen);
    let old = &text[lines.clone()];
    let is_it = |line: &str| {
        let item = item_of(line);
        item.is_some_and(|item| match kind {
            Kind::Tasks => item.task.is_some(),
            Kind::Bullets => matches!(item.sign, Sign::Bullet(_)) && item.task.is_none(),
            Kind::Numbers => matches!(item.sign, Sign::Number(..)),
        })
    };
    let has_words = old.lines().any(|line| !is_blank(line));
    let mut filled = old.lines().filter(|line| !is_blank(line) || !has_words);
    let is_off = has_words && filled.clone().all(is_it);
    let mut number = 0;
    // The first item of a list begins with a one: the others get their numbers after it.
    let mut signed = |line: &str| {
        let (before, words) = match item_of(line) {
            Some(item) => (item.before, item.words),
            None => (quotes(line), quotes(line)),
        };
        number += 1;
        let sign = match kind {
            _ if is_off => String::new(),
            Kind::Bullets => "- ".into(),
            Kind::Numbers => format!("{number}. "),
            Kind::Tasks => "- [ ] ".into(),
        };
        format!("{}{sign}{}", &line[..before], &line[words..])
    };
    if filled.next().is_none() && !old.is_empty() {
        return None;
    }
    let new: Vec<String> = old
        .split('\n')
        .map(|line| match is_blank(line) && has_words {
            true => line.to_owned(),
            false => signed(line),
        })
        .collect();
    let new = renumbered(&new.join("\n"));
    let carets = match chosen.is_empty() {
        true => {
            let grown = new.len() as isize - old.len() as isize;
            Caret::caret(chosen.start.saturating_add_signed(grown).max(lines.start))
        }
        false => Caret::selection(lines.start, lines.start + new.len()),
    };
    Some(Change {
        edits: vec![(lines, new)],
        carets: Some(vec![carets]),
    })
}

/// The level of the heading a place is in; 0: it is in none.
pub fn level_of(text: &str, at: usize) -> usize {
    let line = &text[line_start(text, at)..line_end(text, at)];
    let words = &line[quotes(line)..];
    let signs = words.len() - words.trim_start_matches('#').len();
    let is_one = (1..=6).contains(&signs) && words[signs..].starts_with(' ');
    if is_one { signs } else { 0 }
}

/// Makes the line where the selection begins a heading of a level, from 1; 0: a plain line. What is chosen stays so.
pub fn heading(text: &str, caret: &Caret, level: usize) -> Change {
    let chosen = range_of(caret);
    let line = line_start(text, chosen.start)..line_end(text, chosen.start);
    let words = &text[line.clone()];
    let sign = match level {
        0 => String::new(),
        level => format!("{} ", "#".repeat(level.min(6))),
    };
    let gone = line.start + quotes(words)..line.start + prefix_of(words);
    let at = |place: usize| place.max(gone.end) - gone.end + gone.start + sign.len();
    let caret = selected(at(chosen.start)..at(chosen.end), caret);
    Change::new(vec![(gone, sign)], Some(vec![caret]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::typing::change::marked;

    type Rule = fn(&str, &Caret) -> Option<Change>;

    fn after(rule: Rule, text: &str) -> Option<String> {
        let (plain, carets) = marked::read(text);
        rule(&plain, &carets[0])?;
        Some(marked::run(text, |text, carets| {
            rule(text, &carets[0]).unwrap()
        }))
    }

    fn check(rule: Rule, cases: &[(&str, Option<&str>)]) {
        for (text, expected) in cases {
            assert_eq!(after(rule, text).as_deref(), *expected, "{text:?}");
        }
    }

    /// L27, LG-078, ED-146: Enter goes on with the list, whatever its signs are, with a box and in a quote.
    #[test]
    fn l27_lg078_ed146_enter_goes_on_with_a_list() {
        check(
            enter,
            &[
                ("- a‸", Some("- a\n- ‸")),
                ("  * a‸b", Some("  * a\n  * ‸b")),
                ("- a ‸ b", Some("- a \n- ‸b")),
                ("- [x] a‸", Some("- [x] a\n- [ ] ‸")),
                ("> - a‸", Some("> - a\n> - ‸")),
                ("> a‸", Some("> a\n> ‸")),
                ("- a\n\n  b\n- c‸", Some("- a\n\n  b\n- c\n- ‸")),
                // It is no list, or the caret is before its words.
                ("a‸", None),
                ("‸- a", None),
                ("-a‸", None),
                ("2026.a‸", None),
                ("```\n- a‸\n```", None),
            ],
        );
    }

    /// L27, LG-078, ED-146: the numbers go on, also the ones of the items after it; a list where all are `1.` stays so.
    #[test]
    fn l27_lg078_ed146_the_numbers_follow() {
        check(
            enter,
            &[
                ("1. a‸", Some("1. a\n2. ‸")),
                ("9) a‸", Some("9) a\n10) ‸")),
                (
                    "1. a‸\n2. b\n   - x\n\n3. c\n\nend",
                    Some("1. a\n2. ‸\n3. b\n   - x\n\n4. c\n\nend"),
                ),
                ("1. a\n1. b‸\n1. c", Some("1. a\n1. b\n1. ‸\n1. c")),
                ("1. a‸\n1. b", Some("1. a\n1. ‸\n1. b")),
                // A code of an item is left as it is.
                (
                    "1. a‸\n   ```\n   7. x\n   7. y\n   ```\n2. b",
                    Some("1. a\n2. ‸\n   ```\n   7. x\n   7. y\n   ```\n3. b"),
                ),
                // What is under an item stays under it when its number has a digit more.
                (
                    "8. a‸\n9. b\n   - x\n     - y\n   z",
                    Some("8. a\n9. ‸\n10. b\n    - x\n      - y\n    z"),
                ),
                (
                    "1. a\n   1. x‸\n   2. y\n2. b",
                    Some("1. a\n   1. x\n   2. ‸\n   3. y\n2. b"),
                ),
            ],
        );
    }

    /// L27, ED-146: an empty item ends the list, a nested one goes on one level higher.
    #[test]
    fn l27_ed146_an_empty_item_ends_the_list() {
        check(
            enter,
            &[
                ("- a\n- ‸", Some("- a\n‸")),
                ("- a\n  - ‸", Some("- a\n- ‸")),
                (
                    "1. a\n   - b\n   - ‸\n2. c",
                    Some("1. a\n   - b\n2. ‸\n3. c"),
                ),
                ("- [ ] a\n- [ ] ‸", Some("- [ ] a\n‸")),
                ("> a\n> ‸", Some("> a\n‸")),
                ("> - a\n> - ‸", Some("> - a\n> ‸")),
                ("1. a\n2. ‸\n3. b", Some("1. a\n‸\n2. b")),
            ],
        );
    }

    /// L27, ED-146: Tab puts an item into the one before, under its words, Shift+Tab takes it out; Backspace takes the sign
    /// away.
    #[test]
    fn l27_ed146_tab_and_backspace_at_the_start_of_an_item() {
        check(
            tab,
            &[
                ("- a\n- ‸b", Some("- a\n  - ‸b")),
                ("1. a\n2. ‸b\n3. c", Some("1. a\n   1. ‸b\n2. c")),
                ("- a\n  - b\n  - ‸c", Some("- a\n  - b\n    - ‸c")),
                // What is under it goes with it, and it stands where the others in that item do.
                (
                    "- a\n- ‸b\n  - x\n\n  y\n- c",
                    Some("- a\n  - ‸b\n    - x\n\n    y\n- c"),
                ),
                ("- a\n    - b\n- ‸c", Some("- a\n    - b\n    - ‸c")),
                ("1. a\n   1. b\n2. ‸c", Some("1. a\n   1. b\n   2. ‸c")),
                ("- ‸a", None),
                ("- a\n  - ‸b", None),
                ("- a\n- b‸", None),
                ("a‸", None),
            ],
        );
        check(
            back,
            &[
                ("- a\n  - ‸b", Some("- a\n- ‸b")),
                (
                    "1. a\n   - ‸b\n     - x\n2. c",
                    Some("1. a\n2. ‸b\n   - x\n3. c"),
                ),
                ("- ‸a", None),
                ("- a\n  - b‸", None),
            ],
        );
        check(
            backspace,
            &[
                ("- ‸a", Some("‸a")),
                ("1. a\n2. ‸b\n3. c", Some("1. a\n‸b\n2. c")),
                ("- [ ] ‸a", Some("‸a")),
                ("- a‸", None),
                ("‸a", None),
            ],
        );
    }

    /// L27, LG-078, ED-147: the lines that are chosen become a list, another list, plain lines.
    #[test]
    fn l27_lg078_ed147_lines_become_a_list() {
        let made = |kind: Kind, text: &str| {
            marked::run(text, |text, carets| toggle(text, carets, kind).unwrap())
        };
        assert_eq!(made(Kind::Bullets, "«a\nb»"), "«- a\n- b»");
        assert_eq!(made(Kind::Numbers, "«- a\n\n- b»"), "«1. a\n\n2. b»");
        assert_eq!(made(Kind::Tasks, "«1. a\n2. b»"), "«- [ ] a\n- [ ] b»");
        assert_eq!(made(Kind::Tasks, "«- [ ] a\n- [x] b»"), "«a\nb»");
        assert_eq!(made(Kind::Bullets, "«- a\nb»"), "«- a\n- b»");
        assert_eq!(made(Kind::Bullets, "a‸b"), "- a‸b");
        assert_eq!(made(Kind::Bullets, "- a‸b"), "a‸b");
        assert_eq!(made(Kind::Numbers, "‸"), "1. ‸");
    }

    /// L27, LG-078, ED-147: a line becomes a heading of a level, and plain again.
    #[test]
    fn l27_lg078_ed147_a_heading() {
        let made = |level: usize, text: &str| {
            marked::run(text, |text, carets| heading(text, &carets[0], level))
        };
        assert_eq!(made(2, "x\na‸b"), "x\n## a‸b");
        assert_eq!(made(1, "### a‸b"), "# a‸b");
        assert_eq!(made(0, "### ‸ab"), "‸ab");
        assert_eq!(made(3, "- a‸"), "### a‸");
        assert_eq!(made(9, "‸"), "###### ‸");
        assert_eq!(made(2, "a «b\nc»"), "## a «b\nc»");
        assert_eq!(made(0, "«# b»"), "«b»");
        let text = "> ## a\n#b\n# ";
        assert_eq!(
            [0, 6, 7, text.len()].map(|at| level_of(text, at)),
            [2, 2, 0, 1]
        );
    }

    /// NFR-1: a long list is written anew at a key without a pause.
    #[test]
    fn l27_nfr1_a_long_list() {
        let text: String = (1..20_000).map(|at| format!("{at}. a\n")).collect();
        let started = std::time::Instant::now();
        let caret = Caret::caret("1. a".len());
        let change = enter(&text, &caret).unwrap();
        assert_eq!(change.edits.len(), 1);
        assert!(started.elapsed().as_secs() < 5);
    }
}
