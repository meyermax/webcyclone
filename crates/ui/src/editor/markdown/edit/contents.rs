//! The table of contents of a Markdown text (L27, LG-079, ED-147): a list of links to its headings between two comments, as
//! the reference writes it, so that it is found and written anew.

use std::ops::Range;

use rune::Caret;

use super::fences::Fences;
use crate::editor::{
    markdown::pieces::{self, Heading},
    typing::change::{Change, Edit, line_end, line_start},
};

const MARK: &str = "<!-- TOC -->";

/// The list for some headings with its marks; `None`: there are no headings.
fn written(headings: &[Heading]) -> Option<String> {
    let top = headings.iter().map(|heading| heading.level).min()?;
    let mut lines = vec![MARK.to_owned()];
    lines.extend(headings.iter().map(|heading| {
        let words = heading.words.trim();
        let words = words.replace('[', "\\[").replace(']', "\\]");
        let blanks = "  ".repeat(usize::from(heading.level - top));
        format!("{blanks}* [{words}](#{})", heading.name)
    }));
    lines.push(MARK.to_owned());
    Some(lines.join("\n"))
}

/// The lines between the marks with the marks; a text has one.
fn there(text: &str) -> Option<Range<usize>> {
    let mut fences = Fences::default();
    let mut first = None;
    let mut start = 0;
    for line in text.split('\n') {
        let range = start..start + line.len();
        start = range.end + 1;
        if fences.has(line) || line.trim() != MARK {
            continue;
        }
        match first {
            None => first = Some(range.start),
            Some(first) => return Some(first..range.end),
        }
    }
    None
}

/// What makes the table of contents say what the text has now; `None`: there is none, or it does.
pub fn renewed(text: &str) -> Option<Edit> {
    let range = there(text)?;
    let new = written(&pieces::outline(text))?;
    (text[range.clone()] != *new).then_some((range, new))
}

/// Writes the table of contents at the line of the caret, or the one that is there anew.
pub fn put(text: &str, caret: &Caret) -> Option<Change> {
    if there(text).is_some() {
        return renewed(text).map(|edit| Change::new(vec![edit], None));
    }
    let new = written(&pieces::outline(text))?;
    let line = line_start(text, caret.focus)..line_end(text, caret.focus);
    let is_empty = text[line.clone()].trim().is_empty();
    // Over the words of a line that has some: the caret is before them more often than after.
    let (gone, new) = match is_empty {
        true => (line, new),
        false => (line.start..line.start, format!("{new}\n\n")),
    };
    let after = gone.start + new.trim_end().len();
    Some(Change::one(gone, new, after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::typing::change::marked;

    fn made(text: &str) -> Option<String> {
        let (plain, carets) = marked::read(text);
        put(&plain, &carets[0])?;
        Some(marked::run(text, |text, carets| {
            put(text, &carets[0]).unwrap()
        }))
    }

    /// L27, LG-079, ED-147: the headings of the text, one under another, with the names their links have.
    #[test]
    fn l27_lg079_ed147_the_contents_of_a_text() {
        let text =
            "---\na: b\n---\n‸\n## One `two`\n\n### What's [it]?\n\n## One two\n\n```\n# no\n```\n";
        let list = "<!-- TOC -->\n* [One two](#one-two)\n  * [What's \\[it\\]?](#whats-it)\n* [One two](#one-two-1)\n<!-- TOC -->";
        let new = made(text).expect("a table of contents");
        assert_eq!(new, text.replace('‸', &format!("{list}‸")));
        // It is written anew where it is, and stays when nothing changed.
        let plain = new.replace('‸', "");
        assert_eq!(renewed(&plain), None);
        let changed = plain.replace("## One two\n", "## Three\n");
        let (range, new) = renewed(&changed).expect("another one");
        assert_eq!(&changed[range], list);
        assert!(new.contains("* [Three](#three)\n"));
        assert_eq!(made("a‸"), None);
        assert_eq!(
            made("# a‸").as_deref(),
            Some("<!-- TOC -->\n* [a](#a)\n<!-- TOC -->‸\n\n# a")
        );
        // The marks that a code shows are no table of contents.
        let shown = "```\n<!-- TOC -->\n<!-- TOC -->\n```\n\n# a\n";
        assert_eq!(renewed(shown), None);
        assert_eq!(
            made(&format!("‸\n{shown}")),
            Some(format!("<!-- TOC -->\n* [a](#a)\n<!-- TOC -->‸\n{shown}"))
        );
    }
}
