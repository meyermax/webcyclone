//! The fonts the program carries (UI-17, UI-15, docs/decisions/0141, 0142): Inter for the interface and JetBrains Mono
//! NL for the code, and IBM Plex Mono to choose for the code (RS-3: Rune carries it for the web only, so the file is
//! here), under the SIL Open Font License (`assets/fonts`, the texts of the licenses beside them). Rune is
//! given them in place of its own Inter, so a headless picture and the window have the same letters.
//!
//! The font of the code is the one of the settings `editor.font-family`, `editor.font-size` and `editor.line-spacing`
//! ([`CodeFont`]), with the checks and the words of `main` (`crates/ui/src/themes/font.rs` there): the family is put
//! behind the monospaced slot of Rune, so the editor, the texts of the tool windows and a terminal without a font of its
//! own take it at once. A family is one of the computer or one the program carries; [`code_families`] lists what a
//! person chooses from. The interface has a font of its own to choose, `ui.font-family` (U58, docs/decisions/0192).

use std::{ops::RangeInclusive, sync::Arc};

use rune::{
    TextStyle, Tx,
    text::{LineHeightMode, RichLayoutOptions},
};
use webcyclone_core::{
    Runtime, SettingChange, SettingsStore, ValueCheck, ValueRefusal,
    api::{settings::Settings as _, values::Value},
};

use webcyclone_view_api::dates;

use crate::bell::{Bell, Inbox, forward};

/// The files, for `AppSpec::fonts`.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Italic.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
];

/// The family of the interface and the one of the code.
pub const FAMILIES: (&str, &str) = (UI_FAMILY, CODE_FAMILY);
const UI_FAMILY: &str = "Inter";
/// The standard family of the code, which the program carries, and its size.
pub use webcyclone_view_api::{CODE_FAMILY, CODE_SIZE};
/// The other family of the code the program carries (RS-3).
pub const OTHER_CODE_FAMILY: &str = "IBM Plex Mono";
/// The name the reference gives the font of its code: the one the program carries, where the computer has no family of
/// that name.
const CODE_FAMILY_OF_THE_REFERENCE: &str = "JetBrains Mono";

/// The family of the font of the interface; empty: the standard one. Its size is the zoom of the window.
pub const UI_FONT_SETTING: &str = "ui.font-family";
/// The family of the font of the code; empty: the standard one.
pub const FONT_FAMILY_SETTING: &str = "editor.font-family";
/// In points; 0: the standard size, [`CODE_SIZE`].
pub const FONT_SIZE_SETTING: &str = "editor.font-size";
/// The height of a line in heights of the font; 0: the standard one, [`LINE_SPACING_STANDARD`].
pub const LINE_SPACING_SETTING: &str = "editor.line-spacing";
/// The keys of the three.
pub const FONT_SETTINGS: [&str; 3] = [FONT_FAMILY_SETTING, FONT_SIZE_SETTING, LINE_SPACING_SETTING];

/// Whether the signs a font joins, such as `=>` and `!==`, are drawn as one (E51, docs/decisions/0180). The family the
/// program carries has none of them: a person who wants them chooses one that has.
pub const LIGATURES_SETTING: &str = "editor.ligatures";
/// The features of a font that join its signs; Rune keeps them off for the letters of one width.
const LIGATURES: &str = "'liga' 1, 'calt' 1";
/// A text with more lines is drawn without them: where every letter has a cell of its own, Rune need not shape the lines.
const LIGATURES_TO: usize = 2_000;

pub const LINE_SPACING_STANDARD: f32 = 1.2;
/// The sizes a person may choose, as those of the terminal.
const FONT_SIZES: RangeInclusive<f64> = 6.0..=72.0;
/// The spacings a person may choose: tighter the letters of two lines meet, wider a screen shows a few lines.
const LINE_SPACINGS: RangeInclusive<f64> = 0.6..=3.0;

/// The families a person chooses the font of the code from, for the list of the settings window (RS-3): the ones the
/// program carries first, the standard one before the other, then the monospaced ones of the computer by their names. A
/// setting takes any family of the computer, as in `main`. The first call of the process asks the system, some
/// milliseconds: not on the thread that draws.
pub fn code_families() -> Vec<String> {
    Families::of_the_computer().code
}

/// What the fonts of the settings window are chosen from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Families {
    pub code: Vec<String>,
    pub interface: Vec<String>,
}

impl Families {
    /// The ones the program carries: what there is before the system named its own.
    pub fn carried() -> Self {
        Self {
            code: CARRIED.map(str::to_owned).into(),
            interface: vec![UI_FAMILY.to_owned()],
        }
    }

    /// The ones of the computer too, as [`code_families`] says it. A family whose name begins with a dot is one of the
    /// system, which Font Book does not show either.
    pub fn of_the_computer() -> Self {
        let installed = rune::text::installed_families().iter();
        let installed = installed.map(|family| (family.name(), family.monospace()));
        Self::with(&installed.collect::<Vec<_>>())
    }

    /// The ones the program carries and the installed ones, each with whether its letters are of one width. A family that
    /// the program carries may be installed too: it is one line of the list.
    fn with(installed: &[(&str, bool)]) -> Self {
        let mut families = Self::carried();
        for (name, is_monospaced) in installed {
            if *is_monospaced && !CARRIED.contains(name) {
                families.code.push((*name).to_owned());
            }
            if *name != UI_FAMILY && !name.starts_with('.') {
                families.interface.push((*name).to_owned());
            }
        }
        families
    }
}

/// The families of the code the program carries.
pub const CARRIED: [&str; 2] = [CODE_FAMILY, OTHER_CODE_FAMILY];

fn installed() -> Vec<String> {
    let families = rune::text::installed_families().iter();
    families.map(|family| family.name().to_owned()).collect()
}

/// The family a name stands for: one of the computer as the computer writes it — a person may write `ibm plex mono` —,
/// else one the program carries, also under the name the reference gives it.
fn resolved(installed: &[String], family: &str) -> Option<String> {
    let family = family.trim();
    let same = |name: &&String| name.eq_ignore_ascii_case(family);
    let found = installed
        .iter()
        .find(|name| *name == family)
        .or_else(|| installed.iter().find(same));
    if let Some(found) = found {
        return Some(found.clone());
    }
    let carried = [
        (CODE_FAMILY, CODE_FAMILY),
        (CODE_FAMILY_OF_THE_REFERENCE, CODE_FAMILY),
        (OTHER_CODE_FAMILY, OTHER_CODE_FAMILY),
        (UI_FAMILY, UI_FAMILY),
    ];
    carried
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(family))
        .map(|(_, carried)| (*carried).to_owned())
}

/// The checks of the settings of the fonts (UI-15): a value they refuse is not used, and the person learns why where every
/// value that is not used is told.
pub fn check_values(settings: &SettingsStore) {
    settings.check_values(FONT_FAMILY_SETTING, family_check(installed, CODE_FAMILY));
    settings.check_values(UI_FONT_SETTING, family_check(installed, UI_FAMILY));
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

/// The families of the computer are asked for only for a name that is written: a person without the setting never waits
/// for them. `standard` is the family the program carries for this font.
fn family_check(installed: fn() -> Vec<String>, standard: &'static str) -> ValueCheck {
    Arc::new(move |value| match value {
        Value::Text(family) if family.trim().is_empty() => Ok(()),
        Value::Text(family) if resolved(&installed(), family).is_some() => Ok(()),
        _ => Err(ValueRefusal {
            message: format!(
                "the font family {} is not on this computer, the standard font is used; the editor takes the name \
                 of a family as Font Book shows it",
                shown(value)
            ),
            expected: format!(
                "the name of a font family of this computer, as Font Book shows it, or {standard}, \
                 which comes with WebCyclone, or nothing for it"
            ),
        }),
    })
}

fn shown(value: &Value) -> String {
    match value {
        Value::Text(text) => format!("{text:?}"),
        Value::Number(number) => number.to_string(),
        other => format!("{other:?}"),
    }
}

/// The dates are written as the settings say from now on; whether they were written otherwise.
pub fn choose_dates(settings: &SettingsStore) -> bool {
    match settings.get(dates::SETTING.into()) {
        Ok(Value::Text(format)) => dates::choose(&format),
        _ => false,
    }
}

/// The family of the interface, as the settings give it.
pub fn interface_family(settings: &SettingsStore) -> String {
    family_of(settings, UI_FONT_SETTING, UI_FAMILY)
}

fn family_of(settings: &SettingsStore, key: &str, standard: &str) -> String {
    let family = match settings.get(key.into()) {
        Ok(Value::Text(family)) if !family.trim().is_empty() => resolved(&installed(), &family),
        _ => None,
    };
    family.unwrap_or_else(|| standard.to_owned())
}

/// Puts the families behind the slots of the window; the standard ones draw what they have no letters for. Costs nothing
/// when they are there already.
pub fn put(interface: &str, code: &CodeFont, tx: &mut Tx) {
    let quoted = |family: &str| format!("\"{}\"", family.replace(['"', '\\'], ""));
    let interface = match interface {
        UI_FAMILY => UI_FAMILY.to_owned(),
        other => format!("{}, {}", quoted(other), quoted(UI_FAMILY)),
    };
    let code = format!("{}, {}", quoted(&code.family), quoted(CODE_FAMILY));
    tx.set_font_families(interface, code);
}

/// The font of the code, as the settings give it.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeFont {
    pub family: String,
    /// In points.
    pub size: f32,
    /// The height of a line in heights of the font.
    pub spacing: f32,
    pub has_ligatures: bool,
}

impl Default for CodeFont {
    fn default() -> Self {
        Self {
            family: CODE_FAMILY.into(),
            size: CODE_SIZE,
            spacing: LINE_SPACING_STANDARD,
            has_ligatures: false,
        }
    }
}

impl CodeFont {
    /// The values of the settings of a project, after their checks.
    pub fn read(settings: &SettingsStore) -> Self {
        let number = |key: &str, standard: f32| match settings.get(key.into()) {
            Ok(Value::Number(number)) if number > 0. => number as f32,
            _ => standard,
        };
        Self {
            family: family_of(settings, FONT_FAMILY_SETTING, CODE_FAMILY),
            size: number(FONT_SIZE_SETTING, CODE_SIZE),
            spacing: number(LINE_SPACING_SETTING, LINE_SPACING_STANDARD),
            has_ligatures: settings.get(LIGATURES_SETTING.into()) == Ok(Value::Boolean(true)),
        }
    }

    /// A size some points larger or smaller, one of those a person may choose (E50, docs/decisions/0180).
    pub fn resized(size: f32, by: f32) -> f32 {
        let (least, most) = (*FONT_SIZES.start() as f32, *FONT_SIZES.end() as f32);
        (size + by).clamp(least, most)
    }

    /// The style of the lines of a text of `lines` lines: with the signs joined when a person wants that.
    pub fn style_of(&self, lines: usize) -> TextStyle {
        let style = self.style();
        match self.has_ligatures && lines <= LIGATURES_TO {
            true => style.features(LIGATURES),
            false => style,
        }
    }

    /// The style of a line of the code. Its height is the height of the font — its ascent and descent, as the font has
    /// them — times the spacing, each rounded up to a whole point, as the reference does it. Inside of the view: the
    /// fonts of the window measure it.
    pub fn style(&self) -> TextStyle {
        /// Rune rounds the ascent and the descent to whole points each: at this size that is a thousandth of the font.
        const MEASURED_AT: f32 = 1000.;
        let measured = TextStyle::new(MEASURED_AT, 400.).mono();
        let options = RichLayoutOptions::default().line_height_mode(LineHeightMode::FontMetrics);
        let lines = rune::text::measure_line_metrics_with("x", measured, None, options);
        let font = lines
            .first()
            .map_or(1.32, |line| (line.line_height - 1.) / MEASURED_AT);
        let style = TextStyle::new(self.size, 400.).mono();
        style.lh(((font * self.size).ceil() * self.spacing).ceil())
    }
}

/// Hears of the changes of the settings of the fonts, and of the one of the dates ([`dates`]).
pub struct FontChanges(Inbox<SettingChange>);

impl FontChanges {
    pub fn follow(settings: &SettingsStore, runtime: &dyn Runtime, bell: &Bell) -> Self {
        Self(forward(runtime, bell, settings.subscribe(), |changes| {
            Box::pin(changes.next())
        }))
    }

    /// Whether one of these settings changed since the last call.
    pub fn changed(&self) -> bool {
        let changes = self.0.drain();
        changes.iter().any(|change| {
            let key = change.key.as_str();
            FONT_SETTINGS.contains(&key)
                || [LIGATURES_SETTING, UI_FONT_SETTING, dates::SETTING].contains(&key)
        })
    }
}

#[cfg(test)]
mod tests;
