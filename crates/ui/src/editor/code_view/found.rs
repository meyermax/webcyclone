//! The lines of what Find in the file found, for the stripe (E17, E13, docs/decisions/0180): counted once for an answer of
//! the search, not in each frame.

use std::{cell::RefCell, ops::Range, rc::Rc};

use crate::editor::{
    Tab,
    find::{panel, query::Query},
    text::count_line_feeds,
};

/// What an answer of the search is of: the version of the text, the query and the parts it was looked for in.
type About = (u32, Query, Vec<Range<usize>>);

/// The lines with a match, from zero, each with the number of its first match.
pub type Lines = Rc<[(usize, usize)]>;

/// What the stripe shows of the search of a tab.
#[derive(Default)]
pub struct FoundLines(RefCell<Option<(About, Lines)>>);

impl FoundLines {
    /// The lines for the open panel of the tab. While the search of an edited text runs, the ones before it stay: the
    /// marks would flicker with each letter.
    pub(in crate::editor) fn of(&self, tab: &Tab) -> Lines {
        let mut kept = self.0.borrow_mut();
        let Some(panel) = panel(tab) else {
            *kept = None;
            return Lines::default();
        };
        let session = &panel.session;
        let (query, scopes) = (session.query(), session.scopes());
        let Some(matches) = session.matches(&tab.snapshot) else {
            let same = kept.as_ref().filter(|((_, of, _), _)| of == query);
            return same.map(|(_, lines)| lines.clone()).unwrap_or_default();
        };
        if let Some(((version, of, within), lines)) = &*kept
            && (*version, of, &within[..]) == (tab.version, query, scopes)
        {
            return lines.clone();
        }
        let lines = lines_of(&tab.snapshot, matches);
        *kept = Some(((tab.version, query.clone(), scopes.to_vec()), lines.clone()));
        lines
    }
}

fn lines_of(text: &str, matches: &[Range<usize>]) -> Lines {
    let mut near = (0, 0);
    let mut lines: Vec<(usize, usize)> = Vec::new();
    for (index, found) in matches.iter().enumerate() {
        near.1 += count_line_feeds(&text.as_bytes()[near.0..found.start]);
        near.0 = found.start;
        if lines.last().is_none_or(|(line, _)| *line != near.1) {
            lines.push((near.1, index));
        }
    }
    lines.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E17: a line with several matches has one mark, of the first of them.
    #[test]
    fn e17_a_line_has_one_mark_of_its_first_match() {
        let lines = lines_of("ab ab\n\nab\n", &[0..2, 3..5, 7..9]);
        assert_eq!(&*lines, [(0, 0), (2, 2)]);
        assert!(lines_of("ab", &[]).is_empty());
    }
}
