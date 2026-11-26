//! Selections by syntax, by occurrences and by columns (ED-2), as offsets of the text: what the actions of
//! [`crate::actions`] compute before they set the selections of an editor.
//!
//! The syntax is the tree of the editor and the trees of the languages embedded in it
//! (`read_syntax_highlighter`, `docs/decisions/0020`): nothing is parsed a second time. A column is a
//! grapheme cluster: a letter with combining marks, a flag and a family of emoji are one column each.

use std::ops::Range;

use gpui_kit::component::{
    highlighter::SyntaxHighlighter,
    input::{Rope, RopeExt as _},
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::find::is_word_character;

/// A selection: the range and whether the caret is at its start.
pub(crate) type Selected = (Range<usize>, bool);

/// The pairs whose inside is selected before the pair itself.
const PAIRS: [(&str, &str); 7] = [
    ("(", ")"),
    ("[", "]"),
    ("{", "}"),
    ("\"", "\""),
    ("'", "'"),
    ("`", "`"),
    ("<", ">"),
];

/// The smallest range by syntax that is larger than `range` and has it inside: a node of the tree, or the
/// inside of a node between its brackets or quotes. The innermost tree that has one wins: a script in HTML
/// is selected by its own syntax first.
pub(crate) fn extend(
    highlighter: &SyntaxHighlighter,
    range: &Range<usize>,
) -> Option<Range<usize>> {
    let trees: Vec<_> = highlighter.trees_at(range.start).collect();
    let is_larger = |candidate: &Range<usize>| {
        candidate.start <= range.start && range.end <= candidate.end && candidate != range
    };
    for tree in trees.into_iter().rev() {
        let root = tree.root_node();
        let Some(mut node) = root.descendant_for_byte_range(range.start, range.end) else {
            continue;
        };
        loop {
            let whole = node.byte_range();
            let inside = (node.child_count() >= 2).then(|| {
                let first = node.child(0)?;
                let last = node.child(node.child_count() as u32 - 1)?;
                let is_pair = PAIRS
                    .iter()
                    .any(|(open, close)| first.kind() == *open && last.kind() == *close);
                is_pair.then(|| first.end_byte()..last.start_byte())
            });
            let inside = inside.flatten().filter(|inside| inside.start < inside.end);
            let found = [inside, Some(whole)].into_iter().flatten().find(is_larger);
            if found.is_some() {
                return found;
            }
            match node.parent() {
                Some(parent) => node = parent,
                None => break,
            }
        }
    }
    None
}

/// The word around `offset`, or the one that ends there.
pub(crate) fn word_at(text: &Rope, offset: usize) -> Option<Range<usize>> {
    let row = text.offset_to_point(offset).row;
    let start = text.line_start_offset(row);
    let line = text.slice_line(row).to_string();
    let at = offset - start;
    let is_word = |(_, character): &(usize, char)| is_word_character(*character);
    let before = line[..at].char_indices().rev().take_while(is_word).last();
    let after = line[at..].char_indices().take_while(is_word).last();
    let from = before.map_or(at, |(index, _)| index);
    let to = after.map_or(at, |(index, character)| at + index + character.len_utf8());
    (from < to).then(|| start + from..start + to)
}

/// The next occurrence of `wanted` after `after`, from the start again after the end, that is not one of
/// `taken`. Case matters: the selection is what the user means.
pub(crate) fn next_occurrence(
    text: &str,
    wanted: &str,
    after: usize,
    taken: &[Range<usize>],
) -> Option<Range<usize>> {
    if wanted.is_empty() {
        return None;
    }
    let is_free = |range: &Range<usize>| !taken.contains(range);
    let from_here = text[after..]
        .match_indices(wanted)
        .map(|(at, _)| after + at..after + at + wanted.len());
    let from_start = text[..after.min(text.len())]
        .match_indices(wanted)
        .map(|(at, _)| at..at + wanted.len());
    from_here.chain(from_start).find(is_free)
}

/// Every occurrence of `wanted`.
pub(crate) fn all_occurrences(text: &str, wanted: &str) -> Vec<Range<usize>> {
    if wanted.is_empty() {
        return Vec::new();
    }
    let found = text.match_indices(wanted);
    found.map(|(at, _)| at..at + wanted.len()).collect()
}

/// A place of a column selection: a line and the number of a grapheme cluster in it, which may be past its
/// end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Column {
    pub line: usize,
    pub column: usize,
}

impl Column {
    pub(crate) fn of(text: &Rope, offset: usize) -> Self {
        let row = text.offset_to_point(offset).row;
        let start = text.line_start_offset(row);
        let before = text.slice(start..offset).to_string();
        Self {
            line: row,
            column: before.graphemes(true).count(),
        }
    }

    /// The offset of the column in its line, or the end of a line that is shorter.
    pub(crate) fn offset(&self, text: &Rope) -> usize {
        let start = text.line_start_offset(self.line);
        let line = text.slice_line(self.line).to_string();
        let mut graphemes = line.grapheme_indices(true).skip(self.column);
        start + graphemes.next().map_or(line.len(), |(at, _)| at)
    }
}

/// The selections of a block between two columns: one per line, the caret on the side of `head`.
pub(crate) fn block(text: &Rope, anchor: Column, head: Column) -> Vec<Selected> {
    let lines = anchor.line.min(head.line)..=anchor.line.max(head.line);
    let reversed = head.column < anchor.column;
    let mut selected: Vec<Selected> = lines
        .map(|line| {
            let at = |column| Column { line, column }.offset(text);
            let (from, to) = (at(anchor.column), at(head.column));
            (from.min(to)..from.max(to), reversed)
        })
        .collect();
    // The line of the caret is the active selection.
    if head.line < anchor.line {
        selected.reverse();
    }
    selected.rotate_right(1);
    selected
}

#[cfg(test)]
// Single ranges are what is found.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use gpui_kit::component::highlighter::SyntaxHighlighter;

    use super::*;

    fn parsed(language: &str, text: &str) -> SyntaxHighlighter {
        let mut highlighter = SyntaxHighlighter::new(language);
        assert!(highlighter.update(None, &Rope::from(text), None));
        highlighter
    }

    /// The ranges that extending from `start` goes through, as texts.
    fn growth(highlighter: &SyntaxHighlighter, text: &str, start: Range<usize>) -> Vec<String> {
        let mut range = start;
        let mut chain = Vec::new();
        while let Some(larger) = extend(highlighter, &range) {
            chain.push(text[larger.clone()].to_owned());
            range = larger;
        }
        chain
    }

    /// ED-2, ED-7: the selection grows by the tree, through the inside of quotes and brackets, over Cyrillic
    /// and emoji.
    #[test]
    fn ed2_a_selection_grows_by_the_syntax() {
        crate::grammars::register();
        let text = "function f(цена: number) {\n  return g(\"🚀 ракета\", цена);\n}\n";
        let highlighter = parsed("typescript", text);
        let at = text.find("ракета").unwrap() + 2;
        let chain = growth(&highlighter, text, at..at);
        assert_eq!(chain[0], "🚀 ракета");
        assert_eq!(chain[1], "\"🚀 ракета\"");
        assert_eq!(chain[2], "\"🚀 ракета\", цена");
        assert_eq!(chain[3], "(\"🚀 ракета\", цена)");
        assert!(chain.contains(&"return g(\"🚀 ракета\", цена);".to_owned()));
        assert_eq!(chain.last().unwrap(), text);
        // From the middle of a word: the word first.
        let at = text.find("цена").unwrap() + 2;
        assert_eq!(&growth(&highlighter, text, at..at)[0], "цена");
    }

    /// ED-2: inside a script of HTML the selection grows by the syntax of JavaScript first.
    #[test]
    fn ed2_an_embedded_language_is_selected_by_its_own_syntax() {
        crate::grammars::register();
        let text = "<p>a</p>\n<script>\nconst x = [1, 22];\n</script>\n";
        let highlighter = parsed("html", text);
        let at = text.find("22").unwrap() + 1;
        let chain = growth(&highlighter, text, at..at);
        assert_eq!(chain[0], "22");
        assert_eq!(chain[1], "1, 22");
        assert_eq!(chain[2], "[1, 22]");
        assert!(chain.contains(&"<script>\nconst x = [1, 22];\n</script>".to_owned()));
    }

    /// ED-2, ED-7: a word is made of the letters of any script.
    #[test]
    fn ed2_a_word_is_found_around_the_caret() {
        let text = Rope::from("let цена = $a_1;\n🚀x");
        let word = |at: usize| word_at(&text, at).map(|range| text.slice(range).to_string());
        assert_eq!(word(6).as_deref(), Some("цена"));
        assert_eq!(word(4).as_deref(), Some("цена"));
        assert_eq!(word(12).as_deref(), Some("цена"));
        let dollar = text.to_string().find('$').unwrap();
        assert_eq!(word(dollar).as_deref(), Some("$a_1"));
        assert_eq!(word(3).as_deref(), Some("let"));
        assert_eq!(word(text.to_string().find('=').unwrap()), None);
        let x = text.to_string().find('x').unwrap();
        assert_eq!(word(x).as_deref(), Some("x"));
    }

    /// ED-2: occurrences go round and skip what is selected already.
    #[test]
    fn ed2_occurrences_go_round_and_skip_the_selected_ones() {
        let text = "ab ab xab ab";
        assert_eq!(next_occurrence(text, "ab", 2, &[0..2]), Some(3..5));
        assert_eq!(next_occurrence(text, "ab", 12, &[10..12]), Some(0..2));
        let all = all_occurrences(text, "ab");
        assert_eq!(all, [0..2, 3..5, 7..9, 10..12]);
        assert_eq!(next_occurrence(text, "ab", 12, &all), None);
        assert_eq!(next_occurrence(text, "", 0, &[]), None);
    }

    /// ED-2, ED-7: a block is counted in grapheme clusters, a short line ends it.
    #[test]
    fn ed2_a_block_has_the_same_columns_on_every_line() {
        let text = Rope::from("abcdef\ne\u{301}👩‍👩‍👧xyz\nab\n🇺🇦🇺🇦🇺🇦🇺🇦\n");
        let of = |line, column| Column { line, column };
        let selected = block(&text, of(0, 1), of(3, 3));
        let texts: Vec<_> = selected
            .iter()
            .map(|(range, _)| text.slice(range.clone()).to_string())
            .collect();
        // The line of the caret first.
        assert_eq!(texts, ["🇺🇦🇺🇦", "bc", "👩‍👩‍👧x", "b"]);
        assert!(selected.iter().all(|(_, reversed)| !reversed));
        let up = block(&text, of(3, 3), of(0, 1));
        assert_eq!(up.len(), 4);
        assert_eq!(text.slice(up[0].0.clone()).to_string(), "bc");
        assert!(up.iter().all(|(_, reversed)| *reversed));
        let offset = text.to_string().find("xyz").unwrap();
        assert_eq!(Column::of(&text, offset), of(1, 2));
        assert_eq!(of(2, 9).offset(&text), text.line_end_offset(2));
    }
}
