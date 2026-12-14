//! The font of the code (UI-15, docs/decisions/0141): the family, the size and the spacing of the lines that the
//! settings of the editor give. The family and the size are the monospace font of the theme of gpui-kit, which the
//! editor, the differences, the preview of Find in Files and the terminal without a font of its own take; the core
//! puts them there when the settings change. A theme does not take them back: the themes of gpui-kit carry no font
//! (`ui15_the_font_of_the_settings_stays_when_the_theme_changes`). The spacing is the height of a line of the editor
//! ([`code_line_height`]).
//!
//! Without a value everything is as it was before the settings: the font of gpui-kit and its height of a line, 1.5
//! times the size. A value out of its range or a family this computer does not have is refused by the check of the
//! setting in the store: it is not used, and the person learns why where every other value that is not used is
//! told (the message about the files, the window Settings).

use std::{
    ops::RangeInclusive,
    sync::{Arc, OnceLock},
};

use gpui_kit::{App, Global, Pixels, SharedString, Window, component::Theme as KitTheme, font, px};
use webcyclone_core::{
    SettingsLayer, SettingsStore, ValueCheck, ValueRefusal,
    api::{settings::Settings as _, values::Value},
};

/// The family of the font of the code; empty: the standard monospace font.
pub const FONT_FAMILY_SETTING: &str = "editor.font-family";
/// In points; 0: the standard size.
pub const FONT_SIZE_SETTING: &str = "editor.font-size";
/// The height of a line in heights of the font, as in the reference; 0: the standard height, 1.5 times the size.
pub const LINE_SPACING_SETTING: &str = "editor.line-spacing";
/// The keys of the three.
pub const FONT_SETTINGS: [&str; 3] = [FONT_FAMILY_SETTING, FONT_SIZE_SETTING, LINE_SPACING_SETTING];

/// The sizes a person may choose, as those of the terminal.
pub const FONT_SIZES: RangeInclusive<f64> = 6.0..=72.0;
/// The spacings a person may choose: tighter than 0.6 the letters of two lines meet, wider than 3 a screen shows a
/// few lines.
pub const LINE_SPACINGS: RangeInclusive<f64> = 0.6..=3.0;

/// The families of the fonts of the computer, asked for the first time a family is checked: listing them takes about
/// a tenth of a second on macOS, so a person who sets no family never waits for it.
pub type InstalledFonts = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// The families a test says the computer has ([`super::with_installed_fonts`]): the test platform of GPUI knows
/// none.
pub(super) struct GivenFonts(pub(super) InstalledFonts);

impl Global for GivenFonts {}

/// The families of the computer, listed once for the process.
pub(super) fn installed_fonts(cx: &App) -> InstalledFonts {
    if let Some(given) = cx.try_global::<GivenFonts>() {
        return given.0.clone();
    }
    static LISTED: OnceLock<Vec<String>> = OnceLock::new();
    let text_system = cx.text_system().clone();
    Arc::new(move || LISTED.get_or_init(|| text_system.all_font_names()).clone())
}

/// The checks of the three settings in a store of settings (UI-15).
pub(super) fn check_values(settings: &SettingsStore, installed: InstalledFonts) {
    settings.check_values(FONT_FAMILY_SETTING, family_check(installed));
    settings.check_values(
        FONT_SIZE_SETTING,
        range_check(FONT_SIZES, "size", "6 to 72"),
    );
    settings.check_values(
        LINE_SPACING_SETTING,
        range_check(LINE_SPACINGS, "spacing", "0.6 to 3"),
    );
}

/// A number of the range or 0, which is the standard one.
fn range_check(range: RangeInclusive<f64>, what: &'static str, words: &'static str) -> ValueCheck {
    Arc::new(move |value| match value {
        Value::Number(number) if *number == 0. || range.contains(number) => Ok(()),
        _ => {
            let expected = format!("a number from {words}, or 0 for the standard {what}");
            Err(ValueRefusal {
                // A person reads the message and the fix of a problem of a file, not what is expected.
                message: format!(
                    "the {what} is {}, the editor takes {expected}",
                    shown(value)
                ),
                expected,
            })
        }
    })
}

fn family_check(installed: InstalledFonts) -> ValueCheck {
    Arc::new(move |value| {
        match value {
        Value::Text(family) if family.trim().is_empty() => Ok(()),
        Value::Text(family) if installed_name(&installed(), family).is_some() => Ok(()),
        _ => Err(ValueRefusal {
            message: format!(
                "the font family {} is not on this computer, the standard font is used; the editor takes the name \
                 of a family as Font Book shows it",
                shown(value)
            ),
            expected: "the name of a font family of this computer, as Font Book shows it, or nothing for the \
                       standard font"
                .to_owned(),
        }),
    }
    })
}

/// The name of the family as the computer writes it: a person may write `jetbrains mono`.
fn installed_name<'a>(installed: &'a [String], family: &str) -> Option<&'a String> {
    let family = family.trim();
    let exact = installed.iter().find(|name| *name == family);
    exact.or_else(|| {
        installed
            .iter()
            .find(|name| name.eq_ignore_ascii_case(family))
    })
}

fn shown(value: &Value) -> String {
    match value {
        Value::Text(text) => format!("{text:?}"),
        Value::Number(number) => number.to_string(),
        other => format!("{other:?}"),
    }
}

/// What the settings ask for, after their checks: `None` is the standard one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeFont {
    pub family: Option<SharedString>,
    pub size: Option<Pixels>,
    /// In heights of the font.
    pub spacing: Option<f32>,
}

impl Global for CodeFont {}

impl CodeFont {
    /// The values of a store; one that is not registered there, as in the window without a project, is the standard
    /// one.
    pub(super) fn read(settings: &SettingsStore, installed: &InstalledFonts) -> Self {
        let number = |key: &str| match settings.get(key.into()) {
            Ok(Value::Number(number)) if number > 0. => Some(number as f32),
            _ => None,
        };
        let family = match settings.get(FONT_FAMILY_SETTING.into()) {
            Ok(Value::Text(family)) if !family.trim().is_empty() => {
                installed_name(&installed(), &family).map(|name| SharedString::from(name.clone()))
            }
            _ => None,
        };
        Self {
            family,
            size: number(FONT_SIZE_SETTING).map(px),
            spacing: number(LINE_SPACING_SETTING),
        }
    }

    /// Whether a store has the settings and none of them comes from the file of its project: the font is one for
    /// the application, the one of the user, as the theme.
    pub(super) fn is_of_user(settings: &SettingsStore) -> bool {
        FONT_SETTINGS.iter().all(|key| match settings.origin(key) {
            Ok(origin) => origin != Some(SettingsLayer::Project),
            Err(_) => false,
        })
    }
}

/// The monospace font of gpui-kit as it was before the settings changed it, to go back to.
struct Standard {
    family: SharedString,
    size: Pixels,
}

impl Global for Standard {}

/// Puts the font into the theme of gpui-kit; the standard one where the settings have none.
pub(super) fn apply(font: CodeFont, cx: &mut App) {
    if !cx.has_global::<Standard>() {
        let kit = KitTheme::global(cx);
        let standard = Standard {
            family: kit.mono_font_family.clone(),
            size: kit.mono_font_size,
        };
        cx.set_global(standard);
    }
    let standard = cx.global::<Standard>();
    let family = font.family.clone().unwrap_or(standard.family.clone());
    let size = font.size.unwrap_or(standard.size);
    let kit = KitTheme::global(cx);
    let changed = kit.mono_font_family != family || kit.mono_font_size != size;
    let spacing_changed = cx.try_global::<CodeFont>().map(|old| old.spacing) != Some(font.spacing);
    if changed {
        KitTheme::update(cx, |kit| {
            kit.mono_font_family = family;
            kit.mono_font_size = size;
        });
    }
    cx.set_global(font);
    if spacing_changed && !changed {
        cx.refresh_windows();
    }
}

/// The height of a line of the code in the editor: the height of the font of the theme (its ascent and descent) times
/// the spacing of the settings, each rounded up to a whole pixel, as the reference does it. `None` without a spacing:
/// the editor keeps the height of gpui-kit.
pub fn code_line_height(window: &Window, cx: &App) -> Option<Pixels> {
    let spacing = cx.try_global::<CodeFont>()?.spacing?;
    let kit = KitTheme::global(cx);
    let text = window.text_system();
    let id = text.resolve_font(&font(kit.mono_font_family.clone()));
    let size = kit.mono_font_size;
    // GPUI gives the descent below the baseline as a negative number.
    let height = (text.ascent(id, size) + text.descent(id, size).abs()).ceil();
    Some((height * spacing).ceil())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(names: &[&str]) -> InstalledFonts {
        let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        Arc::new(move || names.clone())
    }

    /// UI-15: a size and a spacing of their ranges or 0, a family of the computer or nothing; the words of a refusal.
    #[test]
    fn ui15_the_checks_take_the_values_of_their_ranges_and_the_fonts_of_the_computer() {
        let size = range_check(FONT_SIZES, "size", "6 to 72");
        for taken in [0., 6., 14., 72.] {
            assert_eq!(size(&Value::Number(taken)), Ok(()), "{taken}");
        }
        for refused in [5.9, 72.5, -1.] {
            assert!(size(&Value::Number(refused)).is_err(), "{refused}");
        }
        let refusal = size(&Value::Number(200.)).unwrap_err();
        assert_eq!(
            refusal.message,
            "the size is 200, the editor takes a number from 6 to 72, or 0 for the standard size"
        );
        assert_eq!(
            refusal.expected,
            "a number from 6 to 72, or 0 for the standard size"
        );

        let spacing = range_check(LINE_SPACINGS, "spacing", "0.6 to 3");
        for taken in [0., 0.6, 1.1, 3.] {
            assert_eq!(spacing(&Value::Number(taken)), Ok(()), "{taken}");
        }
        for refused in [0.5, 3.1] {
            assert!(spacing(&Value::Number(refused)).is_err(), "{refused}");
        }

        let family = family_check(installed(&["JetBrains Mono", "Menlo"]));
        for taken in ["", "  ", "JetBrains Mono", "jetbrains mono", " Menlo "] {
            assert_eq!(family(&Value::Text(taken.into())), Ok(()), "{taken:?}");
        }
        let refusal = family(&Value::Text("JetBrains Mono NL".into())).unwrap_err();
        assert!(
            refusal.message.starts_with(
                "the font family \"JetBrains Mono NL\" is not on this computer, the standard font is used"
            ),
            "{refusal:?}"
        );
        assert_eq!(
            installed_name(&["JetBrains Mono".to_owned()], " jetbrains MONO"),
            Some(&"JetBrains Mono".to_owned())
        );
    }

    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    /// UI-15: the height of a line is the height of the font times the spacing, rounded up as the reference does. The
    /// test platform of GPUI gives every font an ascent of 1.025 and a descent of 0.275 of its size.
    #[gpui_kit::test]
    fn ui15_the_height_of_a_line_is_the_height_of_the_font_times_the_spacing(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let window = cx.add_window(|_, _| Blank);
        let height = |cx: &mut gpui_kit::TestAppContext| {
            window
                .update(cx, |_, window, cx| code_line_height(window, cx))
                .unwrap()
        };
        assert_eq!(height(cx), None, "without a spacing");
        // 14: 14.35 + 3.85 = 18.2, rounded up 19, times 1.1 = 20.9, rounded up 21.
        for (size, spacing, expected) in [(14., 1.1, 21.), (14., 1., 19.), (20., 2., 52.)] {
            cx.update(|cx| {
                let font = CodeFont {
                    family: None,
                    size: Some(px(size)),
                    spacing: Some(spacing),
                };
                apply(font, cx);
            });
            assert_eq!(height(cx), Some(px(expected)), "{size} {spacing}");
        }
        // Without the settings the font of gpui-kit comes back.
        let standard = cx.update(|cx| cx.global::<Standard>().size);
        cx.update(|cx| apply(CodeFont::default(), cx));
        assert_eq!(
            cx.update(|cx| KitTheme::global(cx).mono_font_size),
            standard
        );
        assert_eq!(height(cx), None);
    }
}
