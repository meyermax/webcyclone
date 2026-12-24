//! What is typed and pasted stands where the code around it does (N53, docs/decisions/0183): a line is aligned when `;` or `}`
//! ends it, and pasted lines take the indentation of their new place. The indentation is read from the code itself, without
//! a formatter: from the statement before the line, or from the bracket it is in. Where that says nothing sure — in the
//! middle of an expression, in a string, in a comment — nothing moves.
//!
//! Reformat block is the only one that asks a provider, after the paste.

use rune::{Caret, Key, KeyEvent};
use webcyclone_core::api::documents::Indentation;

use crate::{
    editor::{
        Editor,
        carets::motion::indentation_of,
        code_view::settings::{choice, is_on},
        kinds::indents,
        source::{
            compose::made,
            imports::carried,
            tidy::{self, Parts, Step, Then},
        },
        structure::{Context, Structure},
        typing::{
            change::{self, Change, indentation, line_end, line_start},
            commands,
            grammar::{Holder, holder, statement_start},
            scan::{self, Code, Kind, Place},
        },
    },
    window::State,
};

/// The setting: whether a line is aligned when `;` or `}` is typed.
pub const ON_TYPING: &str = "editor.align-on-typing";
/// The setting: what happens to the indentation of what is pasted.
pub const ON_PASTE: &str = "editor.reformat-on-paste";
pub const INDENT_BLOCK: &str = "indent-block";
pub const INDENT_EACH_LINE: &str = "indent-each-line";
pub const REFORMAT_BLOCK: &str = "reformat-block";
pub const NONE: &str = "none";

/// How many columns the blanks a line begins with take.
fn columns(blanks: &str, size: usize) -> usize {
    blanks.chars().fold(0, |column, blank| match blank {
        '\t' => column + size - column % size,
        _ => column + 1,
    })
}

/// The code around a place, with the width of its indentation.
struct Around<'a> {
    code: Code<'a>,
    size: usize,
}

impl<'a> Around<'a> {
    /// `None`: the language is not read, or the place is in a string or in a comment.
    fn of(text: &'a str, at: usize, language: &str, style: Indentation) -> Option<Self> {
        let place = Place::of(text, language, at);
        let code = place.code(text, at..at, scan::NEAR)?;
        let is_code = code.word_place(at).is_none();
        is_code.then_some(Self {
            code,
            size: style.size.max(1) as usize,
        })
    }

    /// The columns of the line a token is on. A line that begins inside of a bracket that ends before the token goes on
    /// from the line of this bracket: `) {` after the parameters of a function.
    fn column_of(&self, token: usize) -> usize {
        let code = &self.code;
        let mut line = line_start(code.text, code.tokens[token].start);
        loop {
            let blanks = indentation(&code.text[line..]);
            let around = code.bracket_around(line + blanks.len());
            let closed = around.filter(|&open| {
                let mate = code.tokens[open].mate();
                mate.is_some_and(|mate| code.tokens[mate].start < code.tokens[token].start)
            });
            match closed {
                Some(open) => line = line_start(code.text, code.tokens[open].start),
                None => return columns(blanks, self.size),
            }
        }
    }

    fn is_open(&self, token: usize, bracket: u8) -> bool {
        self.code.tokens[token].kind == Kind::Open(bracket)
    }

    /// Whether commas divide what a bracket has.
    fn has_a_list(&self, open: Option<usize>) -> bool {
        let Some(open) = open else {
            return self.code.family == scan::Family::Json;
        };
        match self.code.tokens[open].kind {
            Kind::Open(b'{') if self.code.family.is_script() => {
                matches!(holder(&self.code, open), Holder::Object | Holder::Enum)
            }
            Kind::Open(b'{') => self.code.family == scan::Family::Json,
            _ => true,
        }
    }

    /// Whether the statement after a token is the body of what ends with it: `if (a)`, `else`.
    fn has_a_body(&self, token: usize) -> bool {
        let code = &self.code;
        if self.is_open(token, b'(') {
            let word = code.before(token);
            return word.is_some_and(|word| {
                ["if", "for", "while", "with", "await"]
                    .iter()
                    .any(|name| code.is(word, name))
            });
        }
        code.is(token, "else") || code.is(token, "do")
    }

    /// Whether a statement may end with a token.
    fn ends(&self, token: usize) -> bool {
        let code = &self.code;
        let text = code.text_of(token);
        match code.tokens[token].kind {
            Kind::Sign => matches!(text, ";" | "," | "++" | "--" | ">" | "!"),
            Kind::Word => !matches!(
                text,
                "extends" | "implements" | "new" | "typeof" | "await" | "in" | "of" | "as"
            ),
            _ => true,
        }
    }

    /// The first token of the statement that ends with `last`, with the `if` it is the body of.
    fn statement_of(&self, last: usize, by_comma: bool) -> usize {
        let mut start = statement_start(&self.code, last, by_comma);
        while let Some(before) = self.code.before(start).filter(|&it| self.has_a_body(it)) {
            start = statement_start(&self.code, before, by_comma);
        }
        start
    }

    /// Where a line of its own that begins with `words` at a place stands. `None`: the code does not say it.
    fn column_at(&self, at: usize, words: &str) -> Option<usize> {
        let code = &self.code;
        let open = code.bracket_around(at);
        if words.starts_with([')', ']', '}']) || words.starts_with("</") {
            return Some(self.column_of(open?));
        }
        // It goes on with the line before.
        if words.starts_with(['.', '?', ':', '=', '+', '*', '|', '&', ',']) {
            return None;
        }
        let inside = |open: usize| self.column_of(open) + self.size;
        let before = code.children(open, code.first_from(at).min(code.tokens.len()));
        let mut before = before
            .into_iter()
            .filter(|&token| code.tokens[token].start < at && !code.tokens[token].is_comment());
        let last = before.next_back();
        if code.is_among_elements(at) {
            return match (last, open) {
                (Some(last), _) if code.tokens[last].kind != Kind::TagEnd => {
                    Some(self.column_of(last))
                }
                (_, open) => open.map(inside),
            };
        }
        let Some(last) = last else {
            return match open {
                Some(open) => Some(inside(open)),
                // The window may start in the middle of the text.
                None => (code.window.start == 0).then_some(0),
            };
        };
        let by_comma = self.has_a_list(open);
        if self.has_a_body(last) {
            return Some(self.column_of(self.statement_of(last, by_comma)) + self.size);
        }
        if !self.ends(last) && !self.ends_a_case(last) {
            return None;
        }
        let start = self.statement_of(last, by_comma);
        let is_a_case = |token: usize| code.is(token, "case") || code.is(token, "default");
        let begins_a_case = words.starts_with("case ") || words.starts_with("default:");
        // The statement before is on the line of its bracket.
        let line = line_start(code.text, code.tokens[start].start);
        let is_on_the_line_of = open.filter(|&open| code.tokens[open].start >= line);
        if let Some(open) = is_on_the_line_of {
            return Some(inside(open));
        }
        let column = self.column_of(start);
        match (is_a_case(start), begins_a_case) {
            (true, false) => Some(column + self.size),
            (false, true) => {
                let tokens = code.children(open, start);
                let case = tokens
                    .into_iter()
                    .rev()
                    .find(|&it| it < start && is_a_case(it));
                Some(case.map_or(column, |case| self.column_of(case)))
            }
            _ => Some(column),
        }
    }

    /// `case 1:`, `default:`.
    fn ends_a_case(&self, token: usize) -> bool {
        let start = statement_start(&self.code, token, false);
        self.code.is(token, ":") && (self.code.is(start, "case") || self.code.is(start, "default"))
    }
}

/// A `;` or a `}` typed at a caret with the indentation its line gets by it. `None`: the line stands where it should, or
/// nothing says where.
fn typed(
    text: &str,
    at: usize,
    character: char,
    language: &str,
    style: Indentation,
) -> Option<Change> {
    let line = line_start(text, at);
    let blanks = indentation(&text[line..at]);
    let first = line + blanks.len();
    let is_the_first = first == at;
    let is_the_last = text[at..line_end(text, at)].trim().is_empty();
    if is_the_first != (character == '}') || character == ';' && !is_the_last {
        return None;
    }
    let around = Around::of(text, at, language, style)?;
    let code = &around.code;
    let open = code.bracket_around(at);
    let column = if character == '}' {
        let open = open.filter(|&open| text[code.tokens[open].range()].starts_with('{'))?;
        around.column_of(open)
    } else {
        let token = code.first_from(first);
        let begins = || {
            let mut before = code.before(token).into_iter();
            // `case 1:`, `else`: the statement is a part of a larger one, on a line of its own.
            before.any(|it| around.ends_a_case(it) || around.has_a_body(it))
                || statement_start(code, token, around.has_a_list(open)) == token
        };
        let is_whole = code.bracket_around(first) == open
            && code
                .tokens
                .get(token)
                .is_some_and(|token| token.start == first)
            && begins();
        is_whole.then(|| around.column_at(first, &text[first..at]))??
    };
    let wanted = indentation_of(column, style);
    (wanted != blanks).then(|| {
        let caret = line + wanted.len() + (at - first) + character.len_utf8();
        Change::new(
            vec![(line..first, wanted), (at..at, character.to_string())],
            Some(vec![Caret::caret(caret)]),
        )
    })
}

/// The key of `;` and of `}` in the text in front.
pub(in crate::editor) fn key(s: &mut State, event: &KeyEvent) -> bool {
    let character = match &event.key {
        Key::Text(typed) if &**typed == ";" => ';',
        Key::Text(typed) if &**typed == "}" => '}',
        _ => return false,
    };
    let editor = &mut s.editor;
    let (Some(tab), Some(link)) = (editor.front(), &editor.link) else {
        return false;
    };
    if tab.is_composing() || !is_on(&link.settings, ON_TYPING) {
        return false;
    }
    let change = match tab.edit.carets().as_slice() {
        [caret] if caret.is_empty() => typed(
            &tab.edit.text,
            caret.focus,
            character,
            &tab.language,
            tab.indentation,
        ),
        _ => None,
    };
    let id = tab.id;
    change.is_some_and(|change| commands::make(editor, id, &change))
}

/// How the pasted lines are moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moves {
    /// All of them as the first one: what they are to each other stays.
    Together,
    /// Each by the brackets of the piece.
    Each,
}

/// A paste with the indentation of its place. `was`: how deep the line was that the piece begins in, when the program
/// knows it.
fn pasted(
    text: &str,
    language: &str,
    style: Indentation,
    change: Change,
    moves: Moves,
    was: Option<usize>,
) -> Change {
    let new = match change.edits.as_slice() {
        [(range, new)] => {
            let is_moved = new.contains('\n') || new.starts_with([' ', '\t']);
            is_moved
                .then(|| aligned(text, range.start, new, language, style, moves, was))
                .flatten()
        }
        // One for every caret: they stand where the carets do.
        _ => None,
    };
    let Some((start, new)) = new else {
        return change;
    };
    let (range, old) = &change.edits[0];
    let end = range.start + old.len();
    let moved_end = start + new.len();
    let carets = change.carets.as_ref().map(|carets| {
        let at = |offset: usize| match offset.checked_sub(end) {
            Some(behind) => moved_end + behind,
            None => offset,
        };
        let carets = carets.iter();
        carets
            .map(|caret| Caret::selection(at(caret.anchor), at(caret.focus)))
            .collect()
    });
    Change::new(vec![(start..range.end, new)], carets)
}

/// The piece `new` that is put at `at` with the blanks its lines get there, and where it starts: at the line when it has
/// the first word of its line.
fn aligned(
    text: &str,
    at: usize,
    new: &str,
    language: &str,
    style: Indentation,
    moves: Moves,
    was: Option<usize>,
) -> Option<(usize, String)> {
    let around = Around::of(text, at, language, style)?;
    let size = around.size;
    let line = line_start(text, at);
    let before = &text[line..at];
    let is_alone = before.trim().is_empty();
    let lines: Vec<&str> = new.split('\n').collect();
    let depth = |line: &str| columns(indentation(line), size);
    // The lines whose blanks are theirs, not the middle of a line that is there.
    let is_own = |nth: usize| (nth > 0 || is_alone) && !lines[nth].trim().is_empty();
    let first = (0..lines.len()).find(|&nth| is_own(nth))?;
    let goes_on = !is_alone && !lines[0].trim().is_empty();

    let structure = Structure::of(language, new);
    let starts = lines.iter().scan(0, |start, line| {
        let here = *start;
        *start += line.len() + 1;
        Some(here)
    });
    let starts: Vec<usize> = starts.collect();
    let is_words = |nth: usize| nth > 0 && structure.context_at(starts[nth]) == Context::String;
    // Where the brackets of the piece alone put its lines.
    let mut by_brackets = lines.iter().map(|line| depth(line)).collect::<Vec<_>>();
    for (range, blanks) in indents::auto_indent(new, &(0..new.len()), style, language) {
        by_brackets[starts.partition_point(|start| *start <= range.start) - 1] =
            columns(&blanks, size);
    }
    let was = match first {
        // The blanks before a line of its own say it, unless the piece begins at its first word.
        0 if lines[0].starts_with([' ', '\t']) => depth(lines[0]),
        0 | 1.. if first > 0 && !goes_on => depth(lines[first]),
        _ => was.unwrap_or_else(|| {
            let others = (1..lines.len()).filter(|&nth| is_own(nth) && !is_words(nth));
            let shallowest = others.min_by_key(|&nth| depth(lines[nth]));
            // `case 1:`, `a =>`, `a =`: what follows is a level deeper without a bracket.
            let is_deeper = lines[0].trim_end().ends_with([':', '>', '=']);
            let by_words = if is_deeper { size } else { 0 };
            shallowest.map_or(0, |nth| {
                depth(lines[nth]).saturating_sub(by_brackets[nth] + by_words)
            })
        }),
    };
    let wanted = match goes_on {
        true => columns(indentation(before), size),
        false => match around.column_at(at, lines[first].trim_start()) {
            Some(column) => column,
            // The place says nothing: the caret does, if it is not at the start of the line.
            None if !before.is_empty() => columns(before, size),
            None => return None,
        },
    };

    let mut start = at;
    let mut moved = Vec::with_capacity(lines.len());
    for (nth, line) in lines.iter().enumerate() {
        let is_the_rest = nth > 0
            && nth + 1 == lines.len()
            && line.trim().is_empty()
            && is_alone
            && !text[at..line_end(text, at)].trim().is_empty();
        if is_the_rest {
            // What was behind the caret keeps its indentation.
            moved.push(before.to_owned());
            continue;
        }
        if !is_own(nth) || is_words(nth) {
            moved.push((*line).to_owned());
            continue;
        }
        let column = match (nth == first && !goes_on, moves) {
            (true, _) => wanted,
            (false, Moves::Each) => wanted + by_brackets[nth],
            (false, Moves::Together) => (wanted + depth(line)).saturating_sub(was),
        };
        if nth == 0 {
            start = at - before.len();
        }
        moved.push(indentation_of(column, style) + line.trim_start());
    }
    Some((start, moved.join("\n")))
}

/// Puts what Paste makes of a tab into it: with the indentation of its place and the imports it needs, and formatted after
/// that when the setting says so. Whether the tab took it.
pub(in crate::editor) fn paste(editor: &mut Editor, id: u64, piece: &str, change: Change) -> bool {
    let (Some(tab), Some(link)) = (editor.tab(id), &editor.link) else {
        return commands::make(editor, id, &change);
    };
    let how = choice(&link.settings, ON_PASTE);
    let copied = editor.parts.source.copied.as_ref();
    let was = copied.and_then(|copied| copied.depth_of(piece));
    let size = tab.indentation.size.max(1) as usize;
    let has_elements = matches!(&*tab.language, "typescriptreact" | "javascriptreact");
    let moves = match &*how {
        // The brackets say nothing about the elements.
        INDENT_EACH_LINE if !has_elements => Moves::Each,
        _ => Moves::Together,
    };
    let change = match &*how {
        INDENT_BLOCK | INDENT_EACH_LINE | REFORMAT_BLOCK => pasted(
            &tab.edit.text,
            &tab.language,
            tab.indentation,
            change,
            moves,
            was.map(|blanks| columns(blanks, size)),
        ),
        _ => change,
    };
    let change = carried::with_imports(editor, id, piece, change);
    let block = (how == REFORMAT_BLOCK).then(|| {
        let text = editor.tab(id).map_or("", |tab| &tab.edit.text);
        let (_, ranges) = made(text, &change.edits);
        ranges.into_iter().max_by_key(|range| range.len())
    });
    let is_made = commands::make(editor, id, &change);
    if let (true, Some(Some(block))) = (is_made, block) {
        let steps = vec![Step::Format(Parts::Selected(block))];
        tidy::start(editor, id, steps, Then::Nothing, None);
    }
    is_made
}

/// The blanks of the line a copy begins in.
pub(super) fn blanks_of_the_line(text: &str, at: usize) -> String {
    change::indentation_at(text, at).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: Indentation = Indentation {
        size: 2,
        tabs: false,
    };

    /// Types a character at `|`; `None`: the line stays.
    fn key(marked: &str, character: char) -> Option<String> {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let change = typed(&text, at, character, "typescript", TWO)?;
        let mut after = change::edited(&text, &change.edits);
        after.insert(change.carets.unwrap()[0].focus, '|');
        Some(after)
    }

    #[test]
    fn n53_a_line_is_aligned_when_it_ends() {
        let expected = [
            // After the statement before, in its bracket, at the start of the file.
            ("{\n  a();\n b()|\n}", Some("{\n  a();\n  b();|\n}")),
            ("if (a) {\nb()|\n}", Some("if (a) {\n  b();|\n}")),
            ("  a()|", Some("a();|")),
            (
                "f(\n  a,\n  b,\n) {\nc()|\n}",
                Some("f(\n  a,\n  b,\n) {\n  c();|\n}"),
            ),
            (
                "a\n  .then(() => {\n  b()|\n  })",
                Some("a\n  .then(() => {\n    b();|\n  })"),
            ),
            ("{ a();\nb()|\n}", Some("{ a();\n  b();|\n}")),
            // The body of an `if` without braces is one level deeper, and what follows is not.
            (
                "if (a)\n  b();\nelse\nc()|",
                Some("if (a)\n  b();\nelse\n  c();|"),
            ),
            ("if (a)\n  b()|", None),
            ("if (a)\nb()|", Some("if (a)\n  b();|")),
            ("if (a)\n  b();\n  c()|", Some("if (a)\n  b();\nc();|")),
            (
                "switch (a) {\n  case 1:\n  b()|\n}",
                Some("switch (a) {\n  case 1:\n    b();|\n}"),
            ),
            (
                "switch (a) {\n  case 1:\n    b();\n  c()|\n}",
                Some("switch (a) {\n  case 1:\n    b();\n    c();|\n}"),
            ),
            (
                "switch (a) {\n  case 1: {\n    b();\n  }\n    default: c()|\n}",
                Some("switch (a) {\n  case 1: {\n    b();\n  }\n  default: c();|\n}"),
            ),
            (
                "switch (a) {\n  case 1:\n    b();\n    case 2: c()|\n}",
                Some("switch (a) {\n  case 1:\n    b();\n  case 2: c();|\n}"),
            ),
            (
                "switch (a) {\n  case 1:\n    b();\n    c();\n    case 2: d()|\n}",
                Some("switch (a) {\n  case 1:\n    b();\n    c();\n  case 2: d();|\n}"),
            ),
            // By the lines, without semicolons, after a comment.
            ("a()\n// b\n  c()|", Some("a()\n// b\nc();|")),
            (
                "class A {\n  @B()\n  c = 1;\n\n d = 2|\n}",
                Some("class A {\n  @B()\n  c = 1;\n\n  d = 2;|\n}"),
            ),
            (
                "a = {\n  b: 1,\n};\n  c()|",
                Some("a = {\n  b: 1,\n};\nc();|"),
            ),
            // The end of a statement of several lines.
            ("const a =\n      1|", None),
            ("const a =\n  1;\n  b()|", Some("const a =\n  1;\nb();|")),
            ("a\n    .b()|", None),
            ("f(a,\n    b)|", None),
            ("for (a|)", None),
            // Not code, not the end, nothing to do.
            ("`\n   a|`", None),
            ("// a\n   // b|", None),
            ("{\n    a| b\n}", None),
            ("{\n  a()|\n}", None),
        ];
        for (text, after) in expected {
            assert_eq!(key(text, ';').as_deref(), after, "{text}");
        }
    }

    #[test]
    fn n53_a_closing_brace_stands_as_the_line_that_opened_it() {
        let expected = [
            ("if (a) {\n  b();\n  |", Some("if (a) {\n  b();\n}|")),
            ("  a(() => {\n  |)", None),
            ("  a(() => {\n      |)", Some("  a(() => {\n  }|)")),
            ("f(\n  a,\n): void {\n  |", Some("f(\n  a,\n): void {\n}|")),
            ("{ a|", None),
            ("  |", None),
            ("`${\n  |", None),
        ];
        for (text, after) in expected {
            assert_eq!(key(text, '}').as_deref(), after, "{text}");
        }
    }

    /// Pastes a piece at `|`.
    fn paste(marked: &str, piece: &str, moves: Moves, was: Option<usize>) -> String {
        let at = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let change = Change::one(at..at, piece, at + piece.len());
        let change = pasted(&text, "typescript", TWO, change, moves, was);
        let mut after = change::edited(&text, &change.edits);
        after.insert(change.carets.unwrap()[0].focus, '|');
        after
    }

    #[test]
    fn n53_a_pasted_block_takes_the_indentation_of_its_place() {
        let block = |marked: &str, piece: &str| paste(marked, piece, Moves::Together, None);
        // Copied from the first word of its first line, and with the blanks before it.
        let place = "class A {\n  a() {\n    |\n  }\n}";
        let expected = "class A {\n  a() {\n    if (b) {\n      c();\n    }|\n  }\n}";
        assert_eq!(
            block(place, "if (b) {\n          c();\n        }"),
            expected
        );
        assert_eq!(
            block(place, "        if (b) {\n          c();\n        }"),
            expected
        );
        let at_the_start = "class A {\n  a() {\n|\n  }\n}";
        assert_eq!(block(at_the_start, "if (b) {\n  c();\n}"), expected);
        // What the lines are to each other stays, and so do the lines of a template.
        let piece = "x = a\n    ? b\n    : `\n c`;\n";
        let after = block("{\n  |\n}", piece);
        assert_eq!(
            paste("{\n  |\n}", piece, Moves::Together, Some(0)),
            "{\n  x = a\n      ? b\n      : `\n c`;\n|\n}"
        );
        assert!(after.ends_with("`\n c`;\n|\n}"), "{after}");
        // In the middle of a line the others follow the line.
        let after = block("  {\n    const a = |;\n  }", "{\n  b,\n}");
        assert_eq!(after, "  {\n    const a = {\n      b,\n    }|;\n  }");
        // What was behind the caret stays where it was.
        let after = block("{\n  |b();\n}", "a();\n");
        assert_eq!(after, "{\n  a();\n  |b();\n}");
        // After a statement, and into a `switch` with its cases.
        let after = block("{\n  a();\n|\n}", "\t\tb();\n\t\t{\n\t\t\tc();\n\t\t}");
        assert_eq!(
            after,
            "{\n  a();\n  b();\n  {\n      c();\n  }|\n}".replace("      c", "    c")
        );
        let after = block("switch (a) {\n  case 1:\n    b();\n|\n}", "case 2:\n  c();");
        assert_eq!(
            after,
            "switch (a) {\n  case 1:\n    b();\n  case 2:\n    c();|\n}"
        );
        // A line that goes on stands where the caret is.
        let after = block("a = b\n    |", "+ c\n+ d");
        assert_eq!(after, "a = b\n    + c\n    + d|");
        // A word, a string and a comment are as they were.
        assert_eq!(block("{\n      |\n}", "a"), "{\n      a|\n}");
        assert_eq!(block("`\n  |`", "a\n b"), "`\n  a\n b|`");
        assert_eq!(block("/*\n  |*/", "a\n b"), "/*\n  a\n b|*/");
    }

    /// The elements of JSX and the lines of JSON have their places too.
    #[test]
    fn n53_a_piece_is_pasted_among_elements_and_values() {
        for (language, marked, piece, expected) in [
            (
                "typescriptreact",
                "a = (\n  <p>\n|\n  </p>\n)",
                " <b/>",
                "a = (\n  <p>\n    <b/>\n  </p>\n)",
            ),
            (
                "typescriptreact",
                "a = (\n  <p>\n    <i/>\n|\n  </p>\n)",
                " <b/>",
                "a = (\n  <p>\n    <i/>\n    <b/>\n  </p>\n)",
            ),
            (
                "typescriptreact",
                "a = (\n  <p>\n    <i/>\n|\n)",
                " </p>",
                "a = (\n  <p>\n    <i/>\n  </p>\n)",
            ),
            (
                "json",
                "{\n  \"a\": 1,\n|\n}",
                "\"b\": {\n  \"c\": 2\n}",
                "{\n  \"a\": 1,\n  \"b\": {\n    \"c\": 2\n  }\n}",
            ),
        ] {
            let at = marked.find('|').unwrap();
            let text = marked.replacen('|', "", 1);
            let change = Change::one(at..at, piece, at + piece.len());
            let change = pasted(&text, language, TWO, change, Moves::Together, None);
            assert_eq!(change::edited(&text, &change.edits), expected, "{marked}");
        }
    }

    #[test]
    fn n53_each_pasted_line_stands_by_the_brackets() {
        let piece = "if (b) {\nc({\n        d,\n});\n    }";
        let after = paste("{\n  |\n}", piece, Moves::Each, None);
        assert_eq!(after, "{\n  if (b) {\n    c({\n      d,\n    });\n  }|\n}");
        let after = paste("{\n  |\n}", piece, Moves::Together, Some(0));
        assert_eq!(
            after,
            "{\n  if (b) {\n  c({\n          d,\n  });\n      }|\n}"
        );
    }
}
