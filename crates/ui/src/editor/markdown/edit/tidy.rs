//! Reformat Code of a Markdown text (L27, LG-079, ED-146): the tables become even, the numbers of the lists follow each
//! other, the table of contents says what the headings are now. Where the project has Prettier, it formats instead.

use std::ops::Range;

use super::{contents, lists, tables};
use crate::editor::{
    markdown::html,
    text::difference,
    typing::change::{Edit, edited},
};

/// What puts a text in order, or only the tables that a range of it touches. Each line is an edit of its own, so that a
/// caret stays on its line.
pub fn edits(text: &str, within: Option<Range<usize>>) -> Vec<Edit> {
    if let Some(within) = within {
        let tables = tables::even(text, &within);
        let new = edited(text, &tables);
        return of_the_lines(text, &new);
    }
    // The settings before the text of a page are not Markdown.
    let start = html::settings_before(text);
    let body = lists::numbered(&text[start..]);
    let body = edited(&body, &tables::even(&body, &(0..body.len())));
    let contents = contents::renewed(text);
    let mut edits = of_the_lines(&text[start..], &body);
    for (range, _) in &mut edits {
        *range = range.start + start..range.end + start;
    }
    if let Some((range, new)) = contents {
        edits.retain(|(it, _)| it.end < range.start || range.end < it.start);
        edits.push((range, new));
        edits.sort_by_key(|(range, _)| range.start);
    }
    edits
}

/// The edits for a text whose lines changed, but not how many there are.
fn of_the_lines(old: &str, new: &str) -> Vec<Edit> {
    let mut start = 0;
    let pairs = old.split('\n').zip(new.split('\n'));
    let edits = pairs.filter_map(|(old, new)| {
        let line = start;
        start += old.len() + 1;
        let (range, new) = difference(old, new)?;
        Some((line + range.start..line + range.end, new))
    });
    edits.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L27, LG-079, ED-146: Reformat puts the tables, the numbers and the table of contents in order; what is in order
    /// stays, as does a code and what is before the text.
    #[test]
    fn l27_lg079_ed146_a_text_in_order() {
        let text = "---\na:\n  1. x\n  3. y\n---\n<!-- TOC -->\n<!-- TOC -->\n\n# A\n\n1. a\n3. b\n\n   ```\n   1. x\n   3. y\n   ```\n4. c\n\n|a|b|\n|-|-|\n|long|c|\n\n```\n1. x\n3. y\n```\n";
        let after = edited(text, &edits(text, None));
        assert_eq!(
            after,
            "---\na:\n  1. x\n  3. y\n---\n<!-- TOC -->\n* [A](#a)\n<!-- TOC -->\n\n# A\n\n1. a\n2. b\n\n   ```\n   1. x\n   3. y\n   ```\n3. c\n\n| a    | b |\n|------|---|\n| long | c |\n\n```\n1. x\n3. y\n```\n"
        );
        assert_eq!(edits(&after, None), []);
        // A code that begins on the line of an item.
        let code = "1. ```\n   3. x\n   7. y\n   ```\n5. z\n";
        let new = edited(code, &edits(code, None));
        assert_eq!(new, "1. ```\n   3. x\n   7. y\n   ```\n2. z\n");
        // Of a selection, only the tables it touches.
        let table = text.find("|long").unwrap();
        let some = edited(text, &edits(text, Some(table..table + 1)));
        assert!(some.contains("| a    | b |") && some.contains("3. b"));
        assert_eq!(edits(text, Some(0..10)), []);
    }
}
