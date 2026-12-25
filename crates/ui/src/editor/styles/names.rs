//! The names of style sheets (L21, LG-054): custom properties (`--a`), the variables, mixins, functions and placeholders of
//! SCSS — where they are declared and where they are used.

use std::ops::Range;

use super::sheet::{Sheet, is_of_a_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// `--a`, used as `var(--a)`.
    Custom,
    /// `$a`.
    Variable,
    Mixin,
    Function,
    /// `%a`, used by `@extend`.
    Placeholder,
}

/// A name where it is declared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub kind: Kind,
    /// With its `--`, `$` or `%`.
    pub name: String,
    pub range: Range<usize>,
    /// The value of a variable, the parameters of a mixin and of a function.
    pub value: String,
}

/// SCSS takes `_` and `-` for one sign.
pub fn is_same(one: &str, other: &str) -> bool {
    let sign = |byte: u8| if byte == b'_' { b'-' } else { byte };
    one.len() == other.len() && one.bytes().map(sign).eq(other.bytes().map(sign))
}

/// The end of the name that begins at `from`.
fn end_of(text: &str, from: usize) -> usize {
    let rest = &text[from..];
    from + rest
        .find(|sign: char| !is_of_a_name(sign))
        .unwrap_or(rest.len())
}

/// The names a sheet declares, in the order of the text.
pub fn declared(text: &str, sheet: &Sheet) -> Vec<Named> {
    let variables = sheet.declarations.iter().filter_map(|declaration| {
        let name = &text[declaration.name.clone()];
        let kind = match name.as_bytes() {
            [b'-', b'-', _, ..] => Kind::Custom,
            [b'$', _, ..] => Kind::Variable,
            _ => return None,
        };
        let value = &text[declaration.value.clone()];
        Some(Named {
            kind,
            name: name.to_owned(),
            range: declaration.name.clone(),
            value: value.split_whitespace().collect::<Vec<_>>().join(" "),
        })
    });
    let rules = sheet.blocks.iter().filter_map(|block| {
        let head = &text[block.head.clone()];
        let (kind, skipped) = [
            (Kind::Mixin, "@mixin "),
            (Kind::Function, "@function "),
            (Kind::Custom, "@property "),
            (Kind::Placeholder, "%"),
        ]
        .into_iter()
        .find_map(|(kind, begins)| {
            let rest = head.strip_prefix(begins)?;
            let is_a_sign = kind == Kind::Placeholder;
            let blanks = rest.len() - rest.trim_start().len();
            Some((kind, if is_a_sign { 0 } else { begins.len() + blanks }))
        })?;
        let start = block.head.start + skipped;
        let end = end_of(text, start + usize::from(kind == Kind::Placeholder));
        let is_named = end > start + usize::from(kind == Kind::Placeholder);
        is_named.then(|| Named {
            kind,
            name: text[start..end].to_owned(),
            range: start..end,
            value: text[end..block.head.end].trim().to_owned(),
        })
    });
    let mut all: Vec<Named> = variables.chain(rules).collect();
    all.sort_by_key(|named| named.range.start);
    all
}

/// The name of something at a place, as it is used or declared there.
pub fn at(text: &str, sheet: &Sheet, at: usize) -> Option<(Kind, Range<usize>)> {
    let start = text[..at].rfind(|sign: char| !is_of_a_name(sign));
    let start = start.map_or(0, |found| {
        found + text[found..].chars().next().map_or(1, char::len_utf8)
    });
    let end = end_of(text, at);
    // The pointer may be on the sign itself.
    let is_on_the_sign = start == at && text[at..].starts_with(['$', '%']);
    let (start, end) = match is_on_the_sign {
        true => (at + 1, end_of(text, at + 1)),
        false => (start, end),
    };
    if start == end || sheet.is_apart(start) {
        return None;
    }
    let before = &text[..start];
    if text[start..end].starts_with("--") {
        return Some((Kind::Custom, start..end));
    }
    if before.ends_with('$') {
        return Some((Kind::Variable, start - 1..end));
    }
    let statement = before.rfind(['{', '}', ';']).map_or(0, |found| found + 1);
    let statement = &before[statement..];
    if before.ends_with('%') {
        // `50%` is a number.
        let is_a_name = statement.contains("@extend") || statement.trim_start() == "%";
        return is_a_name.then(|| (Kind::Placeholder, start - 1..end));
    }
    let words = statement.trim_start();
    let is_first = |rule: &str| {
        let rest = words.strip_prefix(rule);
        // With the name of the module it comes from: `@include a.b`.
        rest.is_some_and(|rest| rest.starts_with(' ') && !rest.trim_start().contains([' ', '(']))
    };
    if is_first("@include") || is_first("@mixin") {
        return Some((Kind::Mixin, start..end));
    }
    if is_first("@function") || text[end..].starts_with('(') {
        return Some((Kind::Function, start..end));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::sheet::read;
    use super::*;

    const SHEET: &str = "\
$gap: 4px;
@function twice($a) { @return $a * 2; }
@mixin big($size, $b: 1) { width: $size; }
%card { color: red; }
:root {
  --main:  red;
}
.a {
  @extend %card;
  @include big($gap);
  color: var(--main);
  width: twice($gap) + 50%;
}
";

    /// L21, LG-054: what a sheet declares, with its values and parameters.
    #[test]
    fn l21_lg054_the_names_a_sheet_declares() {
        let named = declared(SHEET, &read(SHEET, true));
        let shown: Vec<String> = named
            .iter()
            .map(|it| format!("{:?} {} {}", it.kind, it.name, it.value))
            .collect();
        assert_eq!(
            shown,
            [
                "Variable $gap 4px",
                "Function twice ($a)",
                "Mixin big ($size, $b: 1)",
                "Placeholder %card ",
                "Custom --main red",
            ]
        );
        for named in &named {
            assert_eq!(&SHEET[named.range.clone()], named.name);
        }
    }

    /// L21, LG-054: the name at a place, wherever in it the pointer is.
    #[test]
    fn l21_lg054_the_name_at_a_place() {
        let sheet = read(SHEET, true);
        let name = |before: &str, after: &str| {
            let place = SHEET.find(&format!("{before}{after}")).unwrap() + before.len();
            let (kind, range) = at(SHEET, &sheet, place)?;
            Some((kind, &SHEET[range]))
        };
        assert_eq!(name("var(--", "main"), Some((Kind::Custom, "--main")));
        assert_eq!(name("var(--main", ")"), Some((Kind::Custom, "--main")));
        assert_eq!(name("big($", "gap"), Some((Kind::Variable, "$gap")));
        assert_eq!(name("big(", "$gap"), Some((Kind::Variable, "$gap")));
        assert_eq!(name("@include b", "ig("), Some((Kind::Mixin, "big")));
        assert_eq!(
            name("@extend %c", "ard"),
            Some((Kind::Placeholder, "%card"))
        );
        assert_eq!(name("width: tw", "ice("), Some((Kind::Function, "twice")));
        assert_eq!(name("  col", "or: var"), None);
        assert_eq!(name("+ 5", "0%"), None);
        assert!(is_same("$a_b", "$a-b") && !is_same("$a", "$b"));
    }
}
