//! The font of the code (UI-15, docs/decisions/0141): the settings `editor.font-family`, `editor.font-size` and
//! `editor.line-spacing` in a running application. The test platform of GPUI has no fonts: the families of the
//! computer are given (`with_installed_fonts`), and every font has an ascent of 1.025 and a descent of 0.275 of its
//! size, so the height of a font of 14 is 18.2, rounded up 19.

use std::ops::Range;

use gpui_kit::{Pixels, TestAppContext, px};
use webcyclone_core::{
    SettingsLayer,
    api::{settings::Settings as _, values::Value},
};
use webcyclone_ui::{
    FONT_FAMILY_SETTING, FONT_SIZE_SETTING, LINE_SPACING_SETTING, with_installed_fonts,
};

use crate::support::{FILE, OTHER_FILE, Profile, Running};

/// Forty numbered lines: enough for rows that are stacked and scrolled.
fn lines() -> String {
    (0..40)
        .map(|line| format!("let line{line} = {line};\n"))
        .collect()
}

/// The application with the families `JetBrains Mono` and `Menlo` on the computer, the settings of the user `settings`
/// and [`FILE`] open.
fn start(settings: &str, cx: &mut TestAppContext) -> Running {
    let profile = Profile::new();
    std::fs::write(profile.settings(), settings).unwrap();
    std::fs::write(profile.project().join(FILE), lines()).unwrap();
    std::fs::write(profile.project().join(OTHER_FILE), lines()).unwrap();
    let running = profile.start(cx);
    let families = vec!["JetBrains Mono".into(), "Menlo".into()];
    running.update(|_, cx| with_installed_fonts(families, cx));
    running.settle();
    running.open_file(FILE);
    running
}

/// The standard height of a line (UI-20, docs/decisions/0142): the height of the font — 1.3 of its size here, in whole
/// pixels — times 1.2, rounded up: 21 for the standard 13.
fn standard_height(size: Pixels) -> Pixels {
    ((size * 1.3).ceil() * 1.2).ceil()
}

/// The monospace font of gpui-kit: the one of the editor, the differences and the terminal without its own.
fn code_font(running: &Running) -> (String, Pixels) {
    let theme = running.theme();
    (theme.mono_font_family.to_string(), theme.mono_font_size)
}

fn line_height(running: &Running, path: &str) -> Pixels {
    let tab = running.tab(path).expect("open");
    let cx = running.cx.borrow();
    cx.read(|cx| {
        let editor = tab.read(cx).editor().read(cx);
        editor.line_height().expect("laid out")
    })
}

/// Where the editor draws a range of the text, in the window.
fn bounds_of(running: &Running, range: Range<usize>) -> gpui_kit::Bounds<Pixels> {
    let tab = running.tab(FILE).expect("open");
    let cx = running.cx.borrow();
    cx.read(|cx| {
        let editor = tab.read(cx).editor().read(cx);
        editor.range_to_bounds(&range).expect("laid out")
    })
}

fn line_start(row: usize) -> usize {
    lines().lines().take(row).map(|line| line.len() + 1).sum()
}

fn set(running: &Running, key: &str, value: impl Into<Value>) {
    let set = running.app.settings.set(SettingsLayer::User, key, value);
    set.unwrap().detach();
    running.settle();
}

/// UI-15, UI-20: without the settings the font of the code is the standard one: JetBrains Mono NL, which comes with the
/// product, at 13, lines of 1.2 heights of the font (docs/decisions/0142; before it, the monospace font of gpui-kit
/// with lines 1.5 times the size).
#[gpui_kit::test]
fn ui15_ui20_without_the_settings_the_font_of_the_code_is_the_standard_one(
    cx: &mut TestAppContext,
) {
    let running = start("", cx);
    let (family, size) = code_font(&running);
    assert_eq!(size, px(13.));
    assert_eq!(family, webcyclone_ui::fonts::CODE_FAMILY);
    assert_eq!(line_height(&running, FILE), standard_height(size));
    assert_eq!(standard_height(size), px(21.));
    for key in [FONT_FAMILY_SETTING, FONT_SIZE_SETTING, LINE_SPACING_SETTING] {
        let default = running.app.settings.get(key.into()).unwrap();
        assert!(
            matches!(&default, Value::Text(text) if text.is_empty())
                || default == Value::Number(0.),
            "{key}: {default:?}"
        );
    }
}

/// UI-15: the three lines of the owner give JetBrains Mono 14 with lines 1.1 times the height of the font, in the editor
/// that is open and in a new one, without a restart; the terminal without a font of its own takes it too; without
/// the lines the standard font comes back.
#[gpui_kit::test]
fn ui15_the_font_of_the_settings_is_the_font_of_every_editor_at_once(cx: &mut TestAppContext) {
    let running = start("", cx);
    let standard = (code_font(&running), line_height(&running, FILE));

    set(&running, FONT_FAMILY_SETTING, "JetBrains Mono");
    set(&running, FONT_SIZE_SETTING, 14.);
    set(&running, LINE_SPACING_SETTING, 1.1);
    assert_eq!(code_font(&running), ("JetBrains Mono".to_owned(), px(14.)));
    // 19 × 1.1 = 20.9, rounded up.
    assert_eq!(
        line_height(&running, FILE),
        px(21.),
        "the editor that was open"
    );
    running.open_file(OTHER_FILE);
    assert_eq!(line_height(&running, OTHER_FILE), px(21.), "a new editor");
    #[cfg(feature = "builtin-terminal")]
    {
        let cx = running.cx.borrow();
        let terminal = cx.read(|cx| {
            let settings = webcyclone_builtin_terminal::settings::Settings::default();
            webcyclone_builtin_terminal::views::font(&settings, cx)
        });
        assert_eq!(terminal, ("JetBrains Mono".into(), px(14.)), "the terminal");
    }

    // A person writes the name as they like it: the computer's is used.
    set(&running, FONT_FAMILY_SETTING, "jetbrains mono");
    assert_eq!(code_font(&running).0, "JetBrains Mono");

    for key in [FONT_FAMILY_SETTING, FONT_SIZE_SETTING, LINE_SPACING_SETTING] {
        running
            .app
            .settings
            .reset(SettingsLayer::User, key)
            .unwrap()
            .detach();
    }
    running.settle();
    assert_eq!(
        (code_font(&running), line_height(&running, OTHER_FILE)),
        standard
    );
    // A tab behind the other one is laid out again when it is shown.
    running.open_file(FILE);
    assert_eq!(line_height(&running, FILE), standard.1);
}

/// UI-15: a family the computer does not have leaves the standard font, and the person is told why where every value
/// that is not used is told; the application goes on.
#[gpui_kit::test]
fn ui15_a_family_the_computer_does_not_have_leaves_the_standard_font_and_says_why(
    cx: &mut TestAppContext,
) {
    let running = start(
        "[editor]\nfont-family = \"No Such Mono\"\nfont-size = 14\n",
        cx,
    );
    let (family, size) = code_font(&running);
    assert_ne!(family, "No Such Mono");
    assert_eq!(size, px(14.), "the size is used all the same");
    assert_eq!(
        running.app.settings.get(FONT_FAMILY_SETTING.into()),
        Ok(Value::Text(String::new())),
        "the default is used"
    );
    let messages = running.messages().join("\n");
    assert!(
        messages.contains(
            "setting editor.font-family: the font family \"No Such Mono\" is not on this computer, the standard \
             font is used"
        ),
        "{messages}"
    );
    let set = running
        .app
        .settings
        .set(SettingsLayer::User, FONT_FAMILY_SETTING, "Other Mono");
    let error = set.err().expect("refused");
    assert_eq!(error.code, "settings.value-refused");
    assert!(
        error.expected.contains("a font family of this computer"),
        "{error}"
    );
    // The editor draws its text.
    assert!(line_height(&running, FILE) > px(0.));
}

/// UI-15: a size or a spacing out of its range is refused with its own words, by a set and in the file.
#[gpui_kit::test]
fn ui15_a_size_or_a_spacing_out_of_its_range_is_refused_with_its_words(cx: &mut TestAppContext) {
    let running = start("[editor]\nline-spacing = 5\n", cx);
    let messages = running.messages().join("\n");
    assert!(
        messages.contains("setting editor.line-spacing: the spacing is 5"),
        "{messages}"
    );
    let size = running.theme().mono_font_size;
    assert_eq!(line_height(&running, FILE), standard_height(size));
    for (key, value, message, expected) in [
        (
            FONT_SIZE_SETTING,
            200.,
            "the size is 200, the editor takes a number from 6 to 72, or 0 for the standard size",
            "a number from 6 to 72, or 0 for the standard size",
        ),
        (
            LINE_SPACING_SETTING,
            0.3,
            "the spacing is 0.3, the editor takes a number from 0.6 to 3, or 0 for the standard spacing",
            "a number from 0.6 to 3, or 0 for the standard spacing",
        ),
    ] {
        let error = running
            .app
            .settings
            .set(SettingsLayer::User, key, value)
            .err()
            .expect("refused");
        assert_eq!(
            (
                error.code.as_str(),
                error.message.as_str(),
                error.expected.as_str()
            ),
            ("settings.value-refused", message, expected),
            "{key}"
        );
    }
}

/// UI-15: with another size and spacing the lines are stacked at the height of a line, the caret is in its line, a
/// screen holds fewer of them, and a scroll by lines moves by that height.
#[gpui_kit::test]
fn ui15_the_lines_and_the_caret_keep_their_places_at_another_size_and_spacing(
    cx: &mut TestAppContext,
) {
    let running = start("", cx);
    let rows_before = visible_rows(&running);
    set(&running, FONT_SIZE_SETTING, 20.);
    set(&running, LINE_SPACING_SETTING, 2.);
    // 20: 20.5 + 5.5 = 26, times 2.
    let height = line_height(&running, FILE);
    assert_eq!(height, px(52.));
    let top = bounds_of(&running, 0..0).origin.y;
    for row in 1..6 {
        let row_top = bounds_of(&running, line_start(row)..line_start(row))
            .origin
            .y;
        assert_eq!(row_top - top, height * row as f32, "row {row}");
    }
    let tab = running.tab(FILE).unwrap();
    let at = line_start(3) + 4;
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(at..at, cx));
    });
    running.settle();
    let line = bounds_of(&running, at..at);
    let caret = {
        let cx = running.cx.borrow();
        cx.read(|cx| {
            let editor = tab.read(cx).editor().read(cx);
            let geometry = editor.prepaint_caret_geometry().expect("drawn");
            let mut caret = geometry.cursor_bounds();
            caret.origin.y += geometry.scroll_offset().y;
            caret
        })
    };
    assert!(
        caret.top() >= line.top() - px(0.5) && caret.bottom() <= line.top() + height + px(0.5),
        "the caret {caret:?} in its line {line:?} of {height:?}"
    );
    let rows_after = visible_rows(&running);
    assert!(
        rows_after < rows_before,
        "a screen holds fewer lines: {rows_before} then {rows_after}"
    );
}

fn visible_rows(running: &Running) -> usize {
    let tab = running.tab(FILE).unwrap();
    let cx = running.cx.borrow();
    cx.read(|cx| {
        let editor = tab.read(cx).editor().read(cx);
        editor.visible_row_range().expect("laid out").len()
    })
}

/// UI-15: a theme brings a font of its own to gpui-kit; the font of the settings stays after the theme changes.
#[cfg(feature = "builtin-themes")]
#[gpui_kit::test]
fn ui15_the_font_of_the_settings_stays_when_the_theme_changes(cx: &mut TestAppContext) {
    let running = start("", cx);
    set(&running, FONT_FAMILY_SETTING, "JetBrains Mono");
    set(&running, FONT_SIZE_SETTING, 14.);
    set(&running, LINE_SPACING_SETTING, 1.1);
    for theme in ["themes.dark", "themes.light", ""] {
        set(&running, "ui.theme", theme);
        assert_eq!(running.theme().is_dark(), theme == "themes.dark", "{theme}");
        assert_eq!(
            (code_font(&running), line_height(&running, FILE)),
            (("JetBrains Mono".to_owned(), px(14.)), px(21.)),
            "{theme:?}"
        );
    }
}

/// UI-20: the font of the code that comes with the product is there where the computer does not have it: a computer
/// with Menlo only. Its name in the settings is taken without a word, and so is the name the reference gives it; the
/// owner's three lines work there.
#[gpui_kit::test]
fn ui20_the_font_that_comes_with_the_product_is_there_without_the_one_of_the_computer(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    std::fs::write(
        profile.settings(),
        "[editor]\nfont-family = \"JetBrains Mono\"\nfont-size = 14\nline-spacing = 1.1\n",
    )
    .unwrap();
    std::fs::write(profile.project().join(FILE), lines()).unwrap();
    let running = profile.start(cx);
    running.update(|_, cx| with_installed_fonts(vec!["Menlo".into()], cx));
    running.settle();
    running.open_file(FILE);
    assert_eq!(
        code_font(&running),
        (webcyclone_ui::fonts::CODE_FAMILY.to_owned(), px(14.)),
        "the owner's lines"
    );
    // 14: 19 × 1.1 = 20.9, rounded up.
    assert_eq!(line_height(&running, FILE), px(21.));
    set(&running, FONT_FAMILY_SETTING, "JetBrains Mono NL");
    assert_eq!(code_font(&running).0, webcyclone_ui::fonts::CODE_FAMILY);
    let messages = running.messages().join("\n");
    assert!(!messages.contains("font-family"), "{messages}");
    // A family of the computer is the computer's (not Menlo: the test platform has no fonts, and gpui-kit puts another
    // one in place of its own Menlo).
    running.update(|_, cx| with_installed_fonts(vec!["Menlo".into(), "Fira Code".into()], cx));
    set(&running, FONT_FAMILY_SETTING, "Fira Code");
    assert_eq!(code_font(&running).0, "Fira Code");
}
