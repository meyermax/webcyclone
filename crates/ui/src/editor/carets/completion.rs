//! What a chosen completion replaces at the other carets (E42, ED-123): the list is of the main caret, and what goes in
//! there goes in at every one.

use std::ops::Range;

use rune::Caret;

use crate::editor::language::word_end;

/// The parts of the text to replace at the carets but the first one, in their order, when `range` is replaced at the
/// first. What was typed before the main caret is taken where the same stands before another one; elsewhere the text goes
/// in at the caret. When the rest of the word goes with it (Tab), it goes at each caret. A caret so near to the one before
/// it that both would replace the same text is left out.
pub fn elsewhere(text: &str, carets: &[Caret], range: &Range<usize>) -> Vec<Range<usize>> {
    let Some((main, others)) = carets.split_first() else {
        return Vec::new();
    };
    let typed = text.get(range.start..main.focus).unwrap_or_default();
    let takes_the_rest = range.end > main.focus;
    let mut taken = vec![range.clone()];
    let mut places = Vec::new();
    for caret in others {
        let (start, end) = caret.range();
        let start = match text[..start].ends_with(typed) {
            true => start - typed.len(),
            false => start,
        };
        let end = match takes_the_rest {
            true => word_end(text, end),
            false => end,
        };
        let place = start..end;
        let is_free = |other: &Range<usize>| other.end < place.start || place.end < other.start;
        if taken.iter().all(is_free) {
            taken.push(place.clone());
            places.push(place);
        }
    }
    places
}

/// The carets after the parentheses, when each of them is between two with nothing inside.
pub fn after_the_calls(text: &str, carets: &[Caret]) -> Option<Vec<Caret>> {
    let after = carets.iter().map(|caret| {
        let at = caret.focus;
        let is_inside = caret.is_empty() && text.get(at.checked_sub(1)?..at + 1) == Some("()");
        is_inside.then(|| Caret::caret(at + 1))
    });
    after.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with the main caret at `^` and the others at `|`; what is replaced at the others.
    fn replaced(marked: &str, before: usize, rest: usize) -> Vec<String> {
        let (mut text, mut main, mut carets) = (String::new(), 0, Vec::new());
        for sign in marked.chars() {
            match sign {
                '^' => main = text.len(),
                '|' => carets.push(Caret::caret(text.len())),
                _ => text.push(sign),
            }
        }
        carets.insert(0, Caret::caret(main));
        let places = elsewhere(&text, &carets, &(main - before..main + rest));
        let shown = places.into_iter().map(|place| {
            let (start, end) = (place.start, place.end);
            format!("{}[{}]{}", &text[..start], &text[start..end], &text[end..])
        });
        shown.collect()
    }

    /// E42, ED-123: the same beginning is replaced at each caret, before the main one and after it, and nothing where
    /// another text stands.
    #[test]
    fn e42_ed123_the_typed_beginning_is_replaced_at_every_caret() {
        assert_eq!(
            replaced("na|; na^; na|; xy|", 2, 0),
            ["[na]; na; na; xy", "na; na; [na]; xy", "na; na; na; xy[]"]
        );
        assert_eq!(replaced("^a |b", 0, 0), ["a []b"]);
    }

    /// E42: Tab takes the rest of the word at each caret, as at the main one.
    #[test]
    fn e42_the_rest_of_the_word_goes_with_it() {
        assert_eq!(
            replaced("na^me na|mes; na|", 2, 2),
            ["name [names]; na", "name names; [na]"]
        );
        assert_eq!(replaced("na^me na|mes", 2, 0), ["name [na]mes"]);
    }

    /// E42: one text is replaced once, and two places never touch.
    #[test]
    fn e42_two_carets_in_one_word_replace_it_once() {
        let nothing = Vec::<String>::new();
        assert_eq!(replaced("na^m|e", 2, 2), nothing);
        assert_eq!(replaced("na^na|", 2, 0), nothing);
        assert_eq!(replaced("na|na^", 2, 0), nothing);
        assert_eq!(replaced("na^m na|m|e", 2, 1), ["nam [name]"]);
        assert_eq!(elsewhere("ab", &[], &(0..1)), Vec::<Range<usize>>::new());
    }

    #[test]
    fn e42_the_carets_leave_the_calls_together() {
        let at = |places: &[usize]| {
            places
                .iter()
                .map(|at| Caret::caret(*at))
                .collect::<Vec<_>>()
        };
        let after = |text: &str, places: &[usize]| {
            let carets = after_the_calls(text, &at(places))?;
            Some(carets.iter().map(|caret| caret.focus).collect::<Vec<_>>())
        };
        assert_eq!(after("a()\nb()", &[6, 2]), Some(vec![7, 3]));
        assert_eq!(
            after("a()\nb(1)", &[6, 2]),
            None,
            "something is typed in one"
        );
        assert_eq!(
            after("a()\nb()", &[2, 0]),
            None,
            "one is at the start of the text"
        );
        let selected = [Caret::selection(1, 2)];
        assert!(after_the_calls("a()", &selected).is_none());
    }
}
