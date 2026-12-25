//! The history of the selected lines of a file (U18, UI-159): the lines are followed from the text of now back through
//! the older ones, and a state in which they are the same as in the next one is not shown.

use std::ops::Range;

use webcyclone_core::line_changes::{Group, compare};

/// The lines of the older text that these lines of the newer one were. A change that touches them is theirs whole.
fn before(groups: &[Group], lines: &Range<usize>) -> Range<usize> {
    let old_of = |line: usize| {
        // The last group above the line: everything after it is moved by the same number.
        let above = groups.iter().rev().find(|group| group.new.end <= line);
        above.map_or(line, |group| line - group.new.end + group.old.end)
    };
    let mut touching = groups.iter().filter(|group| touches(group, lines));
    let Some(first) = touching.next() else {
        let start = old_of(lines.start);
        return start..start + lines.len();
    };
    let last = touching.next_back().unwrap_or(first);
    let start = match first.new.start <= lines.start {
        true => first.old.start,
        false => first.old.start - (first.new.start - lines.start),
    };
    let end = match last.new.end >= lines.end {
        true => last.old.end,
        false => last.old.end + (lines.end - last.new.end),
    };
    start..end
}

fn touches(group: &Group, lines: &Range<usize>) -> bool {
    match group.new.is_empty() {
        // Lines that went from between two of the selected ones.
        true => lines.start < group.new.start && group.new.start < lines.end,
        false => group.new.start < lines.end && lines.start < group.new.end,
    }
}

/// Which of the `texts`, from the newest one, differ in the lines from the text after them; `now`: the text the `lines`
/// are of. A text that is not there (`None`: the file was deleted or its text is not kept) is passed over.
pub fn changed_at(now: &str, lines: Range<usize>, texts: &[Option<String>]) -> Vec<bool> {
    let (mut newer, mut lines) = (now, lines);
    let mut changed = Vec::with_capacity(texts.len());
    for text in texts {
        let Some(older) = text else {
            changed.push(false);
            continue;
        };
        let groups = compare(older, newer);
        changed.push(groups.iter().any(|group| touches(group, &lines)));
        lines = before(&groups, &lines);
        newer = older;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> String {
        text.split(' ').map(|line| format!("{line}\n")).collect()
    }

    fn changed(now: &str, selected: Range<usize>, texts: &[&str]) -> Vec<bool> {
        let texts: Vec<_> = texts.iter().map(|text| Some(lines(text))).collect();
        changed_at(&lines(now), selected, &texts)
    }

    /// UI-159: the lines are found where they were, whatever came or went above them.
    #[test]
    fn u18_ui159_the_selected_lines_are_followed() {
        let texts = [
            // The same as now.
            "x a b c d",
            // A line above came later.
            "a b c d",
            // The second of the lines was another one.
            "a b C d",
            // Only the line after them was another one.
            "a b C D",
            // The first of them was not there.
            "a C D",
        ];
        let expected = [false, false, true, false, true];
        assert_eq!(changed("x a b c d", 2..4, &texts), expected);
    }

    #[test]
    fn u18_ui159_a_part_of_a_change_is_the_whole_change() {
        // Two lines were three, then the lines around them changed: they are followed with all three.
        let texts = ["a 1 2 3 d", "A 1 2 3 d", "A 1 2 4 d"];
        assert_eq!(changed("a b c d", 1..2, &texts), [true, false, true]);
        // A line that went from between the selected ones, and one that went from above them.
        assert_eq!(changed("a b c", 0..2, &["a x b c"]), [true]);
        assert_eq!(changed("a b c", 1..3, &["a x b c"]), [false]);
    }

    #[test]
    fn u18_ui159_a_text_that_is_not_there_is_passed_over() {
        let texts = [None, Some(lines("a B")), None, Some(lines("a B"))];
        let now = lines("a b");
        assert_eq!(changed_at(&now, 1..2, &texts), [false, true, false, false]);
    }
}
