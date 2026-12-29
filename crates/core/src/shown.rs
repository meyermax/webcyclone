//! What the core shows in its own questions and captions from the words of a third-party plugin — its name, the
//! programs and the places it asks for, the arguments of its program, what it says it is doing — reads as it is
//! (PL-15, docs/decisions/0084, 0087): one line of printable characters. Printable is a rule of what is allowed, not a
//! list of what is not: letters, marks after them, digits, punctuation and symbols, and the ordinary space; not a
//! line break, a control or format character, another space, a character of private use or one that is not assigned,
//! nor one that is not seen — the default-ignorable characters of Unicode (U+034F, the variation selectors, the tags
//! U+E0000…, the fillers of Hangul) and the blank of Braille U+2800.

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory as _};

/// How many characters of one text of a third-party plugin the program shows at most, with its arguments in it: a
/// notification, a question, a tooltip, a title. Drawing megabytes would hold the window (docs/decisions/0216).
pub const SHOWN_TEXT: usize = 2_000;

/// How many arguments of a message of a third-party plugin the program keeps.
pub(crate) const SHOWN_ARGUMENTS: usize = 50;

/// How long a title that a third-party plugin contributes may be — of a command, a window, a button —, in characters.
pub const SHOWN_TITLE: usize = 200;

/// `text` with at most `most` characters: the rest is left out, an ellipsis says so.
pub fn cut(text: &mut String, most: usize) {
    // No text has more characters than bytes, so this is enough for almost every one.
    if text.len() <= most {
        return;
    }
    if let Some((end, _)) = text.char_indices().nth(most) {
        text.truncate(end);
        text.push('…');
        // The text may have been megabytes.
        text.shrink_to_fit();
    }
}

/// Why `title` cannot be a title of a third-party plugin, or `None` when it can: one line of at most [`SHOWN_TITLE`]
/// characters without control characters and marks of direction, which would turn what stands beside it.
pub(crate) fn title_problem(title: &str) -> Option<String> {
    let turns = |c: char| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    if let Some(bad) = title.chars().find(|c| c.is_control() || turns(*c)) {
        return Some(format!(
            "it has U+{:04X}: a line break, a control character or a mark of direction",
            u32::from(bad)
        ));
    }
    let length = title.chars().count();
    (length > SHOWN_TITLE).then(|| format!("it has {length} characters"))
}

/// Whether a file is named `name`, which is written in lower case: as the disk of a Mac compares names, without the case
/// and without the characters that are not seen (docs/decisions/0216).
pub fn is_named(file: &std::ffi::OsStr, name: &str) -> bool {
    let file = file.to_string_lossy();
    let mut letters = file.chars().filter(|c| !is_not_seen(*c));
    name.chars().all(|wanted| {
        letters
            .next()
            .is_some_and(|c| c.eq_ignore_ascii_case(&wanted))
    }) && letters.next().is_none()
}

/// Why `text` cannot be shown as it is, or `None` when it can.
pub fn shown_text_problem(text: &str) -> Option<String> {
    let mut characters = text.chars();
    if let Some(first) = characters.next()
        && first.general_category_group() == GeneralCategoryGroup::Mark
    {
        return Some(format!(
            "it starts with U+{:04X}, a mark that joins the character before it",
            u32::from(first)
        ));
    }
    let unseen = text.chars().find(|c| !is_printable(*c))?;
    Some(format!(
        "it has U+{:04X}: a line break, a control or format character, a space other than the ordinary one or a \
         character that is not seen",
        u32::from(unseen)
    ))
}

/// Whether the core may show `text` in its questions as it is: [`shown_text_problem`] says nothing.
pub fn is_shown_text(text: &str) -> bool {
    shown_text_problem(text).is_none()
}

/// `text` as one line that can be shown: every character that is not printable becomes U+FFFD, and the line is cut at
/// `most` characters with an ellipsis. For what a plugin says while it runs, which is not checked before.
pub fn shown_line(text: &str, most: usize) -> String {
    let mut shown: String = text
        .chars()
        .map(|c| if is_printable(c) { c } else { '\u{FFFD}' })
        .take(most)
        .collect();
    if text.chars().count() > most {
        shown.push('…');
    }
    shown
}

/// A letter, a mark, a digit, punctuation or a symbol that is seen, or the ordinary space.
fn is_printable(c: char) -> bool {
    if c == ' ' {
        return true;
    }
    if is_not_seen(c) {
        return false;
    }
    matches!(
        c.general_category_group(),
        GeneralCategoryGroup::Letter
            | GeneralCategoryGroup::Mark
            | GeneralCategoryGroup::Number
            | GeneralCategoryGroup::Punctuation
            | GeneralCategoryGroup::Symbol
    )
}

/// `Default_Ignorable_Code_Point` of Unicode (`DerivedCoreProperties.txt`): drawn as nothing wherever they are; and
/// the blank of Braille, a symbol drawn as a space.
fn is_not_seen(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review C, finding C-10 (PL-15, docs/decisions/0087): printable characters and the ordinary space are shown;
    /// what changes how a text reads is not, whichever list it is in — the ones review A named and the ones it did
    /// not (U+034F, a tag, the blank of Braille, a variation selector, a space other than the ordinary one).
    #[test]
    fn pl15_only_printable_characters_and_the_ordinary_space_are_shown() {
        for shown in [
            "ESLint for Vue — 3.0 (beta)",
            "Prettier: «format» on save",
            "Проверка орфографии",
            "日本語の補完",
            "हिन्दी",
            "café",
            "C++ & C# tools ✓",
            "node_modules/.bin/eslint",
            "--config=.eslintrc.json",
        ] {
            assert_eq!(shown_text_problem(shown), None, "{shown}");
        }
        for unseen in [
            "line\nbreak",
            "tab\there",
            "prettier\u{202E}exe.gnp",
            "Web\u{200B}Cyclone",
            "Web\u{034F}Cyclone",
            "Web\u{E0041}Cyclone",
            "blank\u{2800}space",
            "Web\u{FE0F}Cyclone",
            "Web\u{3164}Cyclone",
            "non\u{00A0}breaking",
            "ideographic\u{3000}space",
            "private\u{E000}use",
            "line\u{2028}separator",
            "soft\u{00AD}hyphen",
            "\u{0301}mark first",
            "unassigned\u{0378}",
        ] {
            assert!(
                shown_text_problem(unseen).is_some(),
                "{}",
                unseen.escape_unicode()
            );
        }
        assert_eq!(shown_line("a\nb\u{202E}c", 10), "a\u{FFFD}b\u{FFFD}c");
        assert_eq!(shown_line("abcdef", 3), "abc…");
    }

    /// PL-16, AR-4: a text of any length is cut to what is shown, whole characters of it; a short one stays.
    #[test]
    fn s7_pl16_a_text_is_cut_to_what_is_shown() {
        for (text, most, shown) in [
            ("abc", 3, "abc"),
            ("abcd", 3, "abc…"),
            ("жжж", 3, "жжж"),
            ("жжжж", 3, "жжж…"),
            ("", 0, ""),
        ] {
            let mut cut_text = text.to_owned();
            cut(&mut cut_text, most);
            assert_eq!(cut_text, shown, "{text}");
        }
        let mut long = "x".repeat(4 << 20);
        cut(&mut long, SHOWN_TEXT);
        assert_eq!(long.chars().count(), SHOWN_TEXT + 1);
        assert!(long.capacity() < 1 << 16, "the megabytes are given back");
    }

    /// PL-15: a title is one line that turns nothing around it.
    #[test]
    fn s7_pl15_a_title_is_one_line() {
        for fine in ["Show Todos", "Показать ⚠\u{FE0F}", "a: b (c) → d", ""] {
            assert_eq!(title_problem(fine), None, "{fine}");
        }
        let longest = "x".repeat(SHOWN_TITLE);
        assert_eq!(title_problem(&longest), None);
        for (bad, why) in [
            ("two\nlines", "U+000A"),
            ("tab\t", "U+0009"),
            ("a\u{202E}b", "U+202E"),
            ("a\u{2066}b", "U+2066"),
        ] {
            let problem = title_problem(bad).unwrap_or_default();
            assert!(problem.contains(why), "{bad:?}: {problem}");
        }
        let longer = "x".repeat(SHOWN_TITLE + 1);
        assert!(title_problem(&longer).is_some_and(|it| it.contains("201")));
    }

    /// AG-5, SEC-1: a name is compared as the disk compares it.
    #[test]
    fn s7_sec1_a_file_is_named_as_the_disk_reads_it() {
        use std::ffi::OsStr;
        for same in [".git", ".GIT", ".Git", ".g\u{200C}it", ".git\u{FEFF}"] {
            assert!(is_named(OsStr::new(same), ".git"), "{same:?}");
        }
        for other in [".gitignore", ".gi", "git", ".github", "", "..git"] {
            assert!(!is_named(OsStr::new(other), ".git"), "{other:?}");
        }
    }
}
