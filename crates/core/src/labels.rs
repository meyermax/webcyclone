//! Labels of plugins that are too long to draw (AR-4): a line of a file may have megabytes.

use crate::api::{positions, text::Span};

/// How much of a label is shown, in UTF-16 code units (`search.search-result`, `tool-windows.tree-node`).
const MAX_LENGTH: u32 = 500;

/// How much of it stands before the first match when the beginning is left out.
const BEFORE_THE_MATCH: u32 = 80;

const CUT: &str = "…";

/// Cuts a label around its first match. The matches in the rest stay where they are.
pub(crate) fn bound(label: &mut String, matches: &mut Vec<Span>) {
    // No text has more units than bytes, so this is enough for almost every label.
    if label.len() <= MAX_LENGTH as usize {
        return;
    }
    let length = positions::utf16_len(label);
    if length <= MAX_LENGTH {
        return;
    }
    let first = matches.first().map_or(0, |span| span.start);
    let wanted = match first < MAX_LENGTH - BEFORE_THE_MATCH {
        true => 0,
        false => (first - BEFORE_THE_MATCH).min(length - MAX_LENGTH),
    };
    let mut unit = 0;
    let (mut start, mut end) = (None, None);
    for (offset, character) in label.char_indices() {
        if start.is_none() && unit >= wanted {
            start = Some((offset, unit));
        }
        let next = unit + character.len_utf16() as u32;
        if let Some((_, first_unit)) = start
            && next - first_unit > MAX_LENGTH
        {
            end = Some((offset, unit));
            break;
        }
        unit = next;
    }
    let (start, first_unit) = start.unwrap_or((label.len(), unit));
    let (end, last_unit) = end.unwrap_or((label.len(), unit));
    let before = if start > 0 { CUT } else { "" };
    let after = if end < label.len() { CUT } else { "" };
    let shift = positions::utf16_len(before);
    matches.retain_mut(|span| {
        let inside = span.start.max(first_unit)..span.end.min(last_unit);
        if inside.is_empty() {
            return false;
        }
        span.start = inside.start - first_unit + shift;
        span.end = inside.end - first_unit + shift;
        true
    });
    *label = format!("{before}{}{after}", &label[start..end]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounded(label: &str, matches: &[(u32, u32)]) -> (String, Vec<(u32, u32)>) {
        let mut label = label.to_owned();
        let spans = matches.iter().map(|&(start, end)| Span { start, end });
        let mut spans = spans.collect();
        bound(&mut label, &mut spans);
        let spans = spans.into_iter().map(|span| (span.start, span.end));
        (label, spans.collect())
    }

    /// What the matches of a label are.
    fn matched(label: &str, matches: &[(u32, u32)]) -> Vec<String> {
        let units: Vec<_> = label.encode_utf16().collect();
        let matched = matches
            .iter()
            .map(|&(start, end)| String::from_utf16(&units[start as usize..end as usize]).unwrap());
        matched.collect()
    }

    #[test]
    fn ar4_a_short_label_stays_as_it_is() {
        for label in ["", "main.ts", &"й".repeat(500), &"👋".repeat(250)] {
            let matches = [(0, 1)];
            assert_eq!(bounded(label, &matches), (label.to_owned(), matches.into()));
        }
        // Long only in bytes.
        let label = "й".repeat(450);
        let matches = [(440, 441)];
        assert_eq!(bounded(&label, &matches), (label, matches.into()));
    }

    #[test]
    fn ar4_a_long_label_is_cut_around_its_first_match() {
        let units = positions::utf16_len;
        for filler in ["a", "й", "👋"] {
            let before = filler.repeat(3_000);
            let label = format!(
                "{before}НАЙДЕНО{}ещё{}",
                "x".repeat(20),
                filler.repeat(3_000)
            );
            let at = units(&before);
            let matches = [(at, at + 7), (at + 27, at + 30), (at + 2_000, at + 2_002)];
            let (cut, found) = bounded(&label, &matches);
            assert!(units(&cut) <= MAX_LENGTH + 2, "{}", units(&cut));
            assert!(cut.starts_with('…') && cut.ends_with('…'), "{cut}");
            assert_eq!(matched(&cut, &found), ["НАЙДЕНО", "ещё"], "{filler}");
        }
    }

    #[test]
    fn ar4_the_beginning_stays_while_the_match_is_near() {
        let label = format!("start{}", "x".repeat(1_000));
        let (cut, found) = bounded(&label, &[(2, 5), (499, 505), (900, 901)]);
        assert!(cut.starts_with("startx") && cut.ends_with('…'));
        assert_eq!(found, [(2, 5), (499, 500)], "a match is cut with the label");
        let (cut, found) = bounded(&label, &[]);
        assert_eq!(cut.chars().count(), 501);
        assert!(found.is_empty());
    }

    #[test]
    fn rel1_matches_that_are_not_in_the_label_do_no_harm() {
        let label = "👋".repeat(1_000);
        for matches in [
            [(5_000, 5_001)],
            [(7, 3)],
            [(u32::MAX - 1, u32::MAX)],
            [(1_999, 2_000)],
        ] {
            let (cut, found) = bounded(&label, &matches);
            let length = positions::utf16_len(&cut);
            assert!(length <= MAX_LENGTH + 2, "{matches:?}");
            let is_inside = |&(start, end): &(u32, u32)| start < end && end <= length;
            assert!(found.iter().all(is_inside), "{matches:?} as {found:?}");
        }
    }
}
