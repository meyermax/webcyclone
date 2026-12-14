//! The colors of the code in the dark appearance (UI-12, docs/decisions/0139): the general attributes of the
//! editor scheme of the reference (`DEFAULT_…`, see NOTICE), its colors of markup and of regular expressions.
//! The contract of themes has no roles for the code, so these are the core's, as the colors of gpui-kit were
//! before them: every theme with the dark appearance gets them, the light appearance keeps the ones of gpui-kit.

use gpui_kit::component::highlighter::{SyntaxColors, ThemeStyle};

/// How a style sets the letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Font {
    Normal,
    Italic,
    Bold,
}

/// A style of the highlighter of gpui-kit: the name of its capture, where the scheme has it, the color, the
/// letters. A name the list leaves out has the color of the text: the scheme gives identifiers, parameters,
/// operators, punctuation and the references to classes and types the color of the text too (`DEFAULT_IDENTIFIER`,
/// `DEFAULT_OPERATION_SIGN`, `DEFAULT_BRACES`, `DEFAULT_CLASS_REFERENCE` are `TEXT`).
pub(super) const DARK: [(&str, &str, Option<u32>, Font); 17] = [
    ("keyword", "DEFAULT_KEYWORD", Some(0xcf8e6d), Font::Normal),
    ("boolean", "DEFAULT_KEYWORD", Some(0xcf8e6d), Font::Normal),
    ("string", "DEFAULT_STRING", Some(0x6aab73), Font::Normal),
    (
        "string.escape",
        "DEFAULT_VALID_STRING_ESCAPE",
        Some(0xcf8e6d),
        Font::Normal,
    ),
    // A key of the language in the open scheme, by the word of the owner (docs/decisions/0139): the grammars of
    // JavaScript and TypeScript name a regular expression `string.special`, others `string.regex`.
    ("string.regex", "JS.REGEXP", Some(0x42c3d4), Font::Normal),
    ("string.special", "JS.REGEXP", Some(0x42c3d4), Font::Normal),
    ("number", "DEFAULT_NUMBER", Some(0x2aacb8), Font::Normal),
    (
        "comment",
        "DEFAULT_LINE_COMMENT, DEFAULT_BLOCK_COMMENT",
        Some(0x7a7e85),
        Font::Normal,
    ),
    (
        "comment.doc",
        "DEFAULT_DOC_COMMENT",
        Some(0x5f826b),
        Font::Italic,
    ),
    (
        "function",
        "DEFAULT_FUNCTION_DECLARATION",
        Some(0x56a8f5),
        Font::Normal,
    ),
    ("constant", "DEFAULT_CONSTANT", Some(0xc77dbb), Font::Italic),
    (
        "property",
        "DEFAULT_INSTANCE_FIELD",
        Some(0xc77dbb),
        Font::Normal,
    ),
    ("preproc", "DEFAULT_METADATA", Some(0xb3ae60), Font::Normal),
    ("tag", "HTML_TAG_NAME", Some(0xd5b778), Font::Normal),
    (
        "attribute",
        "HTML_ATTRIBUTE_NAME",
        Some(0xbababa),
        Font::Normal,
    ),
    // Markup without a color of the scheme: the letters gpui-kit gives it.
    ("emphasis", "", None, Font::Italic),
    ("emphasis.strong", "", None, Font::Bold),
];

/// The colors of the code of the dark appearance for the highlighter of gpui-kit.
pub(super) fn dark() -> SyntaxColors {
    let mut colors = SyntaxColors::default();
    for (name, _, color, font) in DARK {
        *place(&mut colors, name) = Some(style(color, font));
    }
    colors
}

/// A style of gpui-kit: it is made only from its form of data.
fn style(color: Option<u32>, font: Font) -> ThemeStyle {
    let mut style = serde_json::Map::new();
    if let Some(color) = color {
        style.insert("color".into(), format!("#{color:06x}").into());
    }
    match font {
        Font::Normal => {}
        Font::Italic => {
            style.insert("font_style".into(), "italic".into());
        }
        Font::Bold => {
            style.insert("font_weight".into(), 700.into());
        }
    }
    serde_json::from_value(style.into()).expect("a style of gpui-kit")
}

/// The field of a name of [`DARK`].
fn place<'a>(colors: &'a mut SyntaxColors, name: &str) -> &'a mut Option<ThemeStyle> {
    match name {
        "keyword" => &mut colors.keyword,
        "boolean" => &mut colors.boolean,
        "string" => &mut colors.string,
        "string.escape" => &mut colors.string_escape,
        "string.regex" => &mut colors.string_regex,
        "string.special" => &mut colors.string_special,
        "number" => &mut colors.number,
        "comment" => &mut colors.comment,
        "comment.doc" => &mut colors.comment_doc,
        "function" => &mut colors.function,
        "constant" => &mut colors.constant,
        "property" => &mut colors.property,
        "preproc" => &mut colors.preproc,
        "tag" => &mut colors.tag,
        "attribute" => &mut colors.attribute,
        "emphasis" => &mut colors.emphasis,
        "emphasis.strong" => &mut colors.emphasis_strong,
        _ => unreachable!("{name} is not in the list"),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{FontStyle, FontWeight, Hsla, Rgba};

    use super::*;

    fn hex(color: Hsla) -> u32 {
        let rgba = Rgba::from(color);
        let channel = |value: f32| u32::from((value * 255.).round() as u8);
        (channel(rgba.r) << 16) | (channel(rgba.g) << 8) | channel(rgba.b)
    }

    /// UI-12: the highlighter finds each style of the list under its name, and nothing else is colored: the rest
    /// of the code has the color of the text, as in the scheme.
    #[test]
    fn ui12_the_highlighter_has_the_styles_of_the_list() {
        let colors = dark();
        for (name, attribute, color, font) in DARK {
            let style = colors.style(name).unwrap_or_default();
            assert_eq!(style.color.map(hex), color, "{name} ({attribute})");
            let italic = style.font_style == Some(FontStyle::Italic);
            let bold = style.font_weight == Some(FontWeight::BOLD);
            assert_eq!(
                (italic, bold),
                (font == Font::Italic, font == Font::Bold),
                "{name}"
            );
        }
        for name in [
            "variable",
            "variable.parameter",
            "type",
            "type.builtin",
            "constructor",
            "operator",
            "punctuation.bracket",
            "embedded",
        ] {
            assert_eq!(colors.style(name), None, "{name}");
        }
        // The more precise names of the grammars fall back to the ones of the list.
        assert_eq!(colors.style("function.method"), colors.style("function"));
        assert_eq!(
            colors.style("string.special.symbol"),
            colors.style("string")
        );
        assert_eq!(colors.style("constant.builtin"), colors.style("constant"));
    }
}
