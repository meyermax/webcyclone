//! The properties of CSS with the words their values have (L21): the names of the specifications of the W3C as of 2026,
//! written down here. Properties of one browser (`-webkit-…`) are not in it, and nothing is said of them.

use std::{collections::BTreeMap, sync::LazyLock};

/// A line for a property: its name, `:`, its words; `<color>` and the like are [`GROUPS`].
const PROPERTIES: &str = include_str!("properties.txt");

/// The words every property has.
pub const EVERYWHERE: [&str; 5] = ["inherit", "initial", "unset", "revert", "revert-layer"];

/// The words of several properties.
const GROUPS: [(&str, &str); 12] = [
    (
        "<blend>",
        "normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference \
         exclusion hue saturation color luminosity",
    ),
    (
        "<color>",
        "currentColor transparent rgb() hsl() hwb() lab() lch() oklab() oklch() color() color-mix() light-dark() black \
         white red green blue yellow orange purple pink brown gray silver gold navy teal olive maroon aqua cyan fuchsia \
         magenta lime indigo violet crimson coral salmon tomato khaki orchid plum tan beige ivory lavender turquoise \
         skyblue steelblue royalblue slateblue slategray darkblue darkgray darkgreen darkred lightblue lightgray \
         lightgreen whitesmoke rebeccapurple",
    ),
    (
        "<easing>",
        "linear ease ease-in ease-out ease-in-out step-start step-end linear() cubic-bezier() steps()",
    ),
    (
        "<filter>",
        "blur() brightness() contrast() drop-shadow() grayscale() hue-rotate() invert() opacity() saturate() sepia() url()",
    ),
    (
        "<font>",
        "serif sans-serif monospace cursive fantasy system-ui ui-serif ui-sans-serif ui-monospace ui-rounded math emoji",
    ),
    (
        "<image>",
        "url() linear-gradient() radial-gradient() conic-gradient() repeating-linear-gradient() \
         repeating-radial-gradient() repeating-conic-gradient() image-set() cross-fade() element() paint()",
    ),
    (
        "<line>",
        "solid dashed dotted double groove ridge inset outset hidden",
    ),
    (
        "<list>",
        "disc circle square decimal decimal-leading-zero lower-roman upper-roman lower-alpha upper-alpha lower-latin \
         upper-latin lower-greek disclosure-open disclosure-closed",
    ),
    (
        "<shape>",
        "circle() ellipse() inset() polygon() path() rect() xywh() shape()",
    ),
    (
        "<size>",
        "auto min-content max-content fit-content fit-content() stretch calc() min() max() clamp()",
    ),
    (
        "<track>",
        "auto min-content max-content minmax() repeat() fit-content()",
    ),
    (
        "<transform>",
        "translate() translateX() translateY() translateZ() translate3d() rotate() rotateX() rotateY() rotateZ() \
         rotate3d() scale() scaleX() scaleY() scaleZ() scale3d() skew() skewX() skewY() matrix() matrix3d() perspective()",
    ),
];

/// The rules with `@`.
pub const RULES: [&str; 20] = [
    "charset",
    "color-profile",
    "container",
    "counter-style",
    "font-face",
    "font-feature-values",
    "font-palette-values",
    "import",
    "keyframes",
    "layer",
    "media",
    "namespace",
    "page",
    "position-try",
    "property",
    "scope",
    "starting-style",
    "supports",
    "view-transition",
    "custom-media",
];
/// The ones SCSS adds.
pub const RULES_OF_SCSS: [&str; 16] = [
    "at-root", "content", "debug", "each", "else", "error", "extend", "for", "forward", "function",
    "if", "include", "mixin", "return", "use", "warn",
];
/// The rules whose words are not properties of an element.
const APART: [&str; 9] = [
    "color-profile",
    "counter-style",
    "font-face",
    "font-feature-values",
    "font-palette-values",
    "function",
    "property",
    "view-transition",
    "page",
];

static TABLE: LazyLock<BTreeMap<&'static str, &'static str>> = LazyLock::new(|| {
    let lines = PROPERTIES.lines();
    lines.filter_map(|line| line.split_once(':')).collect()
});

pub fn is_known(property: &str) -> bool {
    TABLE.contains_key(property) || TABLE.contains_key(property.to_ascii_lowercase().as_str())
}

pub fn properties() -> impl Iterator<Item = &'static str> {
    TABLE.keys().copied()
}

/// The words of the value of a property, its own first; nothing for one that is not known.
pub fn words(property: &str) -> Vec<&'static str> {
    let property = property.to_ascii_lowercase();
    // A browser has its own name for one that is known.
    let plain = property
        .strip_prefix('-')
        .and_then(|name| Some(name.split_once('-')?.1));
    let found = TABLE.get(property.as_str());
    let Some(words) = found.or_else(|| TABLE.get(plain?)) else {
        return Vec::new();
    };
    let mut all: Vec<&'static str> = Vec::new();
    for word in words.split_whitespace() {
        let group = GROUPS.iter().find(|(name, _)| *name == word);
        let more = group.map_or(word, |(_, words)| words);
        for word in more.split_whitespace() {
            if !all.contains(&word) {
                all.push(word);
            }
        }
    }
    all
}

/// Whether the declarations of a rule are the ones of an element: `@media` has them, `@font-face` has words of its own.
pub fn has_properties(head: &str) -> bool {
    let Some(rule) = head.trim_start().strip_prefix('@') else {
        return true;
    };
    let end = rule.find(|sign: char| !(sign.is_alphanumeric() || sign == '-'));
    !APART.contains(&&rule[..end.unwrap_or(rule.len())])
}

/// The property that was most likely meant by a word that is none.
pub fn nearest(word: &str) -> Option<&'static str> {
    let word = word.to_ascii_lowercase();
    // Two signs of a long word, one of a short one.
    let most = if word.len() > 5 { 2 } else { 1 };
    let near = properties().filter_map(|property| {
        let far = distance(&word, property);
        (far <= most).then_some((far, property))
    });
    near.min().map(|(_, property)| property)
}

/// How many signs one word differs from another in; two neighbors that changed their places count as one.
fn distance(one: &str, other: &str) -> usize {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    if one.len().abs_diff(other.len()) > 2 {
        return usize::MAX;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=other.len()).collect();
    for (row, sign) in one.iter().enumerate() {
        let mut next = vec![row + 1];
        for (column, wanted) in other.iter().enumerate() {
            let replaced = last[column] + usize::from(sign != wanted);
            let mut least = replaced.min(last[column + 1] + 1).min(next[column] + 1);
            let is_turned =
                row > 0 && column > 0 && *sign == other[column - 1] && one[row - 1] == *wanted;
            if is_turned {
                least = least.min(before[column - 1] + 1);
            }
            next.push(least);
        }
        before = std::mem::replace(&mut last, next);
    }
    last[other.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L21, LG-054: the table has every property once, in the order of the letters, with words that are words.
    #[test]
    fn l21_lg054_the_table_of_the_properties() {
        let names: Vec<&str> = PROPERTIES
            .lines()
            .map(|line| line.split_once(':').expect("a name and `:`").0)
            .collect();
        assert!(names.len() > 500);
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        for name in &names {
            assert!(is_known(name));
            for word in words(name) {
                assert!(!word.contains('<'), "{name}: {word}");
            }
        }
        for name in [
            "color",
            "grid-template-columns",
            "inset-inline",
            "text-wrap",
            "COLOR",
        ] {
            assert!(is_known(name), "{name}");
        }
        assert!(!is_known("colour") && !is_known("-webkit-box-reflect"));
        assert_eq!(words("flex-wrap"), ["nowrap", "wrap", "wrap-reverse"]);
        assert_eq!(words("-webkit-flex-wrap"), words("flex-wrap"));
        assert!(words("border").contains(&"solid") && words("border").contains(&"red"));
        assert_eq!(words("nothing"), <[&str; 0]>::default());
    }

    /// L21: a word that is no property is near to the one that was meant, or to none.
    #[test]
    fn l21_the_property_that_was_meant() {
        for (word, meant) in [
            ("colr", Some("color")),
            ("widht", Some("width")),
            ("backgroud-color", Some("background-color")),
            ("Align-item", Some("align-items")),
            ("something", None),
            ("ab", None),
        ] {
            assert_eq!(nearest(word), meant, "{word}");
        }
    }

    /// L21: `@font-face` has words of its own, `@media` has properties.
    #[test]
    fn l21_the_rules_with_properties() {
        for head in ["a", "@media (x)", "@include a", "&:hover", "@keyframes b"] {
            assert!(has_properties(head), "{head}");
        }
        for head in [
            "@font-face",
            "@property --a",
            "@counter-style b",
            "@page :first",
        ] {
            assert!(!has_properties(head), "{head}");
        }
    }
}
