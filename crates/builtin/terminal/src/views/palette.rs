//! The colors of the cells: the roles `terminal-*` and `ansi-*` of the theme (docs/decisions/0051, section 10; on Rune
//! through `Look`, docs/decisions/0139, 0160) for the 16 named colors, the foreground, the background, the cursor and
//! the selection; the cube and the grays of xterm for 16–255; full color as it is; the overrides of the program
//! (OSC 4, 10, 11) first. The colors are kept in sRGB, as the program and the theme give them, and become Rune's colors
//! when they are drawn.

use std::sync::LazyLock;

use alacritty_terminal::{
    term::{cell::Flags, color::Colors},
    vte::ansi::{Color, NamedColor, Rgb},
};
use webcyclone_plugin_api::themes::ColorRole;
use webcyclone_view_api::Look;

/// The roles of the 16 named colors, in the order of xterm.
const ANSI: [ColorRole; 16] = [
    ColorRole::AnsiBlack,
    ColorRole::AnsiRed,
    ColorRole::AnsiGreen,
    ColorRole::AnsiYellow,
    ColorRole::AnsiBlue,
    ColorRole::AnsiMagenta,
    ColorRole::AnsiCyan,
    ColorRole::AnsiWhite,
    ColorRole::AnsiBrightBlack,
    ColorRole::AnsiBrightRed,
    ColorRole::AnsiBrightGreen,
    ColorRole::AnsiBrightYellow,
    ColorRole::AnsiBrightBlue,
    ColorRole::AnsiBrightMagenta,
    ColorRole::AnsiBrightCyan,
    ColorRole::AnsiBrightWhite,
];

/// How much of its color a match has, as in the editors.
const FOUND_SHARE: f32 = 0.35;

/// The colors of the theme, ready for every cell of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    /// The selection may be translucent over the background.
    pub selection: rune::Color,
    /// Over the background of a match of the search.
    pub found: rune::Color,
    pub ansi: [Rgb; 16],
    /// The least contrast of the text with its background ([`readable`]); 1: the colors as they are.
    pub contrast: f32,
}

impl Palette {
    /// The terminal roles of the theme of the window: a role the theme does not list has the color the contract
    /// names for it (`terminal-foreground` → `foreground`…), as `Look` gives it.
    pub fn of(look: &Look) -> Self {
        Self {
            foreground: srgb(look.color(ColorRole::TerminalForeground)),
            background: srgb(look.color(ColorRole::TerminalBackground)),
            cursor: srgb(look.color(ColorRole::TerminalCursor)),
            selection: look.color(ColorRole::TerminalSelection),
            found: look.color(ColorRole::Warning).alpha(FOUND_SHARE),
            ansi: ANSI.map(|role| srgb(look.color(role))),
            contrast: 1.,
        }
    }

    /// The color of a cell, with the overrides of the program.
    pub fn resolve(&self, color: Color, flags: Flags, colors: &Colors, is_foreground: bool) -> Rgb {
        match color {
            Color::Spec(value) => value,
            Color::Indexed(index) => match colors[usize::from(index)] {
                Some(value) => value,
                // Bold makes the first 8 bright, as xterm does.
                None if is_foreground && index < 8 && flags.contains(Flags::BOLD) => {
                    self.indexed(index + 8)
                }
                None => self.indexed(index),
            },
            Color::Named(name) => {
                let name = match name {
                    _ if !is_foreground => name,
                    name if flags.contains(Flags::DIM) => name.to_dim(),
                    name if flags.contains(Flags::BOLD) => name.to_bright(),
                    name => name,
                };
                self.named(name, colors)
            }
        }
    }

    fn named(&self, name: NamedColor, colors: &Colors) -> Rgb {
        if let Some(value) = colors[name] {
            return value;
        }
        let index = name as usize;
        match name {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => dim(self.foreground),
            _ if index < 16 => self.ansi[index],
            // DimBlack…DimWhite.
            _ => dim(self.ansi[index - NamedColor::DimBlack as usize]),
        }
    }

    /// The color of xterm's table: 0–15 the theme, 16–231 the cube 6×6×6, 232–255 the grays.
    pub fn indexed(&self, index: u8) -> Rgb {
        match index {
            0..=15 => self.ansi[usize::from(index)],
            _ => hex(cube(index)),
        }
    }

    /// For the answers to the program (OSC 4, 10, 11): 0–255, then the foreground, the background and the cursor at
    /// the places `alacritty_terminal` gives them.
    pub fn table(&self) -> Vec<Rgb> {
        let mut table: Vec<Rgb> = (0..=255u8).map(|index| self.indexed(index)).collect();
        table.push(self.foreground);
        table.push(self.background);
        table.push(self.cursor);
        table
    }
}

/// 16–231 the cube 6×6×6, 232–255 the grays, as `0xRRGGBB`.
pub fn cube(index: u8) -> u32 {
    match index {
        0..=15 => 0,
        16..=231 => {
            let index = index - 16;
            let level = |value: u8| match value {
                0 => 0,
                value => 55 + 40 * u32::from(value),
            };
            let (r, g, b) = (index / 36, (index / 6) % 6, index % 6);
            (level(r) << 16) | (level(g) << 8) | level(b)
        }
        _ => {
            let gray = 8 + 10 * u32::from(index - 232);
            (gray << 16) | (gray << 8) | gray
        }
    }
}

/// The part of the light of a color in WCAG 2, 0 to 1.
fn luminance(color: Rgb) -> f32 {
    static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|value| {
            let value = value as f32 / 255.;
            match value <= 0.04045 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            }
        })
    });
    let linear = |value: u8| LINEAR[usize::from(value)];
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

/// How many times lighter `light` is than `dark`, as WCAG 2 counts the contrast; less than 1 when it is darker.
fn ratio(light: f32, dark: f32) -> f32 {
    (light + 0.05) / (dark + 0.05)
}

/// The color of a text on its background: as it is when the contrast is enough, else the nearest one on its way to white
/// or to black that has it (U30, UI-155). It stays on its side of the background where that is enough.
pub fn readable(ink: Rgb, paper: Rgb, least: f32) -> Rgb {
    let (of_ink, of_paper) = (luminance(ink), luminance(paper));
    if ratio(of_ink, of_paper).max(ratio(of_paper, of_ink)) >= least {
        return ink;
    }
    let (white, black) = (ratio(1., of_paper), ratio(of_paper, 0.));
    let goes_to_white = match of_ink >= of_paper {
        true => white >= least || white >= black,
        false => black < least && white > black,
    };
    let end = if goes_to_white { 255. } else { 0. };
    let mixed = |share: f32| {
        let mix = |value: u8| (f32::from(value) + (end - f32::from(value)) * share).round() as u8;
        Rgb {
            r: mix(ink.r),
            g: mix(ink.g),
            b: mix(ink.b),
        }
    };
    let is_enough = |color: Rgb| match goes_to_white {
        true => ratio(luminance(color), of_paper) >= least,
        false => ratio(of_paper, luminance(color)) >= least,
    };
    let (mut less, mut enough) = (0., 1.);
    for _ in 0..8 {
        let middle = (less + enough) / 2.;
        match is_enough(mixed(middle)) {
            true => enough = middle,
            false => less = middle,
        }
    }
    mixed(enough)
}

/// `0xRRGGBB` as a color of the terminal.
pub fn hex(value: u32) -> Rgb {
    let [_, r, g, b] = value.to_be_bytes();
    Rgb { r, g, b }
}

/// A color of the terminal as Rune draws it.
pub fn color(rgb: Rgb) -> rune::Color {
    rune::Color::srgb_u8(rgb.r, rgb.g, rgb.b)
}

/// A color of Rune (linear) back in sRGB, as the theme gave it.
fn srgb(color: rune::Color) -> Rgb {
    let encode = |value: f32| {
        let value = value.clamp(0., 1.);
        let encoded = if value <= 0.003_130_8 {
            value * 12.92
        } else {
            1.055 * value.powf(1. / 2.4) - 0.055
        };
        (encoded * 255.).round() as u8
    };
    Rgb {
        r: encode(color.r),
        g: encode(color.g),
        b: encode(color.b),
    }
}

/// Two thirds of the lightness, in HSL as `main` dimmed (`Hsla::l * 2 / 3`).
fn dim(color: Rgb) -> Rgb {
    let (r, g, b) = (
        f32::from(color.r) / 255.,
        f32::from(color.g) / 255.,
        f32::from(color.b) / 255.,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) / 2.;
    let delta = max - min;
    let (hue, saturation) = if delta == 0. {
        (0., 0.)
    } else {
        let saturation = delta / (1. - (2. * lightness - 1.).abs());
        let hue = if max == r {
            ((g - b) / delta).rem_euclid(6.)
        } else if max == g {
            (b - r) / delta + 2.
        } else {
            (r - g) / delta + 4.
        };
        (hue / 6., saturation)
    };
    let lightness = lightness * 2. / 3.;
    let chroma = (1. - (2. * lightness - 1.).abs()) * saturation;
    let sector = hue * 6.;
    let x = chroma * (1. - (sector.rem_euclid(2.) - 1.).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.),
        1 => (x, chroma, 0.),
        2 => (0., chroma, x),
        3 => (0., x, chroma),
        4 => (x, 0., chroma),
        _ => (chroma, 0., x),
    };
    let base = lightness - chroma / 2.;
    let channel = |value: f32| ((value + base).clamp(0., 1.) * 255.).round() as u8;
    Rgb {
        r: channel(r),
        g: channel(g),
        b: channel(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(dark: bool) -> Palette {
        Palette::of(&Look::standard(dark))
    }

    /// A palette whose 16 named colors all differ (the standard look gives a color and its bright one alike).
    fn distinct(dark: bool) -> Palette {
        Palette {
            ansi: std::array::from_fn(|index| hex(0x0a0b0c * (index as u32 + 1))),
            ..palette(dark)
        }
    }

    #[test]
    fn run1_ru7_the_256_colors_of_xterm() {
        assert_eq!(cube(16), 0x000000);
        assert_eq!(cube(196), 0xff0000);
        assert_eq!(cube(231), 0xffffff);
        assert_eq!(cube(232), 0x080808);
        assert_eq!(cube(255), 0xeeeeee);
        let palette = palette(true);
        assert_eq!(palette.indexed(1), palette.ansi[1]);
        assert_eq!(palette.indexed(196), hex(0xff0000));
        assert_eq!(palette.table().len(), 259);
        assert_eq!(palette.table()[257], palette.background);
    }

    /// RUN-1, UI-5: the named colors are the roles of the theme, bold makes the first eight bright, full color and the
    /// overrides of the program stay.
    #[test]
    fn run1_ui5_ru7_the_colors_of_the_theme_and_of_the_program() {
        for dark in [false, true] {
            let palette = distinct(dark);
            let colors = Colors::default();
            let red = Color::Named(NamedColor::Red);
            assert_eq!(
                palette.resolve(red, Flags::BOLD, &colors, true),
                palette.ansi[9]
            );
            assert_eq!(
                palette.resolve(red, Flags::BOLD, &colors, false),
                palette.ansi[1]
            );
            let indexed_red = Color::Indexed(1);
            assert_eq!(
                palette.resolve(indexed_red, Flags::BOLD, &colors, true),
                palette.ansi[9],
                "bold makes color 1 of the table bright as well"
            );
            let foreground = Color::Named(NamedColor::Foreground);
            assert_eq!(
                palette.resolve(foreground, Flags::empty(), &colors, true),
                palette.foreground
            );
            let spec = Color::Spec(Rgb { r: 1, g: 2, b: 3 });
            assert_eq!(
                palette.resolve(spec, Flags::BOLD, &colors, true),
                hex(0x010203)
            );
            let mut set = Colors::default();
            set[NamedColor::Background] = Some(Rgb { r: 255, g: 0, b: 0 });
            let background = Color::Named(NamedColor::Background);
            assert_eq!(
                palette.resolve(background, Flags::empty(), &set, false),
                hex(0xff0000)
            );
            let dimmed = palette.resolve(red, Flags::DIM, &colors, true);
            assert_ne!(dimmed, palette.ansi[1], "dim is darker");
        }
    }

    /// U30, UI-155: a color with enough contrast stays; another one goes to white or to black just as far as it has to,
    /// on its side of the background where that is enough.
    #[test]
    fn u30_ui155_a_text_can_be_read_on_its_background() {
        let contrast = |ink: Rgb, paper: Rgb| {
            let (ink, paper) = (luminance(ink), luminance(paper));
            ratio(ink, paper).max(ratio(paper, ink))
        };
        let (white, black) = (hex(0xffffff), hex(0x000000));
        assert_eq!(contrast(black, white).round(), 21.);
        assert!((contrast(hex(0x767676), white) - 4.54).abs() < 0.01);
        assert_eq!(readable(hex(0x767676), white, 4.5), hex(0x767676));
        assert_eq!(readable(hex(0x777777), white, 4.5), hex(0x767676));
        assert_eq!(readable(hex(0x777777), white, 1.), hex(0x777777));
        for (ink, paper) in [
            (0xffff00, 0xffffff),
            (0x333333, 0x1e1e1e),
            (0x1e1e1e, 0x1e1e1e),
            (0x000080, 0x000000),
            (0x101010, 0x202020),
            (0xf0f0f0, 0xe0e0e0),
            (0x808080, 0x7f7f7f),
        ] {
            let made = readable(hex(ink), hex(paper), 4.5);
            let has = contrast(made, hex(paper));
            assert!((4.5..5.).contains(&has), "{ink:06x} on {paper:06x}: {has}");
        }
        // Yellow on white stays yellow: darker, with no blue.
        let yellow = readable(hex(0xffff00), white, 4.5);
        assert!(yellow.r == yellow.g && yellow.b == 0, "{yellow:?}");
        // Darker than its background, which is too dark for a black text: it goes to white.
        let light = readable(hex(0x101010), hex(0x202020), 4.5);
        assert!(light.r > 0x20, "{light:?}");
        let dark = readable(hex(0xf0f0f0), hex(0xe0e0e0), 4.5);
        assert!(dark.r < 0xe0, "{dark:?}");
        // Nothing has more contrast than black or white.
        assert_eq!(readable(hex(0x808080), hex(0x808080), 21.), black);
        assert_eq!(readable(hex(0x808080), hex(0x404040), 21.), white);
        // To the other side of the background, and there no further than it has to.
        let other_side = readable(hex(0x909090), hex(0x808080), 5.);
        assert!(other_side.r < 0x10, "{other_side:?}");
        assert!((5.0..5.1).contains(&contrast(other_side, hex(0x808080))));
    }

    /// RU-7, UI-5 (docs/decisions/0139): the colors of a theme are the ones the theme lists for its terminal roles, in
    /// sRGB as it gave them; the light and the dark standard looks differ.
    #[test]
    fn ru7_ui5_the_terminal_roles_of_the_theme() {
        use webcyclone_plugin_api::themes::{
            Appearance, Color as ThemeColor, Theme, ThemeColor as RoleColor,
        };
        let role = |role, red| RoleColor {
            role,
            color: ThemeColor {
                red,
                green: 10,
                blue: 20,
                alpha: 255,
            },
        };
        let theme = Theme {
            id: "sample.theme".into(),
            name_key: "theme".into(),
            appearance: Appearance::Dark,
            colors: vec![
                role(ColorRole::TerminalBackground, 1),
                role(ColorRole::Foreground, 2),
                role(ColorRole::AnsiRed, 3),
            ],
        };
        let themed = Palette::of(&Look::of(&theme));
        assert_eq!(themed.background, Rgb { r: 1, g: 10, b: 20 });
        assert_eq!(
            themed.foreground,
            Rgb { r: 2, g: 10, b: 20 },
            "terminal-foreground falls back to foreground"
        );
        assert_eq!(themed.ansi[1], Rgb { r: 3, g: 10, b: 20 });
        assert_ne!(palette(false), palette(true));
        assert_eq!(dim(hex(0x000000)), hex(0x000000));
        assert_eq!(dim(hex(0xffffff)), hex(0xaaaaaa));
    }
}
