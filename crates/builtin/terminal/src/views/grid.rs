//! The element that paints the screen of a tab: the backgrounds in runs of a color, the glyphs from a cache of
//! (cluster, bold, italic) in one layer, the underlines, the cursor and the link under the pointer (report of
//! the probe of the terminal, item 4: 300×100 cells with a color each in 7 ms, without shaping a line per
//! frame). The copy of the screen comes from the session, which never makes the frame wait (AR-4).

use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use alacritty_terminal::{term::cell::Flags, vte::ansi::CursorShape};
use gpui_kit::{
    App, BorderStyle, Bounds, Element, ElementId, ElementInputHandler, Entity, Focusable as _,
    Font, FontId, FontStyle, FontWeight, GlobalElementId, GlyphId, Hsla, InspectorElementId,
    LayoutId, Pixels, ShapedLine, Style, TextAlign, TextRun, Window, fill, font, outline, point,
    px, relative, size,
};

use super::TerminalWindow;
use crate::{
    limits::{GLYPH_CACHE, NEW_CLUSTERS_PER_FRAME},
    session::{Cell, GridSize, Snapshot},
};

/// A glyph of a cluster, with the font the system fell back to for it.
#[derive(Clone, Copy, Debug)]
struct CachedGlyph {
    font_id: FontId,
    id: GlyphId,
    x: Pixels,
    is_emoji: bool,
}

type GlyphKey = (String, bool, bool);

/// The glyphs of the clusters drawn lately, for one font and size. Two generations (finding 10 of the review
/// B): a cluster drawn again moves to the new one; when the new one has more than [`GLYPH_CACHE`] clusters
/// at the start of a frame, the old one goes. A frame shapes at most [`NEW_CLUSTERS_PER_FRAME`] clusters it
/// has not seen; the others are drawn by the next frames.
#[derive(Default)]
pub struct Glyphs {
    font: Option<(Font, Pixels)>,
    shaped: HashMap<GlyphKey, Rc<[CachedGlyph]>>,
    older: HashMap<GlyphKey, Rc<[CachedGlyph]>>,
    /// New clusters this frame may still shape.
    budget: usize,
}

impl Glyphs {
    /// How many clusters the cache keeps now, for the tests and the measures.
    pub(crate) fn len(&self) -> usize {
        self.shaped.len() + self.older.len()
    }

    fn start_frame(&mut self) {
        if self.shaped.len() > GLYPH_CACHE {
            self.older = std::mem::take(&mut self.shaped);
        }
        self.budget = NEW_CLUSTERS_PER_FRAME;
    }
}

/// How long the last frames took to prepare and paint, for the measures of AR-4.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameTime {
    pub prepare: Duration,
    pub paint: Duration,
    /// How old the copy of the screen was: zero when the frame took the model itself.
    pub age: Duration,
}

/// The size of a cell and of the grid in a box, for a font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub cell: (Pixels, Pixels),
    pub ascent: Pixels,
    pub descent: Pixels,
}

impl Metrics {
    /// The width of a cell is the advance of `m`, fractional; its height the ascent and the descent without
    /// a gap, so that the lines of boxes join (report of the probe, item 8).
    pub fn of(base: &Font, font_size: Pixels, window: &Window) -> Self {
        let text = window.text_system();
        let font_id = text.resolve_font(base);
        let width = text
            .advance(font_id, font_size, 'm')
            .map(|advance| advance.width)
            .unwrap_or(font_size * 0.6);
        let ascent = text.ascent(font_id, font_size);
        // GPUI gives the descent below the baseline as a negative number.
        let descent = text.descent(font_id, font_size).abs();
        Self {
            cell: (width, (ascent + descent).ceil()),
            ascent,
            descent,
        }
    }

    pub fn grid(&self, bounds: Bounds<Pixels>) -> GridSize {
        GridSize {
            columns: ((bounds.size.width / self.cell.0) as usize).max(2),
            lines: ((bounds.size.height / self.cell.1) as usize).max(1),
        }
    }
}

pub struct Grid {
    pub view: Entity<TerminalWindow>,
}

struct GlyphOp {
    origin: gpui_kit::Point<Pixels>,
    glyph: CachedGlyph,
    color: Hsla,
}

pub struct Prepared {
    age: Duration,
    composing: Option<(gpui_kit::Point<Pixels>, ShapedLine)>,
    glyphs: Vec<GlyphOp>,
    lines: Vec<(Bounds<Pixels>, Hsla)>,
    rects: Vec<(Bounds<Pixels>, Hsla)>,
    cursor: Option<(Bounds<Pixels>, CursorShape, Option<ShapedLine>)>,
    link: Vec<Bounds<Pixels>>,
    cell_height: Pixels,
    font_size: Pixels,
    cursor_color: Hsla,
    link_color: Hsla,
    started: Instant,
}

impl Prepared {
    /// A frame of a view that failed: nothing to paint.
    fn nothing(started: Instant, cell_height: Pixels, font_size: Pixels) -> Self {
        Self {
            age: Duration::ZERO,
            composing: None,
            glyphs: Vec::new(),
            lines: Vec::new(),
            rects: Vec::new(),
            cursor: None,
            link: Vec::new(),
            cell_height,
            font_size,
            cursor_color: Hsla::default(),
            link_color: Hsla::default(),
            started,
        }
    }
}

impl Element for Grid {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let started = Instant::now();
        let settings = self.view.read(cx).shared.settings();
        let (family, font_size) = super::font(&settings, cx);
        let base = font(family);
        let metrics = Metrics::of(&base, font_size, window);
        let (cell_width, cell_height) = metrics.cell;
        // The size follows the panel; the copy of the screen comes without waiting for the model.
        let frame = self.view.update(cx, |view, cx| {
            view.guarded(None, cx, |view, cx| {
                view.lay_out(bounds, metrics, cx);
                Some(view.frame(window, cx))
            })
        });
        let Some(frame) = frame else {
            return Prepared::nothing(started, cell_height, font_size);
        };
        let super::Frame {
            age,
            marked,
            snapshot,
            palette,
            cursor_on,
            focused,
            link,
            glyphs,
            is_stale,
        } = frame;
        if is_stale {
            // The task that parses has the model: its copy comes in the next frame.
            window.request_animation_frame();
        }
        let mut cache = glyphs.borrow_mut();
        if cache.font.as_ref() != Some(&(base.clone(), font_size)) {
            *cache = Glyphs {
                font: Some((base.clone(), font_size)),
                ..Glyphs::default()
            };
        }
        cache.start_frame();
        let mut starved = false;
        let colors = &snapshot.colors;
        let resolved = |cell: &Cell| {
            let mut fg = palette.resolve(cell.fg, cell.flags, colors, true);
            let mut bg = palette.resolve(cell.bg, cell.flags, colors, false);
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.selected {
                bg = palette.selection;
            }
            (fg, bg)
        };
        let (ascent, descent) = (metrics.ascent, metrics.descent);
        let mut glyph_ops = Vec::new();
        let mut lines = Vec::new();
        let mut rects = Vec::new();
        for (line, cells) in snapshot.rows.iter().enumerate() {
            let y = bounds.origin.y + cell_height * line as f32;
            let colored: Vec<(Hsla, Hsla)> = cells.iter().map(resolved).collect();
            // Backgrounds: runs of the same color, one quad each.
            let mut column = 0;
            while column < cells.len() {
                let bg = colored[column].1;
                let start = column;
                while column < cells.len() && colored[column].1 == bg {
                    column += 1;
                }
                if bg != palette.background {
                    // Whole pixels at both ends: no seams between neighbours of a fractional width.
                    let left = (bounds.origin.x + cell_width * start as f32).floor();
                    let right = (bounds.origin.x + cell_width * column as f32).ceil();
                    rects.push((
                        Bounds::new(point(left, y), size(right - left, cell_height)),
                        bg,
                    ));
                }
            }
            let baseline = y + (cell_height - (ascent + descent)) / 2. + ascent;
            for (column, cell) in cells.iter().enumerate() {
                if cell.flags.intersects(
                    Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN,
                ) {
                    continue;
                }
                let fg = colored[column].0;
                let x = bounds.origin.x + cell_width * column as f32;
                let width = match cell.flags.contains(Flags::WIDE_CHAR) {
                    true => cell_width * 2.,
                    false => cell_width,
                };
                if cell.flags.intersects(Flags::ALL_UNDERLINES) {
                    let at = point(x, baseline + px(2.));
                    lines.push((Bounds::new(at, size(width, px(1.))), fg));
                }
                if cell.flags.contains(Flags::STRIKEOUT) {
                    let at = point(x, baseline - ascent / 3.);
                    lines.push((Bounds::new(at, size(width, px(1.))), fg));
                }
                if cell.c == ' ' && cell.zerowidth.is_none() {
                    continue;
                }
                let Some(shaped) = shaped(&mut cache, &base, font_size, cell, window) else {
                    starved = true;
                    continue;
                };
                for glyph in shaped.iter() {
                    glyph_ops.push(GlyphOp {
                        origin: point(x + glyph.x, baseline),
                        glyph: *glyph,
                        color: fg,
                    });
                }
            }
        }
        drop(cache);
        if starved {
            // Clusters this frame had no time to shape: the next frame draws them.
            window.request_animation_frame();
        }
        // The cursor: a block with the character in the color of the background over it; an empty block
        // without the focus.
        let (cursor_line, cursor_column) = snapshot.cursor;
        // What the input method composes, underlined at the cursor instead of it.
        let composing = marked.and_then(|marked| {
            let line = usize::try_from(cursor_line).ok()?;
            let origin = point(
                bounds.origin.x + cell_width * cursor_column as f32,
                bounds.origin.y + cell_height * line as f32,
            );
            let run = TextRun {
                underline: Some(gpui_kit::UnderlineStyle {
                    thickness: px(1.),
                    color: Some(palette.foreground),
                    wavy: false,
                }),
                ..text_run(&base, &Cell::blank(), marked.len(), palette.foreground)
            };
            let shaped = window
                .text_system()
                .shape_line(marked.into(), font_size, &[run], None);
            Some((origin, shaped))
        });
        let cursor =
            (snapshot.cursor_shape != CursorShape::Hidden && cursor_on && composing.is_none())
                .then(|| {
                    let line = usize::try_from(cursor_line).ok()?;
                    let cell = snapshot.rows.get(line)?.get(cursor_column)?;
                    let width = match cell.flags.contains(Flags::WIDE_CHAR) {
                        true => cell_width * 2.,
                        false => cell_width,
                    };
                    let origin = point(
                        bounds.origin.x + cell_width * cursor_column as f32,
                        bounds.origin.y + cell_height * line as f32,
                    );
                    let shape = match focused {
                        true => snapshot.cursor_shape,
                        false => CursorShape::HollowBlock,
                    };
                    let glyph = (shape == CursorShape::Block && cell.c != ' ').then(|| {
                        let run = text_run(&base, cell, cell.c.len_utf8(), palette.background);
                        let text = cell.c.to_string();
                        window
                            .text_system()
                            .shape_line(text.into(), font_size, &[run], None)
                    });
                    Some((Bounds::new(origin, size(width, cell_height)), shape, glyph))
                })
                .flatten();
        let link = link
            .map(|cells| {
                let underline = |&(line, start, end): &(usize, usize, usize)| {
                    let x = bounds.origin.x + cell_width * start as f32;
                    let y = bounds.origin.y + cell_height * (line + 1) as f32 - px(2.);
                    Bounds::new(point(x, y), size(cell_width * (end - start) as f32, px(1.)))
                };
                cells.iter().map(underline).collect()
            })
            .unwrap_or_default();
        Prepared {
            age,
            composing,
            glyphs: glyph_ops,
            lines,
            rects,
            cursor,
            link,
            cell_height,
            font_size,
            cursor_color: palette.cursor,
            link_color: palette.ansi[12],
            started,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let prepare = prepared.started.elapsed();
        let painting = Instant::now();
        window.paint_layer(|window| {
            for (rect, color) in &prepared.rects {
                window.paint_quad(fill(*rect, *color));
            }
        });
        let font_size = prepared.font_size;
        // One layer: the primitives of a layer skip the bounds tree of the scene, 4–5 times cheaper
        // (report of the probe, section 3).
        window.paint_layer(|window| {
            for op in &prepared.glyphs {
                let _ = match op.glyph.is_emoji {
                    true => window.paint_emoji(op.origin, op.glyph.font_id, op.glyph.id, font_size),
                    false => window.paint_glyph(
                        op.origin,
                        op.glyph.font_id,
                        op.glyph.id,
                        font_size,
                        op.color,
                    ),
                };
            }
            for (rect, color) in &prepared.lines {
                window.paint_quad(fill(*rect, *color));
            }
        });
        if let Some((rect, shape, glyph)) = &prepared.cursor {
            let color = prepared.cursor_color;
            match shape {
                CursorShape::Block => {
                    window.paint_quad(fill(*rect, color));
                    if let Some(glyph) = glyph {
                        let height = prepared.cell_height;
                        let _ = glyph.paint(rect.origin, height, TextAlign::Left, None, window, cx);
                    }
                }
                CursorShape::Beam => window.paint_quad(fill(
                    Bounds::new(rect.origin, size(px(2.), rect.size.height)),
                    color,
                )),
                CursorShape::Underline => window.paint_quad(fill(
                    Bounds::new(
                        point(rect.origin.x, rect.bottom() - px(2.)),
                        size(rect.size.width, px(2.)),
                    ),
                    color,
                )),
                _ => window.paint_quad(outline(*rect, color, BorderStyle::Solid)),
            }
        }
        for link in &prepared.link {
            window.paint_quad(fill(*link, prepared.link_color));
        }
        if let Some((origin, shaped)) = &prepared.composing {
            let height = prepared.cell_height;
            let _ = shaped.paint(*origin, height, TextAlign::Left, None, window, cx);
        }
        // The keys the view does not take and the text the input method composes come to the view.
        let focus = self.view.read(cx).focus_handle(cx);
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        let time = FrameTime {
            prepare,
            paint: painting.elapsed(),
            age: prepared.age,
        };
        self.view.update(cx, |view, _| view.painted(time));
    }
}

/// The glyphs of a cell: shaped once for its cluster, bold and italic, with the font the system falls back
/// to (emoji, CJK).
/// The glyphs of the cluster of a cell: from the cache, or shaped now while the frame has budget for new
/// clusters; `None` when it has none left.
fn shaped(
    cache: &mut Glyphs,
    base: &Font,
    font_size: Pixels,
    cell: &Cell,
    window: &Window,
) -> Option<Rc<[CachedGlyph]>> {
    let mut cluster = String::new();
    cluster.push(cell.c);
    if let Some(marks) = &cell.zerowidth {
        cluster.extend(marks);
    }
    let key = (
        cluster,
        cell.flags.contains(Flags::BOLD),
        cell.flags.contains(Flags::ITALIC),
    );
    if let Some(cached) = cache.shaped.get(&key) {
        return Some(cached.clone());
    }
    if let Some(cached) = cache.older.remove(&key) {
        cache.shaped.insert(key, cached.clone());
        return Some(cached);
    }
    if cache.budget == 0 {
        return None;
    }
    cache.budget -= 1;
    let run = text_run(base, cell, key.0.len(), Hsla::default());
    let layout = window
        .text_system()
        .layout_line(key.0.as_str(), font_size, &[run], None);
    let glyphs: Rc<[CachedGlyph]> = layout
        .runs
        .iter()
        .flat_map(|run| {
            run.glyphs.iter().map(move |glyph| CachedGlyph {
                font_id: run.font_id,
                id: glyph.id,
                x: glyph.position.x,
                is_emoji: glyph.is_emoji,
            })
        })
        .collect();
    cache.shaped.insert(key, glyphs.clone());
    Some(glyphs)
}

fn text_run(base: &Font, cell: &Cell, len: usize, color: Hsla) -> TextRun {
    let mut font = base.clone();
    if cell.flags.contains(Flags::BOLD) {
        font.weight = FontWeight::BOLD;
    }
    if cell.flags.contains(Flags::ITALIC) {
        font.style = FontStyle::Italic;
    }
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// The copy a frame draws, the empty screen before the first one.
pub fn empty(size: GridSize) -> Rc<Snapshot> {
    Rc::new(crate::session::Session::empty(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RUN-1: the grid takes as many whole cells as fit, at least two columns and a line.
    #[test]
    fn run1_the_grid_follows_the_size_of_the_panel() {
        let metrics = Metrics {
            cell: (px(7.22), px(14.)),
            ascent: px(11.),
            descent: px(3.),
        };
        let bounds = |width: f32, height: f32| {
            Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)))
        };
        assert_eq!(
            metrics.grid(bounds(800., 310.)),
            GridSize {
                columns: 110,
                lines: 22
            }
        );
        assert_eq!(
            metrics.grid(bounds(1., 1.)),
            GridSize {
                columns: 2,
                lines: 1
            }
        );
    }
}
