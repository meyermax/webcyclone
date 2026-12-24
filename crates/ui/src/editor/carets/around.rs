//! What the caret and the selection do with the structure of the code (E10, E32): Extend Selection and Shrink Selection,
//! Move Caret to Matching Brace, Move Caret to Code Block Start and End. What is inside of what says
//! [`crate::editor::structure`]; here are the carets.

use rune::Caret;

use super::{motion, occurrences::Carets};
use crate::editor::structure::Structure;

/// What Extend Selection selected so far: Shrink Selection goes back over it.
#[derive(Debug, Default)]
pub struct Grown {
    /// The carets before each press.
    before: Vec<Carets>,
    /// The carets as the last press left them, and the version of the text: any others mean that something else came in
    /// between.
    left: Carets,
    revision: u64,
}

impl Grown {
    /// The selection of every caret grown by one step; `None` when each is the whole text. `parts`: a part of a name in
    /// camel case comes before the name.
    pub fn extend(
        &mut self,
        text: &str,
        structure: &Structure,
        carets: &[Caret],
        parts: bool,
        revision: u64,
    ) -> Option<Carets> {
        let grown: Carets = carets
            .iter()
            .map(|caret| {
                let (start, end) = caret.range();
                let grown = structure.grow(text, &(start..end));
                let grown = grown.map(|grown| match parts {
                    true => part_of(text, start..end, grown),
                    false => grown,
                });
                grown.map_or(*caret, |range| Caret::selection(range.start, range.end))
            })
            .collect();
        if grown == carets {
            return None;
        }
        if self.left != carets || self.revision != revision {
            self.before.clear();
        }
        self.before.push(carets.to_vec());
        Some(grown)
    }

    /// The carets before the last press; `None` when nothing was grown.
    pub fn shrink(&mut self, carets: &[Caret], revision: u64) -> Option<Carets> {
        if self.left != carets || self.revision != revision {
            return None;
        }
        self.before.pop()
    }

    /// The carets as the field has them after a press.
    pub fn left(&mut self, carets: Carets, revision: u64) {
        self.left = carets;
        self.revision = revision;
    }
}

/// The part of the name `grown` that has the selection, when it is less than the name.
fn part_of(
    text: &str,
    selected: std::ops::Range<usize>,
    grown: std::ops::Range<usize>,
) -> std::ops::Range<usize> {
    let is_a_name = !text[grown.clone()]
        .contains(|sign: char| !sign.is_alphanumeric() && sign != '_' && sign != '$');
    let part = motion::part_at(text, &grown, selected.start);
    let has_it = part.start <= selected.start && selected.end <= part.end;
    match is_a_name && has_it && part.len() > selected.len() {
        true => part,
        false => grown,
    }
}

/// Move Caret to Matching Brace: from a side of a bracket to the same side of its pair, so that a second press goes back.
/// A caret at no bracket goes to the beginning of the block it is in.
pub fn matching_brace(structure: &Structure, caret: usize) -> Option<usize> {
    let Some((opening, closing)) = structure.pair_at(caret) else {
        return block_start(structure, caret);
    };
    Some(match caret {
        _ if caret == opening.start => closing.end,
        _ if caret == opening.end => closing.start,
        _ if caret == closing.start => opening.end,
        _ => opening.start,
    })
}

/// Before the brace that begins the block around the caret; from there the next press goes to the block around it.
pub fn block_start(structure: &Structure, caret: usize) -> Option<usize> {
    structure
        .block_around(caret)
        .map(|block| block.range().start)
}

/// Behind the brace that ends the block around the caret.
pub fn block_end(structure: &Structure, caret: usize) -> Option<usize> {
    structure.block_around(caret).map(|block| block.range().end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "function f(a) {\n  if (a) {\n    call(oneWord, 2);\n  }\n}\n";

    fn structure(text: &str) -> Structure {
        Structure::of("typescript", text)
    }

    /// What is selected after each press from a caret.
    fn presses(from: usize, parts: bool) -> Vec<&'static str> {
        let (mut grown, mut carets) = (Grown::default(), vec![Caret::caret(from)]);
        let mut selected = Vec::new();
        while let Some(next) = grown.extend(CODE, &structure(CODE), &carets, parts, 1) {
            let (start, end) = next[0].range();
            selected.push(&CODE[start..end]);
            grown.left(next.clone(), 1);
            carets = next;
        }
        selected
    }

    /// E10, ED-59: from the caret to the word, the argument, the call, the statement, the block, the function, the text; the
    /// part of a name first when the words are of camel case.
    #[test]
    fn e10_ed59_the_selection_grows_by_the_structure() {
        let caret = CODE.find("Word").unwrap() + 1;
        let whole = presses(caret, false);
        assert_eq!(whole[0], "oneWord");
        assert!(whole.contains(&"oneWord, 2"), "{whole:?}");
        assert!(whole.contains(&"call(oneWord, 2);"), "{whole:?}");
        assert_eq!(*whole.last().unwrap(), CODE);
        assert!(whole.windows(2).all(|pair| pair[0].len() < pair[1].len()));
        let by_parts = presses(caret, true);
        assert_eq!(by_parts[..2], ["Word", "oneWord"]);
        assert_eq!(by_parts[1..], whole[..]);
        // Among signs that are no name there are no parts, and a selection over two parts grows to the name.
        let signs = CODE.find(");").unwrap() + 1;
        assert_eq!(presses(signs, true), presses(signs, false));
        let start = CODE.find("eWord").unwrap();
        let over = [Caret::selection(start, start + 2)];
        let name = Grown::default().extend(CODE, &structure(CODE), &over, true, 1);
        assert_eq!(name, Some(vec![Caret::selection(start - 2, start + 5)]));
    }

    /// E10: Shrink goes back over the same steps with every caret, and not after the text or the carets changed.
    #[test]
    fn e10_shrink_goes_back() {
        let code = structure(CODE);
        let start = vec![
            Caret::caret(CODE.find("call").unwrap() + 1),
            Caret::caret(CODE.find("2").unwrap()),
        ];
        let mut grown = Grown::default();
        let first = grown.extend(CODE, &code, &start, false, 1).unwrap();
        assert_eq!(first.len(), 2);
        assert_eq!(&CODE[first[0].range().0..first[0].range().1], "call");
        grown.left(first.clone(), 1);
        let second = grown.extend(CODE, &code, &first, false, 1).unwrap();
        grown.left(second.clone(), 1);
        assert_eq!(grown.shrink(&second, 2), None, "another text");
        assert_eq!(grown.shrink(&first, 1), None, "other carets");
        assert_eq!(grown.shrink(&second, 1), Some(first.clone()));
        grown.left(first.clone(), 1);
        assert_eq!(grown.shrink(&first, 1), Some(start.clone()));
        grown.left(start.clone(), 1);
        assert_eq!(grown.shrink(&start, 1), None);
        // What was grown before another caret was put is not gone back over.
        let again = grown.extend(CODE, &code, &start, false, 1).unwrap();
        grown.left(again, 1);
        let elsewhere = vec![Caret::caret(0)];
        let there = grown.extend(CODE, &code, &elsewhere, false, 1).unwrap();
        grown.left(there.clone(), 1);
        assert_eq!(grown.shrink(&there, 1), Some(elsewhere));
        assert_eq!(grown.before.len(), 0);
        // Neither is what was grown in another text.
        let first = grown.extend(CODE, &code, &start, false, 1).unwrap();
        grown.left(first.clone(), 1);
        grown.extend(CODE, &code, &first, false, 2).unwrap();
        assert_eq!(grown.before, [first]);
    }

    /// E32, ED-65: to the same side of the pair and back; at no bracket to the beginning of the block.
    #[test]
    fn e32_ed65_the_caret_goes_to_the_matching_brace() {
        let code = structure(CODE);
        let (open, close) = (
            CODE.find("{\n    call").unwrap(),
            CODE.find("}\n}").unwrap(),
        );
        for (from, to) in [(open, close + 1), (open + 1, close)] {
            assert_eq!(matching_brace(&code, from), Some(to));
            assert_eq!(matching_brace(&code, to), Some(from), "and back");
        }
        let word = CODE.find("call").unwrap() + 1;
        assert_eq!(matching_brace(&code, word), Some(open));
        assert_eq!(matching_brace(&code, 2), None, "in no block");
    }

    /// E32, ED-66: to the edges of the block around the caret, then of the one around it.
    #[test]
    fn e32_ed66_the_caret_goes_to_the_edges_of_the_blocks() {
        let code = structure(CODE);
        let inner = CODE.find("{\n    call").unwrap();
        let outer = CODE.find("{\n  if").unwrap();
        let word = CODE.find("oneWord").unwrap();
        assert_eq!(block_start(&code, word), Some(inner));
        assert_eq!(block_start(&code, inner), Some(outer));
        assert_eq!(block_start(&code, outer), None);
        assert_eq!(block_end(&code, word), Some(CODE.find("}\n}").unwrap() + 1));
        assert_eq!(
            block_end(&code, CODE.find("}\n}").unwrap() + 1),
            Some(CODE.len() - 1)
        );
    }
}
