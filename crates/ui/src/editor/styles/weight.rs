//! How much a selector weighs (L21, LG-054): the numbers of its ids, of its classes and of its elements, by which a browser
//! chooses between two declarations.

use std::ops::Range;

use super::sheet::{Sheet, is_of_a_name};

/// The ids; the classes, the attributes and the states; the elements.
pub type Weight = [u32; 3];

fn sum(one: Weight, other: Weight) -> Weight {
    [0, 1, 2].map(|at| one[at].saturating_add(other[at]))
}

/// The states whose words are selectors: they weigh as the heaviest of them.
const OF_THEIR_WORDS: [&str; 5] = ["is", "not", "has", "matches", "-webkit-any"];
/// The parts of an element that are written with one `:` too.
const PARTS: [&str; 4] = ["before", "after", "first-line", "first-letter"];

/// The parts of a list of selectors, each with its place.
fn parts(text: &str) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0_usize, 0);
    for (at, sign) in text.char_indices() {
        match sign {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(start..at);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(start..text.len());
    parts
}

/// The heaviest of a list of selectors.
fn heaviest(text: &str, of_the_parent: Weight, depth: u32) -> Weight {
    let weights = parts(text).into_iter();
    let weights = weights.map(|part| weight(&text[part], of_the_parent, depth));
    weights.max().unwrap_or_default()
}

/// The weight of one selector; `&` weighs as the selectors of the block it is in.
fn weight(selector: &str, of_the_parent: Weight, depth: u32) -> Weight {
    /// Nobody writes selectors in selectors deeper than that.
    const DEEPEST: u32 = 16;
    let mut weight = [0; 3];
    if depth > DEEPEST {
        return weight;
    }
    let mut at = 0;
    while let Some(sign) = selector[at..].chars().next() {
        let next = at + sign.len_utf8();
        let name = |from: usize| {
            let rest = &selector[from..];
            let length = rest.find(|sign: char| !is_of_a_name(sign) && sign != '\\');
            from + length.unwrap_or(rest.len())
        };
        at = match sign {
            '#' => {
                weight[0] += 1;
                name(next)
            }
            '.' | '%' => {
                weight[1] += 1;
                name(next)
            }
            '[' => {
                weight[1] += 1;
                let end = selector[next..].find(']');
                end.map_or(selector.len(), |end| next + end + 1)
            }
            '&' => {
                weight = sum(weight, of_the_parent);
                name(next)
            }
            ':' => {
                let is_a_part = selector[next..].starts_with(':');
                let start = next + usize::from(is_a_part);
                let end = name(start);
                let word = selector[start..end].to_ascii_lowercase();
                let words = selector[end..]
                    .starts_with('(')
                    .then(|| closing(selector, end));
                let inside = words.clone().map(|words| &selector[words]);
                if is_a_part || PARTS.contains(&word.as_str()) {
                    weight[2] += 1;
                } else if OF_THEIR_WORDS.contains(&word.as_str()) {
                    let inside = inside.unwrap_or_default();
                    weight = sum(weight, heaviest(inside, of_the_parent, depth + 1));
                } else if word != "where" {
                    weight[1] += 1;
                    // `:nth-child(2 of .a)`
                    if let Some((_, of)) = inside.and_then(|inside| inside.split_once(" of ")) {
                        weight = sum(weight, heaviest(of, of_the_parent, depth + 1));
                    }
                }
                words.map_or(end, |words| (words.end + 1).min(selector.len()))
            }
            sign if is_of_a_name(sign) => {
                weight[2] += 1;
                name(next)
            }
            _ => next,
        };
    }
    weight
}

/// What is in the parentheses that open at `at`.
fn closing(text: &str, at: usize) -> Range<usize> {
    let mut depth = 0_usize;
    for (from, sign) in text[at..].char_indices() {
        match sign {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at + 1..at + from;
        }
    }
    at + 1..text.len()
}

/// `#{…}` of SCSS: what it writes is not known here, and so is what the selector weighs.
const PUT_IN: &str = "#{";

/// What the selectors of the blocks around a block weigh together, when that is known.
fn around(text: &str, sheet: &Sheet, block: usize) -> Option<Weight> {
    let mut chain = Vec::new();
    let mut next = sheet.blocks[block].parent;
    while let Some(parent) = next {
        chain.push(parent);
        next = sheet.blocks[parent].parent;
    }
    chain.into_iter().rev().try_fold([0; 3], |outer, block| {
        let head = &text[sheet.blocks[block].head.clone()];
        if head.starts_with('@') {
            return Some(outer);
        }
        let weights = parts(head).into_iter();
        let weights = weights.map(|part| nested(&head[part], outer));
        (!head.contains(PUT_IN)).then(|| weights.max().unwrap_or(outer))
    })
}

/// The weight of a selector in a block: without `&` it is about what is inside of the elements of the block.
fn nested(selector: &str, outer: Weight) -> Weight {
    let own = weight(selector, outer, 0);
    match selector.contains('&') {
        true => own,
        false => sum(outer, own),
    }
}

/// The selector at a place of the head of a block, with its weight.
pub fn at(text: &str, sheet: &Sheet, at: usize) -> Option<(Range<usize>, Weight)> {
    let blocks = sheet.blocks.iter();
    let block = blocks
        .enumerate()
        .find(|(_, block)| block.head.start <= at && at < block.head.end)?
        .0;
    let head = sheet.blocks[block].head.clone();
    let words = &text[head.clone()];
    let is_a_step = matches!(words.trim(), "from" | "to") || words.trim().ends_with('%');
    if words.starts_with('@') || words.ends_with(':') || is_a_step {
        return None;
    }
    let part = parts(words)
        .into_iter()
        .find(|part| at - head.start <= part.end)?;
    let selector = &words[part.clone()];
    if selector.contains(PUT_IN) {
        return None;
    }
    let start = head.start + part.start + selector.len() - selector.trim_start().len();
    let weight = nested(selector, around(text, sheet, block)?);
    Some((start..start + selector.trim().len(), weight))
}

#[cfg(test)]
mod tests {
    use super::super::sheet::read;
    use super::*;

    /// L21, LG-054: the examples of the specification (Selectors 4, 17) and some more.
    #[test]
    fn l21_lg054_the_weight_of_a_selector() {
        for (selector, expected) in [
            ("*", [0, 0, 0]),
            ("li", [0, 0, 1]),
            ("ul li", [0, 0, 2]),
            ("ul ol+li", [0, 0, 3]),
            ("h1 + *[rel=up]", [0, 1, 1]),
            ("ul ol li.red", [0, 1, 3]),
            ("li.red.level", [0, 2, 1]),
            ("#x34y", [1, 0, 0]),
            ("#s12:not(foo)", [1, 0, 1]),
            (".foo :is(.bar, #baz)", [1, 1, 0]),
            (":is(em, #foo)", [1, 0, 0]),
            (".qux:where(em, #foo#bar#baz)", [0, 1, 0]),
            (":nth-child(even of li, .item)", [0, 2, 0]),
            (":not(em, strong#foo)", [1, 0, 1]),
            ("a::before", [0, 0, 2]),
            ("a:after", [0, 0, 2]),
            ("a:hover", [0, 1, 1]),
            ("a[href=\"#b.c\"]", [0, 1, 1]),
        ] {
            assert_eq!(weight(selector, [0; 3], 0), expected, "{selector}");
        }
    }

    /// L21: a selector in a block weighs with the ones around it; `&` is all of them.
    #[test]
    fn l21_the_weight_in_a_block() {
        let text = ".a, #b {\n  .c { x: y }\n  &:hover { x: y }\n  @media (x) { d { x: y } }\n}\n@keyframes e { from { x: y } }";
        let sheet = read(text, true);
        let of = |selector: &str| {
            let place = text.find(selector).unwrap();
            let (range, weight) = at(text, &sheet, place)?;
            Some((&text[range], weight))
        };
        assert_eq!(of(".a"), Some((".a", [0, 1, 0])));
        assert_eq!(of("#b"), Some(("#b", [1, 0, 0])));
        assert_eq!(of(".c"), Some((".c", [1, 1, 0])));
        assert_eq!(of("&:hover"), Some(("&:hover", [1, 1, 0])));
        assert_eq!(of("d {"), Some(("d", [1, 0, 1])));
        assert_eq!(of("@media"), None);
        assert_eq!(of("from"), None);
        assert_eq!(of("x: y"), None);
    }

    /// L21: what `#{…}` writes is not known, so nothing is said of a selector with it or in a block with it.
    #[test]
    fn l21_the_weight_of_what_is_put_in_is_not_known() {
        let text = ".a-#{$b}, .c {\n  .d { x: y }\n}\n@media #{$wide} { .e { x: y } }";
        let sheet = read(text, true);
        let of = |selector: &str| Some(at(text, &sheet, text.find(selector).unwrap())?.1);
        assert_eq!(of(".a-"), None);
        assert_eq!(of("$b"), None);
        assert_eq!(of(".c"), Some([0, 1, 0]));
        assert_eq!(of(".d"), None);
        assert_eq!(of(".e"), Some([0, 1, 0]));
    }

    /// NFR-1: selectors in selectors without an end are read in one go.
    #[test]
    fn l21_nfr1_a_deep_selector_is_read_at_once() {
        let started = std::time::Instant::now();
        weight(&":is(a,".repeat(2_000), [0; 3], 0);
        weight(&"&".repeat(20_000), [u32::MAX; 3], 0);
        assert!(started.elapsed().as_secs() < 5);
    }
}
