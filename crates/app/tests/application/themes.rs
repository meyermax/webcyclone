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
