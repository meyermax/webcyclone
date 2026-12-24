//! The file of a color scheme (U44, docs/decisions/0192). Its name is the name of the scheme.
//!
//! ```toml
//! appearance = "dark"     # the theme it was made over
//!
//! [colors]                # only the ones that differ from the theme
//! keyword = "#cf8e6d"
//!
//! [languages.typescript]  # for this language instead of the ones above
//! keyword = "#ff7ab2"
//! ```

use std::{fmt::Write as _, ops::Range};

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use super::{Colors, LANGUAGES, PARTS, Scheme};

/// What a name cannot have: it is the name of a file on every system.
const NOT_IN_A_NAME: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|', '#'];
const LONGEST_NAME: usize = 80;

/// Whether a scheme can be named so.
pub fn is_a_name(name: &str) -> bool {
    let is_wrong = |it: char| it.is_control() || NOT_IN_A_NAME.contains(&it);
    !name.is_empty()
        && name.trim() == name
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name.chars().count() <= LONGEST_NAME
        && !name.contains(is_wrong)
}

/// `#rrggbb`, or `#rgb`.
pub fn color_of(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|it| it.is_ascii_hexdigit()) {
        return None;
    }
    let color = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        3 => {
            let part = |shift: u32| ((color >> shift) & 0xf) * 0x11;
            Some((part(8) << 16) | (part(4) << 8) | part(0))
        }
        6 => Some(color),
        _ => None,
    }
}

/// The text of the file of a scheme.
pub fn text(scheme: &Scheme) -> String {
    let appearance = if scheme.is_dark { "dark" } else { "light" };
    let mut text = format!(
        "# A color scheme of WebCyclone: the colors that differ from the ones of the theme.\n\
         # Settings | Editor | Color Scheme changes them.\n\
         appearance = \"{appearance}\"\n"
    );
    let mut table = |name: &str, colors: &Colors| {
        if colors.is_empty() {
            return;
        }
        let _ = write!(text, "\n[{name}]\n");
        // In the order of the page.
        for (part, _) in PARTS {
            if let Some(color) = colors.get(part) {
                let _ = writeln!(text, "{part} = \"#{color:06x}\"");
            }
        }
    };
    table("colors", &scheme.colors);
    for (language, _) in LANGUAGES {
        if let Some(colors) = scheme.languages.get(language) {
            table(&format!("languages.{language}"), colors);
        }
    }
    text
}

type Table<'a> = DeTable<'a>;
type Item<'a> = Spanned<DeValue<'a>>;
/// What is wrong with an entry: where, what and what was expected.
type Wrong = (Range<usize>, String, &'static str);

const A_COLOR: &str = "a color as \"#cf8e6d\"";

/// Reads a scheme; `place` is what the errors call the file. An entry with an error is left out, the others stay.
pub fn parse(text: &str, name: &str, place: &str) -> (Scheme, Vec<ApiError>) {
    let mut scheme = Scheme::new(name.to_owned(), true);
    let mut wrong: Vec<Wrong> = Vec::new();
    let (table, syntax_errors) = DeTable::parse_recoverable(text);
    for error in &syntax_errors {
        let at = error.span().unwrap_or(text.len()..text.len());
        let expected = "a TOML document with the tables [colors] and [languages.<name>]";
        wrong.push((at, error.message().to_owned(), expected));
    }
    if syntax_errors.is_empty() {
        for (key, value) in table.get_ref() {
            match key.get_ref().as_ref() {
                "appearance" => match value.get_ref().as_str() {
                    Some("dark") => scheme.is_dark = true,
                    Some("light") => scheme.is_dark = false,
                    _ => wrong.push((
                        value.span(),
                        "`appearance` is another".into(),
                        "\"dark\" or \"light\"",
                    )),
                },
                "colors" => scheme.colors = colors(value, false, &mut wrong),
                "languages" => languages(value, &mut scheme, &mut wrong),
                other => wrong.push((
                    key.span(),
                    format!("`{other}` is not a key of a color scheme"),
                    "appearance, [colors] or [languages.<name>]",
                )),
            }
        }
    }
    let errors = wrong.into_iter().map(|(at, message, expected)| {
        let line = text[..at.start.min(text.len())].matches('\n').count() + 1;
        let fix = "correct the file, or choose the color in Settings | Editor | Color Scheme";
        let place = format!("file {place}, line {line}");
        ErrorCode::SettingsInvalidFile.error(place, message, expected, fix)
    });
    let errors = errors.collect();
    (scheme, errors)
}

fn table_of<'a, 'b>(value: &'b Item<'a>, wrong: &mut Vec<Wrong>) -> Option<&'b Table<'a>> {
    let table = value.get_ref().as_table();
    if table.is_none() {
        wrong.push((value.span(), "it is not a table".into(), "a table"));
    }
    table
}

/// `is_of_a_language`: only of the words, the editor around them is the same for every language.
fn colors(value: &Item<'_>, is_of_a_language: bool, wrong: &mut Vec<Wrong>) -> Colors {
    let mut colors = Colors::new();
    for (key, value) in table_of(value, wrong).into_iter().flatten() {
        let known = PARTS.iter().find(|(part, what)| {
            *part == key.get_ref() && (!is_of_a_language || what.is_of_a_language())
        });
        let color = value.get_ref().as_str().and_then(color_of);
        match (known, color) {
            (Some((part, _)), Some(color)) => {
                colors.insert(part, color);
            }
            (Some((part, _)), None) => {
                let message = format!("`{part}` is not a color");
                wrong.push((value.span(), message, A_COLOR));
            }
            (None, _) => {
                let message = match is_of_a_language {
                    true => format!("`{}` has no color of a language", key.get_ref()),
                    false => format!("`{}` has no color in a scheme", key.get_ref()),
                };
                let expected = "keyword, string, number, comment, function and the like";
                wrong.push((key.span(), message, expected));
            }
        }
    }
    colors
}

fn languages(value: &Item<'_>, scheme: &mut Scheme, wrong: &mut Vec<Wrong>) {
    for (key, value) in table_of(value, wrong).into_iter().flatten() {
        let known = LANGUAGES
            .iter()
            .find(|(language, _)| *language == key.get_ref());
        let Some((language, _)) = known else {
            let message = format!("`{}` has no colors of its own", key.get_ref());
            let expected = "typescript, json, css, html or markdown";
            wrong.push((key.span(), message, expected));
            continue;
        };
        let colors = colors(value, true, wrong);
        if !colors.is_empty() {
            scheme.languages.insert(language, colors);
        }
    }
}
