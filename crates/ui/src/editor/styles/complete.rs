//! What can be written at a place of a style sheet (L21, LG-054): the properties, the words of the value of one, the names
//! the sheets of the project declare, the rules with `@`.

use std::ops::Range;

use super::{
    names::{Kind, Named},
    sheet::{Sheet, is_of_a_name},
    table,
};

/// Where the caret is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place<'a> {
    /// The name of a property; `has_value`: its `:` is there already.
    Property {
        has_value: bool,
    },
    Value(&'a str),
    /// In `var(…)`.
    Custom,
    /// After `@`.
    Rule,
    /// After `@include` and after `@extend`.
    Mixin,
    Placeholder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Property,
    Word,
    Function,
    Rule,
    Named(Kind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    /// What is written, if it is not the label.
    pub written: String,
    pub detail: Option<String>,
    pub what: What,
}

/// The word before the caret, with the signs a name begins with, and the rest of it after the caret.
fn word(text: &str, caret: usize) -> Range<usize> {
    let before = &text[..caret];
    let name = before.trim_end_matches(is_of_a_name).len();
    let has_a_sign = before[..name].ends_with(['$', '@', '%']);
    let after = &text[caret..];
    let end = after.find(|sign: char| !is_of_a_name(sign));
    name - usize::from(has_a_sign)..caret + end.unwrap_or(after.len())
}

/// Where the words begin that the place is among: after the last `{`, `}` or `;`.
fn statement<'a>(text: &'a str, sheet: &Sheet, at: usize) -> &'a str {
    let ends = text[..at].rmatch_indices(['{', '}', ';']);
    let mut ends = ends.filter(|(end, sign)| {
        let is_code = *sign == "{" && text[..*end].ends_with('#');
        !is_code && !sheet.is_apart(*end)
    });
    let start = ends.next().map_or(0, |(end, _)| end + 1);
    let words = &text[start..at];
    // A comment before them is none of them.
    let comment = words.rfind("*/").map_or(0, |end| end + 2);
    words[comment..].trim_start()
}

fn place<'a>(
    text: &'a str,
    sheet: &Sheet,
    word: &Range<usize>,
    is_scss: bool,
) -> Option<Place<'a>> {
    if sheet.is_apart(word.start) || word.start > 0 && sheet.is_apart(word.start - 1) {
        let before = text[..word.start].chars().next_back();
        // The end of a string or of a comment is no part of it.
        let is_after = before.is_some_and(|sign| matches!(sign, '"' | '\'' | ')' | '/'));
        if !is_after || sheet.is_apart(word.start) {
            return None;
        }
    }
    let words = statement(text, sheet, word.start);
    let begins = |sign: char| text[word.start..].starts_with(sign);
    if text[..word.start].trim_end().ends_with("var(") {
        return Some(Place::Custom);
    }
    if begins('@') {
        return words.is_empty().then_some(Place::Rule);
    }
    if let Some(rule) = words.strip_prefix('@') {
        let (rule, rest) = rule.split_once(' ').unwrap_or((rule, ""));
        // With the name of the module it comes from: `@include names.big`.
        let module = rest.trim().strip_suffix('.');
        let is_first =
            rest.trim().is_empty() || module.is_some_and(|module| module.chars().all(is_of_a_name));
        return match rule {
            "include" if is_first => Some(Place::Mixin),
            "extend" => Some(Place::Placeholder),
            "use" | "import" | "forward" => None,
            // The arguments of a mixin and the like are values.
            _ => is_scss.then_some(Place::Value("")),
        };
    }
    if let Some((property, _)) = words.split_once(':') {
        let property = property.trim();
        let is_one = table::is_known(property) || property.starts_with(['-', '$']);
        // Otherwise it is a selector: `a:hover`.
        return is_one.then_some(Place::Value(property));
    }
    let block = sheet.block_at(word.start)?;
    let head = &text[sheet.blocks[block].head.clone()];
    if !words.is_empty() || !table::has_properties(head) || begins('$') || begins('%') {
        return None;
    }
    let has_value = text[word.end..].trim_start().starts_with(':');
    Some(Place::Property { has_value })
}

/// What fits at a caret: the range of the text it takes the place of, and the items, the most likely first. `names`: what
/// the sheets of the project declare, the ones of this one first.
pub fn complete(
    text: &str,
    sheet: &Sheet,
    caret: usize,
    names: &[Named],
    is_scss: bool,
) -> Option<(Range<usize>, Vec<Item>)> {
    let word = word(text, caret);
    let place = place(text, sheet, &word, is_scss)?;
    // `50%` is a number.
    if text[word.start..].starts_with('%') && place != Place::Placeholder {
        return None;
    }
    let plain = |label: &str, what: What| Item {
        label: label.to_owned(),
        written: label.to_owned(),
        detail: None,
        what,
    };
    let named = |kind: Kind| {
        let mut seen: Vec<&str> = Vec::new();
        let of_the_kind = names.iter().filter(move |named| named.kind == kind);
        let items = of_the_kind.filter_map(move |named| {
            if seen.contains(&named.name.as_str()) {
                return None;
            }
            seen.push(&named.name);
            Some(Item {
                detail: Some(named.value.clone()).filter(|value| !value.is_empty()),
                ..plain(&named.name, What::Named(kind))
            })
        });
        items.collect::<Vec<_>>()
    };
    let items = match place {
        Place::Property { has_value } => {
            let properties = table::properties().map(|property| Item {
                written: match has_value {
                    true => property.to_owned(),
                    false => format!("{property}: "),
                },
                ..plain(property, What::Property)
            });
            properties.collect()
        }
        Place::Value(property) => {
            let words = table::words(property).into_iter();
            let words = words.map(|word| match word.strip_suffix("()") {
                Some(function) => Item {
                    written: format!("{function}("),
                    ..plain(word, What::Function)
                },
                None => plain(word, What::Word),
            });
            let mut items: Vec<Item> = words.collect();
            if is_scss {
                items.extend(named(Kind::Variable));
                items.extend(named(Kind::Function).into_iter().map(|item| Item {
                    written: format!("{}(", item.label),
                    ..item
                }));
            }
            items.extend(named(Kind::Custom).into_iter().map(|item| Item {
                written: format!("var({})", item.label),
                ..item
            }));
            let is_a_property = table::is_known(property) || property.starts_with('-');
            let everywhere = table::EVERYWHERE.iter().filter(|_| is_a_property);
            items.extend(everywhere.map(|word| plain(word, What::Word)));
            items
        }
        Place::Custom => named(Kind::Custom),
        Place::Mixin => named(Kind::Mixin),
        Place::Placeholder => named(Kind::Placeholder),
        Place::Rule => {
            let of_scss = table::RULES_OF_SCSS.iter().filter(|_| is_scss);
            let rules = table::RULES.iter().chain(of_scss);
            rules
                .map(|rule| plain(&format!("@{rule}"), What::Rule))
                .collect()
        }
    };
    Some((word, items))
}

#[cfg(test)]
mod tests {
    use super::super::{names::declared, sheet::read};
    use super::*;

    /// The labels at the mark `‸`, with the text the first of them makes.
    fn labels(marked: &str) -> Option<(Vec<String>, String)> {
        let caret = marked.find('‸').expect("a mark");
        let text = marked.replace('‸', "");
        let sheet = read(&text, true);
        let names = declared(&text, &sheet);
        let (word, items) = complete(&text, &sheet, caret, &names, true)?;
        let typed = &text[word.start..caret];
        let fits = items.iter().filter(|item| item.label.starts_with(typed));
        let fits: Vec<&Item> = fits.collect();
        let made = fits.first().map(|item| {
            let (before, after) = (&text[..word.start], &text[word.end..]);
            format!("{before}{}{after}", item.written)
        });
        let labels = fits.iter().map(|item| item.label.clone()).collect();
        Some((labels, made.unwrap_or_default()))
    }

    fn first(marked: &str) -> String {
        labels(marked).map(|(_, made)| made).unwrap_or_default()
    }

    /// L21, LG-054: a property in a block, with its colon when that is missing.
    #[test]
    fn l21_lg054_the_name_of_a_property() {
        assert_eq!(first("a { fle‸ }"), "a { flex:  }");
        assert_eq!(first("a { fle‸x: 1 }"), "a { flex: 1 }");
        assert_eq!(
            first("a {\n  color: red;\n  /* b */ top‸\n}"),
            "a {\n  color: red;\n  /* b */ top: \n}"
        );
        assert_eq!(first("a { b { heig‸ } }"), "a { b { height:  } }");
        for text in [
            "fle‸",
            "@font-face { fle‸ }",
            "a { /* fle‸ */ }",
            "a.fle‸ { }",
        ] {
            assert_eq!(labels(text), None, "{text}");
        }
    }

    /// L21, LG-054: the words of the value, the variables, the functions.
    #[test]
    fn l21_lg054_the_value_of_a_property() {
        assert_eq!(
            first("a { display: inline-f‸; }"),
            "a { display: inline-flex; }"
        );
        assert_eq!(first("a { margin: 0 au‸ }"), "a { margin: 0 auto }");
        assert_eq!(first("a { color: rgb‸ }"), "a { color: rgb( }");
        assert_eq!(first("a { color: inh‸ }"), "a { color: inherit }");
        assert_eq!(
            first("$gap: 1px; a { top: $‸ }"),
            "$gap: 1px; a { top: $gap }"
        );
        assert_eq!(first("$gap: 1px; $b: $g‸;"), "$gap: 1px; $b: $gap;");
        assert_eq!(
            first(":root { --main: red } a { color: --m‸ }"),
            ":root { --main: red } a { color: var(--main) }"
        );
        assert_eq!(
            first(":root { --main: red } a { color: var(--m‸) }"),
            ":root { --main: red } a { color: var(--main) }"
        );
        let (all, _) = labels("a { display: ‸ }").unwrap();
        assert!(all[0] == "block" && all.contains(&"grid".to_owned()));
        for text in [
            "a { width: 50%‸ }",
            "a { b:hov‸ }",
            "a { content: \"re‸\" }",
            "a:ho‸",
        ] {
            assert_eq!(labels(text), None, "{text}");
        }
    }

    /// L21, LG-054: the rules, the mixins, the placeholders.
    #[test]
    fn l21_lg054_the_rules_and_the_mixins() {
        assert_eq!(first("@med‸"), "@media");
        assert_eq!(first("a { @inc‸ }"), "a { @include }");
        assert_eq!(
            first("@mixin big { } a { @include ‸ }"),
            "@mixin big { } a { @include big }"
        );
        assert_eq!(
            first("%card { } a { @extend %‸; }"),
            "%card { } a { @extend %card; }"
        );
        assert_eq!(
            first("@mixin big { } a { @include names.b‸; }"),
            "@mixin big { } a { @include names.big; }"
        );
        assert_eq!(
            first("$gap: 1px; a { @include big($‸); }"),
            "$gap: 1px; a { @include big($gap); }"
        );
        // A plain sheet has none of SCSS.
        let sheet = read("a { @inc }", false);
        let (_, items) = complete("a { @inc }", &sheet, 8, &[], false).unwrap();
        assert!(items.iter().all(|item| item.label != "@include"));
    }
}
