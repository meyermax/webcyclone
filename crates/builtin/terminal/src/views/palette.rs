//! The colors of the cells: the roles `terminal-*` and `ansi-*` of the theme (docs/decisions/0051, section
//! 10) for the 16 named colors, the foreground, the background, the cursor and the selection; the cube and the
//! grays of xterm for 16–255; full color as it is; the overrides of the program (OSC 4, 10, 11) first.

use alacritty_terminal::{
    term::{cell::Flags, color::Colors},
    vte::ansi::{Color, NamedColor, Rgb},
};
use gpui_kit::{Hsla, Rgba};
use webcyclone_view_api::TerminalColors;

/// The colors of the theme, ready for every cell of a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub foreground: Hsla,
    pub background: Hsla,
    pub cursor: Hsla,
    pub selection: Hsla,
    pub ansi: [Hsla; 16],
}

impl Palette {
    pub fn of(roles: &TerminalColors) -> Self {
        Self {
            foreground: roles.foreground,
            background: roles.background,
            cursor: roles.cursor,
            selection: roles.selection,
            ansi: roles.ansi,
        }
    }

    /// The color of a cell, with the overrides of the program.
    pub fn resolve(
        &self,
        color: Color,
        flags: Flags,
        colors: &Colors,
        is_foreground: bool,
    ) -> Hsla {
        match color {
            Color::Spec(value) => rgb(value),
            Color::Indexed(index) => match colors[usize::from(index)] {
                Some(value) => rgb(value),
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

    fn named(&self, name: NamedColor, colors: &Colors) -> Hsla {
        if let Some(value) = colors[name] {
            return rgb(value);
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
    pub fn indexed(&self, index: u8) -> Hsla {
        match index {
            0..=15 => self.ansi[usize::from(index)],
            _ => hex(cube(index)),
        }
    }

    /// For the answers to the program (OSC 4, 10, 11): 0–255, then the foreground, the background and the
    /// cursor at the places `alacritty_terminal` gives them.
    pub fn table(&self) -> Vec<Rgb> {
        let mut table: Vec<Rgb> = (0..=255u8)
            .map(|index| to_rgb(self.indexed(index)))
            .collect();
        table.push(to_rgb(self.foreground));
        table.push(to_rgb(self.background));
        table.push(to_rgb(self.cursor));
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

pub fn hex(value: u32) -> Hsla {
    Rgba {
        r: ((value >> 16) & 0xff) as f32 / 255.,
        g: ((value >> 8) & 0xff) as f32 / 255.,
        b: (value & 0xff) as f32 / 255.,
        a: 1.,
    }
    .into()
}

fn rgb(color: Rgb) -> Hsla {
    hex((u32::from(color.r) << 16) | (u32::from(color.g) << 8) | u32::from(color.b))
}

fn to_rgb(color: Hsla) -> Rgb {
    let rgba = color.to_rgb();
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
    Rgb {
        r: channel(rgba.r),
        g: channel(rgba.g),
        b: channel(rgba.b),
    }
}

fn dim(color: Hsla) -> Hsla {
    Hsla {
        l: color.l * 2. / 3.,
        ..color
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_view_api::ThemeRoles;

    use super::*;

    fn palette(is_dark: bool) -> Palette {
        let kit = gpui_kit::component::Theme::default();
        Palette::of(&ThemeRoles::of(&kit, is_dark).terminal)
    }

    #[test]
    fn run1_the_256_colors_of_xterm() {
        assert_eq!(cube(16), 0x000000);
        assert_eq!(cube(196), 0xff0000);
        assert_eq!(cube(231), 0xffffff);
        assert_eq!(cube(232), 0x080808);
        assert_eq!(cube(255), 0xeeeeee);
        let palette = palette(true);
        assert_eq!(palette.indexed(1), palette.ansi[1]);
        assert_eq!(palette.table().len(), 259);
    }

    /// RUN-1, UI-5: the named colors are the roles of the theme, bold makes the first eight bright, full
    /// color and the overrides of the program stay.
    #[test]
    fn run1_ui5_the_colors_of_the_theme_and_of_the_program() {
        for is_dark in [false, true] {
            let palette = palette(is_dark);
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
        }
    }
}
