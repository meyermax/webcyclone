//! The fonts that come with the product (docs/decisions/0142): Inter for the interface (UI-17) and JetBrains Mono NL
//! for the code (UI-20). They are compiled into the program and given to the text system of the process at the
//! start: only WebCyclone sees them, nothing is installed on the computer. Inter is the font of the interface of the
//! reference; JetBrains Mono NL is JetBrains Mono without ligatures, which the reference leaves off by default.
//!
//! A font that does not load leaves its place to the one there was before: the font of the system for the interface,
//! the monospace font of gpui-kit for the code. Nothing fails for it.
//!
//! Sources, versions and checksums are in `NOTICE` and in the record of the decision.

use std::borrow::Cow;

use gpui_kit::{App, Global};

/// The family of the font of the interface.
pub const UI_FAMILY: &str = "Inter";

/// The family of the font of the code when the settings name none.
pub const CODE_FAMILY: &str = "JetBrains Mono NL";

/// The name the reference gives its font of the code: without such a family on the computer, it is the one that
/// comes with the product.
pub const CODE_FAMILY_OF_THE_REFERENCE: &str = "JetBrains Mono";

/// Inter 4.1 (https://github.com/rsms/inter, release v4.1): regular, semibold and bold, the weights the interface
/// uses.
const UI_FONTS: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
];

/// JetBrains Mono NL 2.304 (https://github.com/JetBrains/JetBrainsMono, release v2.304): regular, italic, bold and
/// bold italic, the styles the highlighter of the code uses.
const CODE_FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Italic.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-BoldItalic.ttf"),
];

/// Which of the fonts that come with the product the text system has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShippedFonts {
    /// Inter.
    pub ui: bool,
    /// JetBrains Mono NL.
    pub code: bool,
}

impl Global for ShippedFonts {}

impl ShippedFonts {
    /// The families that are there, for the check of the family of the code.
    pub fn families(self) -> Vec<&'static str> {
        let ui = self.ui.then_some(UI_FAMILY);
        let code = self.code.then_some(CODE_FAMILY);
        ui.into_iter().chain(code).collect()
    }
}

/// Gives the fonts to the text system, once for the process.
pub fn load(cx: &mut App) -> ShippedFonts {
    if let Some(loaded) = cx.try_global::<ShippedFonts>() {
        return *loaded;
    }
    let add = |fonts: &[&'static [u8]], cx: &App| {
        let fonts = fonts.iter().map(|font| Cow::Borrowed(*font)).collect();
        cx.text_system().add_fonts(fonts).is_ok()
    };
    let shipped = ShippedFonts {
        ui: add(&UI_FONTS, cx),
        code: add(&CODE_FONTS, cx),
    };
    cx.set_global(shipped);
    shipped
}

/// The fonts the text system was given; none before [`load`].
pub fn shipped(cx: &App) -> ShippedFonts {
    cx.try_global::<ShippedFonts>().copied().unwrap_or_default()
}

/// The bytes of the fonts, for a test of what they are.
pub fn files() -> (Vec<&'static [u8]>, Vec<&'static [u8]>) {
    (UI_FONTS.to_vec(), CODE_FONTS.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tables of an OpenType file: tag, offset.
    fn tables(font: &[u8]) -> Vec<([u8; 4], usize)> {
        let count = u16::from_be_bytes([font[4], font[5]]) as usize;
        (0..count)
            .map(|index| {
                let record = &font[12 + 16 * index..28 + 16 * index];
                let tag = [record[0], record[1], record[2], record[3]];
                let offset = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
                (tag, offset as usize)
            })
            .collect()
    }

    fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        let (_, offset) = tables(font).into_iter().find(|(found, _)| found == tag)?;
        Some(&font[offset..])
    }

    fn u16_at(bytes: &[u8], at: usize) -> usize {
        u16::from_be_bytes([bytes[at], bytes[at + 1]]) as usize
    }

    /// The tags of the features of the table of substitutions: where ligatures are.
    fn substitutions(font: &[u8]) -> Vec<String> {
        let Some(gsub) = table(font, b"GSUB") else {
            return Vec::new();
        };
        let list = &gsub[u16_at(gsub, 6)..];
        (0..u16_at(list, 0))
            .map(|index| String::from_utf8_lossy(&list[2 + 6 * index..6 + 6 * index]).into_owned())
            .collect()
    }

    /// A name of the table of names in the platform Windows, UTF-16.
    fn name(font: &[u8], id: usize) -> Option<String> {
        let names = table(font, b"name")?;
        let strings = u16_at(names, 4);
        (0..u16_at(names, 2)).find_map(|index| {
            let record = 6 + 12 * index;
            let field = |at: usize| u16_at(names, record + at);
            (field(0) == 3 && field(6) == id).then(|| {
                let start = strings + field(10);
                let bytes = &names[start..start + field(8)];
                let units: Vec<u16> = bytes
                    .chunks(2)
                    .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            })
        })
    }

    /// The family as the system groups it: the typographic family when there is one.
    fn family(font: &[u8]) -> String {
        name(font, 16).or_else(|| name(font, 1)).expect("a family")
    }

    /// UI-17, UI-20: the files are the fonts they are said to be — Inter for the interface, JetBrains Mono NL for the
    /// code —, of the versions `NOTICE` names.
    #[test]
    fn ui17_ui20_the_files_are_inter_and_jetbrains_mono_nl_of_their_versions() {
        let (ui, code) = files();
        assert_eq!(ui.len(), 3);
        assert_eq!(code.len(), 4);
        for font in ui {
            assert_eq!(family(font), UI_FAMILY);
            let version = name(font, 5).unwrap();
            assert!(version.starts_with("Version 4.001"), "{version}");
        }
        let mut styles = Vec::new();
        for font in code {
            assert_eq!(family(font), CODE_FAMILY);
            let version = name(font, 5).unwrap();
            assert!(version.starts_with("Version 2.304"), "{version}");
            styles.push(name(font, 2).unwrap());
        }
        assert_eq!(styles, ["Regular", "Italic", "Bold", "Bold Italic"]);
    }

    /// UI-20: the font of the code that comes with the product has no ligatures, as the reference has none by default:
    /// its table of substitutions has no feature that joins letters (JetBrains Mono has them in `calt`).
    #[test]
    fn ui20_the_font_of_the_code_has_no_ligatures() {
        let (_, code) = files();
        for font in code {
            let features = substitutions(font);
            for joining in ["liga", "calt", "dlig", "clig", "rlig"] {
                assert!(
                    !features.iter().any(|feature| feature == joining),
                    "{features:?}"
                );
            }
        }
        // The check sees ligatures where they are: the interface's font has its contextual alternates.
        let (ui, _) = files();
        assert!(substitutions(ui[0]).iter().any(|feature| feature == "calt"));
    }

    /// The families of what loaded, and none of what did not.
    #[test]
    fn ui17_ui20_the_families_are_the_ones_that_loaded() {
        let both = ShippedFonts {
            ui: true,
            code: true,
        };
        assert_eq!(both.families(), [UI_FAMILY, CODE_FAMILY]);
        let none = ShippedFonts::default();
        assert_eq!(none.families(), Vec::<&str>::new());
    }
}
