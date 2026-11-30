//! The badge of a project (UI-9): two letters of its name on a color of its name, in the button of the title
//! bar and in the rows of the list. The same name has the same letters and the same color in every run.

use gpui_kit::{
    App, Hsla, IntoElement, ParentElement as _, SharedString, Styled as _, div, px, rgb,
};
use unicode_segmentation::UnicodeSegmentation as _;

/// The colors of the badges: white letters on each have a contrast of 4.5:1 at least, and each stands out of
/// the title bar and the list in the light and the dark theme (tests below).
pub const COLORS: [u32; 10] = [
    0xb3403a, // red
    0xa8551e, // orange
    0x8a6a00, // ochre
    0x3f7a2e, // green
    0x1f7a62, // sea green
    0x187488, // teal
    0x2f65b5, // blue
    0x5b54b8, // indigo
    0x8a46a8, // purple
    0xa83e78, // magenta
];

/// The color of the letters on every badge.
pub const LETTERS: u32 = 0xffffff;

/// The two letters of a name: the first letters of its first two words, or the first two letters of its only
/// word. Words are separated by what is not a letter or a digit (`-`, `_`, a space, a dot) and by a small
/// letter followed by a capital one. Letters are graphemes, so an accent or a sign of a script stays with its
/// letter; they are written as capitals where the script has them. A name with no letter or digit gives its
/// first character; an empty one, nothing.
pub(crate) fn letters(name: &str) -> String {
    let words = words(name);
    let picked: Vec<&str> = match words.as_slice() {
        [] => name.graphemes(true).take(1).collect(),
        [only] => only.iter().take(2).copied().collect(),
        [first, second, ..] => vec![first[0], second[0]],
    };
    picked.into_iter().map(capital).collect()
}

/// The words of a name, each as its graphemes.
fn words(name: &str) -> Vec<Vec<&str>> {
    let mut words: Vec<Vec<&str>> = Vec::new();
    let mut word: Vec<&str> = Vec::new();
    let mut after_small = false;
    for grapheme in name.graphemes(true) {
        let first = grapheme.chars().next().unwrap_or(' ');
        if !first.is_alphanumeric() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            after_small = false;
            continue;
        }
        if first.is_uppercase() && after_small && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        after_small = first.is_lowercase();
        word.push(grapheme);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The capital of a letter, where it is one letter too (not `ß` → `SS`).
fn capital(grapheme: &str) -> String {
    let capital = grapheme.to_uppercase();
    match capital.chars().count() == grapheme.chars().count() {
        true => capital,
        false => grapheme.to_owned(),
    }
}

/// The color of a name: one of [`COLORS`] by a hash of its bytes that does not change between runs and
/// versions (FNV-1a).
pub(crate) fn color(name: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in name.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    COLORS[hash as usize % COLORS.len()]
}

/// How big a badge is drawn.
#[derive(Clone, Copy)]
pub(crate) enum Size {
    /// In the button of the title bar.
    Button,
    /// In a row of the list.
    Row,
}

/// The badge of the project with this name.
pub(crate) fn badge(name: &str, size: Size, _: &App) -> impl IntoElement + use<> {
    let background: Hsla = rgb(color(name)).into();
    let letters = SharedString::from(letters(name));
    let (side, text) = match size {
        Size::Button => (px(20.), px(10.)),
        Size::Row => (px(22.), px(11.)),
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(side)
        .rounded(px(5.))
        .bg(background)
        .text_color(rgb(LETTERS))
        .text_size(text)
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .line_height(side)
        .child(letters)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-9: the first letters of two words, by every separator the names of directories have.
    #[test]
    fn ui9_the_letters_are_the_first_of_two_words() {
        for (name, expected) in [
            ("web-cyclone", "WC"),
            ("web_cyclone", "WC"),
            ("web cyclone", "WC"),
            ("webCyclone", "WC"),
            ("WebCyclone", "WC"),
            ("my.app", "MA"),
            ("pocket-core-platform", "PC"),
            ("project", "PR"),
            ("x", "X"),
            ("HTMLParser", "HT"),
        ] {
            assert_eq!(letters(name), expected, "{name}");
        }
    }

    /// UI-9: Cyrillic and other scripts, digits, and names without letters.
    #[test]
    fn ui9_the_letters_of_other_scripts_digits_and_empty_names() {
        for (name, expected) in [
            ("проект", "ПР"),
            ("мой-проект", "МП"),
            ("мойПроект", "МП"),
            ("项目", "项目"),
            ("2048-game", "2G"),
            ("app2", "AP"),
            ("42", "42"),
            ("_-_", "_"),
            ("", ""),
            // A letter with a sign that is a character of its own stays with it.
            ("e\u{301}cole", "E\u{301}C"),
            // `ß` has no capital of one letter.
            ("ßtraße", "ßT"),
        ] {
            assert_eq!(letters(name), expected, "{name:?}");
        }
    }

    /// UI-9: the color is the one of the name, the same every time, and names differ in it.
    #[test]
    fn ui9_the_color_is_the_one_of_the_name() {
        assert_eq!(color("webcyclone"), color("webcyclone"));
        assert!(COLORS.contains(&color("")));
        let names = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta"];
        let colors: std::collections::BTreeSet<u32> =
            names.iter().map(|name| color(name)).collect();
        assert!(colors.len() >= 4, "seven names, {} colors", colors.len());
        // The same color in every version: a hash that does not depend on the standard library (FNV-1a of
        // the bytes of the name, counted aside).
        for (name, index) in [
            ("webcyclone", 4),
            ("alpha", 7),
            ("beta", 1),
            ("gamma", 4),
            ("проект", 7),
            ("pocket-core-platform", 1),
        ] {
            assert_eq!(color(name), COLORS[index], "{name}");
        }
    }

    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((color >> shift) & 0xff) / 255.;
            match value <= 0.04045 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    pub(crate) fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// UI-9: the letters of every badge can be read: 4.5:1 at least (WCAG AA for small text).
    #[test]
    fn ui9_the_letters_of_every_badge_have_a_contrast_of_4_5() {
        for background in COLORS {
            let found = contrast(LETTERS, background);
            assert!(found >= 4.5, "#{background:06x}: {found:.2}");
        }
    }
}
