//! The screen of a tab as Rune's terminal grid (`rune::grid`, the feature `terminal-grid`): one element for the whole
//! screen, a row of cells per line, painted by Rune without an element per row or per cell (report of the probe of the
//! terminal, item 4, docs/decisions/0160). A row is the text of its narrow cells as one shaped line with spans of
//! colour, weight, slant and underline; the cells that must sit on their column — wide CJK, emoji, glyphs of other
//! fonts — are pinned cells; the backgrounds and the selection are runs of fills under the text. A row Rune is handed
//! again keeps its shaped layout, so the rows are kept by their cells: a screen where one line changed shapes that line
//! only.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    rc::Rc,
};

use alacritty_terminal::{
    term::{
        cell::Flags,
        color::{COUNT, Colors},
    },
    vte::ansi::{Color as CellColor, Rgb},
};
use rune::{GridRow, Span, TextDecoration, TextStyle};
use webcyclone_view_api::CODE_FAMILY;

use super::palette::{Palette, color, readable};
use crate::session::{Cell, GridSize, Snapshot};

/// The size of a cell in points, for a font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub cell: (f32, f32),
}

impl Metrics {
    /// Before the font was measured: the advance of JetBrains Mono NL, the font of the code (600 thousandths of the
    /// size).
    pub fn estimate(size: f32) -> Self {
        Self::measured(size * 0.6, size)
    }

    /// The width of a cell is the advance of a character of the font, fractional, as the text measured it; its height
    /// the ascent and the descent of JetBrains Mono NL without a gap (1320 thousandths of the size), whole, so that the
    /// lines of boxes join (report of the probe, item 8) — the height `main` had.
    pub fn measured(advance: f32, size: f32) -> Self {
        Self {
            cell: (advance, (size * 1.32).ceil()),
        }
    }

    /// The grid takes as many whole cells as fit, at least two columns and a line.
    pub fn grid(&self, width: f32, height: f32) -> GridSize {
        let fit = |length: f32, cell: f32| match cell > 0. {
            true => (length.max(0.) / cell) as usize,
            false => 0,
        };
        GridSize {
            columns: fit(width, self.cell.0).max(2),
            lines: fit(height, self.cell.1).max(1),
        }
    }
}

/// The font of the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: String,
    pub size: f32,
}

impl Font {
    /// The style of a row: its line is the height of a cell.
    pub fn style(&self, metrics: &Metrics) -> TextStyle {
        let style = TextStyle::new(self.size, 400.).lh(metrics.cell.1);
        self.with_family(style)
    }

    /// What the family has no letters for is drawn with the standard font of the code, and so is a family the computer
    /// does not have.
    fn with_family(&self, style: TextStyle) -> TextStyle {
        let family = self.family.replace(['"', '\\'], "");
        let families = format!("\"{family}\", \"{CODE_FAMILY}\"");
        style.family(rune::tok::Family::intern(&families))
    }

    /// The style the font is measured with: its own line.
    pub fn measuring(&self) -> TextStyle {
        let style = TextStyle::new(self.size, 400.);
        self.with_family(style)
    }
}

/// The text a font is measured with: [`MEASURED`] characters, whose width is that many cells.
pub const MEASURE_TEXT: &str = "MMMMMMMMMMMMMMMMMMMM";
pub const MEASURED: usize = 20;

/// What a row looks like besides its cells: the block cursor on it, at a column.
type Extra = Option<usize>;

/// The rows the screen drew last, by their cells: the same cells give the same row, and Rune draws it as it drew it.
#[derive(Default)]
pub struct Rows {
    kept: HashMap<u64, Vec<KeptRow>>,
    /// What every row depends on: a change of it makes every row again.
    basis: Option<(Palette, TextStyle, u64)>,
    /// How many rows the last screen made anew, for the tests and the measures.
    pub made: usize,
}

struct KeptRow {
    cells: Vec<Cell>,
    extra: Extra,
    row: Rc<GridRow>,
}

impl Rows {
    /// The rows of a screen. `block` is the cursor drawn as a block: its line and column.
    pub fn of(
        &mut self,
        snapshot: &Snapshot,
        palette: &Palette,
        style: TextStyle,
        block: Option<(usize, usize)>,
    ) -> Vec<Rc<GridRow>> {
        let basis = (*palette, style, colors_print(&snapshot.colors));
        if self.basis.as_ref() != Some(&basis) {
            self.kept.clear();
            self.basis = Some(basis);
        }
        let mut kept = std::mem::take(&mut self.kept);
        let mut made = 0;
        let rows = snapshot.rows.iter().enumerate().map(|(line, cells)| {
            let extra = block
                .filter(|(at, _)| *at == line)
                .map(|(_, column)| column);
            let print = row_print(cells, extra);
            let found = kept.get_mut(&print).and_then(|rows| {
                let at = rows
                    .iter()
                    .position(|row| row.extra == extra && row.cells == *cells)?;
                Some(rows.swap_remove(at))
            });
            let row = found.unwrap_or_else(|| {
                made += 1;
                KeptRow {
                    cells: cells.clone(),
                    extra,
                    row: Rc::new(row(cells, palette, &snapshot.colors, style, extra)),
                }
            });
            let shown = row.row.clone();
            self.kept.entry(print).or_default().push(row);
            shown
        });
        let rows = rows.collect();
        self.made = made;
        rows
    }
}

/// A print of the colors the program set: they change every row.
fn colors_print(colors: &Colors) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for index in 0..COUNT {
        rgb_print(colors[index], &mut hasher);
    }
    hasher.finish()
}

fn rgb_print(rgb: Option<Rgb>, hasher: &mut impl Hasher) {
    rgb.map(|rgb| (rgb.r, rgb.g, rgb.b)).hash(hasher);
}

fn color_print(color: CellColor, hasher: &mut impl Hasher) {
    match color {
        CellColor::Named(name) => (0u8, name as u8).hash(hasher),
        CellColor::Spec(rgb) => (1u8, rgb.r, rgb.g, rgb.b).hash(hasher),
        CellColor::Indexed(index) => (2u8, index).hash(hasher),
    }
}

/// A print of the cells of a row and of what else it shows.
fn row_print(cells: &[Cell], extra: Extra) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    extra.hash(&mut hasher);
    for cell in cells {
        cell.c.hash(&mut hasher);
        cell.zerowidth.hash(&mut hasher);
        color_print(cell.fg, &mut hasher);
        color_print(cell.bg, &mut hasher);
        cell.flags.bits().hash(&mut hasher);
        cell.selected.hash(&mut hasher);
        cell.found.hash(&mut hasher);
    }
    hasher.finish()
}

/// Whether a character is drawn in the line of its row: a narrow one of the monospace font, whose advance is a cell.
/// Others are pinned to their column, so that a glyph of another font cannot move the ones after it.
fn is_in_the_line(c: char) -> bool {
    matches!(c,
        ' '..='~'
        | '\u{a0}'..='\u{17f}'
        | '\u{370}'..='\u{3ff}'
        | '\u{400}'..='\u{4ff}'
        | '\u{2500}'..='\u{259f}'
    )
}

/// Whether a character is a part of a picture — a frame, a bar, a logo, an arrow of a prompt — and not of a text: its
/// color is as the program gave it, next to the backgrounds it goes on from.
fn is_a_picture(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{259f}' | '\u{e0a0}'..='\u{e0d7}' | '\u{1fb00}'..='\u{1fbff}')
}

/// The colors of a cell: inverse swaps them, the selection has its own background.
pub fn colors_of(cell: &Cell, palette: &Palette, colors: &Colors) -> (Rgb, Background) {
    let mut fg = palette.resolve(cell.fg, cell.flags, colors, true);
    let mut bg = palette.resolve(cell.bg, cell.flags, colors, false);
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if palette.contrast > 1. && !is_a_picture(cell.c) {
        // A dim text says that it matters less: it has half of the contrast.
        let is_dim = cell.flags.contains(Flags::DIM);
        let least = palette.contrast / if is_dim { 2. } else { 1. };
        fg = readable(fg, bg, least);
    }
    let background = match bg == palette.background {
        _ if cell.selected => Background::Selection,
        _ if cell.found => Background::Found,
        true => Background::Screen,
        false => Background::Color(bg),
    };
    (fg, background)
}

/// What is under a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Background {
    /// The background of the screen: nothing is drawn.
    Screen,
    Color(Rgb),
    Selection,
    /// A match of the search, in place of the color the program gave the cell.
    Found,
}

/// The style of a run of the line.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    fg: Rgb,
    bold: bool,
    italic: bool,
    underline: bool,
}

/// One row of the screen as Rune draws it.
pub fn row(
    cells: &[Cell],
    palette: &Palette,
    colors: &Colors,
    style: TextStyle,
    block: Extra,
) -> GridRow {
    let mut text = String::with_capacity(cells.len());
    let mut runs: Vec<(usize, usize, Look)> = Vec::new();
    let mut struck: Vec<std::ops::Range<usize>> = Vec::new();
    let mut fills: Vec<(u16, u16, rune::Color)> = Vec::new();
    let mut pinned: Vec<(u16, u16, String, TextStyle, rune::Color)> = Vec::new();
    let mut fill = |column: usize, background: Option<rune::Color>| {
        let column = column as u16;
        match (fills.last_mut(), background) {
            (Some(last), Some(color)) if last.1 == column && last.2 == color => last.1 += 1,
            (_, Some(color)) => fills.push((column, column + 1, color)),
            (_, None) => {}
        }
    };
    for (column, cell) in cells.iter().enumerate() {
        let (mut fg, background) = colors_of(cell, palette, colors);
        let mut background = match background {
            Background::Screen => None,
            Background::Color(rgb) => Some(color(rgb)),
            Background::Selection => Some(palette.selection),
            Background::Found => Some(palette.found),
        };
        if block == Some(column) {
            fg = palette.background;
            background = Some(color(palette.cursor));
        }
        fill(column, background);
        if cell.flags.contains(Flags::WIDE_CHAR) && block == Some(column) {
            // The block of a wide character covers both of its cells.
            fill(column + 1, background);
        }
        let start = text.len();
        let is_spacer = cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
        if is_spacer || cell.flags.contains(Flags::HIDDEN) || cell.c == '\0' {
            text.push(' ');
            continue;
        }
        let look = Look {
            fg,
            bold: cell.flags.contains(Flags::BOLD),
            italic: cell.flags.contains(Flags::ITALIC),
            underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
        };
        // A wide character is never in the line: it is outside the ranges of `is_in_the_line`.
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        if !is_in_the_line(cell.c) {
            let mut cluster = String::from(cell.c);
            if let Some(marks) = &cell.zerowidth {
                cluster.extend(marks);
            }
            let mut pinned_style = style;
            if look.bold {
                pinned_style.weight = 700.;
            }
            if look.italic {
                pinned_style = pinned_style.italic();
            }
            let width = if wide { 2 } else { 1 };
            pinned.push((column as u16, width, cluster, pinned_style, color(fg)));
            text.push(' ');
            continue;
        }
        text.push(cell.c);
        if let Some(marks) = &cell.zerowidth {
            text.extend(marks);
        }
        if cell.flags.contains(Flags::STRIKEOUT) {
            struck.push(start..text.len());
        }
        match runs.last_mut() {
            Some(last) if last.1 == start && last.2 == look => last.1 = text.len(),
            _ => runs.push((start, text.len(), look)),
        }
    }
    let default = palette.foreground;
    let spans = runs
        .into_iter()
        .filter(|(_, _, look)| look.fg != default || look.bold || look.italic || look.underline)
        .map(|(start, end, look)| Span {
            color: (look.fg != default).then(|| color(look.fg)),
            weight: look.bold.then_some(700.),
            italic: look.italic,
            underline: look.underline.then(|| color(look.fg)),
            ..Span::new(start, end)
        })
        .collect();
    let wraps = cells
        .last()
        .is_some_and(|cell| cell.flags.contains(Flags::WRAPLINE));
    let mut row = GridRow::new(text, spans, style)
        .color(color(default))
        .wraps(wraps);
    for (start, end, color) in fills {
        row = row.fill(start, end, color);
    }
    for (column, width, cluster, style, color) in pinned {
        row = row.cell(column, width, cluster, style, color);
    }
    if !struck.is_empty() {
        let fg = color(default);
        row = row.text_decorations(
            struck
                .into_iter()
                .map(|range| TextDecoration::strikethrough(range).color(fg)),
        );
    }
    row
}

/// The copy a frame draws before the first one: the empty screen.
pub fn empty(size: GridSize) -> Rc<Snapshot> {
    Rc::new(crate::session::Session::empty(size))
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::vte::ansi::NamedColor;
    use webcyclone_view_api::Look as ThemeLook;

    use super::*;
    use crate::views::palette::hex;

    /// RUN-1, RU-7: the grid takes as many whole cells as fit, at least two columns and a line.
    #[test]
    fn run1_ru7_the_grid_follows_the_size_of_the_panel() {
        let metrics = Metrics::measured(7.22, 10.);
        assert_eq!(metrics.cell, (7.22, 14.));
        assert_eq!(
            metrics.grid(800., 310.),
            GridSize {
                columns: 110,
                lines: 22
            }
        );
        assert_eq!(
            metrics.grid(1., 1.),
            GridSize {
                columns: 2,
                lines: 1
            }
        );
        assert_eq!(Metrics::estimate(13.).cell, (13. * 0.6, 18.));
    }

    fn cell(c: char) -> Cell {
        Cell { c, ..Cell::blank() }
    }

    /// RU-7, UI-5: a row is its text in one line with the colors of the cells as spans, the backgrounds and the
    /// selection as fills, a wide character pinned to its two columns, and the block of the cursor in the colors of
    /// the theme.
    #[test]
    fn ru7_a_row_of_cells() {
        let palette = Palette::of(&ThemeLook::standard(true));
        let colors = Colors::default();
        let style = TextStyle::new(13., 400.);
        let mut cells: Vec<Cell> = "ab  ".chars().map(cell).collect();
        cells[0].fg = CellColor::Named(NamedColor::Red);
        cells[0].flags = Flags::BOLD;
        cells[1].bg = CellColor::Named(NamedColor::Blue);
        cells[2] = Cell {
            flags: Flags::WIDE_CHAR,
            ..cell('日')
        };
        cells[3] = Cell {
            flags: Flags::WIDE_CHAR_SPACER,
            selected: true,
            ..cell(' ')
        };
        let made = row(&cells, &palette, &colors, style, None);
        assert_eq!(made.text(), "ab  ");
        let spans = made.spans();
        assert_eq!(spans.len(), 1, "the default color needs no span");
        assert_eq!(
            (spans[0].start, spans[0].end, spans[0].weight),
            (0, 1, Some(700.))
        );
        assert_eq!(
            spans[0].color,
            Some(color(palette.ansi[9])),
            "bold red is bright"
        );
        assert_eq!(
            made.fill_count(),
            2,
            "blue under b, the selection under the spacer"
        );
        assert_eq!(made.cell_count(), 1, "the wide character is pinned");
        assert_eq!(made.default_color(), Some(color(palette.foreground)));
        let with_cursor = row(&cells, &palette, &colors, style, Some(0));
        assert_eq!(with_cursor.fill_count(), 3, "the block under the cursor");
        let cursor_span = with_cursor.spans()[0].color;
        assert_eq!(
            cursor_span,
            Some(color(palette.background)),
            "the character under the block"
        );
        let wrapped = Cell {
            flags: Flags::WRAPLINE,
            ..cell('z')
        };
        assert!(row(&[wrapped], &palette, &colors, style, None).is_wrapped());
    }

    /// U30, UI-155: a text that is hard to read gets the contrast of the settings with its own background, a dim one half
    /// of it; frames and bars keep their colors, and so does everything when the setting is 1.
    #[test]
    fn u30_ui155_the_contrast_of_a_text() {
        let of = |palette: &Palette, cell: &Cell| colors_of(cell, palette, &Colors::default()).0;
        let as_is = Palette::of(&ThemeLook::standard(true));
        let palette = Palette {
            contrast: 4.5,
            ..as_is
        };
        let gray = hex(0x505050);
        let text = Cell {
            fg: CellColor::Spec(gray),
            bg: CellColor::Spec(hex(0x303030)),
            ..cell('a')
        };
        assert_eq!(of(&as_is, &text), gray);
        assert_eq!(
            of(&palette, &text),
            readable(gray, hex(0x303030), 4.5),
            "with its own background"
        );
        let dim = Cell {
            flags: Flags::DIM,
            ..text.clone()
        };
        assert_eq!(of(&palette, &dim), readable(gray, hex(0x303030), 2.25));
        assert_ne!(of(&palette, &dim), of(&palette, &text));
        for c in ['─', '█', '\u{e0b0}', '\u{1fb00}'] {
            let picture = Cell { c, ..text.clone() };
            assert_eq!(of(&palette, &picture), gray, "{c:?}");
        }
        let inverse = Cell {
            flags: Flags::INVERSE,
            ..text
        };
        let (ink, background) = colors_of(&inverse, &palette, &Colors::default());
        assert_eq!(background, Background::Color(gray));
        assert_eq!(ink, readable(hex(0x303030), gray, 4.5));
    }

    /// RU-7, AR-4: a screen handed again keeps its rows — the same `Rc`, so Rune draws them as it drew them — and a
    /// changed line or palette makes only what changed.
    #[test]
    fn ru7_ar4_unchanged_rows_are_kept() {
        let size = GridSize {
            columns: 4,
            lines: 3,
        };
        let mut snapshot = crate::session::Session::empty(size);
        snapshot.rows = vec![
            "abcd".chars().map(cell).collect(),
            "efgh".chars().map(cell).collect(),
            "ijkl".chars().map(cell).collect(),
        ];
        let palette = Palette::of(&ThemeLook::standard(false));
        let style = TextStyle::new(13., 400.);
        let mut rows = Rows::default();
        let first = rows.of(&snapshot, &palette, style, None);
        assert_eq!(rows.made, 3);
        let again = rows.of(&snapshot, &palette, style, None);
        assert_eq!(rows.made, 0);
        assert!(first.iter().zip(&again).all(|(a, b)| Rc::ptr_eq(a, b)));
        snapshot.rows[1][0].c = 'E';
        let changed = rows.of(&snapshot, &palette, style, Some((2, 0)));
        assert_eq!(rows.made, 2, "the changed line and the line of the cursor");
        assert!(Rc::ptr_eq(&first[0], &changed[0]));
        // Scrolled by a line: the rows are found by their cells; the line that had the cursor and the one that has it
        // now are made.
        snapshot.rows.rotate_left(1);
        let scrolled = rows.of(&snapshot, &palette, style, Some((2, 0)));
        assert_eq!(rows.made, 2);
        assert!(Rc::ptr_eq(&changed[1], &scrolled[0]));
        let dark = Palette::of(&ThemeLook::standard(true));
        rows.of(&snapshot, &dark, style, None);
        assert_eq!(rows.made, 3, "another palette makes every row");
    }
}
