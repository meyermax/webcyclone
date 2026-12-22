//! The colors of the code (ED-1, UI-12, docs/decisions/0139, 0158). Which language a file is written in says the core
//! (`webcyclone_core::language_of` and the languages of plugins), the one place for it; here is which lexer of Rune
//! (`rune-highlights`, under the code editor of rune-kit) reads that language, and which color each kind of token has.
//!
//! In `main` the grammars of tree-sitter in gpui-kit colored the code, with rules of ours on top of their queries
//! (`crates/editor/src/grammars.rs` of `main`). The branch has no gpui-kit and no tree-sitter: Rune's lexers give the
//! tokens, and rune-kit colors them by 17 kinds ([`Syntax`]). The colors of the dark appearance are the ones of `0139`;
//! where the kinds of Rune join what the reference tells apart, the decision says what differs.

use rune::Color;
use rune_kit::syntax::{Paint, Syntax, SyntaxSession, SyntaxTheme};
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{CodeColors, CodeKinds, Look};

/// The lexer of Rune for a language of the contract (`documents.wit`); `None` for plain text and the languages of
/// plugins, which Rune does not color.
pub fn lexer_of(language: &str) -> Option<&'static str> {
    Some(match language {
        "typescript" => "typescript",
        "typescriptreact" => "tsx",
        "javascript" => "javascript",
        "javascriptreact" => "jsx",
        "json" => "json",
        "jsonc" => "jsonc",
        "css" => "css",
        "scss" => "scss",
        "html" => "html",
        "markdown" => "markdown",
        _ => return None,
    })
}

/// The colors of the code of the dark appearance (UI-12, `0139`): the kind of Rune, the attribute of the scheme of the
/// reference it stands for, the color. A kind the list leaves out has the color of the text, as identifiers,
/// parameters, operators, punctuation and the references to classes and types in the scheme.
pub const DARK: [(Syntax, &str, u32); 8] = [
    (Syntax::Keyword, "DEFAULT_KEYWORD", 0xcf8e6d),
    (Syntax::String, "DEFAULT_STRING", 0x6aab73),
    // Numbers; Rune gives booleans, constants and escapes this kind too.
    (Syntax::Number, "DEFAULT_NUMBER", 0x2aacb8),
    (
        Syntax::Comment,
        "DEFAULT_LINE_COMMENT, DEFAULT_BLOCK_COMMENT",
        0x7a7e85,
    ),
    (Syntax::Function, "DEFAULT_FUNCTION_DECLARATION", 0x56a8f5),
    (Syntax::Property, "DEFAULT_INSTANCE_FIELD", 0xc77dbb),
    (Syntax::Regex, "JS.REGEXP", 0x42c3d4),
    (Syntax::Attribute, "HTML_ATTRIBUTE_NAME", 0xbababa),
];

/// The kinds that have the color of the text in the scheme of the reference.
const AS_TEXT: [Syntax; 6] = [
    Syntax::Type,
    Syntax::Punctuation,
    Syntax::Operator,
    Syntax::Variable,
    Syntax::Parameter,
    Syntax::Link,
];

/// The colors of the code for the look of the window: the list of `0139` in the dark appearance; in the light one,
/// Rune's own light colors, legible on the card of the editor — `main` had the light colors of gpui-kit there, which
/// the branch does not have (a question to the owner in the report of the station).
pub fn syntax_theme(look: &Look) -> SyntaxTheme {
    let text = look.color(ColorRole::Foreground);
    let mut theme = SyntaxTheme::neutral(look.dark);
    for kind in AS_TEXT {
        theme = theme.with(kind, text);
    }
    if look.dark {
        for (kind, _, color) in DARK {
            theme = theme.with(kind, Color::srgb(color));
        }
        theme = theme.with(Syntax::Heading, Color::srgb(0xcf8e6d));
    }
    theme
}

/// Every kind of token, in the order of the numbers of [`CodeColors`].
const KINDS: [Syntax; 17] = [
    Syntax::Keyword,
    Syntax::String,
    Syntax::Number,
    Syntax::Comment,
    Syntax::Function,
    Syntax::Property,
    Syntax::Regex,
    Syntax::Attribute,
    Syntax::Type,
    Syntax::Punctuation,
    Syntax::Operator,
    Syntax::Variable,
    Syntax::Parameter,
    Syntax::Link,
    Syntax::Heading,
    Syntax::Inserted,
    Syntax::Deleted,
];

/// The colors of the code for the views of plugins, such as the difference of git (station S2, docs/decisions/0163):
/// the lexers and the colors of the editor.
pub fn code_colors() -> CodeColors {
    CodeColors {
        kinds: kinds_of,
        palette: |look| {
            let theme = syntax_theme(look);
            KINDS.iter().map(|kind| theme.color(*kind)).collect()
        },
    }
}

/// The kinds of the tokens of a whole text. A session of Rune reads it, not the highlighter of the editor, which colors
/// the first 128 KiB of a text only.
fn kinds_of(language: &str, text: &str) -> CodeKinds {
    let Some(lexer) = lexer_of(language) else {
        return Vec::new();
    };
    let mut session = SyntaxSession::new(Some(lexer), text);
    session.flush();
    let mut kinds = Vec::new();
    let mut found = Vec::new();
    for line in 0..session.line_count() {
        let Some(start) = session.line_byte_offset(line) else {
            break;
        };
        found.clear();
        if session.line_highlights_into(line, &mut found).is_none() {
            break;
        }
        for (range, paint) in &found {
            let Paint::Kind(kind) = paint else {
                continue;
            };
            if let Some(number) = KINDS.iter().position(|known| known == kind) {
                kinds.push((start + range.start..start + range.end, number as u8));
            }
        }
    }
    kinds
}

#[cfg(test)]
mod tests {
    use webcyclone_core::{LANGUAGES, language_of};

    use super::*;

    /// ED-1: every language of the contract but plain text has its lexer, by the name of the file, and Rune knows it.
    #[test]
    fn ru5_ed1_the_lexer_follows_from_the_language_of_the_file() {
        for (path, lexer) in [
            ("src/app.ts", Some("typescript")),
            ("src/App.tsx", Some("tsx")),
            ("index.js", Some("javascript")),
            ("Button.jsx", Some("jsx")),
            ("package.json", Some("json")),
            ("tsconfig.json", Some("jsonc")),
            ("styles/main.css", Some("css")),
            ("styles/theme.scss", Some("scss")),
            ("public/index.html", Some("html")),
            ("README.md", Some("markdown")),
            ("LEGACY.TS", Some("typescript")),
            ("Makefile", None),
            ("photo.png", None),
        ] {
            assert_eq!(lexer_of(language_of(path)), lexer, "{path}");
        }
        for language in LANGUAGES {
            if let Some(lexer) = lexer_of(language) {
                assert!(rune_kit::syntax::known(lexer), "{language}: {lexer}");
            }
        }
    }

    /// UI-12: in the dark appearance each kind of the list has its color of `0139`, the kinds of the text the color of
    /// the text; the light appearance keeps Rune's colors of the kinds of the list.
    #[test]
    fn ru5_ui12_the_dark_code_has_the_colors_of_the_list() {
        let dark = Look::standard(true);
        let theme = syntax_theme(&dark);
        for (kind, attribute, color) in DARK {
            assert_eq!(
                theme.color(kind),
                Color::srgb(color),
                "{kind:?} ({attribute})"
            );
        }
        for kind in AS_TEXT {
            assert_eq!(
                theme.color(kind),
                dark.color(ColorRole::Foreground),
                "{kind:?}"
            );
        }
        let light = syntax_theme(&Look::standard(false));
        assert_ne!(light.color(Syntax::Keyword), Color::srgb(0xcf8e6d));
        assert_eq!(
            light.color(Syntax::Keyword),
            SyntaxTheme::neutral(false).color(Syntax::Keyword)
        );
    }

    /// GIT-3, UI-12: the views of plugins color the code with the lexers and the colors of the editor, in a text of any
    /// length; a language without a lexer has no colors.
    #[test]
    fn rs2_git3_ui12_the_views_of_plugins_have_the_colors_of_the_editor() {
        let colors = code_colors();
        let line = "const a = 'b';\n";
        let text = line.repeat(20_000);
        let kinds = (colors.kinds)("typescript", &text);
        let of = |byte: usize| {
            let found = kinds.iter().find(|(range, _)| range.contains(&byte));
            found.map(|(_, kind)| KINDS[*kind as usize])
        };
        assert_eq!(of(0), Some(Syntax::Keyword));
        assert_eq!(of(10), Some(Syntax::String));
        assert_eq!(of(13), Some(Syntax::Punctuation));
        // Past the first 128 KiB, which the highlighter of the editor stops at.
        let last = line.len() * 19_999;
        assert!(last > 128 * 1024);
        assert_eq!(of(last), Some(Syntax::Keyword));
        assert_eq!(of(last + 10), Some(Syntax::String));
        assert!((colors.kinds)("plaintext", &text).is_empty());
        let look = Look::standard(true);
        assert_eq!(
            (colors.palette)(&look)[0],
            syntax_theme(&look).color(Syntax::Keyword)
        );
    }
}
