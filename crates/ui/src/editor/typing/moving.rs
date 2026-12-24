//! Move Statement Up and Down, Move Element Left and Right (E7, docs/decisions/0178): a statement, a method, a property or a
//! block changes places with the one beside it; a statement goes into the block of the next `if` or loop, and out of its
//! own; an argument, a parameter or an element of an array changes places with its neighbor in the line.

use std::ops::Range;

use rune::Caret;

use super::{
    change::{Change, indentation, indentation_at, line_end, line_start, lines_of, range_of},
    lines,
    pieces::{Shifted, blocks_of, first_word, is_control, levels_of, whole_lines},
};
use crate::editor::structure::{Level, Part, Separated, Structure};

/// The statements that stay at their level: they mean something only there.
const STAYS: [&str; 4] = ["import", "export", "case", "default"];

/// What moves: the parts of a level by their numbers, and their lines.
struct Moving<'a> {
    levels: &'a [Level],
    first: usize,
    last: usize,
    lines: Range<usize>,
}

/// The innermost parts that have the lines of the selection and nothing else on their lines.
fn moving<'a>(text: &str, levels: &'a [Level], last_line: usize) -> Option<Moving<'a>> {
    levels.iter().enumerate().find_map(|(nth, level)| {
        let first = level.at;
        let last = last_line_part(&level.parts, last_line)?;
        let top = whole_lines(text, &level.parts[first])?;
        let bottom = whole_lines(text, &level.parts[last])?;
        Some(Moving {
            levels: &levels[nth..],
            first,
            last,
            lines: top.start..bottom.end,
        })
    })
}

/// The part with a place.
fn last_line_part(parts: &[Part], at: usize) -> Option<usize> {
    let found = parts.partition_point(|part| part.range.end < at);
    parts.get(found).filter(|part| part.from <= at)?;
    Some(found)
}

/// Moves the statement of the main caret, or the ones of its selection. In a text without statements the lines move.
pub fn statement(text: &str, carets: &[Caret], language: &str, unit: &str, up: bool) -> Change {
    let Some(caret) = carets.first() else {
        return Change::default();
    };
    let selected = lines_of(text, &range_of(caret));
    let content = |line: usize| line + indentation(&text[line..line_end(text, line)]).len();
    let structure = Structure::of(language, text);
    let levels = levels_of(&structure, text, content(selected.start));
    let last_line = content(line_start(text, selected.end));
    let is_blank = text[selected.clone()].trim().is_empty();
    let found = moving(text, &levels, last_line).filter(|_| !is_blank);
    let Some(moving) = found else {
        return lines::shift(text, carets, up);
    };
    let level = &moving.levels[0];
    let sibling = match up {
        true => moving.first.checked_sub(1),
        false => Some(moving.last + 1).filter(|next| *next < level.parts.len()),
    };
    let first = &level.parts[moving.first];
    let moves_through_blocks = level.separated == Separated::AsStatements
        && level.parts[moving.first..=moving.last]
            .iter()
            .all(|part| !STAYS.contains(&first_word(&text[part.range.clone()])));
    let moved = Moved {
        structure: &structure,
        text,
        lines: moving.lines.clone(),
        deep: indentation_at(text, first.from),
        unit,
        caret: *caret,
    };
    let found = match sibling {
        Some(sibling) => {
            let part = &level.parts[sibling];
            let Some(other) = whole_lines(text, part) else {
                return Change::default();
            };
            let is_open = moves_through_blocks && is_control(&text[part.range.clone()]);
            let blocks = match is_open {
                true => blocks_of(&structure, text, level.node, &part.range),
                false => Vec::new(),
            };
            let block = if up { blocks.last() } else { blocks.first() };
            let entered = block.and_then(|&block| moved.entering_block(block, up));
            entered.or_else(|| {
                let ends = (level.parts[moving.last].range.end, part.range.end);
                Some(moved.past(other, ends, level.separated))
            })
        }
        None if moves_through_blocks => out_of(&moved, &moving, up),
        None => None,
    };
    found.unwrap_or_default()
}

/// Out of the block of an `if`, a loop, a `try`: into the next block of the same statement, or beside the statement. The
/// block of a function or of a class keeps what it has.
fn out_of(moved: &Moved<'_>, moving: &Moving<'_>, up: bool) -> Option<Change> {
    let (level, around) = (&moving.levels[0], moving.levels.get(1)?);
    let (structure, text) = (moved.structure, moved.text);
    let block = level.node?;
    let part = &around.parts[around.at];
    let is_right_in_it = structure.parent(block) == around.node;
    if !is_right_in_it || !is_control(&text[part.range.clone()]) {
        return None;
    }
    let blocks = blocks_of(structure, text, around.node, &part.range);
    let at = blocks.iter().position(|one| *one == block)?;
    let next = match up {
        true => at.checked_sub(1).map(|at| blocks[at]),
        false => blocks.get(at + 1).copied(),
    };
    if let Some(next) = next {
        return moved.entering_block(next, up);
    }
    let lines = whole_lines(text, part)?;
    let place = if up { lines.start } else { lines.end + 1 };
    Some(moved.to(place, indentation_at(text, part.from)))
}

/// Lines that go to another place.
struct Moved<'a> {
    structure: &'a Structure,
    text: &'a str,
    lines: Range<usize>,
    deep: &'a str,
    unit: &'a str,
    caret: Caret,
}

impl Moved<'_> {
    /// The caret, or its selection, whose places in the lines go through `place`.
    fn caret(&self, place: impl Fn(usize) -> usize) -> Vec<Caret> {
        let at = |at: usize| place(at.clamp(self.lines.start, self.lines.end));
        vec![Caret::selection(
            at(self.caret.anchor),
            at(self.caret.focus),
        )]
    }

    /// Into a block: at its start from above, at its end from below. `None`: its braces have code on their lines.
    fn entering_block(&self, block: usize, up: bool) -> Option<Change> {
        let text = self.text;
        let block_node = &self.structure.nodes()[block];
        let (opening, closing) = (block_node.opening(), block_node.closing());
        let behind = text[opening.end..line_end(text, opening.end)].trim();
        let before = &text[line_start(text, closing.start)..closing.start];
        let is_apart = (behind.is_empty() || behind.starts_with("//")) && before.trim().is_empty();
        if !is_apart {
            return None;
        }
        let parts = self.structure.parts(text, Some(block));
        let deep = match parts.first() {
            Some(first) => indentation_at(text, first.from).to_owned(),
            None => format!("{before}{}", self.unit),
        };
        let place = match up {
            true => line_start(text, closing.start),
            false => line_end(text, opening.end) + 1,
        };
        Some(self.to(place, &deep))
    }

    /// Before the line that starts at `place`, or behind the last one.
    fn to(&self, place: usize, deep: &str) -> Change {
        let (text, lines) = (self.text, &self.lines);
        let shifted = Shifted::of(self.structure, text, lines.clone(), self.deep, deep);
        // The last line has no line break of its own: the one before it goes.
        let gone = match lines.end < text.len() {
            true => lines.start..lines.end + 1,
            false => lines.start.saturating_sub(1)..lines.end,
        };
        let is_behind_all = place > text.len();
        let start = match place <= lines.start {
            true => place,
            false => place - gone.len(),
        };
        let new = match is_behind_all {
            true => format!("\n{}", shifted.text),
            false => format!("{}\n", shifted.text),
        };
        let carets = self.caret(|at| start + shifted.place(at));
        let place = place.min(text.len());
        Change::new(
            vec![(gone, String::new()), (place..place, new)],
            Some(carets),
        )
    }

    /// Changes places with the lines `other`; `ends`: where the last parts of the two end, before the commas, which stay
    /// between them.
    fn past(&self, other: Range<usize>, ends: (usize, usize), separated: Separated) -> Change {
        let text = self.text;
        let piece = |lines: &Range<usize>, end: usize| {
            let behind = &text[end..line_end(text, end)];
            let has_a_sign = separated == Separated::ByCommas && behind.starts_with([',', ';']);
            let sign = usize::from(has_a_sign);
            (&text[lines.start..end], &behind[..sign], &behind[sign..])
        };
        let (own, others) = (piece(&self.lines, ends.0), piece(&other, ends.1));
        let is_down = self.lines.start < other.start;
        let (top, bottom, lines) = match is_down {
            true => (own, others, (&self.lines, &other)),
            false => (others, own, (&other, &self.lines)),
        };
        let between = &text[lines.0.end..lines.1.start];
        let above = format!("{}{}{}{between}", bottom.0, top.1, bottom.2);
        let new = format!("{above}{}{}{}", top.0, bottom.1, top.2);
        let start = lines.0.start + if is_down { above.len() } else { 0 };
        let carets = self.caret(|at| start + (at - self.lines.start).min(own.0.len()));
        Change::new(vec![(lines.0.start..lines.1.end, new)], Some(carets))
    }
}

/// Moves the argument, the parameter or the element of a list at the main caret, or the ones of its selection. The first one
/// goes nowhere to the left, the last one nowhere to the right.
pub fn element(text: &str, carets: &[Caret], language: &str, left: bool) -> Change {
    let Some(caret) = carets.first() else {
        return Change::default();
    };
    let range = range_of(caret);
    let structure = Structure::of(language, text);
    let levels = structure.levels(text, range.start);
    // The code of a function that is an argument is not the argument.
    let mut near = levels
        .iter()
        .take_while(|level| level.separated == Separated::ByCommas);
    let list = near
        .find(|level| level.parts.len() > 1 && last_line_part(&level.parts, range.end).is_some());
    let Some(level) = list else {
        return Change::default();
    };
    let last = last_line_part(&level.parts, range.end).unwrap_or(level.at);
    let sibling = match left {
        true => level.at.checked_sub(1),
        false => Some(last + 1).filter(|next| *next < level.parts.len()),
    };
    let Some(other) = sibling.map(|at| level.parts[at].range.clone()) else {
        return Change::default();
    };
    let own = level.parts[level.at].range.start..level.parts[last].range.end;
    let (first, second) = match left {
        true => (&other, &own),
        false => (&own, &other),
    };
    let between = &text[first.end..second.start];
    let new = format!("{}{between}{}", &text[second.clone()], &text[first.clone()]);
    let start = match left {
        true => first.start,
        false => first.start + second.len() + between.len(),
    };
    let at = |at: usize| start + at.clamp(own.start, own.end) - own.start;
    let caret = Caret::selection(at(caret.anchor), at(caret.focus));
    Change::new(vec![(first.start..second.end, new)], Some(vec![caret]))
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    fn moved(language: &str, marked: &str, up: bool) -> String {
        marked::run(marked, |text, carets| {
            statement(text, carets, language, "  ", up)
        })
    }

    fn down(marked: &str) -> String {
        moved("typescript", marked, false)
    }

    fn up(marked: &str) -> String {
        moved("typescript", marked, true)
    }

    /// E7: a statement of several lines goes past its neighbor as a whole, with the comment above it, the caret and the
    /// selection with it; the empty lines between the two stay.
    #[test]
    fn e7_a_statement_goes_past_its_neighbor() {
        assert_eq!(down("a‸(\n  1,\n);\n\nb();\n"), "b();\n\na‸(\n  1,\n);\n");
        assert_eq!(up("a(\n  1,\n);\nb‸();"), "b‸();\na(\n  1,\n);");
        assert_eq!(down("// c\na‸();\nb();"), "b();\n// c\na‸();");
        assert_eq!(down("«a();\nb();»\nc();"), "c();\n«a();\nb();»");
        assert_eq!(up("a();\nb(); // d‸"), "b();‸ // d\na();");
        // Without braces the `else` is of its `if` too.
        assert_eq!(
            down("if (a)\n  b();\nelse\n  c‸();\nd();"),
            "d();\nif (a)\n  b();\nelse\n  c‸();"
        );
        assert_eq!(
            up("if (a)\n  b();\nelse\n  c();\nd‸();"),
            "d‸();\nif (a)\n  b();\nelse\n  c();"
        );
    }

    /// E7: a function, a method and a class go as a whole past each other: from their head and from their end.
    #[test]
    fn e7_a_method_goes_as_a_whole() {
        let class = "class A {\n  b‸() {\n    c();\n  }\n\n  d() {}\n}";
        let after = "class A {\n  d() {}\n\n  b‸() {\n    c();\n  }\n}";
        assert_eq!(down(class), after);
        assert_eq!(up(after), class);
        assert_eq!(down(after), after, "it does not leave its class");
        assert_eq!(
            down("function a() {\n  b();\n}‸\nfunction c() {\n}"),
            "function c() {\n}\nfunction a() {\n  b();\n}‸"
        );
        let last = "function a() {\n  b‸();\n}\nc();";
        assert_eq!(down(last), last, "nor its function");
    }

    /// E7: a statement goes into the block of the next `if` or loop as deep as the block is, through its `else`, and out.
    #[test]
    fn e7_a_statement_goes_through_the_blocks() {
        let steps = [
            "a‸();\nif (b) {\n  c();\n} else {\n}\nd();",
            "if (b) {\n  a‸();\n  c();\n} else {\n}\nd();",
            "if (b) {\n  c();\n  a‸();\n} else {\n}\nd();",
            "if (b) {\n  c();\n} else {\n  a‸();\n}\nd();",
            "if (b) {\n  c();\n} else {\n}\na‸();\nd();",
            "if (b) {\n  c();\n} else {\n}\nd();\na‸();",
        ];
        for two in steps.windows(2) {
            assert_eq!(down(two[0]), two[1]);
            assert_eq!(up(two[1]), two[0]);
        }
        assert_eq!(down(steps[5]), steps[5]);
        assert_eq!(up(steps[0]), steps[0]);
    }

    /// E7: a block on one line, the braces of a `switch` and of a function are passed; imports stay outside.
    #[test]
    fn e7_what_is_not_entered() {
        assert_eq!(down("a‸();\nif (b) { c(); }"), "if (b) { c(); }\na‸();");
        assert_eq!(
            down("a‸();\nswitch (b) {\n  case 1:\n}"),
            "switch (b) {\n  case 1:\n}\na‸();"
        );
        assert_eq!(
            down("import a‸ from 'a';\nif (b) {\n}"),
            "if (b) {\n}\nimport a‸ from 'a';"
        );
    }

    /// E7: a property and an element on lines of their own move, the comma stays between the two.
    #[test]
    fn e7_the_properties_keep_their_commas() {
        assert_eq!(
            down("a = {\n  b‸: 1, // one\n  c: 2\n};"),
            "a = {\n  c: 2,\n  b‸: 1 // one\n};"
        );
        assert_eq!(
            moved("json", "{\n  \"a\": 1,\n  \"b‸\": {\n  }\n}", true),
            "{\n  \"b‸\": {\n  },\n  \"a\": 1\n}"
        );
        assert_eq!(
            moved("css", ".a {\n  b‸: c;\n}\n.d {\n}", false),
            ".a {\n  b‸: c;\n}\n.d {\n}"
        );
        assert_eq!(
            moved("css", ".a‸ {\n  b: c;\n}\n.d {\n}", false),
            ".d {\n}\n.a‸ {\n  b: c;\n}"
        );
    }

    /// E7: the words of a template keep their blanks when it goes deeper; a text without statements moves by lines.
    #[test]
    fn e7_the_words_of_a_template_stay() {
        assert_eq!(
            down("a‸(`b\n  c`,\n  d);\nif (e) {\n}"),
            "if (e) {\n  a‸(`b\n  c`,\n    d);\n}"
        );
        assert_eq!(moved("plaintext", "a‸\nb", false), "b\na‸");
        assert_eq!(down("a();\n‸\nb();"), "a();\nb();\n‸");
    }

    fn element_moved(marked: &str, left: bool) -> String {
        marked::run(marked, |text, carets| {
            element(text, carets, "typescript", left)
        })
    }

    /// E7: an argument, a parameter and an element of an array change places with the next one; the caret stays in it.
    #[test]
    fn e7_an_element_moves_in_its_list() {
        let right = |marked: &str| element_moved(marked, false);
        let left = |marked: &str| element_moved(marked, true);
        assert_eq!(right("f(a‸b, c(1), d)"), "f(c(1), a‸b, d)");
        assert_eq!(left("f(ab, c‸, d)"), "f(c‸, ab, d)");
        assert_eq!(
            right("function f(a‸: A<B, C>, b = 1) {}"),
            "function f(b = 1, a‸: A<B, C>) {}"
        );
        assert_eq!(left("[a, «b, c», d]"), "[«b, c», a, d]");
        assert_eq!(right("({ a‸: 1, b })"), "({ b, a‸: 1 })");
        assert_eq!(right("f(a,\n  b‸,\n  c)"), "f(a,\n  c,\n  b‸)");
        for same in ["f(a, b‸)", "f(a‸)", "a‸;", "f(() => { a‸; }, b)"] {
            assert_eq!(right(same), same);
        }
        assert_eq!(
            right("f(g(a‸), b)"),
            "f(b, g(a‸))",
            "it is alone in its own list"
        );
    }
}
