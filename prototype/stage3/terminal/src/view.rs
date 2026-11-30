//! The view of a terminal in GPUI: a grid element that paints the cells, and the input of the keyboard and
//! the mouse. All of it is ours: alacritty_terminal has no drawing.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::Event,
    grid::{Dimensions, Scroll},
    index::{Column, Point as GridPoint, Side},
    selection::{Selection, SelectionType},
    term::{TermMode, cell::Flags, viewport_to_point},
    vte::ansi::CursorShape,
};
use gpui_kit::{
    App, Bounds, ClipboardItem, Context, Element, ElementId, Entity, FocusHandle, Focusable, Font,
    FontStyle, FontWeight, GlobalElementId, InspectorElementId, InteractiveElement as _,
    IntoElement, KeyDownEvent, Keystroke, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Render, ScrollDelta, ScrollEvent, ShapedLine,
    SharedString, StrikethroughStyle, Style, Styled as _, Task, TextAlign, TextRun, UnderlineStyle,
    Window, div, fill, font, point, px, relative, size,
};

use crate::{
    keys::{self, MouseButton as ReportButton},
    links::{self, Found, Target},
    palette,
    session::{Session, Size},
};

/// Timings of one frame of the grid.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStat {
    pub lock_wait: Duration,
    pub snapshot: Duration,
    pub shaping: Duration,
    pub paint: Duration,
    pub cells: usize,
    pub segments: usize,
}

/// How the cells become pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    /// A shaped line (`shape_line` with the width of a cell forced) per run of narrow cells.
    Lines,
    /// Each cell its glyphs from a cache of (cluster, bold, italic): `paint_glyph`, no shaping per frame.
    Glyphs,
}

/// How a frame takes the model from the thread that parses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockPolicy {
    /// `lock`: the frame waits for the parse of a part.
    Wait,
    /// `try_lock`: a busy model gives the last copy.
    Try,
}

/// A glyph of a cluster, with the font the system fell back to.
#[derive(Clone, Copy, Debug)]
pub struct CachedGlyph {
    font_id: gpui_kit::FontId,
    id: gpui_kit::GlyphId,
    x: Pixels,
    is_emoji: bool,
}

type GlyphKey = (String, bool, bool);

#[derive(Clone, Debug)]
pub struct Hovered {
    /// Per line of the viewport the columns [start, end) of the link: a wrapped one has several.
    pub cells: Vec<(usize, usize, usize)>,
    pub target: Target,
}

pub struct TerminalView {
    pub session: Session,
    focus: FocusHandle,
    pub font_family: SharedString,
    pub font_size: Pixels,
    pub size: Size,
    pub cell: (Pixels, Pixels),
    origin: Rc<RefCell<gpui_kit::Point<Pixels>>>,
    pub cursor_on: bool,
    pub blink: bool,
    pub option_as_meta: bool,
    pub stats: Rc<RefCell<Vec<FrameStat>>>,
    pub hovered: Option<Hovered>,
    selecting: bool,
    pub title: Option<String>,
    /// Whether the view asks for a frame on each wakeup of the model.
    pub follow: bool,
    pub frames_asked: u64,
    pub renderer: Renderer,
    pub lock_policy: LockPolicy,
    /// Frames that found the model busy and drew the last copy, and the oldest copy drawn.
    pub busy_frames: std::cell::Cell<u64>,
    pub stale_max: std::cell::Cell<Duration>,
    last: Rc<RefCell<Option<(Rc<Vec<Vec<Snap>>>, (i32, usize), CursorShape, Instant)>>>,
    glyphs: Rc<
        RefCell<(
            Pixels,
            std::collections::HashMap<GlyphKey, Rc<[CachedGlyph]>>,
        )>,
    >,
    _events: Task<()>,
    _blink: Option<Task<()>>,
}

impl TerminalView {
    pub fn new(session: Session, font_size: f32, cx: &mut Context<Self>) -> Self {
        let events = session.events.clone();
        let wakeup = session.wakeup.clone();
        let task = cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let alive = this.update(cx, |view, cx| match event {
                    Event::Wakeup => {
                        wakeup.store(false, Ordering::Release);
                        if view.follow {
                            view.frames_asked += 1;
                            cx.notify();
                        }
                    }
                    Event::Title(title) => view.title = Some(title),
                    Event::ResetTitle => view.title = None,
                    Event::ClipboardStore(_, text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text))
                    }
                    Event::Exit => cx.notify(),
                    Event::Bell => {}
                    _ => {}
                });
                if alive.is_err() {
                    return;
                }
            }
        });
        Self {
            size: Size {
                columns: 80,
                lines: 24,
            },
            session,
            focus: cx.focus_handle(),
            font_family: "Menlo".into(),
            font_size: px(font_size),
            cell: (px(8.), px(16.)),
            origin: Rc::default(),
            cursor_on: true,
            blink: true,
            option_as_meta: true,
            stats: Rc::default(),
            hovered: None,
            selecting: false,
            title: None,
            follow: true,
            frames_asked: 0,
            renderer: Renderer::Glyphs,
            lock_policy: LockPolicy::Try,
            busy_frames: Default::default(),
            stale_max: Default::default(),
            last: Rc::default(),
            glyphs: Rc::default(),
            _events: task,
            _blink: None,
        }
    }

    /// The cursor blinks every 500 ms while the view has the focus.
    pub fn start_blinking(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let alive = this.update(cx, |view, cx| {
                    if view.blink {
                        view.cursor_on = !view.cursor_on;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        });
        self._blink = Some(task);
    }

    pub fn stop_blinking(&mut self) {
        self._blink = None;
        self.cursor_on = true;
    }

    /// The top left corner of the grid in the window, from the last frame.
    pub fn origin(&self) -> gpui_kit::Point<Pixels> {
        *self.origin.borrow()
    }

    pub fn write(&self, bytes: Vec<u8>) {
        self.session.writer.write(bytes);
    }

    /// A keystroke for the terminal: `true` when it was taken.
    pub fn key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &keystroke.modifiers;
        if m.platform {
            return match keystroke.key.as_str() {
                "c" => {
                    let text = self.session.term.lock().selection_to_string();
                    if let Some(text) = text {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    true
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.paste(&text);
                    }
                    true
                }
                _ => false,
            };
        }
        let mode = *self.session.term.lock().mode();
        let Some(bytes) = keys::to_bytes(keystroke, mode, self.option_as_meta) else {
            return false;
        };
        {
            let mut term = self.session.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        self.cursor_on = true;
        self.hovered = None;
        self.write(bytes);
        cx.notify();
        true
    }

    pub fn paste(&self, text: &str) {
        let mode = *self.session.term.lock().mode();
        self.write(keys::paste(text, mode));
    }

    fn grid_point(&self, position: gpui_kit::Point<Pixels>) -> (GridPoint, Side, usize, usize) {
        let origin = *self.origin.borrow();
        let x = (position.x - origin.x).max(px(0.));
        let y = (position.y - origin.y).max(px(0.));
        let column = ((x / self.cell.0) as usize).min(self.size.columns.saturating_sub(1));
        let line = ((y / self.cell.1) as usize).min(self.size.lines.saturating_sub(1));
        let fraction = (x / self.cell.0) - column as f32;
        let side = if fraction < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let offset = self.session.term.lock().grid().display_offset();
        let point = viewport_to_point(offset, GridPoint::new(line, Column(column)));
        (point, side, column, line)
    }

    fn mouse_mode(&self, shift: bool) -> Option<TermMode> {
        let mode = *self.session.term.lock().mode();
        (mode.intersects(TermMode::MOUSE_MODE) && !shift).then_some(mode)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let (point, side, column, line) = self.grid_point(event.position);
        if let Some(mode) = self.mouse_mode(event.modifiers.shift) {
            let button = match event.button {
                MouseButton::Left => ReportButton::Left,
                MouseButton::Middle => ReportButton::Middle,
                _ => ReportButton::Right,
            };
            if let Some(bytes) =
                keys::mouse_report(button, true, false, column, line, &event.modifiers, mode)
            {
                self.write(bytes);
            }
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        if event.modifiers.platform
            && let Some(hovered) = self.hovered.clone()
        {
            println!("open: {:?}", hovered.target);
            return;
        }
        let kind = match event.click_count {
            2 => SelectionType::Semantic,
            3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        self.session.term.lock().selection = Some(Selection::new(kind, point, side));
        self.selecting = true;
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (point, side, column, line) = self.grid_point(event.position);
        if self.selecting {
            if let Some(selection) = self.session.term.lock().selection.as_mut() {
                selection.update(point, side);
            }
            cx.notify();
            return;
        }
        if let Some(mode) = self.mouse_mode(event.modifiers.shift)
            && event.pressed_button.is_some()
            && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
            && let Some(bytes) = keys::mouse_report(
                ReportButton::Left,
                true,
                true,
                column,
                line,
                &event.modifiers,
                mode,
            )
        {
            self.write(bytes);
        }
        let hovered = event
            .modifiers
            .platform
            .then(|| self.link_at(line, column))
            .flatten();
        if hovered.as_ref().map(|h| h.cells.clone())
            != self.hovered.as_ref().map(|h| h.cells.clone())
        {
            self.hovered = hovered;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (_, _, column, line) = self.grid_point(event.position);
        if let Some(mode) = self.mouse_mode(event.modifiers.shift)
            && let Some(bytes) = keys::mouse_report(
                ReportButton::Left,
                false,
                false,
                column,
                line,
                &event.modifiers,
                mode,
            )
        {
            self.write(bytes);
        }
        self.selecting = false;
        cx.notify();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y.round() as i32,
            ScrollDelta::Pixels(delta) => (delta.y / self.cell.1).round() as i32,
        };
        if lines == 0 {
            return;
        }
        let (_, _, column, line) = self.grid_point(event.position);
        let mode = *self.session.term.lock().mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            let button = if lines > 0 {
                ReportButton::WheelUp
            } else {
                ReportButton::WheelDown
            };
            for _ in 0..lines.unsigned_abs() {
                if let Some(bytes) =
                    keys::mouse_report(button, true, false, column, line, &event.modifiers, mode)
                {
                    self.write(bytes);
                }
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let key = if lines > 0 { "\x1bOA" } else { "\x1bOB" };
            self.write(key.repeat(lines.unsigned_abs() as usize).into_bytes());
        } else {
            self.session
                .term
                .lock()
                .scroll_display(Scroll::Delta(lines));
            cx.notify();
        }
    }

    /// The link under the pointer: the text of the logical line (wrapped rows joined) searched by
    /// [`links::find`]; ESLint rows take the path above. OSC 8 links of the cells first.
    pub fn link_at(&self, line: usize, column: usize) -> Option<Hovered> {
        let term = self.session.term.lock();
        let offset = term.grid().display_offset();
        let point = viewport_to_point(offset, GridPoint::new(line, Column(column)));
        if let Some(link) = term.grid()[point].hyperlink() {
            // The extent of an OSC 8 link: the neighbours with the same one.
            let row = &term.grid()[point.line];
            let same = |c: usize| row[Column(c)].hyperlink().as_ref() == Some(&link);
            let start = (0..=column)
                .rev()
                .take_while(|&c| same(c))
                .last()
                .unwrap_or(column);
            let end = (column..term.columns())
                .take_while(|&c| same(c))
                .last()
                .unwrap_or(column)
                + 1;
            return Some(Hovered {
                cells: vec![(line, start, end)],
                target: Target::Url(link.uri().to_owned()),
            });
        }
        let logical = Logical::of(&term, point.line);
        let byte = logical.byte_of(point.line, column)?;
        let mut found = links::find(&logical.text);
        if found.is_empty() {
            // An ESLint row: the nearest logical line above that is only an absolute path.
            let mut above: alacritty_terminal::index::Line = logical.first - 1usize;
            for _ in 0..200 {
                if above.0 < -(term.history_size() as i32) {
                    break;
                }
                let previous = Logical::of(&term, above);
                let trimmed = previous.text.trim();
                if trimmed.is_empty() {
                    break;
                }
                if trimmed.starts_with('/') && !trimmed.contains(' ') {
                    found.extend(links::eslint_row(&logical.text, trimmed));
                    break;
                }
                above = previous.first - 1usize;
            }
        }
        let Found { start, end, target } = found
            .into_iter()
            .find(|f| f.start <= byte && byte < f.end)?;
        let mut cells: Vec<(usize, usize, usize)> = Vec::new();
        for &(grid_line, column) in &logical.map[start..end] {
            let Ok(view_line) = usize::try_from(grid_line.0 + offset as i32) else {
                continue;
            };
            match cells.last_mut() {
                Some(last) if last.0 == view_line => last.2 = column + 1,
                _ => cells.push((view_line, column, column + 1)),
            }
        }
        Some(Hovered { cells, target })
    }
}

/// A logical line: the rows a long line was wrapped into, as one text, and the cell of each byte.
struct Logical {
    first: alacritty_terminal::index::Line,
    text: String,
    map: Vec<(alacritty_terminal::index::Line, usize)>,
}

impl Logical {
    /// At most 50 rows: a longer line is searched in that part only.
    fn of<T>(term: &alacritty_terminal::Term<T>, line: alacritty_terminal::index::Line) -> Self {
        let grid = term.grid();
        let columns = term.columns();
        let wraps = |l: alacritty_terminal::index::Line| {
            grid[l][Column(columns - 1)].flags.contains(Flags::WRAPLINE)
        };
        let top = alacritty_terminal::index::Line(-(term.history_size() as i32));
        let bottom = alacritty_terminal::index::Line(term.screen_lines() as i32 - 1);
        let mut first = line;
        while first > top && (first - line).0 > -50 && wraps(first - 1usize) {
            first = first - 1usize;
        }
        let mut last = line;
        while last < bottom && (last - line).0 < 50 && wraps(last) {
            last = last + 1usize;
        }
        let mut text = String::new();
        let mut map = Vec::new();
        let mut current = first;
        while current <= last {
            let row = &grid[current];
            for c in 0..columns {
                let cell = &row[Column(c)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                text.push(cell.c);
                map.extend(std::iter::repeat_n((current, c), cell.c.len_utf8()));
            }
            current = current + 1usize;
        }
        Self { first, text, map }
    }

    fn byte_of(&self, line: alacritty_terminal::index::Line, column: usize) -> Option<usize> {
        self.map.iter().position(|&(l, c)| l == line && c >= column)
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("terminal")
            .track_focus(&self.focus)
            .key_context("terminal")
            .size_full()
            .bg(palette::hex(palette::BACKGROUND))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if view.key(&event.keystroke, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(Grid { view: cx.entity() })
    }
}

/// The element that paints the cells.
pub struct Grid {
    view: Entity<TerminalView>,
}

/// A piece of a row painted as one shaped line: its first column and its text with runs.
struct Segment {
    column: usize,
    line: ShapedLine,
}

/// A copy of what is seen: cells with their colors resolved, the cursor.
pub fn snapshot<T: alacritty_terminal::event::EventListener>(
    term: &alacritty_terminal::Term<T>,
) -> crate::session::Seen {
    let columns = term.columns();
    let lines = term.screen_lines();
    let content = term.renderable_content();
    let colors = content.colors;
    let selection = content.selection;
    let offset = content.display_offset;
    let cursor = content.cursor;
    let mut grid: Vec<Vec<Snap>> = vec![Vec::with_capacity(columns); lines];
    for indexed in content.display_iter {
        let Some(row) = usize::try_from(indexed.point.line.0 + offset as i32)
            .ok()
            .and_then(|line| grid.get_mut(line))
        else {
            continue;
        };
        let cell = indexed.cell;
        let mut fg = palette::resolve(cell.fg, cell.flags, colors, true);
        let mut bg = palette::resolve(cell.bg, cell.flags, colors, false);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if selection.is_some_and(|range| range.contains(indexed.point)) {
            bg = palette::SELECTION;
        }
        row.push(Snap {
            c: cell.c,
            zerowidth: cell.zerowidth().map(<[char]>::to_vec),
            fg,
            bg,
            flags: cell.flags,
        });
    }
    (
        grid,
        (cursor.point.line.0 + offset as i32, cursor.point.column.0),
        cursor.shape,
    )
}

/// A glyph to paint: its baseline origin.
struct GlyphOp {
    origin: gpui_kit::Point<Pixels>,
    glyph: CachedGlyph,
    color: u32,
}

pub struct Prepared {
    glyph_ops: Vec<GlyphOp>,
    /// Underlines and strikes of the glyph renderer.
    lines: Vec<(Bounds<Pixels>, u32)>,
    rects: Vec<(Bounds<Pixels>, u32)>,
    rows: Vec<(usize, Vec<Segment>)>,
    cursor: Option<(Bounds<Pixels>, CursorShape, Option<ShapedLine>)>,
    link: Vec<Bounds<Pixels>>,
    stat: FrameStat,
    started: Instant,
}

#[derive(Clone)]
pub struct Snap {
    c: char,
    zerowidth: Option<Vec<char>>,
    fg: u32,
    bg: u32,
    flags: Flags,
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
        let (family, font_size) = {
            let view = self.view.read(cx);
            (view.font_family.clone(), view.font_size)
        };
        let base = font(family);
        let font_id = window.text_system().resolve_font(&base);
        let cell_width = window
            .text_system()
            .advance(font_id, font_size, 'm')
            .map(|advance| advance.width)
            .unwrap_or(font_size * 0.6);
        let ascent = window.text_system().ascent(font_id, font_size);
        let descent = window.text_system().descent(font_id, font_size);
        // GPUI gives the descent below the baseline as a negative number.
        let descent = descent.abs();
        let cell_height = (ascent + descent).ceil();
        let columns = ((bounds.size.width / cell_width) as usize).max(2);
        let lines = ((bounds.size.height / cell_height) as usize).max(1);
        let new_size = Size { columns, lines };
        self.view.update(cx, |view, _| {
            *view.origin.borrow_mut() = bounds.origin;
            view.cell = (cell_width, cell_height);
            if view.size != new_size {
                view.size = new_size;
                view.session
                    .resize(new_size, f32::from(cell_width), f32::from(cell_height));
            }
        });
        let view = self.view.read(cx);
        let (cursor_on, focused, hovered) = (
            view.cursor_on,
            view.focus.is_focused(window),
            view.hovered.clone(),
        );

        // Copy what is seen under the lock; everything else without it. With `try_lock` the frame never
        // waits for the thread that parses (AR-4): a busy model gives the last copy and another frame.
        let locking = Instant::now();
        let blocking = view.lock_policy == LockPolicy::Wait;
        let term = if blocking {
            Some(view.session.term.lock())
        } else {
            view.session.term.try_lock_unfair()
        };
        let lock_wait = locking.elapsed();
        let copying = Instant::now();
        let last = view.last.clone();
        let (grid, cursor_point, cursor_shape) = match term {
            Some(term) => {
                let (grid, cursor_point, shape) = snapshot(&term);
                drop(term);
                let grid = Rc::new(grid);
                *last.borrow_mut() = Some((grid.clone(), cursor_point, shape, Instant::now()));
                (grid, cursor_point, shape)
            }
            None => {
                view.busy_frames.set(view.busy_frames.get() + 1);
                // The thread that parses has the model: the last copy now, a new one in the next frame. That
                // thread makes a copy between two parts when asked (variant B).
                window.request_animation_frame();
                view.session
                    .snapshot_wanted
                    .store(true, std::sync::atomic::Ordering::Release);
                if let Some((at, (grid, point, shape))) =
                    view.session.snapshot.lock().expect("the copy").take()
                {
                    *last.borrow_mut() = Some((Rc::new(grid), point, shape, at));
                }
                match last.borrow().clone() {
                    Some((grid, point, shape, at)) => {
                        let age = at.elapsed();
                        if age > view.stale_max.get() {
                            view.stale_max.set(age);
                        }
                        (grid, point, shape)
                    }
                    None => (
                        Rc::new(vec![Vec::new(); lines]),
                        (0, 0),
                        CursorShape::Hidden,
                    ),
                }
            }
        };
        let cursor = alacritty_terminal::term::RenderableCursor {
            shape: cursor_shape,
            point: GridPoint::new(
                alacritty_terminal::index::Line(cursor_point.0),
                Column(cursor_point.1),
            ),
        };
        let _ = cursor.point;
        let snapshot = copying.elapsed();

        let shaping = Instant::now();
        let renderer = self.view.read(cx).renderer;
        let cache = self.view.read(cx).glyphs.clone();
        let mut cache = cache.borrow_mut();
        if cache.0 != font_size {
            *cache = (font_size, Default::default());
        }
        let glyph_cache = &mut cache.1;
        let mut glyph_ops = Vec::new();
        let mut glyph_lines = Vec::new();
        let mut rects = Vec::new();
        let mut rows = Vec::with_capacity(lines);
        let mut segments_count = 0;
        let default_bg = palette::BACKGROUND;
        for (line, cells) in grid.iter().enumerate() {
            let y = bounds.origin.y + cell_height * line as f32;
            // Backgrounds: runs of the same color, one quad each.
            let mut column = 0;
            while column < cells.len() {
                let bg = cells[column].bg;
                let start = column;
                while column < cells.len() && cells[column].bg == bg {
                    column += 1;
                }
                if bg != default_bg {
                    let x = bounds.origin.x + cell_width * start as f32;
                    // Whole pixels at both ends: no seams between neighbours of fractional width.
                    let left = x.floor();
                    let right = (bounds.origin.x + cell_width * column as f32).ceil();
                    rects.push((
                        Bounds::new(point(left, y), size(right - left, cell_height)),
                        bg,
                    ));
                }
            }
            if renderer == Renderer::Glyphs {
                let baseline = y + (cell_height - (ascent + descent)) / 2. + ascent;
                for (column, cell) in cells.iter().enumerate() {
                    if cell.flags.intersects(
                        Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN,
                    ) {
                        continue;
                    }
                    let x = bounds.origin.x + cell_width * column as f32;
                    let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                        cell_width * 2.
                    } else {
                        cell_width
                    };
                    if cell.flags.intersects(Flags::ALL_UNDERLINES) {
                        glyph_lines.push((
                            Bounds::new(point(x, baseline + px(2.)), size(width, px(1.))),
                            cell.fg,
                        ));
                    }
                    if cell.flags.contains(Flags::STRIKEOUT) {
                        glyph_lines.push((
                            Bounds::new(point(x, baseline - ascent / 3.), size(width, px(1.))),
                            cell.fg,
                        ));
                    }
                    if cell.c == ' ' && cell.zerowidth.is_none() {
                        continue;
                    }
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
                    let cached = glyph_cache.get(&key).cloned();
                    let cached = match cached {
                        Some(cached) => cached,
                        None => {
                            let run = text_run(&base, cell, key.0.len());
                            let layout = window.text_system().layout_line(
                                key.0.as_str(),
                                font_size,
                                &[run],
                                None,
                            );
                            let shaped: Rc<[CachedGlyph]> = layout
                                .runs
                                .iter()
                                .flat_map(|run| {
                                    run.glyphs.iter().map(move |g| CachedGlyph {
                                        font_id: run.font_id,
                                        id: g.id,
                                        x: g.position.x,
                                        is_emoji: g.is_emoji,
                                    })
                                })
                                .collect();
                            glyph_cache.insert(key, shaped.clone());
                            shaped
                        }
                    };
                    for glyph in cached.iter() {
                        glyph_ops.push(GlyphOp {
                            origin: point(x + glyph.x, baseline),
                            glyph: *glyph,
                            color: cell.fg,
                        });
                        segments_count += 1;
                    }
                }
                rows.push((line, Vec::new()));
                continue;
            }
            // Text: a segment is a run of narrow cells without combining marks; a wide or a combined one is a
            // segment of its own. Each is shaped with the width of a cell forced.
            let mut segments = Vec::new();
            let mut column = 0;
            while column < cells.len() {
                let cell = &cells[column];
                if cell.flags.intersects(
                    Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN,
                ) || (cell.c == ' '
                    && cell.zerowidth.is_none()
                    && !cell
                        .flags
                        .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT))
                {
                    column += 1;
                    continue;
                }
                let start = column;
                let mut text = String::new();
                let mut runs: Vec<TextRun> = Vec::new();
                let single = cell.flags.contains(Flags::WIDE_CHAR) || cell.zerowidth.is_some();
                loop {
                    let cell = &cells[column];
                    let before = text.len();
                    text.push(cell.c);
                    if let Some(marks) = &cell.zerowidth {
                        text.extend(marks);
                    }
                    let run = text_run(&base, cell, text.len() - before);
                    match runs.last_mut() {
                        Some(last) if same_style(last, &run) => last.len += run.len,
                        _ => runs.push(run),
                    }
                    column += 1;
                    if single || column >= cells.len() {
                        break;
                    }
                    let next = &cells[column];
                    if next.flags.intersects(
                        Flags::WIDE_CHAR
                            | Flags::WIDE_CHAR_SPACER
                            | Flags::LEADING_WIDE_CHAR_SPACER
                            | Flags::HIDDEN,
                    ) || next.zerowidth.is_some()
                    {
                        break;
                    }
                }
                let force = (!single).then_some(cell_width);
                let shaped = window
                    .text_system()
                    .shape_line(text.into(), font_size, &runs, force);
                segments.push(Segment {
                    column: start,
                    line: shaped,
                });
            }
            segments_count += segments.len();
            rows.push((line, segments));
        }

        // The cursor: a block with the character in the color of the background over it.
        let cursor = (cursor.shape != CursorShape::Hidden && cursor_on && cursor_point.0 >= 0)
            .then(|| {
                let (line, column) = (cursor_point.0 as usize, cursor_point.1);
                let cell = grid.get(line)?.get(column)?;
                let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                    cell_width * 2.
                } else {
                    cell_width
                };
                let origin = point(
                    bounds.origin.x + cell_width * column as f32,
                    bounds.origin.y + cell_height * line as f32,
                );
                let shape = if focused {
                    cursor.shape
                } else {
                    CursorShape::HollowBlock
                };
                let glyph = (shape == CursorShape::Block && cell.c != ' ').then(|| {
                    let mut inverse = cell.clone();
                    inverse.fg = palette::BACKGROUND;
                    let run = text_run(&base, &inverse, cell.c.len_utf8());
                    window.text_system().shape_line(
                        cell.c.to_string().into(),
                        font_size,
                        &[run],
                        None,
                    )
                });
                Some((Bounds::new(origin, size(width, cell_height)), shape, glyph))
            })
            .flatten();
        let link: Vec<Bounds<Pixels>> = hovered
            .map(|h| {
                h.cells
                    .iter()
                    .map(|&(line, start, end)| {
                        let x = bounds.origin.x + cell_width * start as f32;
                        let y = bounds.origin.y + cell_height * (line + 1) as f32 - px(2.);
                        Bounds::new(point(x, y), size(cell_width * (end - start) as f32, px(1.)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let stat = FrameStat {
            lock_wait,
            snapshot,
            shaping: shaping.elapsed(),
            paint: Duration::ZERO,
            cells: columns * lines,
            segments: segments_count,
        };
        drop(cache);
        Prepared {
            glyph_ops,
            lines: glyph_lines,
            rects,
            rows,
            cursor,
            link,
            stat,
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
        let painting = Instant::now();
        let (cell_width, cell_height) = self.view.read(cx).cell;
        window.paint_layer(|window| {
            for (rect, color) in &prepared.rects {
                window.paint_quad(fill(*rect, palette::hex(*color)));
            }
        });
        let font_size = self.view.read(cx).font_size;
        // One layer: the primitives of a layer skip the bounds tree of the scene (as `ShapedLine::paint`).
        window.paint_layer(|window| {
            let mut last = (u32::MAX, palette::hex(0));
            for op in &prepared.glyph_ops {
                if last.0 != op.color {
                    last = (op.color, palette::hex(op.color));
                }
                let _ = if op.glyph.is_emoji {
                    window.paint_emoji(op.origin, op.glyph.font_id, op.glyph.id, font_size)
                } else {
                    window.paint_glyph(op.origin, op.glyph.font_id, op.glyph.id, font_size, last.1)
                };
            }
            for (rect, color) in &prepared.lines {
                window.paint_quad(fill(*rect, palette::hex(*color)));
            }
        });
        for (line, segments) in &prepared.rows {
            let y = bounds.origin.y + cell_height * *line as f32;
            for segment in segments {
                let x = bounds.origin.x + cell_width * segment.column as f32;
                let _ =
                    segment
                        .line
                        .paint(point(x, y), cell_height, TextAlign::Left, None, window, cx);
            }
        }
        if let Some((rect, shape, glyph)) = &prepared.cursor {
            let color = palette::hex(palette::CURSOR);
            match shape {
                CursorShape::Block => {
                    window.paint_quad(fill(*rect, color));
                    if let Some(glyph) = glyph {
                        let _ = glyph.paint(
                            rect.origin,
                            cell_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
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
                _ => window.paint_quad(gpui_kit::outline(
                    *rect,
                    color,
                    gpui_kit::BorderStyle::Solid,
                )),
            }
        }
        for link in &prepared.link {
            window.paint_quad(fill(*link, palette::hex(0x61afef)));
        }
        let mut stat = prepared.stat;
        stat.paint = painting.elapsed();
        let _ = prepared.started;
        self.view.read(cx).stats.borrow_mut().push(stat);
    }
}

fn text_run(base: &Font, cell: &Snap, len: usize) -> TextRun {
    let mut font = base.clone();
    if cell.flags.contains(Flags::BOLD) {
        font.weight = FontWeight::BOLD;
    }
    if cell.flags.contains(Flags::ITALIC) {
        font.style = FontStyle::Italic;
    }
    let color = palette::hex(cell.fg);
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: cell
            .flags
            .intersects(Flags::ALL_UNDERLINES)
            .then_some(UnderlineStyle {
                thickness: px(1.),
                color: Some(color),
                wavy: cell.flags.contains(Flags::UNDERCURL),
            }),
        strikethrough: cell
            .flags
            .contains(Flags::STRIKEOUT)
            .then_some(StrikethroughStyle {
                thickness: px(1.),
                color: Some(color),
            }),
    }
}

fn same_style(a: &TextRun, b: &TextRun) -> bool {
    a.font == b.font
        && a.color == b.color
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
}
