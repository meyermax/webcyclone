//! The colors of the code in the themes of the product (UI-12, docs/decisions/0139): the editor of a file of
//! TypeScript, as the person sees it.

use std::ops::Range;

use gpui_kit::{
    HighlightStyle, Hsla, Rgba, TestAppContext,
    component::{highlighter::HighlightTheme, input::InputHighlighter},
};

use crate::support::{Profile, Running};

const CODE: &str = "const limit = 42;\nconst pattern = /^a+$/u;\n// A note.\nexport function name(value: string) {\n  return value.length + \"text\";\n}\n";

/// The styles of the highlighter of the editor of `path`, with the theme of the window.
fn styles(running: &Running, path: &str) -> Option<Vec<(Range<usize>, HighlightStyle)>> {
    let theme = running.theme().highlight_theme.clone();
    let tab = running.tab(path)?;
    running.cx.borrow().read(|cx| {
        let editor = tab.read(cx).editor().read(cx);
        let length = editor.text().len();
        editor.read_highlighter(|highlighter: &dyn InputHighlighter| {
            highlighter.styles(&(0..length), &*theme)
        })
    })
}

fn hex(color: Hsla) -> String {
    let rgba = Rgba::from(color);
    let channel = |value: f32| (value * 255.).round() as u8;
    let [r, g, b] = [rgba.r, rgba.g, rgba.b].map(channel);
    format!("{r:02x}{g:02x}{b:02x}")
}

/// The style of each byte of `word`, the first time it is in the code; one style for all of them.
fn style_of(styles: &[(Range<usize>, HighlightStyle)], word: &str) -> Option<HighlightStyle> {
    let start = CODE.find(word).expect("the word is in the code");
    let at = |byte: usize| {
        let style = styles.iter().rev().find(|(range, _)| range.contains(&byte));
        style.map(|(_, style)| *style)
    };
    let first = at(start);
    let same = (start..start + word.len()).all(|byte| at(byte) == first);
    assert!(same, "`{word}` has more than one style: {styles:?}");
    first
}

/// Opens the code in the theme the user chose and waits until the editor has colored it.
fn open(theme: &str, cx: &mut TestAppContext) -> (Running, Vec<(Range<usize>, HighlightStyle)>) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), format!("[ui]\ntheme = \"{theme}\"\n")).unwrap();
    std::fs::write(profile.project().join("code.ts"), CODE).unwrap();
    let running = profile.start(cx);
    running.open_file("code.ts");
    for _ in 0..100 {
        let styles = styles(&running, "code.ts").unwrap_or_default();
        if styles.iter().any(|(_, style)| style.color.is_some()) {
            return (running, styles);
        }
        running.settle();
    }
    panic!("the editor does not color the code");
}

/// UI-12: in the dark theme the editor colors the code with the colors of the editor scheme of the reference,
/// by its general attributes (`DEFAULT_…`); the names are the ones of the source.
#[gpui_kit::test]
fn ui12_the_dark_theme_colors_the_code_with_the_colors_of_the_scheme(cx: &mut TestAppContext) {
    let (_running, styles) = open("themes.dark", cx);
    let mut problems = Vec::new();
    for (word, attribute, color, italic) in [
        ("const", "DEFAULT_KEYWORD", "cf8e6d", false),
        ("export", "DEFAULT_KEYWORD", "cf8e6d", false),
        ("42", "DEFAULT_NUMBER", "2aacb8", false),
        ("// A note.", "DEFAULT_LINE_COMMENT", "7a7e85", false),
        ("\"text\"", "DEFAULT_STRING", "6aab73", false),
        ("/^a+$/u", "JS.REGEXP", "42c3d4", false),
        ("name", "DEFAULT_FUNCTION_DECLARATION", "56a8f5", false),
        ("length", "DEFAULT_INSTANCE_FIELD", "c77dbb", false),
    ] {
        let style = style_of(&styles, word).unwrap_or_default();
        let shown = (
            style.color.map(hex),
            style.font_style == Some(gpui_kit::FontStyle::Italic),
        );
        if shown != (Some(color.to_owned()), italic) {
            problems.push(format!(
                "`{word}`: {shown:?} instead of {attribute} {color}, italic {italic}"
            ));
        }
    }
    // What the scheme colors as the text of the editor has the color of the text.
    for word in ["value", "(", ";"] {
        let style = style_of(&styles, word).unwrap_or_default();
        if style.color.is_some() {
            problems.push(format!("`{word}` is colored: {style:?}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// UI-12: the light theme keeps the colors of the code of gpui-kit.
#[gpui_kit::test]
fn ui12_the_light_theme_keeps_the_colors_of_the_code(cx: &mut TestAppContext) {
    let (running, styles) = open("themes.light", cx);
    assert!(!running.theme().is_dark());
    let standard = HighlightTheme::default_light();
    for (word, name) in [
        ("const", "keyword"),
        ("42", "number"),
        ("\"text\"", "string"),
    ] {
        let expected = standard
            .style
            .syntax
            .style(name)
            .and_then(|style| style.color);
        let shown = style_of(&styles, word).and_then(|style| style.color);
        assert_eq!(shown.map(hex), expected.map(hex), "`{word}`");
    }
}

/// The cases of the rules of the grammars (UI-12, docs/decisions/0139, section on the rules): JavaScript and
/// TypeScript, with their neighbours that the rules leave as they were.
const SCRIPT: &str = "/**\n * The total.\n * @param items what is ordered\n */\nconst MAX_ITEMS = 100;\nconst Max = 3;\n\
                      let trueValue = true;\nlet nothing = null;\nlet missing = undefined;\nlet off = false;\n\
                      // A plain comment.\n/* A block comment. */\nclass Base {\n  name() {\n    return \"base\";\n  }\n}\n\
                      class Order extends Base {\n  items = [];\n  count() {\n    if (this.items.length >= MAX_ITEMS) {\n      \
                      return super.name().length;\n    }\n    return this.items.length;\n  }\n}\n";

/// The comment of documentation of the cases.
const JSDOC: &str = "/**\n * The total.\n * @param items what is ordered\n */";

/// The types of TypeScript itself.
const TYPES: &str =
    "let typed: string | number | boolean | void | any | unknown | never | object = 1;\n";

/// The files of the cases: the code of each with its types where the language has them.
const FILES: [(&str, bool); 4] = [
    ("cases.ts", true),
    ("cases.tsx", true),
    ("cases.js", false),
    ("cases.jsx", false),
];

fn code_of(typed: bool) -> String {
    match typed {
        true => format!("{SCRIPT}{TYPES}"),
        false => SCRIPT.to_owned(),
    }
}

/// The style of `word` where it is first in `code` after `context`: one style for all its bytes.
fn style_in(
    code: &str,
    styles: &[(Range<usize>, HighlightStyle)],
    context: &str,
    word: &str,
) -> Option<HighlightStyle> {
    let at = code
        .find(context)
        .unwrap_or_else(|| panic!("{context:?} is in the code"));
    let start = at
        + context
            .find(word)
            .unwrap_or_else(|| panic!("{word:?} in {context:?}"));
    let style_at = |byte: usize| {
        let style = styles.iter().rev().find(|(range, _)| range.contains(&byte));
        style.map(|(_, style)| *style)
    };
    let first = style_at(start);
    let same = (start..start + word.len()).all(|byte| style_at(byte) == first);
    assert!(same, "`{word}` has more than one style");
    first
}

/// Opens the files of the cases in the theme and waits until the editor of each has colored it.
fn open_cases(
    theme: &str,
    cx: &mut TestAppContext,
) -> (Running, Vec<(&'static str, String, Styles)>) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), format!("[ui]\ntheme = \"{theme}\"\n")).unwrap();
    for (file, typed) in FILES {
        std::fs::write(profile.project().join(file), code_of(typed)).unwrap();
    }
    let running = profile.start(cx);
    let mut opened = Vec::new();
    for (file, typed) in FILES {
        running.open_file(file);
        let styles = (0..100).find_map(|_| {
            let styles = styles(&running, file).unwrap_or_default();
            let colored = styles.iter().any(|(_, style)| style.color.is_some());
            if !colored {
                running.settle();
            }
            colored.then_some(styles)
        });
        let styles = styles.unwrap_or_else(|| panic!("{file}: the editor does not color the code"));
        opened.push((file, code_of(typed), styles));
    }
    (running, opened)
}

type Styles = Vec<(Range<usize>, HighlightStyle)>;

/// What a style shows: the color and whether the letters are italic.
fn shown(style: Option<HighlightStyle>) -> (Option<String>, bool) {
    let style = style.unwrap_or_default();
    (
        style.color.map(hex),
        style.font_style == Some(gpui_kit::FontStyle::Italic),
    )
}

/// UI-12: in the dark theme TypeScript, TSX, JavaScript and JSX color as the reference does the literals `true`,
/// `false`, `null`, `undefined`, `this` and `super` and the types of TypeScript — the color of a keyword —, a
/// constant in capitals — the color of a constant, italic —, a comment of documentation — its color, italic.
#[gpui_kit::test]
fn ui12_the_scripts_color_literals_this_types_constants_and_jsdoc_as_the_reference(
    cx: &mut TestAppContext,
) {
    const KEYWORD: (&str, bool) = ("cf8e6d", false);
    let (_running, opened) = open_cases("themes.dark", cx);
    let mut problems = Vec::new();
    for (file, code, styles) in &opened {
        let mut cases = vec![
            ("= true;", "true", KEYWORD),
            ("= false;", "false", KEYWORD),
            ("= null;", "null", KEYWORD),
            ("= undefined;", "undefined", KEYWORD),
            ("this.items.length >=", "this", KEYWORD),
            ("super.name", "super", KEYWORD),
            ("const MAX_ITEMS", "MAX_ITEMS", ("c77dbb", true)),
            (">= MAX_ITEMS", "MAX_ITEMS", ("c77dbb", true)),
            (JSDOC, JSDOC, ("5f826b", true)),
        ];
        if code.contains(TYPES) {
            for word in [
                "string", "number", "boolean", "void", "any", "unknown", "never", "object",
            ] {
                cases.push((TYPES, word, KEYWORD));
            }
        }
        for (context, word, (color, italic)) in cases {
            let found = shown(style_in(code, styles, context, word));
            if found != (Some(color.to_owned()), italic) {
                problems.push(format!(
                    "{file}: `{word}`: {found:?} instead of {color}, italic {italic}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// UI-12: what the rules must not touch keeps its color: a name that starts as a literal, a name with a capital
/// and small letters, a comment and a block comment that are not documentation, the property after `this`.
#[gpui_kit::test]
fn ui12_the_neighbours_of_the_rules_keep_their_colors(cx: &mut TestAppContext) {
    let (_running, opened) = open_cases("themes.dark", cx);
    let mut problems = Vec::new();
    for (file, code, styles) in &opened {
        for (context, word, expected) in [
            ("let trueValue", "trueValue", (None, false)),
            ("const Max ", "Max", (None, false)),
            (
                "// A plain comment.",
                "// A plain comment.",
                (Some("7a7e85"), false),
            ),
            (
                "/* A block comment. */",
                "/* A block comment. */",
                (Some("7a7e85"), false),
            ),
            ("this.items.length >=", "items", (Some("c77dbb"), false)),
        ] {
            let found = shown(style_in(code, styles, context, word));
            let expected = (expected.0.map(str::to_owned), expected.1);
            if found != expected {
                problems.push(format!(
                    "{file}: `{word}`: {found:?} instead of {expected:?}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// UI-12: the light theme colors what the rules give with its own styles of the same names: a keyword, a constant,
/// a comment of documentation (which the light theme of gpui-kit colors as a comment).
#[gpui_kit::test]
fn ui12_the_light_theme_colors_the_rules_with_its_own_styles(cx: &mut TestAppContext) {
    let (running, opened) = open_cases("themes.light", cx);
    assert!(!running.theme().is_dark());
    let standard = HighlightTheme::default_light();
    let color_of = |name: &str| {
        standard
            .style
            .syntax
            .style(name)
            .and_then(|style| style.color)
            .map(hex)
    };
    let (file, code, styles) = &opened[0];
    for (context, word, name) in [
        ("= true;", "true", "keyword"),
        ("= null;", "null", "keyword"),
        ("this.items.length >=", "this", "keyword"),
        (TYPES, "string", "keyword"),
        ("const MAX_ITEMS", "MAX_ITEMS", "constant"),
        (JSDOC, JSDOC, "comment.doc"),
        ("// A plain comment.", "// A plain comment.", "comment"),
    ] {
        let found = style_in(code, styles, context, word).and_then(|style| style.color);
        assert_eq!(found.map(hex), color_of(name), "{file}: `{word}` as {name}");
    }
}
