//! The colors of the code (ED-1, UI-12, docs/decisions/0139, 0158). Which language a file is written in says the core
//! (`webcyclone_core::language_of` and the languages of plugins), the one place for it; here is which lexer of Rune
//! (`rune-highlights`, under the code editor of rune-kit) reads that language, and which color each kind of token has.
//!
//! In `main` the grammars of tree-sitter in gpui-kit colored the code, with rules of ours on top of their queries
//! (`crates/editor/src/grammars.rs` of `main`). The branch has no gpui-kit and no tree-sitter: Rune's lexers give the
//! tokens, and rune-kit colors them by 17 kinds ([`Syntax`]). The colors are the ones of `main` (RS-12, `0173`): in the
//! dark appearance the list of `0139`, in the light one the ones gpui-kit had there. Where a kind of Rune joins what
//! `main` tells apart — the types of the language, the literals, the constants, the colon — the word itself decides
//! ([`kind_of`]). The editor paints those words over the colors of Rune (`words`), and everything else reads its
//! code with them at once.

use std::ops::Range;

use rune::{Color, El, Span, rich};
use rune_kit::{
    Kit,
    syntax::{Highlighter, Paint, Syntax, SyntaxSession, SyntaxTheme},
};
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{CodeColors, CodeKinds, Look};

use super::{
    data::{self, markup::is_markup},
    regexp::Colored,
};
use crate::color_schemes::{self, LANGUAGES};

/// The lexer of Rune for a language of the contract (`documents.wit`) and for the ones of the files beside the code
/// (`super::data`); `None` for plain text and the languages of plugins, which Rune does not color.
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
        "dockerfile" => "dockerfile",
        other => return data::lexer_of(other),
    })
}

/// A constant in capitals and a comment of documentation, which Rune has no kinds for: two kinds that only the lexer of
/// patches gives, whose lines have other ones here ([`kind_of`]).
pub const CONSTANT: Syntax = Syntax::Inserted;
pub const DOC_COMMENT: Syntax = Syntax::Deleted;

/// The name of a tag of HTML and of a component of JSX (L16, docs/decisions/0210): Rune takes it for a keyword or a type. It
/// has the kind of the text of a link, which only Markdown has, and the languages with tags have a color of their own
/// for it ([`has_tags`]). In a patch it is the kind of the lines that are gone.
pub const TAG: Syntax = Syntax::Link;
/// `HTML_TAG_NAME` of the scheme of the reference (`0139`).
const DARK_TAG: u32 = 0xd5b778;
/// The keywords of TypeScript that stand where a tag would: `Partial<typeof a>`.
const IN_TYPES: [&str; 9] = [
    "typeof", "keyof", "const", "readonly", "unique", "infer", "in", "out", "new",
];

/// The language of patches, and its lexer.
const PATCH: &str = "diff";
/// The lexers of the files of keys with values: a key is a keyword there, as in the reference.
const WITH_KEYS: [&str; 5] = ["yaml", "dotenv", "toml", "ini", "properties"];

/// The words TypeScript and JavaScript color as keywords in `main`, whatever Rune takes them for.
const LITERALS: [&str; 6] = ["true", "false", "null", "undefined", "this", "super"];
/// The types of TypeScript itself.
const TYPES: [&str; 10] = [
    "any", "bigint", "boolean", "never", "number", "object", "string", "symbol", "unknown", "void",
];

/// The colors of the code of the dark appearance (UI-12, `0139`): the kind of Rune, the attribute of the scheme of the
/// reference it stands for, the color. A kind the list leaves out has the color of the text, as identifiers,
/// parameters, operators, punctuation and the references to classes and types in the scheme.
pub const DARK: [(Syntax, &str, u32); 10] = [
    (Syntax::Keyword, "DEFAULT_KEYWORD", 0xcf8e6d),
    (Syntax::String, "DEFAULT_STRING", 0x6aab73),
    (Syntax::Number, "DEFAULT_NUMBER", 0x2aacb8),
    (CONSTANT, "DEFAULT_CONSTANT", 0xc77dbb),
    (DOC_COMMENT, "DEFAULT_DOC_COMMENT", 0x5f826b),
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

/// The colors of the code of the light appearance: the ones of the theme `Default Light` of gpui-kit, which `main` had
/// there. The kinds the list leaves out have the color of the text.
pub const LIGHT: [(Syntax, u32); 14] = [
    (Syntax::Keyword, 0x0433ff),
    (Syntax::String, 0x036a07),
    (Syntax::Number, 0x0433ff),
    (CONSTANT, 0xc5060b),
    (DOC_COMMENT, 0x007fff),
    (Syntax::Comment, 0x007fff),
    (Syntax::Function, 0x0000a2),
    (Syntax::Property, 0x333333),
    (Syntax::Variable, 0x333333),
    (Syntax::Parameter, 0x333333),
    (Syntax::Regex, 0x036a07),
    (Syntax::Attribute, 0x957931),
    (Syntax::Type, 0x6f42c1),
    (Syntax::Heading, 0x0433ff),
];

/// The kinds that have the color of the text in the scheme of the reference.
pub const AS_TEXT: [Syntax; 6] = [
    Syntax::Type,
    Syntax::Punctuation,
    Syntax::Operator,
    Syntax::Variable,
    Syntax::Parameter,
    Syntax::Link,
];

/// The colors of the code of a language of the contract for the look of the window: the ones of the theme with the ones of
/// the color scheme of the person over them (U44, docs/decisions/0192). An empty language has the ones for every language.
pub fn syntax_theme(look: &Look, language: &str) -> SyntaxTheme {
    let mut theme = theme_of(look);
    if has_tags(language) {
        theme = with_tags(theme, look.dark);
    }
    if language == PATCH {
        theme = theme.with(TAG, look.color(ColorRole::Error));
    }
    color_schemes::paint(look, language, theme)
}

/// The colors of a language that has tags.
fn with_tags(theme: SyntaxTheme, is_dark: bool) -> SyntaxTheme {
    let color = match is_dark {
        true => Color::srgb(DARK_TAG),
        // Of `main` in the light appearance.
        false => theme.color(Syntax::Keyword),
    };
    theme.with(TAG, color)
}

/// The colors of a language of a plugin with a grammar (PL-11), whose query may name tags.
pub fn theme_of_a_grammar(look: &Look, language: &str) -> SyntaxTheme {
    let theme = with_tags(theme_of(look), look.dark);
    color_schemes::paint(look, language, theme)
}

/// Whether the texts of a language of the contract may have tags: the ones of an entry of [`LANGUAGES`] have the same
/// colors.
pub fn has_tags(language: &str) -> bool {
    let group = color_schemes::group_of(language).map(|group| LANGUAGES[group].0);
    matches!(group, Some("typescript" | "html"))
}

/// The kit a field of code is built with: its text without a kind has the color of the scheme.
pub fn kit(look: &Look, language: &str) -> Kit {
    let mut kit = Kit::neutral(look.dark);
    if let Some(color) = color_schemes::text_of(look, language) {
        kit.c.text_base = color;
    }
    kit
}

/// The colors of the code that go with the theme: [`DARK`] or [`LIGHT`].
fn theme_of(look: &Look) -> SyntaxTheme {
    let text = look.color(ColorRole::Foreground);
    let mut theme = SyntaxTheme::neutral(look.dark);
    for kind in AS_TEXT {
        theme = theme.with(kind, text);
    }
    if look.dark {
        for (kind, _, color) in DARK {
            theme = theme.with(kind, Color::srgb(color));
        }
        return theme.with(Syntax::Heading, Color::srgb(0xcf8e6d));
    }
    for (kind, color) in LIGHT {
        theme = theme.with(kind, Color::srgb(color));
    }
    theme
}

/// Whether the lexer reads TypeScript or JavaScript.
fn is_script(lexer: &str) -> bool {
    matches!(lexer, "typescript" | "tsx" | "javascript" | "jsx")
}

/// Whether a language of the contract is TypeScript or JavaScript.
pub fn is_a_script(language: &str) -> bool {
    lexer_of(language).is_some_and(is_script)
}

/// Goes over the tokens of a text in their order and says the kinds `main` had for them.
struct Kinds<'a> {
    lexer: &'a str,
    code: &'a str,
    /// The token before is the beginning of a comment of documentation that has not ended.
    in_doc: bool,
    /// The regular expression that the last token was in (L29): Rune has one kind for all of it.
    expression: Option<Colored>,
}

impl<'a> Kinds<'a> {
    fn new(lexer: &'a str, code: &'a str) -> Self {
        Self {
            lexer,
            code,
            in_doc: false,
            expression: None,
        }
    }

    /// What Rune takes for one token of `kind`, by its pieces.
    fn of(&mut self, kind: Syntax, at: &Range<usize>, mut say: impl FnMut(Range<usize>, Syntax)) {
        let known = self.expression.take();
        let known = known.filter(|expression| at.start < expression.range.end);
        self.expression = known.or_else(|| {
            let begins = kind == Syntax::Regex && is_script(self.lexer);
            begins.then(|| Colored::at(self.code, at.start)).flatten()
        });
        let Some(expression) = &self.expression else {
            say(
                at.clone(),
                kind_of(self.lexer, kind, self.code, at, &mut self.in_doc),
            );
            return;
        };
        let end = at.end.min(expression.range.end);
        expression.pieces(&(at.start..end), &mut say);
        // The blanks after it.
        if end < at.end {
            say(end..at.end, kind);
        }
    }
}

/// The kind `main` had for a piece of code that Rune takes for `kind`; the blanks after a word are in its piece. `in_doc`
/// says whether the piece before it is the
/// beginning of a comment of documentation that has not ended: Rune gives a long comment by its lines.
fn kind_of(lexer: &str, kind: Syntax, code: &str, at: &Range<usize>, in_doc: &mut bool) -> Syntax {
    let word = &code[at.clone()];
    if kind == Syntax::Comment {
        let begins = word.starts_with("/**") && !word.starts_with("/**/");
        let is_doc = *in_doc || begins && is_script(lexer);
        *in_doc = is_doc && !word.trim_end().ends_with("*/");
        return if is_doc { DOC_COMMENT } else { kind };
    }
    *in_doc = false;
    let word = word.trim_end();
    let (before, after) = (&code[..at.start], &code[at.start + word.len()..]);
    if is_a_tag(lexer, kind, word, (before, after)) {
        return TAG;
    }
    match kind {
        Syntax::Inserted if lexer == PATCH => Syntax::String,
        Syntax::Deleted if lexer == PATCH => TAG,
        // The sign at the beginning of a line has the color of the line.
        Syntax::Keyword if lexer == PATCH && word.starts_with('+') => Syntax::String,
        Syntax::Keyword if lexer == PATCH && word.starts_with('-') => TAG,
        Syntax::Variable if lexer == "dotenv" && after.trim_start().starts_with('=') => {
            Syntax::Keyword
        }
        Syntax::Property if WITH_KEYS.contains(&lexer) => Syntax::Keyword,
        // A value of YAML without quotes is a text.
        Syntax::String if lexer == "yaml" && !word.starts_with(['"', '\'']) => Syntax::Variable,
        // The colon before a type.
        Syntax::Keyword if !word.contains(char::is_alphanumeric) => Syntax::Punctuation,
        // An escape in a string.
        Syntax::Number if word.starts_with('\\') => Syntax::Keyword,
        Syntax::Number if matches!(word, "true" | "false") => Syntax::Keyword,
        Syntax::String | Syntax::Property | Syntax::Regex | Syntax::Attribute => kind,
        _ if !is_script(lexer) => kind,
        _ if LITERALS.contains(&word) => Syntax::Keyword,
        Syntax::Type if TYPES.contains(&word) => Syntax::Keyword,
        Syntax::Number | Syntax::Variable | Syntax::Type if is_in_capitals(word) => CONSTANT,
        // A name of one capital letter, which Rune takes for a constant.
        Syntax::Number if word.starts_with(char::is_alphabetic) => Syntax::Type,
        _ => kind,
    }
}

/// Whether a word that Rune takes for a keyword or a type is the name of a tag: `<div`, `</Card`, `<Card.Title`.
fn is_a_tag(lexer: &str, kind: Syntax, word: &str, (before, after): (&str, &str)) -> bool {
    let has_tags = is_markup(lexer) || matches!(lexer, "jsx" | "tsx");
    if !has_tags || !matches!(kind, Syntax::Keyword | Syntax::Type) {
        return false;
    }
    // The parts of the name before this one.
    let is_of_a_name = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$' | '.');
    let start = match before.ends_with('.') {
        true => before.trim_end_matches(is_of_a_name),
        false => before,
    };
    if start.ends_with("</") {
        return true;
    }
    let Some(outside) = start.strip_suffix('<') else {
        return false;
    };
    if kind == Syntax::Keyword {
        // `<!DOCTYPE` is no tag.
        return !word.starts_with('!') && !IN_TYPES.contains(&word) && !TYPES.contains(&word);
    }
    // `List<Item>` has a name before the bracket, `<T,>(a: T)` and `<T extends A>` have parameters in them.
    let has_a_name = outside.ends_with(|letter: char| is_of_a_name(letter) || letter == ')');
    let after = after.trim_start();
    !has_a_name && !after.starts_with(',') && !after.starts_with("extends ")
}

/// Whether a name is written as a constant: capitals, digits and `_`, two characters at least (`MAX_ITEMS`, not `Max`).
fn is_in_capitals(word: &str) -> bool {
    let name = word.trim_start_matches('_').as_bytes();
    let is_of = |byte: &u8| byte.is_ascii_uppercase() || byte.is_ascii_digit() || *byte == b'_';
    name.len() > 1 && name[0].is_ascii_uppercase() && name.iter().all(is_of)
}

/// A word of the code that `main` takes for another kind than Rune.
pub struct Word {
    pub at: Range<usize>,
    pub of_rune: Syntax,
    pub kind: Syntax,
}

/// The words of a piece of code, 128 KiB of it at most, that `main` takes for another kind than Rune.
pub fn other_kinds(lexer: &str, code: &str) -> Vec<Word> {
    let mut kinds = Kinds::new(lexer, code);
    let mut words = Vec::new();
    for (at, paint) in Highlighter::builtin().highlight(Some(lexer), code).iter() {
        let Paint::Kind(of_rune) = *paint else {
            continue;
        };
        kinds.of(of_rune, at, |at, kind| {
            if kind != of_rune {
                words.push(Word { at, of_rune, kind });
            }
        });
    }
    words
}

/// Whether the code of a language has colors: Rune has a lexer for it, or a person described it.
pub fn has_colors(language: &str) -> bool {
    lexer_of(language).is_some() || data::own_type(language).is_some()
}

/// The words of a piece of code that the editor paints over the colors of Rune; in a type of files that a person
/// described Rune has none, so it is every word with a color.
pub fn painted_over(language: &str, code: &str) -> Vec<Word> {
    if let Some(lexer) = lexer_of(language) {
        return other_kinds(lexer, code);
    }
    let words = data::own_type(language).map(|own| own.words(code));
    let words = words.unwrap_or_default().into_iter();
    let of_rune = Syntax::Variable;
    words.map(|(at, kind)| Word { at, of_rune, kind }).collect()
}

/// Every kind of token, in the order of the numbers of [`CodeColors`]. The numbers go through them for each language that
/// may have colors of its own ([`LANGUAGES`]), after the ones for the others: who draws the code knows only the number.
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
            let languages = LANGUAGES.iter().map(|(_, languages)| languages[0]);
            let themes = std::iter::once("").chain(languages);
            let themes = themes.map(|language| syntax_theme(look, language));
            let colors = themes.flat_map(|theme| KINDS.map(|kind| theme.color(kind)));
            colors.collect()
        },
    }
}

/// The kinds of the tokens of a whole text, by a lexer of Rune, in their order. A session of Rune reads it, not the
/// highlighter of the editor, which colors the first 128 KiB of a text only.
pub fn tokens(lexer: &str, text: &str) -> Vec<(Range<usize>, Syntax)> {
    let mut session = SyntaxSession::new(Some(lexer), text);
    session.flush();
    let mut tokens = Vec::new();
    let mut found = Vec::new();
    let mut own = Kinds::new(lexer, text);
    // Rune says where a line is by adding up all the lines before it, which took a minute for a text of 100 thousand
    // lines. They come in their order here.
    let mut next = 0;
    for line in 0..session.line_count() {
        let start = next;
        let Some(length) = session.line_text(line).map(str::len) else {
            break;
        };
        let ending = session.line_ending(line);
        next += length + ending.map_or(0, |ending| ending.len_bytes());
        found.clear();
        if session.line_highlights_into(line, &mut found).is_none() {
            break;
        }
        for (range, paint) in &found {
            let Paint::Kind(kind) = paint else {
                continue;
            };
            let range = start + range.start..start + range.end;
            own.of(*kind, &range, |range, kind| tokens.push((range, kind)));
        }
    }
    tokens
}

/// The kinds of the tokens of a whole text in a language of the contract, by their numbers.
pub fn kinds_of(language: &str, text: &str) -> CodeKinds {
    let tokens = match (lexer_of(language), data::own_type(language)) {
        (Some(lexer), _) => tokens(lexer, text),
        (None, Some(own)) => own.words(text),
        (None, None) => return Vec::new(),
    };
    // The numbers of the language begin after the ones of the languages before it.
    let before = color_schemes::group_of(language).map_or(0, |group| (group + 1) * KINDS.len());
    let kinds = tokens.into_iter().filter_map(|(range, kind)| {
        let number = KINDS.iter().position(|known| *known == kind)?;
        Some((range, (before + number) as u8))
    });
    kinds.collect()
}

/// The parts of a text that a search tells from the code (N35).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Comment,
    String,
}

/// Which part a word of this kind of [`kinds_of`] is, in any language; `None`: of the code.
pub fn part_of(kind: u8) -> Option<Part> {
    match KINDS[usize::from(kind) % KINDS.len()] {
        Syntax::Comment | DOC_COMMENT => Some(Part::Comment),
        Syntax::String => Some(Part::String),
        _ => None,
    }
}

/// The words of a piece of code outside of a field in their colors, such as a line of what a search found.
pub fn spans_of(language: &str, text: &str, look: &Look) -> Vec<Span> {
    colored(&kinds_of(language, text), look)
}

/// A line of code outside of a field, with its words of the kinds [`kinds_of`] found.
pub fn line(line: String, kinds: &CodeKinds, look: &Look) -> El {
    let text = color_schemes::text_of(look, language_of(kinds));
    rich(line, colored(kinds, look)).color(text.unwrap_or_else(|| look.text()))
}

/// The language the numbers were given for: one of its entry of [`LANGUAGES`].
fn language_of(kinds: &CodeKinds) -> &'static str {
    let number = kinds.first().map_or(0, |(_, number)| usize::from(*number));
    let group = (number / KINDS.len()).checked_sub(1);
    group.map_or("", |group| LANGUAGES[group].1[0])
}

fn colored(kinds: &CodeKinds, look: &Look) -> Vec<Span> {
    let theme = syntax_theme(look, language_of(kinds));
    let spans = kinds.iter().map(|(at, number)| {
        let color = theme.color(KINDS[usize::from(*number) % KINDS.len()]);
        Span::new(at.start, at.end).color(color)
    });
    spans.collect()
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
    /// the text; the light appearance has the colors of gpui-kit, as in `main` (RS-12).
    #[test]
    fn ru5_ui12_the_dark_code_has_the_colors_of_the_list() {
        let dark = Look::standard(true);
        let theme = syntax_theme(&dark, "typescript");
        for (kind, attribute, color) in DARK {
            assert_eq!(
                theme.color(kind),
                Color::srgb(color),
                "{kind:?} ({attribute})"
            );
        }
        for kind in AS_TEXT.into_iter().filter(|kind| *kind != TAG) {
            assert_eq!(
                theme.color(kind),
                dark.color(ColorRole::Foreground),
                "{kind:?}"
            );
        }
        let light = Look::standard(false);
        let theme = syntax_theme(&light, "typescript");
        for (kind, color) in LIGHT {
            assert_eq!(theme.color(kind), Color::srgb(color), "{kind:?}");
        }
        for kind in [Syntax::Punctuation, Syntax::Operator] {
            assert_eq!(
                theme.color(kind),
                light.color(ColorRole::Foreground),
                "{kind:?}"
            );
        }
    }

    /// RS-12, UI-12: the types of the language, the literals and the escapes are keywords, a colon is as the text, a
    /// constant in capitals and a comment of documentation have colors of their own, in the editor and in the views of
    /// plugins, as in `main`.
    #[test]
    fn rs12_ui12_the_words_that_rune_joins_have_the_kinds_of_main() {
        let code = concat!(
            "/** One\n * two */\n// three\n/**/\n",
            "const MAX_ITEMS: number = 12;\n",
            "function name(of: Holder, is: boolean): string | null {\n",
            "  return is ? this.text : 'a\\n' + true;\n}\nclass C implements F {}\n",
        );
        let of_rune = Highlighter::builtin().highlight(Some("typescript"), code);
        let painted_over = other_kinds("typescript", code);
        let in_views = kinds_of("typescript", code);
        for (word, expected) in [
            ("/** One", Some(DOC_COMMENT)),
            (" * two", Some(DOC_COMMENT)),
            ("// three", Some(Syntax::Comment)),
            ("/**/", Some(Syntax::Comment)),
            ("const", Some(Syntax::Keyword)),
            ("MAX_ITEMS", Some(CONSTANT)),
            (": number", Some(Syntax::Punctuation)),
            ("number", Some(Syntax::Keyword)),
            ("12", Some(Syntax::Number)),
            ("name", Some(Syntax::Function)),
            ("Holder", Some(Syntax::Type)),
            ("boolean", Some(Syntax::Keyword)),
            ("string", Some(Syntax::Keyword)),
            ("null", Some(Syntax::Keyword)),
            ("this", Some(Syntax::Keyword)),
            ("'a", Some(Syntax::String)),
            ("\\n", Some(Syntax::Keyword)),
            ("true", Some(Syntax::Keyword)),
            ("F {", Some(Syntax::Type)),
        ] {
            let at = code.find(word).unwrap();
            let editor = painted_over.iter().find(|word| word.at.contains(&at));
            let editor = editor.map(|word| Paint::Kind(word.kind)).or_else(|| {
                let found = of_rune.iter().find(|(range, _)| range.contains(&at));
                found.map(|(_, paint)| *paint)
            });
            assert_eq!(editor, expected.map(Paint::Kind), "the editor: {word:?}");
            let views = in_views.iter().find(|(range, _)| range.contains(&at));
            let views = views.map(|(_, kind)| KINDS[usize::from(*kind) % KINDS.len()]);
            assert_eq!(views, expected, "the views: {word:?}");
        }
    }

    /// LG-005, UI-12: the names of the tags and of the components have the color of the scheme of the reference, in the
    /// editor and in the views of plugins; the types between the same brackets do not, and a link of Markdown stays as
    /// the text.
    #[test]
    fn l16_lg005_the_names_of_the_tags() {
        let is_a_tag = |language: &str, code: &str, word: &str| {
            let at = code.find(word).unwrap();
            let lexer = lexer_of(language).unwrap();
            let editor = other_kinds(lexer, code).into_iter();
            let editor = editor
                .filter(|word| word.at.contains(&at))
                .any(|word| word.kind == TAG);
            let group = color_schemes::group_of(language).unwrap() + 1;
            let views = kinds_of(language, code).into_iter();
            let views = views
                .filter(|(range, _)| range.contains(&at))
                .any(|(_, kind)| {
                    usize::from(kind) / KINDS.len() == group
                        && KINDS[usize::from(kind) % KINDS.len()] == TAG
                });
            assert_eq!(editor, views, "{word} of {code}");
            editor
        };
        let html = "<!DOCTYPE html>\n<section class=\"a\">text<b>x</b></section>\n";
        for word in ["section class", "b>x", "section>\n"] {
            assert!(is_a_tag("html", html, word), "{word}");
        }
        assert!(!is_a_tag("html", html, "class"));
        let code = "const a = <T,>(b: List<Item>) => <div id=\"c\"><Card.Title /><Menu>x</Menu></div>;\n\
                    type K = Partial<typeof a>;\nconst n = b < Limit;\n";
        for word in ["div id", "Card", "Menu>x", "Menu></", "div>;"] {
            assert!(is_a_tag("typescriptreact", code, word), "{word}");
        }
        for word in ["T,>", "Item", "typeof", "Limit", "Partial"] {
            assert!(!is_a_tag("typescriptreact", code, word), "{word}");
        }
        let dark = Look::standard(true);
        for language in ["typescriptreact", "javascriptreact", "html"] {
            assert_eq!(
                syntax_theme(&dark, language).color(TAG),
                Color::srgb(0xd5b778)
            );
        }
        let of_markdown = syntax_theme(&dark, "markdown").color(Syntax::Link);
        assert_eq!(of_markdown, dark.color(ColorRole::Foreground));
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
            found.map(|(_, kind)| KINDS[usize::from(*kind) % KINDS.len()])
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
            syntax_theme(&look, "typescript").color(Syntax::Keyword)
        );
    }

    /// UI-12: a color is at the bytes of its word, whatever ends the lines before it: also an empty line, a letter of two
    /// bytes, a `\r` alone, and no end at all.
    #[test]
    fn ui12_the_colors_are_at_their_bytes_whatever_ends_the_lines() {
        let text = "const a = 1;\r\n\r\n// \u{434}\u{430}\nconst b = 2;\n\nconst c = 3;\rconst d = 4;\r\nconst e = 5;";
        let kinds = kinds_of("typescript", text);
        let of = |kind: Syntax| {
            let kinds = kinds.iter();
            let of_kind = kinds.filter(|(_, it)| KINDS[usize::from(*it) % KINDS.len()] == kind);
            let words = of_kind.map(|(range, _)| text[range.clone()].trim_end());
            words.collect::<Vec<_>>()
        };
        assert_eq!(of(Syntax::Keyword), ["const"; 5]);
        assert_eq!(of(Syntax::Number), ["1", "2", "3", "4", "5"]);
        assert_eq!(of(Syntax::Comment), ["// \u{434}\u{430}"]);
    }

    /// LG-001, ED-99: the files beside the code have the colors of the reference, in the editor and in the views of
    /// plugins: a key is a keyword, a value of YAML without quotes is a text, a tag is a tag, and the lines of a patch
    /// say what came and what is gone.
    #[test]
    fn l1_lg001_ed99_the_files_beside_the_code_have_colors() {
        use Syntax::{Attribute, Comment, Keyword, Number, String as Text, Variable};
        type Words = &'static [(&'static str, Syntax)];
        let samples: [(&str, &str, Words); 18] = [
            (
                "yaml",
                "# One\nservices:\n  api:\n    image: node\n    name: \"two\"\n    ports: 80\n",
                &[
                    ("# One", Comment),
                    ("services", Keyword),
                    ("image", Keyword),
                    ("node", Variable),
                    ("\"two", Text),
                    ("80", Number),
                ],
            ),
            (
                "dotenv",
                "# One\nAPI_KEY=\"two\"\n",
                &[("# One", Comment), ("API_KEY", Keyword), ("\"two", Text)],
            ),
            (
                "shellscript",
                "# One\nif [ -f a ]; then\n  echo \"two\"\nfi\n",
                &[("# One", Comment), ("if", Keyword), ("\"two", Text)],
            ),
            (
                "sql",
                "-- One\nSELECT name FROM users WHERE id = 12 AND a = 'two';\n",
                &[
                    ("-- One", Comment),
                    ("SELECT", Keyword),
                    ("12", Number),
                    ("'two", Text),
                ],
            ),
            (
                "graphql",
                "# One\nquery Users {\n  user(name: \"two\") { id }\n}\n",
                &[("# One", Comment), ("query", Keyword), ("\"two", Text)],
            ),
            (
                "prisma",
                "// One\nmodel User {\n  id Int @id\n  a String @map(\"two\")\n}\n",
                &[("// One", Comment), ("model", Keyword), ("\"two", Text)],
            ),
            (
                "toml",
                "# One\n[package]\nname = \"two\"\nport = 80\n",
                &[
                    ("# One", Comment),
                    ("name", Keyword),
                    ("\"two", Text),
                    ("80", Number),
                ],
            ),
            (
                "xml",
                "<!-- One -->\n<note to=\"two\">text</note>\n",
                &[
                    ("<!-- One", Comment),
                    ("note to", TAG),
                    ("to=", Attribute),
                    ("\"two", Text),
                    ("note>", TAG),
                ],
            ),
            (
                "less",
                "// One\n@color: red;\n.a { width: 12px; content: 'two'; }\n",
                &[("// One", Comment), ("12", Number), ("'two", Text)],
            ),
            (
                "sass",
                "// One\n.a\n  width: 12px\n  content: 'two'\n",
                &[("// One", Comment), ("12", Number), ("'two", Text)],
            ),
            (
                "postcss",
                "/* One */\n.a { width: 12px; content: 'two'; }\n",
                &[("/* One", Comment), ("12", Number), ("'two", Text)],
            ),
            (
                "vue",
                "<!-- One -->\n<template>\n  <Card id=\"two\">a</Card>\n</template>\n<script>\nconst b = 12;\n</script>\n",
                &[
                    ("<!-- One", Comment),
                    ("template", TAG),
                    ("Card", TAG),
                    ("id", Attribute),
                    ("\"two", Text),
                    ("const", Keyword),
                    ("12", Number),
                ],
            ),
            (
                "svelte",
                "<!-- One -->\n<script>\nconst b = 12;\n</script>\n<p id=\"two\">a</p>\n",
                &[
                    ("<!-- One", Comment),
                    ("const", Keyword),
                    ("p id", TAG),
                    ("\"two", Text),
                ],
            ),
            (
                "astro",
                "---\nconst b = 12;\n---\n<!-- One -->\n<p id=\"two\">a</p>\n",
                &[
                    ("const", Keyword),
                    ("12", Number),
                    ("<!-- One", Comment),
                    ("p id", TAG),
                    ("\"two", Text),
                ],
            ),
            (
                "ini",
                "; One\n[section]\nname = two\n",
                &[("; One", Comment), ("name", Keyword)],
            ),
            (
                "properties",
                "# One\nname = two\n",
                &[("# One", Comment), ("name", Keyword)],
            ),
            (
                "makefile",
                "# One\nall: main.o\n\t@echo \"two\"\n",
                &[("# One", Comment), ("\"two", Text)],
            ),
            (
                "diff",
                "--- a/one\n+++ b/one\n@@ -1,2 +1,2 @@\n same\n-gone\n+came\n",
                &[("-gone", TAG), ("+came", Text)],
            ),
        ];
        let mut wrong = String::new();
        for (language, code, words) in samples {
            let lexer = lexer_of(language).unwrap();
            let of_rune = Highlighter::builtin().highlight(Some(lexer), code);
            let own = other_kinds(lexer, code);
            let views = kinds_of(language, code);
            let mut is_wrong = false;
            for (word, expected) in words {
                let at = code.find(word).unwrap();
                let editor = own.iter().find(|word| word.at.contains(&at));
                let editor = editor.map(|word| Paint::Kind(word.kind)).or_else(|| {
                    let found = of_rune.iter().find(|(range, _)| range.contains(&at));
                    found.map(|(_, paint)| *paint)
                });
                let in_views = views.iter().find(|(range, _)| range.contains(&at));
                let in_views = in_views.map(|(_, kind)| KINDS[usize::from(*kind) % KINDS.len()]);
                if editor != Some(Paint::Kind(*expected)) || in_views != Some(*expected) {
                    is_wrong = true;
                    wrong += &format!(
                        "{language}: {word:?} is {editor:?}, {in_views:?}, not {expected:?}\n"
                    );
                }
            }
            if is_wrong {
                for (range, paint) in of_rune.iter() {
                    wrong += &format!("    {:?} {paint:?}\n", &code[range.clone()]);
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong}");
        let dark = Look::standard(true);
        assert_eq!(syntax_theme(&dark, "xml").color(TAG), Color::srgb(DARK_TAG));
        assert_eq!(
            syntax_theme(&dark, "diff").color(TAG),
            dark.color(ColorRole::Error)
        );
    }
}
