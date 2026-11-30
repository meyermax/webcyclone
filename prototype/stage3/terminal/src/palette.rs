//! Colors of the cells: 16 named, the 256 of xterm, full color; overrides by OSC 4/10/11 (`Term::colors`).

use alacritty_terminal::{
    term::{cell::Flags, color::Colors},
    vte::ansi::{Color, NamedColor, Rgb},
};
use gpui_kit::{Hsla, Rgba};

/// A dark scheme of 16 colors. The product takes them from the theme.
pub const DARK: [u32; 16] = [
    0x1e1f22, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf, //
    0x5c6370, 0xff7b86, 0xb5e890, 0xffd68a, 0x7cc4ff, 0xde96f0, 0x6fd4e0, 0xffffff,
];
pub const FOREGROUND: u32 = 0xd4d4d4;
pub const BACKGROUND: u32 = 0x1e1f22;
pub const CURSOR: u32 = 0xe0e0e0;
pub const SELECTION: u32 = 0x214283;

pub fn hex(value: u32) -> Hsla {
    Rgba {
        r: ((value >> 16) & 0xff) as f32 / 255.,
        g: ((value >> 8) & 0xff) as f32 / 255.,
        b: (value & 0xff) as f32 / 255.,
        a: 1.,
    }
    .into()
}

fn rgb(color: Rgb) -> u32 {
    (u32::from(color.r) << 16) | (u32::from(color.g) << 8) | u32::from(color.b)
}

/// The color of xterm's table: 0–15 the scheme, 16–231 the cube 6×6×6, 232–255 the grays.
pub fn indexed(index: u8) -> u32 {
    match index {
        0..=15 => DARK[usize::from(index)],
        16..=231 => {
            let index = index - 16;
            let level = |value: u8| {
                if value == 0 {
                    0
                } else {
                    55 + 40 * u32::from(value)
                }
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

/// The value of a color of a cell as 0xRRGGBB, with the overrides the program set.
pub fn resolve(color: Color, flags: Flags, colors: &Colors, is_foreground: bool) -> u32 {
    let named = |name: NamedColor| -> u32 {
        if let Some(value) = colors[name] {
            return rgb(value);
        }
        let index = name as usize;
        match name {
            NamedColor::Foreground | NamedColor::BrightForeground => FOREGROUND,
            NamedColor::Background => BACKGROUND,
            NamedColor::Cursor => CURSOR,
            NamedColor::DimForeground => dim(FOREGROUND),
            _ if index < 16 => DARK[index],
            // DimBlack…DimWhite.
            _ => dim(DARK[index - NamedColor::DimBlack as usize]),
        }
    };
    match color {
        Color::Spec(value) => rgb(value),
        Color::Indexed(index) => match colors[usize::from(index)] {
            Some(value) => rgb(value),
            // Bold makes the first 8 bright, as xterm does.
            None if is_foreground && index < 8 && flags.contains(Flags::BOLD) => indexed(index + 8),
            None => indexed(index),
        },
        Color::Named(name) => {
            let name = match name {
                _ if !is_foreground => name,
                name if flags.contains(Flags::DIM) => name.to_dim(),
                name if flags.contains(Flags::BOLD) => name.to_bright(),
                name => name,
            };
            named(name)
        }
    }
}

pub fn dim(value: u32) -> u32 {
    let channel = |shift: u32| (((value >> shift) & 0xff) * 2 / 3) << shift;
    channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run1_the_256_colors_of_xterm() {
        assert_eq!(indexed(16), 0x000000);
        assert_eq!(indexed(196), 0xff0000);
        assert_eq!(indexed(231), 0xffffff);
        assert_eq!(indexed(232), 0x080808);
        assert_eq!(indexed(255), 0xeeeeee);
        assert_eq!(indexed(1), DARK[1]);
    }

    #[test]
    fn run1_bold_makes_the_first_eight_bright_and_full_color_stays() {
        let colors = Colors::default();
        let red = Color::Named(NamedColor::Red);
        assert_eq!(resolve(red, Flags::BOLD, &colors, true), DARK[9]);
        assert_eq!(resolve(red, Flags::BOLD, &colors, false), DARK[1]);
        let spec = Color::Spec(Rgb { r: 1, g: 2, b: 3 });
        assert_eq!(resolve(spec, Flags::BOLD, &colors, true), 0x010203);
    }
}
