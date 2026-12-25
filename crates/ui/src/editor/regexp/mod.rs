//! Regular expressions of JavaScript and TypeScript (L29, LG-088, LG-089, docs/decisions/0210): their parts have colors, what is
//! wrong in one has a wave, and the list of ⌥⏎ opens the card where a person tries it on a sample and reads what its
//! parts mean ([`card`]). The syntax and the check are of our own ([`read`], [`run`]): the crate `regex` has another
//! syntax, without what stands around a match and without references to groups.

pub mod card;
mod explain;
pub mod read;
pub mod run;

#[cfg(test)]
mod cases;
#[cfg(test)]
mod tests;

use std::ops::Range;

use rune::{DecorationStyle, TextDecoration};
use rune_kit::syntax::Syntax;
use rust_i18n::t;
use webcyclone_core::api::{commands::Command, manifest::Contribution, themes::ColorRole};

use self::read::{Flags, Flaw, Literal, Part, Wrong};
use super::{
    Editor, Tab, code,
    refactor::intentions::list::{Refactoring, Row},
    structure::{Kind, Structure},
    text::Change,
    words,
};
use crate::window::State;

/// The card with the field for a sample.
pub const CHECK: &str = "editor.check-regexp";
/// The same card, at the parts of the expression.
pub const EXPLAIN: &str = "editor.explain-regexp";

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub card: Option<card::Card>,
    /// The last sample: an expression is seldom tried once.
    sample: String,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The version of the text and the rows that were looked at.
    of: Option<(u32, Vec<Range<usize>>)>,
    /// What is wrong in the expressions there, with the whole expression.
    flaws: Vec<(Range<usize>, Flaw)>,
}

pub fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        })
    };
    vec![
        command(CHECK, "editor.regexp.commands.check"),
        command(EXPLAIN, "editor.regexp.commands.explain"),
    ]
}

/// The kind of a part, whose color it has.
pub fn kind_of(part: Part) -> Syntax {
    match part {
        Part::Group => Syntax::Punctuation,
        Part::Name => Syntax::Property,
        Part::Set => Syntax::Keyword,
        Part::Sign => Syntax::Function,
    }
}

/// A literal in a text, with the kinds of its parts.
pub struct Colored {
    pub range: Range<usize>,
    /// In their order; what is between them are letters.
    parts: Vec<(Range<usize>, Syntax)>,
}

impl Colored {
    /// The literal that starts with the slash at `start`.
    pub fn at(text: &str, start: usize) -> Option<Self> {
        let literal = Literal::at(text, start)?;
        let flags = Flags::read(&text[literal.flags.clone()]).unwrap_or_default();
        let reading = read::read(&text[literal.pattern.clone()], flags);
        let from = literal.pattern.start;
        let parts = reading
            .parts
            .into_iter()
            .map(|(range, part)| (from + range.start..from + range.end, kind_of(part)));
        Some(Self {
            range: literal.range(),
            parts: parts.collect(),
        })
    }

    /// The pieces of a range of the literal, each of one kind.
    pub fn pieces(&self, range: &Range<usize>, mut say: impl FnMut(Range<usize>, Syntax)) {
        let mut at = range.start;
        let first = self.parts.partition_point(|(part, _)| part.end <= at);
        for (part, kind) in &self.parts[first..] {
            if part.start >= range.end {
                break;
            }
            let start = part.start.max(at);
            if at < start {
                say(at..start, Syntax::Regex);
            }
            at = part.end.min(range.end);
            say(start..at, *kind);
        }
        if at < range.end {
            say(at..range.end, Syntax::Regex);
        }
    }
}

/// What is wrong in the literal of a range of a text.
fn flaw_in(text: &str, start: usize) -> Option<(Range<usize>, Flaw)> {
    let literal = Literal::at(text, start)?;
    let Some(flags) = Flags::read(&text[literal.flags.clone()]) else {
        let flaw = Flaw {
            range: literal.flags.clone(),
            wrong: Wrong::Flags,
        };
        return Some((literal.range(), flaw));
    };
    let read = read::read(&text[literal.pattern.clone()], flags);
    let flaw = read.pattern.err()?;
    let from = literal.pattern.start;
    let range = from + flaw.range.start..from + flaw.range.end;
    // What is not known here is not wrong.
    (flaw.wrong != Wrong::Unknown).then(|| {
        let wrong = flaw.wrong;
        (literal.range(), Flaw { range, wrong })
    })
}

/// The start of a frame: the expressions in sight are read when they are other ones, and the check says what it found.
pub fn poll(s: &mut State) -> bool {
    let line = s.code_font.style().line_px();
    let mut changed = card::poll(&mut s.editor);
    for id in s.editor.texts_in_sight() {
        let height = s.editor.height.points_of(id);
        let Some(tab) = s.editor.tabs.iter_mut().find(|tab| tab.id == id) else {
            continue;
        };
        if code::is_a_script(&tab.language) {
            changed |= look(tab, line, height);
        }
    }
    changed
}

fn look(tab: &mut Tab, line: f32, height: f32) -> bool {
    let rows = words::in_sight(tab, &tab.rows(), line, height);
    let now = (tab.version, rows);
    if tab.parts.regexp.of.as_ref() == Some(&now) || *tab.edit.text != *tab.snapshot {
        return false;
    }
    let Some(structure) = tab.structure() else {
        // It is read soon.
        return false;
    };
    let nodes = structure.nodes().iter();
    let expressions = nodes.filter(|node| node.kind == Kind::RegularExpression);
    let in_sight = expressions.map(|node| node.range()).filter(|range| {
        let mut rows = now.1.iter();
        rows.any(|row| range.start < row.end && row.start < range.end)
    });
    let flaws: Vec<_> = in_sight
        .filter_map(|range| flaw_in(&tab.snapshot, range.start))
        .collect();
    let kept = &mut tab.parts.regexp;
    kept.of = Some(now);
    let differs = kept.flaws != flaws;
    kept.flaws = flaws;
    differs
}

/// The text is another version: the waves behind the edit move with it until the expressions are read again.
pub fn edited(tab: &mut Tab, change: &Change) {
    let replaced = &change.replaced;
    let moved = |range: &Range<usize>| {
        let at = |at: usize| at + change.inserted - replaced.len();
        at(range.start)..at(range.end)
    };
    tab.parts.regexp.flaws.retain_mut(|(whole, flaw)| {
        if whole.start >= replaced.end {
            *whole = moved(whole);
            flaw.range = moved(&flaw.range);
            return true;
        }
        whole.end <= replaced.start
    });
}

/// A wave under what is wrong, where the language server does not say it itself.
pub fn decorations(s: &State, tab: &Tab) -> Vec<TextDecoration> {
    let problems = &s.editor.language.problems;
    let is_in_front = s.editor.front == Some(tab.id);
    let is_told = |whole: &Range<usize>| {
        let mut found = problems.found().iter();
        is_in_front && found.any(|(_, at)| whole.start < at.end && at.start < whole.end)
    };
    let caret = tab.edit.focus;
    let flaws = tab.parts.regexp.flaws.iter();
    flaws
        .filter(|(whole, _)| whole.end <= tab.snapshot.len() && !is_told(whole))
        // What is being typed is not wrong yet.
        .filter(|(_, flaw)| flaw.range.end != caret)
        .map(|(_, flaw)| {
            TextDecoration::underline(flaw.range.clone())
                .style(DecorationStyle::Wavy)
                .color(s.look.color(ColorRole::Error))
        })
        .collect()
}

/// An expression that a command is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Here {
    /// As a literal: `/a+/g`.
    pub literal: String,
    /// Its place in the text; `None`: it is written as a string, `new RegExp('a+', 'g')`.
    pub place: Option<Range<usize>>,
}

/// The expression around a caret: a literal, or the string that `RegExp(` gets.
pub fn around(structure: &Structure, text: &str, caret: usize) -> Option<Here> {
    let nodes = structure.nodes().iter();
    let mut here = nodes.filter(|node| {
        let range = node.range();
        range.start <= caret && caret <= range.end
    });
    here.find_map(|node| match node.kind {
        Kind::RegularExpression => {
            let range = Literal::at(text, node.range().start)?.range();
            Some(Here {
                literal: text[range.clone()].to_owned(),
                place: Some(range),
            })
        }
        Kind::String => {
            let before = text[..node.range().start].trim_end();
            let before = before.strip_suffix('(')?.trim_end();
            before.ends_with("RegExp").then(|| Here {
                literal: format!(
                    "/{}/{}",
                    source_of(&unescaped(&text[node.inside()])),
                    flags_after(&text[node.range().end..])
                ),
                place: None,
            })
        }
        _ => None,
    })
}

/// `, 'gi'` after the first argument of `RegExp(`.
fn flags_after(text: &str) -> &str {
    let flags = text.trim_start().strip_prefix(',').map(str::trim_start);
    let flags = flags.and_then(|text| {
        let quote = text.chars().next().filter(|it| matches!(it, '\'' | '"'))?;
        Some(text[1..].split_once(quote)?.0)
    });
    flags
        .filter(|flags| flags.bytes().all(|flag| flag.is_ascii_alphabetic()))
        .unwrap_or_default()
}

/// What a string of the code says.
pub fn unescaped(written: &str) -> String {
    let mut text = String::with_capacity(written.len());
    let mut letters = written.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            text.push(letter);
            continue;
        }
        let Some(escaped) = letters.next() else {
            break;
        };
        let rest = letters.as_str();
        let code = match escaped {
            'x' => rest.get(..2).map(|digits| (digits, 2)),
            'u' if rest.starts_with('{') => {
                let end = rest.find('}').unwrap_or(rest.len());
                rest.get(1..end).map(|digits| (digits, end + 1))
            }
            'u' => rest.get(..4).map(|digits| (digits, 4)),
            _ => None,
        };
        let code = code.and_then(|(digits, length)| {
            let letter = char::from_u32(u32::from_str_radix(digits, 16).ok()?)?;
            Some((letter, rest.get(length..).unwrap_or_default()))
        });
        if let Some((letter, after)) = code {
            text.push(letter);
            letters = after.chars();
            continue;
        }
        match escaped {
            'n' => text.push('\n'),
            't' => text.push('\t'),
            'r' => text.push('\r'),
            'b' => text.push('\u{8}'),
            'f' => text.push('\u{c}'),
            'v' => text.push('\u{b}'),
            '0' => text.push('\0'),
            // The line goes on.
            '\n' => {}
            other => text.push(other),
        }
    }
    text
}

/// A pattern as it stands between the slashes of a literal.
fn source_of(pattern: &str) -> String {
    if pattern.is_empty() {
        return "(?:)".to_owned();
    }
    let mut source = String::with_capacity(pattern.len());
    let mut in_a_set = false;
    let mut is_escaped = false;
    for letter in pattern.chars() {
        match letter {
            '\n' | '\r' => {
                // `\` before a break says the break.
                if is_escaped {
                    source.pop();
                }
                source.push_str(if letter == '\n' { "\\n" } else { "\\r" });
            }
            '/' if !in_a_set && !is_escaped => source.push_str("\\/"),
            _ => source.push(letter),
        }
        match letter {
            '[' if !is_escaped => in_a_set = true,
            ']' if !is_escaped => in_a_set = false,
            _ => {}
        }
        is_escaped = letter == '\\' && !is_escaped;
    }
    source
}

/// The expression at the caret of the text in front.
fn at_the_caret(editor: &Editor) -> Option<Here> {
    let tab = editor.front()?;
    if !code::is_a_script(&tab.language) || *tab.edit.text != *tab.snapshot {
        return None;
    }
    let caret = tab.edit.focus;
    match tab.structure() {
        Some(structure) => around(structure, &tab.snapshot, caret),
        None => around(
            &Structure::of(&tab.language, &tab.snapshot),
            &tab.snapshot,
            caret,
        ),
    }
}

/// What the list of ⌥⏎ has about the expression at the caret.
pub(super) fn rows(editor: &Editor) -> Vec<Row> {
    let Some(here) = at_the_caret(editor) else {
        return Vec::new();
    };
    let check = match flaw_in(&here.literal, 0) {
        Some((_, flaw)) => {
            let wrong = explain::words_of(flaw.wrong);
            t!("editor.regexp.check_wrong", wrong = wrong)
        }
        None => t!("editor.regexp.commands.check"),
    };
    let rows = [
        (check, CHECK),
        (t!("editor.regexp.commands.explain"), EXPLAIN),
    ];
    rows.into_iter()
        .map(|(title, command)| {
            Row::Command(Refactoring::new(title.into_owned(), command, Vec::new()))
        })
        .collect()
}

/// Opens the card about the expression at the caret, or says that there is none.
pub fn open(s: &mut State, explains: bool) {
    match at_the_caret(&s.editor) {
        Some(here) => card::open(s, here, explains),
        None => {
            let none = t!("editor.regexp.answers.none_here").into_owned();
            super::language::tools::say(&mut s.editor, none);
        }
    }
}
