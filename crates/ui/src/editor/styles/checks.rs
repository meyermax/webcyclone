//! What is wrong in a style sheet (L21, LG-054): signs that are missing, a property nobody knows, one that is written over in
//! the same block, a unit after zero.

use std::{collections::HashMap, ops::Range};

use super::{
    sheet::{Block, Declaration, Sheet, Wrong, is_of_a_name},
    table,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Signs(Wrong),
    /// With the property that was meant, if one is near.
    Unknown(Option<&'static str>),
    /// The same property comes later in the block.
    Overwritten,
    /// `px` of `0px`.
    Unit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub range: Range<usize>,
    pub kind: Kind,
}

/// The properties of the modules of CSS, which no browser sees.
const OF_MODULES: [&str; 2] = ["composes", "compose-with"];
/// The units of a length: a zero of them is a zero.
const LENGTHS: [&str; 28] = [
    "px", "em", "rem", "ex", "rex", "ch", "rch", "cap", "ic", "lh", "rlh", "vw", "vh", "vmin",
    "vmax", "vb", "vi", "svw", "svh", "lvw", "lvh", "dvw", "dvh", "cm", "mm", "in", "pt", "pc",
];

/// Everything in the order of the text.
pub fn check(text: &str, sheet: &Sheet) -> Vec<Found> {
    let signs = sheet.wrong.iter().map(|(range, wrong)| Found {
        range: range.clone(),
        kind: Kind::Signs(*wrong),
    });
    let mut found: Vec<Found> = signs.collect();
    found.extend(unknown(text, sheet));
    found.extend(overwritten(text, sheet));
    for declaration in &sheet.declarations {
        units(text, declaration, &mut found);
    }
    found.sort_by_key(|found| (found.range.start, found.range.end));
    found
}

/// Whether the words before `:` in a block are the properties of an element.
fn has_properties(text: &str, block: &Block) -> bool {
    let head = &text[block.head.clone()];
    // The names in `:export` of a module are its own, the ones in `margin: { … }` are parts of a property.
    let is_apart =
        head.starts_with(":export") || head.starts_with(":import") || head.ends_with(':');
    !is_apart && table::has_properties(head)
}

fn unknown<'a>(text: &'a str, sheet: &'a Sheet) -> impl Iterator<Item = Found> + 'a {
    sheet.declarations.iter().filter_map(|declaration| {
        let block = &sheet.blocks[declaration.block?];
        let name = &text[declaration.name.clone()];
        let is_plain = name.starts_with(|sign: char| sign.is_ascii_alphabetic())
            && name.chars().all(is_of_a_name);
        let is_known = table::is_known(name) || OF_MODULES.contains(&name);
        let is_wrong = is_plain && !is_known && has_properties(text, block);
        is_wrong.then(|| Found {
            range: declaration.name.clone(),
            kind: Kind::Unknown(table::nearest(name)),
        })
    })
}

fn overwritten(text: &str, sheet: &Sheet) -> Vec<Found> {
    let mut found = Vec::new();
    let is_important = |declaration: &Declaration| {
        let value = &text[declaration.value.clone()];
        value.trim_end().to_ascii_lowercase().ends_with("important")
    };
    // From the end: what comes later in the block of each name, and how many declarations the block has had since.
    let mut later: HashMap<(usize, String), (usize, &Declaration)> = HashMap::new();
    let mut counts = vec![0_usize; sheet.blocks.len()];
    for declaration in sheet.declarations.iter().rev() {
        let Some(block) = declaration.block else {
            continue;
        };
        let count = counts[block];
        counts[block] += 1;
        let name = text[declaration.name.clone()].to_ascii_lowercase();
        // A variable of SCSS changes on its way.
        if name.starts_with('$') || name.contains('#') {
            continue;
        }
        let Some((at, other)) = later.insert((block, name), (count, declaration)) else {
            continue;
        };
        let is_as_strong = is_important(declaration) == is_important(other);
        let is_the_same = text[declaration.value.clone()] == text[other.value.clone()];
        // Two lines beside each other are a value for an old browser and one for a new.
        if is_as_strong && (at + 1 < count || is_the_same) {
            found.push(Found {
                range: declaration.name.start..declaration.value.end,
                kind: Kind::Overwritten,
            });
        }
    }
    found
}

/// The units after a zero, but where a unit is needed: in a calculation, and in a value that is used elsewhere.
fn units(text: &str, declaration: &Declaration, found: &mut Vec<Found>) {
    let name = &text[declaration.name.clone()];
    if name.starts_with(['-', '$']) || name.starts_with("flex") || declaration.block.is_none() {
        return;
    }
    let value = &text[declaration.value.clone()];
    let mut before = ' ';
    let mut calculations: Vec<bool> = Vec::new();
    let mut word = 0;
    let mut quote = None;
    for (at, sign) in value.char_indices() {
        if quote.is_some() {
            quote = quote.filter(|open| *open != sign);
            before = sign;
            continue;
        }
        match sign {
            '"' | '\'' => quote = Some(sign),
            '(' => {
                let function = value[word..at].to_ascii_lowercase();
                let is_plain = function.is_empty() || PLAIN.contains(&function.as_str());
                calculations.push(!is_plain);
            }
            ')' => {
                calculations.pop();
            }
            '0' if !is_of_a_number(before) && !calculations.contains(&true) => {
                let rest = &value[at + 1..];
                let length = rest.find(|sign: char| !sign.is_alphanumeric() && sign != '.');
                let unit = &rest[..length.unwrap_or(rest.len())];
                let is_a_length = LENGTHS.iter().any(|it| it.eq_ignore_ascii_case(unit));
                if is_a_length {
                    let start = declaration.value.start + at + 1;
                    found.push(Found {
                        range: start..start + unit.len(),
                        kind: Kind::Unit,
                    });
                }
            }
            _ => {}
        }
        if !is_of_a_name(sign) {
            word = at + sign.len_utf8();
        }
        before = sign;
    }
}

/// The functions where a zero is a zero as anywhere else.
const PLAIN: [&str; 12] = [
    "translate",
    "translatex",
    "translatey",
    "translate3d",
    "inset",
    "circle",
    "ellipse",
    "polygon",
    "blur",
    "drop-shadow",
    "linear-gradient",
    "radial-gradient",
];

fn is_of_a_number(sign: char) -> bool {
    is_of_a_name(sign) || matches!(sign, '.' | '#' | '$')
}

#[cfg(test)]
mod tests {
    use super::super::sheet::read;
    use super::*;

    fn found(text: &str) -> Vec<(&str, Kind)> {
        let found = check(text, &read(text, true)).into_iter();
        found
            .map(|found| (&text[found.range], found.kind))
            .collect()
    }

    /// L21, LG-054: a property nobody knows, with the one that was meant; not the ones of a browser, of a variable, of a
    /// rule with words of its own.
    #[test]
    fn l21_lg054_a_property_that_is_not_known() {
        assert_eq!(
            found("a { colr: red; }"),
            [("colr", Kind::Unknown(Some("color")))]
        );
        assert_eq!(
            found("a { b { something: 1 } }"),
            [("something", Kind::Unknown(None))]
        );
        for text in [
            "a { color: red; -webkit-box-reflect: below; --mine: 1; $a: 2; #{$b}: 3; b#{$c}: 4; }",
            "@font-face { ascent-override: 1; }",
            "@property --a { syntax: '*'; inherits: false; }",
            ":export { mainColor: red; }",
            "a { composes: b from './c.css'; margin: { top: 1px; } }",
            "@media (min-width: 1px) { a { COLOR: red } }",
            "$map: (a: b);",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    /// L21, LG-054: a declaration that another one of the block takes the place of. Two beside each other are for an old
    /// browser and for a new one.
    #[test]
    fn l21_lg054_a_declaration_that_is_written_over() {
        assert_eq!(
            found("a { top: 1px; color: red; top: 2px; }"),
            [("top: 1px", Kind::Overwritten)]
        );
        assert_eq!(
            found("a { top: 1px; top: 1px }"),
            [("top: 1px", Kind::Overwritten)]
        );
        for text in [
            "a { height: 100vh; height: 100dvh; }",
            "a { top: 1px !important; color: red; top: 2px; }",
            "a { top: 1px; b { top: 2px; } }",
            "a { $b: 1; top: 1px; $b: 2; }",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    /// L21, LG-054: a zero needs no unit, but in a calculation, of a time, and in a value that is used elsewhere.
    #[test]
    fn l21_lg054_a_unit_after_zero() {
        assert_eq!(
            found("a { margin: 0px 10px 0em; }"),
            [("px", Kind::Unit), ("em", Kind::Unit)]
        );
        assert_eq!(
            found("a { transform: translate(0px, 1px); }"),
            [("px", Kind::Unit)]
        );
        for text in [
            "a { margin: 0 10px 0.5em 100px 1.0px; }",
            "a { width: calc(100% - 0px); top: max(0px, 1px); }",
            "a { transition: all 0s; --a: 0px; $b: 0px; flex: 1 1 0px; }",
            "a { color: #0ch; width: $a0px; background: url(0px); content: \"0px\"; }",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    /// L21: the signs that are missing are among what is found, in the order of the text.
    #[test]
    fn l21_everything_is_found_in_the_order_of_the_text() {
        assert_eq!(
            found("a {\n  colr: red\n  top: 0px;"),
            [
                ("{", Kind::Signs(Wrong::Open)),
                ("colr", Kind::Unknown(Some("color"))),
                ("d", Kind::Signs(Wrong::Semicolon)),
                ("px", Kind::Unit),
            ]
        );
    }
}
