//! Copy and Cut without a selection take the whole line, and such a line is pasted as a line (E6, docs/decisions/0178).

use rune::Caret;

use super::change::{Change, blocks, line_end, line_start, moved, range_of};

/// Where a line that was copied without a selection goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineGoes {
    /// Above the line of the caret.
    #[default]
    Above,
    /// Below the line of the caret.
    Below,
    /// Where the caret is, as any other text.
    AtTheCaret,
}

impl LineGoes {
    /// The values of the setting.
    pub const CHOICES: [&str; 3] = ["above", "below", "at-the-caret"];

    pub fn of(choice: &str) -> Self {
        match choice {
            "below" => Self::Below,
            "at-the-caret" => Self::AtTheCaret,
            _ => Self::Above,
        }
    }
}

/// The lines of the carets, each with its line break; `None` when something is selected: that is what is copied then.
pub fn lines(text: &str, carets: &[Caret]) -> Option<String> {
    let nothing_is_selected = carets.iter().all(|caret| caret.is_empty());
    nothing_is_selected.then(|| {
        let blocks = blocks(text, carets).into_iter();
        blocks.map(|block| format!("{}\n", &text[block])).collect()
    })
}

/// The lines of the carets selected with their line breaks, as a copy without a selection leaves them.
pub fn select_lines(text: &str, carets: &[Caret]) -> Change {
    let blocks = blocks(text, carets).into_iter();
    let selections = blocks.map(|block| {
        let end = (block.end + 1).min(text.len());
        Caret::selection(end, block.start)
    });
    Change {
        edits: Vec::new(),
        carets: Some(selections.collect()),
    }
}

/// Puts a text in place of every selection, with the caret after it. As many lines as there are carets go one to each,
/// as they were copied with as many selections.
pub fn insert(text: &str, carets: &[Caret], content: &str) -> Change {
    let mut in_order: Vec<usize> = (0..carets.len()).collect();
    in_order.sort_by_key(|&caret| range_of(&carets[caret]).start);
    let lines: Vec<&str> = content.split('\n').collect();
    let is_shared = carets.len() > 1 && lines.len() == carets.len();
    let mut edits = Vec::new();
    let mut places = vec![0; carets.len()];
    let mut shift = 0_isize;
    for (nth, &caret) in in_order.iter().enumerate() {
        let range = range_of(&carets[caret]);
        let new = if is_shared { lines[nth] } else { content };
        places[caret] = range.start.saturating_add_signed(shift) + new.len();
        shift += new.len() as isize - range.len() as isize;
        if &text[range.clone()] != new {
            edits.push((range, new.to_owned()));
        }
    }
    Change {
        edits,
        carets: Some(places.into_iter().map(Caret::caret).collect()),
    }
}

/// Pastes lines that were copied without a selection next to the line of every caret, which stays where it is in its
/// line. `None`: something is selected, or the lines go where the caret is — then they are a text like another.
pub fn paste_lines(text: &str, carets: &[Caret], lines: &str, goes: LineGoes) -> Option<Change> {
    if goes == LineGoes::AtTheCaret || !carets.iter().all(|caret| caret.is_empty()) {
        return None;
    }
    let mut places: Vec<usize> = carets
        .iter()
        .map(|caret| match goes {
            LineGoes::Below => line_end(text, caret.focus),
            _ => line_start(text, caret.focus),
        })
        .collect();
    places.sort_unstable();
    places.dedup();
    let words = lines.strip_suffix('\n').unwrap_or(lines);
    let edits: Vec<_> = places
        .into_iter()
        .map(|at| match goes {
            LineGoes::Below => (at..at, format!("\n{words}")),
            _ => (at..at, format!("{words}\n")),
        })
        .collect();
    let above = goes == LineGoes::Above;
    let carets = carets
        .iter()
        .map(|caret| Caret::caret(moved(&edits, caret.focus, above)));
    Some(Change {
        carets: Some(carets.collect()),
        edits,
    })
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    fn copied(marked: &str) -> Option<String> {
        let (text, carets) = marked::read(marked);
        lines(&text, &carets)
    }

    /// E6: a copy without a selection takes the line of every caret, once, with its line break.
    #[test]
    fn e6_a_copy_without_a_selection_takes_the_line() {
        assert_eq!(copied("a\n  b‸c\nd").as_deref(), Some("  bc\n"));
        assert_eq!(copied("a\nb‸").as_deref(), Some("b\n"));
        assert_eq!(copied("a‸b‸\nc\nd‸").as_deref(), Some("ab\nd\n"));
        assert_eq!(copied("a«b»"), None);
        assert_eq!(copied("a«b»\nc‸"), None);
        assert_eq!(marked::run("a\nb‸c\nd", select_lines), "a\n«bc\n»d");
        assert_eq!(marked::run("a\nb‸", select_lines), "a\n«b»");
    }

    /// E6: a text takes the place of every selection; as many lines as carets go one to each.
    #[test]
    fn e6_a_text_goes_to_every_caret() {
        let run = |marked: &str, content: &str| {
            marked::run(marked, |text, carets| insert(text, carets, content))
        };
        assert_eq!(run("a«b»c", "xy"), "axy‸c");
        assert_eq!(run("«a»b«c»", "x"), "x‸bx‸");
        assert_eq!(run("a‸\nb‸", "x\ny"), "ax‸\nby‸");
        assert_eq!(run("a‸\nb‸", "x\ny\nz"), "ax\ny\nz‸\nbx\ny\nz‸");
        assert_eq!(run("a«b»c", ""), "a‸c");
        let (text, carets) = marked::read("c‸ab‸");
        let turned = insert(&text, &[carets[1], carets[0]], "x\ny");
        let places: Vec<usize> = turned
            .carets
            .unwrap()
            .iter()
            .map(|caret| caret.focus)
            .collect();
        assert_eq!(
            places,
            [5, 2],
            "the lines go down the text, the carets keep their order"
        );
    }

    /// E6: such a line goes above the line of the caret, below it or to the caret, as the setting says; the caret stays in
    /// its place; a selection is replaced as by any text.
    #[test]
    fn e6_a_copied_line_is_pasted_as_a_line() {
        let paste = |marked: &str, goes| {
            marked::run(marked, |text, carets| {
                paste_lines(text, carets, "x\n", goes).unwrap_or_default()
            })
        };
        assert_eq!(paste("a\nb‸c", LineGoes::Above), "a\nx\nb‸c");
        assert_eq!(paste("a\n‸bc", LineGoes::Above), "a\nx\n‸bc");
        assert_eq!(paste("a\nbc‸\nd", LineGoes::Below), "a\nbc‸\nx\nd");
        assert_eq!(paste("a‸\nb‸", LineGoes::Above), "x\na‸\nx\nb‸");
        let (text, carets) = marked::read("a‸");
        assert_eq!(
            paste_lines(&text, &carets, "x\n", LineGoes::AtTheCaret),
            None
        );
        let (text, carets) = marked::read("«a»");
        assert_eq!(paste_lines(&text, &carets, "x\n", LineGoes::Above), None);
        assert_eq!(
            LineGoes::CHOICES.map(LineGoes::of),
            [LineGoes::Above, LineGoes::Below, LineGoes::AtTheCaret]
        );
    }
}
