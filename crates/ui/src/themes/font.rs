//! The font of the code (UI-15, docs/decisions/0141): the family, the size and the spacing of the lines that the
//! settings of the editor give. The family and the size are the monospace font of the theme of gpui-kit, which the
//! editor, the differences, the preview of Find in Files and the terminal without a font of its own take; the core
//! puts them there when the settings change. A theme does not take them back: the themes of gpui-kit carry no font
//! (`ui15_the_font_of_the_settings_stays_when_the_theme_changes`). The spacing is the height of a line of the editor
//! ([`code_line_height`]).
//!
//! Without a value the code has the standard font (UI-20, docs/decisions/0142): JetBrains Mono NL, which comes with the
//! product, at 13, with lines of 1.2 heights of the font — the values of the reference; without that font, the
//! monospace font of gpui-kit. A family is one of the computer or one that comes with the product; `JetBrains Mono`,
//! the name the reference gives its font, is the one that comes with the product when the computer has no family of
//! that name. A value out of its range or a family neither has is refused by the check of the setting in the store:
//! it is not used, and the person learns why where every other value that is not used is told (the message about the
//! files, the window Settings).
//!
//! The font of the interface (UI-17) is put into the theme of gpui-kit here too: Inter, which comes with the product,
//! else the one of the system.

use std::{
    ops::RangeInclusive,
    sync::{Arc, OnceLock},
};

use gpui_kit::{App, Global, Pixels, SharedString, Window, component::Theme as KitTheme, font, px};

use crate::fonts::{self, CODE_FAMILY, CODE_FAMILY_OF_THE_REFERENCE, ShippedFonts, UI_FAMILY};
use webcyclone_core::{
    SettingsLayer, SettingsStore, ValueCheck, ValueRefusal,
    api::{settings::Settings as _, values::Value},
};

/// The size of the font of the code without the setting: the reference's.
pub const FONT_SIZE_STANDARD: Pixels = px(13.);
/// The height of a line of the code without the setting, in heights of the font: the reference's.
pub const LINE_SPACING_STANDARD: f32 = 1.2;
/// The family of the font of the code; empty: the standard one, JetBrains Mono NL that comes with the product.
pub const FONT_FAMILY_SETTING: &str = "editor.font-family";
/// In points; 0: the standard size, [`FONT_SIZE_STANDARD`].
pub const FONT_SIZE_SETTING: &str = "editor.font-size";
/// The height of a line in heights of the font, as in the reference; 0: the standard one, [`LINE_SPACING_STANDARD`].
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
pub(super) fn check_values(
    settings: &SettingsStore,
    installed: InstalledFonts,
    shipped: ShippedFonts,
) {
    settings.check_values(FONT_FAMILY_SETTING, family_check(installed, shipped));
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

fn family_check(installed: InstalledFonts, shipped: ShippedFonts) -> ValueCheck {
    Arc::new(move |value| {
        match value {
        Value::Text(family) if family.trim().is_empty() => Ok(()),
        Value::Text(family) if resolved_family(&installed(), family, shipped).is_some() => Ok(()),
        _ => Err(ValueRefusal {
            message: format!(
                "the font family {} is not on this computer, the standard font is used; the editor takes the name \
                 of a family as Font Book shows it",
                shown(value)
            ),
            expected: "the name of a font family of this computer, as Font Book shows it, or JetBrains Mono NL, \
                       which comes with WebCyclone, or nothing for it"
                .to_owned(),
        }),
    }
    })
}

/// The family a name stands for: one of the computer as the computer writes it — a person may write `jetbrains mono` —,
/// else one that comes with the product, also under the name the reference gives it.
fn resolved_family(installed: &[String], family: &str, shipped: ShippedFonts) -> Option<String> {
    if let Some(name) = installed_name(installed, family) {
        return Some(name.clone());
    }
    let family = family.trim();
    let mut ours = shipped.families().into_iter();
    if let Some(name) = ours.find(|name| name.eq_ignore_ascii_case(family)) {
        return Some(name.to_owned());
    }
    (shipped.code && family.eq_ignore_ascii_case(CODE_FAMILY_OF_THE_REFERENCE))
        .then(|| CODE_FAMILY.to_owned())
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
    pub(super) fn read(
        settings: &SettingsStore,
        installed: &InstalledFonts,
        shipped: ShippedFonts,
    ) -> Self {
        let number = |key: &str| match settings.get(key.into()) {
            Ok(Value::Number(number)) if number > 0. => Some(number as f32),
            _ => None,
        };
        let family = match settings.get(FONT_FAMILY_SETTING.into()) {
            Ok(Value::Text(family)) if !family.trim().is_empty() => {
                resolved_family(&installed(), &family, shipped).map(SharedString::from)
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

/// The fonts without the settings: the ones that come with the product, else the ones of gpui-kit as they were before
/// anything changed them.
struct Standard {
    family: SharedString,
    size: Pixels,
    /// Of the interface.
    ui_family: SharedString,
}

impl Global for Standard {}

/// Puts the font into the theme of gpui-kit; the standard one where the settings have none. The font of the interface
/// too.
pub(super) fn apply(font: CodeFont, cx: &mut App) {
    if !cx.has_global::<Standard>() {
        let shipped = fonts::shipped(cx);
        let kit = KitTheme::global(cx);
        let standard = Standard {
            family: match shipped.code {
                true => CODE_FAMILY.into(),
                false => kit.mono_font_family.clone(),
            },
            size: FONT_SIZE_STANDARD,
            ui_family: match shipped.ui {
                true => UI_FAMILY.into(),
                false => kit.font_family.clone(),
            },
        };
        cx.set_global(standard);
    }
    let standard = cx.global::<Standard>();
    let family = font.family.clone().unwrap_or(standard.family.clone());
    let size = font.size.unwrap_or(standard.size);
    let ui_family = standard.ui_family.clone();
    let kit = KitTheme::global(cx);
    let changed = kit.mono_font_family != family
        || kit.mono_font_size != size
        || kit.font_family != ui_family;
    let spacing_changed = cx.try_global::<CodeFont>().map(|old| old.spacing) != Some(font.spacing);
    if changed {
        KitTheme::update(cx, |kit| {
            kit.mono_font_family = family;
            kit.mono_font_size = size;
            kit.font_family = ui_family;
        });
    }
    cx.set_global(font);
    if spacing_changed && !changed {
        cx.refresh_windows();
    }
}

/// The height of a line of the code in the editor: the height of the font of the theme (its ascent and descent) times
/// the spacing of the settings, or the standard one, each rounded up to a whole pixel, as the reference does it.
/// `None` before the font of the settings is applied: the editor keeps the height of gpui-kit.
pub fn code_line_height(window: &Window, cx: &App) -> Option<Pixels> {
    let spacing = cx.try_global::<CodeFont>()?.spacing;
    let spacing = spacing.unwrap_or(LINE_SPACING_STANDARD);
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

        // Without the fonts that come with the product: the families of the computer only.
        let family = family_check(
            installed(&["JetBrains Mono", "Menlo"]),
            ShippedFonts::default(),
        );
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

    /// UI-20: the font of the code that comes with the product is a family the editor takes on a computer that does
    /// not have it, also under the name the reference gives it; a family of that name on the computer is the
    /// computer's. Without the font loaded neither name is taken.
    #[test]
    fn ui20_the_font_that_comes_with_the_product_is_taken_where_the_computer_has_none() {
        let shipped = ShippedFonts {
            ui: true,
            code: true,
        };
        let menlo = ["Menlo".to_owned()];
        let resolved =
            |installed: &[String], name: &str, shipped| resolved_family(installed, name, shipped);
        assert_eq!(
            resolved(&menlo, "JetBrains Mono NL", shipped).as_deref(),
            Some(CODE_FAMILY)
        );
        assert_eq!(
            resolved(&menlo, "jetbrains mono nl", shipped).as_deref(),
            Some(CODE_FAMILY)
        );
        assert_eq!(
            resolved(&menlo, "JetBrains Mono", shipped).as_deref(),
            Some(CODE_FAMILY)
        );
        assert_eq!(
            resolved(&menlo, "Inter", shipped).as_deref(),
            Some(UI_FAMILY)
        );
        assert_eq!(resolved(&menlo, "menlo", shipped).as_deref(), Some("Menlo"));
        let with_mono = ["JetBrains Mono".to_owned()];
        assert_eq!(
            resolved(&with_mono, "JetBrains Mono", shipped).as_deref(),
            Some("JetBrains Mono")
        );
        let none = ShippedFonts::default();
        assert_eq!(resolved(&menlo, "JetBrains Mono NL", none), None);
        assert_eq!(resolved(&menlo, "JetBrains Mono", none), None);

        let family = family_check(installed(&["Menlo"]), shipped);
        for taken in ["JetBrains Mono NL", "JetBrains Mono", "Menlo"] {
            assert_eq!(family(&Value::Text(taken.into())), Ok(()), "{taken:?}");
        }
        assert!(family(&Value::Text("No Such Mono".into())).is_err());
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
        assert_eq!(
            height(cx),
            None,
            "before the font of the settings is applied"
        );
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
        // Without the settings the standard font comes back (UI-20): 13, 13.325 + 3.575 = 16.9, rounded up 17, times
        // the standard 1.2 = 20.4, rounded up 21.
        cx.update(|cx| apply(CodeFont::default(), cx));
        assert_eq!(
            cx.update(|cx| KitTheme::global(cx).mono_font_size),
            FONT_SIZE_STANDARD
        );
        assert_eq!(FONT_SIZE_STANDARD, px(13.));
        assert_eq!(LINE_SPACING_STANDARD, 1.2);
        assert_eq!(height(cx), Some(px(21.)));
    }

    /// The fonts of the theme after the standard font is applied, with the fonts that come with the product loaded or
    /// not; and the ones gpui-kit had before.
    fn standard_fonts(
        shipped: bool,
        cx: &mut gpui_kit::TestAppContext,
    ) -> ((String, String, Pixels), (String, String)) {
        cx.update(gpui_kit::init);
        let before = cx.update(|cx| {
            let kit = KitTheme::global(cx);
            (
                kit.font_family.to_string(),
                kit.mono_font_family.to_string(),
            )
        });
        cx.update(|cx| {
            cx.set_global(ShippedFonts {
                ui: shipped,
                code: shipped,
            });
            apply(CodeFont::default(), cx);
        });
        let after = cx.update(|cx| {
            let kit = KitTheme::global(cx);
            let fonts = (
                kit.font_family.to_string(),
                kit.mono_font_family.to_string(),
            );
            (fonts.0, fonts.1, kit.mono_font_size)
        });
        (after, before)
    }

    /// UI-17, UI-20: with the fonts that come with the product the interface has Inter and the code JetBrains Mono NL
    /// at 13.
    #[gpui_kit::test]
    fn ui17_ui20_the_fonts_that_come_with_the_product_are_the_standard_ones(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (after, _) = standard_fonts(true, cx);
        assert_eq!(
            after,
            (UI_FAMILY.to_owned(), CODE_FAMILY.to_owned(), px(13.))
        );
    }

    /// UI-17, UI-20: without them — they did not load — the font of the system and the monospace font of gpui-kit
    /// stay, and nothing fails.
    #[gpui_kit::test]
    fn ui17_ui20_without_the_fonts_the_ones_there_were_stay(cx: &mut gpui_kit::TestAppContext) {
        let ((ui, code, size), (system, mono)) = standard_fonts(false, cx);
        assert_eq!((ui, code), (system, mono));
        assert_eq!(size, px(13.));
    }
}
