//! Carets at the occurrences of a text (ED-2, E11): Add Selection for Next Occurrence, Unselect Occurrence, Select All
//! Occurrences. Without a selection the word at the caret is selected first, and only whole words are its occurrences;
//! an occurrence of a selection is anywhere. The case matters: what is selected is what the person means.
//!
//! The one added last is the primary caret: the window scrolls to it, the next one is looked for after it, and Unselect
//! Occurrence takes it away.

use std::{ops::Range, sync::atomic::AtomicBool};

use rune::Caret;

use crate::editor::{
    find::query::Query,
    language::{word_end, word_start},
};

/// The carets of a field, the primary one first, as Rune gives and takes them.
pub type Carets = Vec<Caret>;

/// The word around a caret, or the one that ends there; empty when there is none.
pub fn word_at(text: &str, caret: usize) -> Range<usize> {
    word_start(text, caret)..word_end(text, caret)
}

fn range_of(caret: &Caret) -> Range<usize> {
    let (start, end) = caret.range();
    start..end
}

/// The selection of the words at the carets that select nothing; whether any of them has a word.
fn select_words(text: &str, carets: &[Caret]) -> Option<Carets> {
    let mut is_any = false;
    let selected = carets.iter().map(|caret| {
        let word = word_at(text, caret.focus);
        if !caret.is_empty() || word.is_empty() {
            return *caret;
        }
        is_any = true;
        Caret::selection(word.start, word.end)
    });
    let selected = selected.collect();
    is_any.then_some(selected)
}

/// What Add Selection for Next Occurrence makes of the carets.
#[derive(Debug, PartialEq, Eq)]
pub enum Added {
    /// The words at the carets are selected: from now on only whole words are occurrences.
    Words(Carets),
    /// One more occurrence, the primary caret now.
    Next(Carets),
    /// Every occurrence is selected, or there is no word at the caret.
    Nothing,
}

/// Add Selection for Next Occurrence: `whole_words` when the selection came from [`Added::Words`].
pub fn add_next(text: &str, carets: &[Caret], whole_words: bool) -> Added {
    let Some(primary) = carets.first() else {
        return Added::Nothing;
    };
    if primary.is_empty() {
        return select_words(text, carets).map_or(Added::Nothing, Added::Words);
    }
    let selected = range_of(primary);
    let query = Query::exact(&text[selected.clone()], whole_words);
    let Ok(Some(matcher)) = query.matcher() else {
        return Added::Nothing;
    };
    // The selections in the order of the text: what is found is compared with the one it may be.
    let mut taken: Vec<Range<usize>> = carets.iter().map(range_of).collect();
    taken.sort_unstable_by_key(|range| range.start);
    let is_free = |range: &Range<usize>| {
        let after = taken.partition_point(|taken| taken.end <= range.start);
        taken.get(after).is_none_or(|next| next.start >= range.end)
    };
    let next = matcher
        .find_in(text, selected.end..text.len())
        .chain(matcher.find_in(text, 0..selected.start))
        .find(is_free);
    let Some(next) = next else {
        return Added::Nothing;
    };
    let mut more = vec![match primary.anchor <= primary.focus {
        true => Caret::selection(next.start, next.end),
        false => Caret::selection(next.end, next.start),
    }];
    more.extend_from_slice(carets);
    Added::Next(more)
}

/// Unselect Occurrence: the caret added last goes, and the one before it in the text is the primary one, from the last one
/// again before the first. The selection of the only caret goes.
pub fn remove_last(carets: &[Caret]) -> Carets {
    let Some((primary, others)) = carets.split_first() else {
        return Vec::new();
    };
    let last = match others.iter().max_by_key(|caret| caret.range()) {
        None => return vec![Caret::caret(primary.focus)],
        Some(last) => last,
    };
    let before = others
        .iter()
        .filter(|caret| caret.range() < primary.range())
        .max_by_key(|caret| caret.range())
        .unwrap_or(last);
    let mut left = vec![*before];
    left.extend(others.iter().filter(|caret| *caret != before));
    left
}

/// Select All Occurrences: every occurrence of the selection of the primary caret, or of the word at it as a whole word.
/// The occurrence at the caret stays the primary one, so the window does not move. `None` when there is nothing to look
/// for.
pub fn all(text: &str, primary: &Caret, whole_words: bool) -> Option<Carets> {
    let (selected, whole_words) = match primary.is_empty() {
        true => (word_at(text, primary.focus), true),
        false => (range_of(primary), whole_words),
    };
    let query = Query::exact(&text[selected.clone()], whole_words);
    let matcher = query.matcher().ok()??;
    // Occurrences do not overlap: they are counted from the selected one both ways, so that it is one of them.
    let around = [0..selected.start, selected.end..text.len()];
    let others = matcher.find_all(text, &around, &AtomicBool::new(false))?;
    let mut carets = vec![Caret::selection(selected.start, selected.end)];
    let others = others.into_iter();
    carets.extend(others.map(|range| Caret::selection(range.start, range.end)));
    Some(carets)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text with its carets marked: `|` a caret, `[…]` a selection, `*` before the primary one.
    fn marked(marked: &str) -> (String, Carets) {
        let (mut text, mut carets, mut open, mut primary) = (String::new(), Vec::new(), None, 0);
        for character in marked.chars() {
            match character {
                '*' => primary = carets.len(),
                '|' => carets.push(Caret::caret(text.len())),
                '[' => open = Some(text.len()),
                ']' => carets.push(Caret::selection(open.take().unwrap(), text.len())),
                other => text.push(other),
            }
        }
        let first = carets.remove(primary);
        carets.insert(0, first);
        (text, carets)
    }

    /// The marks of [`marked`] for carets.
    fn shown(text: &str, carets: &[Caret]) -> String {
        let mut marks: Vec<(usize, &str)> = Vec::new();
        for (index, caret) in carets.iter().enumerate() {
            let (start, end) = caret.range();
            if index == 0 && carets.len() > 1 {
                marks.push((start, "*"));
            }
            match start == end {
                true => marks.push((start, "|")),
                false => marks.extend([(start, "["), (end, "]")]),
            }
        }
        // The end of a selection stands before the start of the next one.
        marks.sort_by_key(|(at, mark)| (*at, *mark != "]"));
        let mut shown = text.to_owned();
        for (at, mark) in marks.iter().rev() {
            shown.insert_str(*at, mark);
        }
        shown
    }

    /// The carets after `steps` presses of ⌃G.
    fn after(start: &str, steps: usize) -> String {
        let (text, mut carets) = marked(start);
        let mut whole_words = false;
        for _ in 0..steps {
            match add_next(&text, &carets, whole_words) {
                Added::Words(words) => (carets, whole_words) = (words, true),
                Added::Next(more) => carets = more,
                Added::Nothing => return format!("nothing: {}", shown(&text, &carets)),
            }
        }
        shown(&text, &carets)
    }

    /// ED-2, E11: the word first, then its next occurrence as a whole word, round the end of the text, until all of them
    /// are selected.
    #[test]
    fn e11_the_next_occurrence_of_a_word_is_a_whole_word() {
        let start = "ab цена ценам це|на $цена цена";
        assert_eq!(after(start, 1), "ab цена ценам [цена] $цена цена");
        assert_eq!(after(start, 2), "ab цена ценам [цена] $цена *[цена]");
        assert_eq!(after(start, 3), "ab *[цена] ценам [цена] $цена [цена]");
        assert_eq!(
            after(start, 4),
            "nothing: ab *[цена] ценам [цена] $цена [цена]"
        );
        assert_eq!(after("a  |  b", 1), "nothing: a  |  b", "no word there");
        // Of several carets each one that selects nothing gets its word.
        assert_eq!(after("*a|b [c]d e|", 1), "*[ab] [c]d [e]");
    }

    /// ED-2, E11: the occurrences of a selection are anywhere, in its case.
    #[test]
    fn e11_the_next_occurrence_of_a_selection_is_anywhere() {
        let start = "[ab] Ab xaby ab";
        assert_eq!(after(start, 1), "[ab] Ab x*[ab]y ab");
        assert_eq!(after(start, 2), "[ab] Ab x[ab]y *[ab]");
        assert_eq!(after(start, 3), "nothing: [ab] Ab x[ab]y *[ab]");
        // One that overlaps a selection is none.
        assert_eq!(after("a[aa]aa", 1), "a[aa]*[aa]");
        assert_eq!(after("a[aa]a", 1), "nothing: a[aa]a");
    }

    /// ED-2, E11: the caret of a new occurrence is at the same end of it.
    #[test]
    fn e11_a_new_occurrence_is_selected_in_the_same_direction() {
        let backwards = [Caret::selection(2, 0)];
        let Added::Next(carets) = add_next("ab ab", &backwards, false) else {
            panic!("there is one more");
        };
        assert_eq!(carets, [Caret::selection(5, 3), Caret::selection(2, 0)]);
    }

    /// ED-2, E11: Unselect Occurrence goes back the way the occurrences came, and ends with the caret alone.
    #[test]
    fn e11_unselect_takes_the_last_occurrence_away() {
        let removed = |start: &str| {
            let (text, carets) = marked(start);
            shown(&text, &remove_last(&carets))
        };
        // The one after the end of the text came last.
        assert_eq!(removed("*[ab] [ab] [ab]"), "ab [ab] *[ab]");
        assert_eq!(removed("ab [ab] *[ab]"), "ab [ab] ab");
        assert_eq!(removed("[ab] [ab] *[ab] [ab]"), "[ab] *[ab] ab [ab]");
        assert_eq!(removed("ab [ab] ab"), "ab ab| ab");
    }

    /// ED-2, E11: every occurrence at once; the one at the caret is the primary one.
    #[test]
    fn e11_select_all_occurrences_keeps_the_one_at_the_caret() {
        let of = |start: &str| {
            let (text, carets) = marked(start);
            all(&text, &carets[0], false).map(|carets| shown(&text, &carets))
        };
        assert_eq!(of("ab a|b xab ab").unwrap(), "[ab] *[ab] xab [ab]");
        assert_eq!(of("ab [ab] xab ab").unwrap(), "[ab] *[ab] x[ab] [ab]");
        assert_eq!(of(" | "), None);
        // Counted from the start of the text the occurrences would be others than the one that is selected.
        assert_eq!(of("a[aa]aa").unwrap(), "a*[aa][aa]");
    }
}
