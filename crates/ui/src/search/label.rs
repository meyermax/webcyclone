//! A row of results: the label with what matched standing out, the detail after it.

use std::ops::Range;

use gpui_kit::{
    App, FontWeight, HighlightStyle, IntoElement, ParentElement as _, SharedString, Styled as _,
    StyledText, component::ActiveTheme as _, div,
};
use webcyclone_core::api::text::Span;

/// The parts of a label as byte ranges, in order and apart. A part outside the label is cut to it, one
/// inside a character grows to the whole of it: the spans come from plugins.
pub(crate) fn byte_ranges(label: &str, spans: &[Span]) -> Vec<Range<usize>> {
    // Where each UTF-16 unit starts, in bytes; the end of the label too.
    let mut starts = Vec::with_capacity(label.len() + 1);
    for (at, character) in label.char_indices() {
        for _ in 0..character.len_utf16() {
            starts.push(at);
        }
    }
    starts.push(label.len());
    let byte = |unit: u32, round_up: bool| -> usize {
        let unit = (unit as usize).min(starts.len() - 1);
        let at = starts[unit];
        // The second unit of a pair starts where the first one does.
        let inside_pair = unit > 0 && starts[unit - 1] == at && unit < starts.len() - 1;
        match round_up && inside_pair {
            true => starts[unit..]
                .iter()
                .copied()
                .find(|&next| next > at)
                .unwrap_or(label.len()),
            false => at,
        }
    };
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut spans: Vec<&Span> = spans.iter().filter(|span| span.start < span.end).collect();
    spans.sort_by_key(|span| span.start);
    for span in spans {
        let range = byte(span.start, false)..byte(span.end, true);
        if range.is_empty() {
            continue;
        }
        match ranges.last_mut() {
            Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
            _ => ranges.push(range),
        }
    }
    ranges
}

/// The label with its matches.
pub(crate) fn highlighted(label: &str, matches: &[Span], cx: &App) -> StyledText {
    let style = HighlightStyle {
        color: Some(cx.theme().blue),
        font_weight: Some(FontWeight::BOLD),
        ..HighlightStyle::default()
    };
    let ranges = byte_ranges(label, matches);
    StyledText::new(SharedString::from(label.to_owned()))
        .with_highlights(ranges.into_iter().map(move |range| (range, style)))
}

/// The label, and the detail in grey after it.
pub(crate) fn row(
    label: &str,
    matches: &[Span],
    detail: Option<&str>,
    cx: &App,
) -> impl IntoElement + use<> {
    let detail = detail.map(|detail| SharedString::from(detail.to_owned()));
    let muted = cx.theme().muted_foreground;
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_none()
                .max_w_3_4()
                .truncate()
                .child(highlighted(label, matches, cx)),
        )
        .children(detail.map(|detail| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(muted)
                .child(detail)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32, end: u32) -> Span {
        Span { start, end }
    }

    fn parts<'a>(label: &'a str, spans: &[Span]) -> Vec<&'a str> {
        let ranges = byte_ranges(label, spans);
        ranges.into_iter().map(|range| &label[range]).collect()
    }

    #[test]
    fn nav6_the_units_of_the_api_are_parts_of_the_label() {
        assert_eq!(parts("main.ts", &[span(0, 4)]), ["main"]);
        assert_eq!(parts("İя.ts", &[span(1, 2)]), ["я"]);
        assert_eq!(parts("👋 user", &[span(3, 7)]), ["user"]);
        assert_eq!(parts("👋 user", &[span(0, 2)]), ["👋"]);
        assert_eq!(parts("a b c", &[span(0, 1), span(4, 5)]), ["a", "c"]);
    }

    /// REL-1: spans of a plugin may be anything.
    #[test]
    fn rel1_spans_that_do_not_fit_the_label_do_no_harm() {
        // Inside a pair: the whole emoji.
        assert_eq!(parts("👋x", &[span(1, 2)]), ["👋"]);
        assert_eq!(parts("x👋", &[span(1, 2)]), ["👋"]);
        assert_eq!(parts("main", &[span(2, 100)]), ["in"]);
        assert_eq!(
            parts("main", &[span(10, 20), span(3, 1), span(2, 2)]),
            [""; 0]
        );
        // Overlapping and out of order: joined.
        assert_eq!(
            parts("abcdef", &[span(3, 5), span(0, 2), span(1, 4)]),
            ["abcde"]
        );
        assert_eq!(parts("", &[span(0, 1)]), [""; 0]);
    }
}
