//! The gutter of the editor of gpui-kit with the marks of git (GIT-1), the marks of inheritance (NAV-8) and a
//! column of blame (GIT-6), without a change of the fork: one empty `GutterDecorationCollection` keeps a strip
//! before the line numbers as wide as all three, and an element after the editor draws them over it with the
//! layout of the same frame, as `crates/editor/src/language/marks.rs` does for the marks of inheritance.
//!
//!   probe gutter <lines> <light|dark> [--wrap] [--fold] [--no-blame] [--no-git] [--keys N] [--picture FILE]
//!
//! The text of the document is compared with its base (the text of HEAD, here a generated one) off the main
//! thread: one comparison at a time, the newest text after it; an edit moves the marks below it at once.

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, ContentMask, Context,
    Element, ElementId, Entity, Focusable as _, GlobalElementId, Hsla, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, MouseButton, ParentElement as _, Pixels, Point,
    Render, SharedString, StatefulInteractiveElement as _, Style, Styled as _, Subscription, Task,
    TextRun, Window, anchored,
    component::{
        ActiveTheme as _, Theme, ThemeMode, h_flex,
        input::{
            Editor, EditorState, GutterDecorationCollection, InputEditsEvent,
            OverviewRulerDecoration, OverviewRulerDecorationCollection, OverviewRulerLane, Rope,
            RopeExt as _,
        },
        v_flex,
    },
    deferred, div, point,
    prelude::FluentBuilder as _,
    px, relative, size,
};

use crate::{
    bench::{ms, rss_kib},
    frames::{self, frame_after},
    patch::{self, Group},
    texts,
};

/// A column of the marks of inheritance, as in the product (`marks::SLOT`).
const SLOT: Pixels = px(14.);
const MARKS: Pixels = px(28.);
/// The bar of git and the space after it.
const BAR: Pixels = px(3.);
const GIT: Pixels = px(6.);
/// Between the text of blame and the marks.
const BLAME_GAP: Pixels = px(8.);
/// A comparison starts this long after the edit that wants it, if none is running.
const SETTLE: Duration = Duration::from_millis(8);

/// What the probe saw, for the report.
#[derive(Default)]
struct Stats {
    /// Time of our handler of an edit on the main thread.
    on_edit: Vec<Duration>,
    /// Time of a comparison in the background.
    diffs: Vec<Duration>,
    /// From the edit to the marks of its text.
    lag: Vec<Duration>,
    /// The overlay of the last frame: its time in prepaint and how many elements it built.
    overlay: Vec<Duration>,
    elements: usize,
    /// The first line the overlay drew and its top: compared with the layout of the editor after the frame.
    first_drawn: Option<(usize, Pixels)>,
    bars: Vec<(usize, Bounds<Pixels>)>,
    blames: Vec<(usize, Bounds<Pixels>)>,
    clicks: Vec<String>,
}

/// The marks of one document.
struct Gutter {
    editor: Entity<EditorState>,
    base: Arc<String>,
    groups: Vec<Group>,
    /// Bumped by every edit; a comparison is for the version it started with.
    version: u64,
    /// The edits after the text of the last comparison that was started, by lines, with their versions and
    /// times: replayed on its result, so a result that comes late is still right.
    log: Vec<(u64, Instant, Lines)>,
    comparing: Option<Task<()>>,
    /// A comparison is wanted after the running one.
    again: bool,
    git: bool,
    blame: bool,
    blame_width: Pixels,
    /// Who and when, per line of the base: generated.
    authors: Vec<SharedString>,
    popup: Option<(usize, Point<Pixels>)>,
    stats: Rc<RefCell<Stats>>,
    _strip: GutterDecorationCollection,
    ruler: OverviewRulerDecorationCollection,
    _edits: Subscription,
}

impl Gutter {
    fn new(
        editor: Entity<EditorState>,
        base: String,
        git: bool,
        blame: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let authors = blame_labels(&base);
        let blame_width = if blame {
            widest(&authors, window, cx) + BLAME_GAP
        } else {
            px(0.)
        };
        let width = blame_width + MARKS + if git { GIT } else { px(0.) };
        let (strip, ruler) = editor.update(cx, |editor, cx| {
            editor.set_gutter_decorations_width(width, cx);
            (
                editor.create_gutter_decorations_collection(Vec::new(), cx),
                editor.create_overview_ruler_decorations_collection(Vec::new(), cx),
            )
        });
        let edits = cx.subscribe(&editor, Self::on_edits);
        let mut gutter = Self {
            editor,
            base: Arc::new(base),
            groups: Vec::new(),
            version: 0,
            log: Vec::new(),
            comparing: None,
            again: false,
            git,
            blame,
            blame_width,
            authors,
            popup: None,
            stats: Rc::default(),
            _strip: strip,
            ruler,
            _edits: edits,
        };
        if git {
            gutter.compare(cx);
        }
        gutter
    }

    /// An edit: the marks below it move at once; a comparison of the new text comes after.
    fn on_edits(
        &mut self,
        _: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if !self.git {
            return;
        }
        let began = Instant::now();
        self.version += 1;
        for (edit, _) in event.edits() {
            let lines = Lines {
                start: edit.start_position.row,
                old_end: edit.old_end_position.row,
                new_end: edit.new_end_position.row,
            };
            shift(&mut self.groups, lines);
            self.log.push((self.version, began, lines));
        }
        if self.comparing.is_some() {
            self.again = true;
        } else {
            self.compare(cx);
        }
        self.stats.borrow_mut().on_edit.push(began.elapsed());
        cx.notify();
    }

    /// Compares the text of the editor with the base off the main thread. The rope is shared, not copied.
    fn compare(&mut self, cx: &mut Context<Self>) {
        let rope: Rope = self.editor.read(cx).text().clone();
        let base = self.base.clone();
        let version = self.version;
        let pause = cx.background_executor().timer(SETTLE);
        self.again = false;
        let task = cx.spawn(async move |this, cx| {
            pause.await;
            let compared = cx
                .background_spawn(async move {
                    let began = Instant::now();
                    let text = rope.to_string();
                    let groups = patch::imara_groups(&base, &text, imara_diff::Algorithm::Myers);
                    (groups, began.elapsed())
                })
                .await;
            let _ = this.update(cx, |this, cx| this.compared(version, compared, cx));
        });
        self.comparing = Some(task);
    }

    fn compared(
        &mut self,
        version: u64,
        (mut groups, took): (Vec<Group>, Duration),
        cx: &mut Context<Self>,
    ) {
        self.comparing = None;
        let mut stats = self.stats.borrow_mut();
        stats.diffs.push(took);
        // The edit that made the compared text: the marks of its text are here now.
        if let Some((_, at, _)) = self
            .log
            .iter()
            .rev()
            .find(|(logged, _, _)| *logged == version)
        {
            stats.lag.push(at.elapsed());
        }
        // The edits made while it was compared move its groups as they moved the shown ones.
        self.log.retain(|(logged, _, _)| *logged > version);
        for (_, _, lines) in &self.log {
            shift(&mut groups, *lines);
        }
        {
            self.groups = groups;
            let rope = self.editor.read(cx).text().clone();
            let ruler: Vec<_> = self
                .groups
                .iter()
                .map(|group| {
                    let (start, end) = line_span(&rope, group);
                    OverviewRulerDecoration::new(start..end)
                        .with_lane(OverviewRulerLane::Left)
                        .with_color(color(kind(group), cx))
                })
                .collect();
            drop(stats);
            self.ruler.set(ruler, cx);
        }
        if self.again || version != self.version {
            self.compare(cx);
        }
        cx.notify();
    }

    /// The old lines of a group come back (GIT-1: revert from the gutter). One edit of the editor, one undo.
    fn revert(&mut self, group: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.get(group).cloned() else {
            return;
        };
        let old: String = patch::lines(&self.base)[group.old.clone()].concat();
        let applied = self.editor.update(cx, |editor, cx| {
            let rope = editor.text().clone();
            let (start, end) = line_span(&rope, &group);
            editor.apply_edits(vec![(start..end, old)], window, cx)
        });
        self.popup = None;
        self.stats
            .borrow_mut()
            .clicks
            .push(format!("revert {:?}: applied {applied}", group));
        cx.notify();
    }
}

/// An edit by lines: where it starts, where the replaced text ended, where the new text ends.
#[derive(Clone, Copy, Debug)]
struct Lines {
    start: usize,
    old_end: usize,
    new_end: usize,
}

/// Moves the groups below an edit by its lines; a group the edit is in covers the new lines too, until the
/// next comparison says what changed.
fn shift(groups: &mut [Group], lines: Lines) {
    let delta = lines.new_end as isize - lines.old_end as isize;
    for group in groups {
        if group.new.start > lines.old_end {
            group.new.start = group.new.start.saturating_add_signed(delta);
            group.new.end = group.new.end.saturating_add_signed(delta);
        } else if group.new.end > lines.start
            || (group.new.is_empty() && group.new.start == lines.start)
        {
            group.new.end = group
                .new
                .end
                .saturating_add_signed(delta)
                .max(lines.new_end + 1);
        }
    }
}

/// Bytes of the new lines of a group in the rope; an empty group is the start of its line.
fn line_span(rope: &Rope, group: &Group) -> (usize, usize) {
    let lines = rope.lines_len();
    let at = |line: usize| {
        if line >= lines {
            rope.len()
        } else {
            rope.line_start_offset(line)
        }
    };
    (at(group.new.start), at(group.new.end))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Added,
    Modified,
    Deleted,
}

fn kind(group: &Group) -> Kind {
    match (group.old.is_empty(), group.new.is_empty()) {
        (true, _) => Kind::Added,
        (_, true) => Kind::Deleted,
        _ => Kind::Modified,
    }
}

/// The colors of the theme: success for added, info for modified, the muted text for deleted.
fn color(kind: Kind, cx: &App) -> Hsla {
    match kind {
        Kind::Added => cx.theme().success,
        Kind::Modified => cx.theme().info,
        Kind::Deleted => cx.theme().muted_foreground,
    }
}

/// «Author, date» for each line: runs of lines of one commit, a few authors with Cyrillic names.
fn blame_labels(base: &str) -> Vec<SharedString> {
    let authors = [
        "Anna Petrova",
        "Иван Сидоров",
        "Max",
        "Ольга Кузнецова-Смирнова",
        "bot",
    ];
    let mut random = texts::Random::new(3);
    let mut labels = Vec::new();
    let mut current = SharedString::default();
    for (line, _) in base.split_inclusive('\n').enumerate() {
        if line % 7 == 0 || current.is_empty() {
            let author = authors[random.below(authors.len())];
            let day = 1 + random.below(28);
            let month = 1 + random.below(12);
            current = format!("{author}  2026-{month:02}-{day:02}").into();
        }
        labels.push(current.clone());
    }
    labels
}

/// The width of the widest label, shaped with the font of the editor: the column is as wide as its content.
fn widest(labels: &[SharedString], window: &mut Window, cx: &App) -> Pixels {
    let mut distinct: Vec<&SharedString> = labels.iter().collect();
    distinct.sort();
    distinct.dedup();
    let font = gpui_kit::Font {
        family: cx.theme().mono_font_family.clone(),
        ..Default::default()
    };
    let size = cx.theme().mono_font_size * 0.85;
    distinct
        .into_iter()
        .map(|label| {
            let run = TextRun {
                len: label.len(),
                font: font.clone(),
                color: cx.theme().foreground,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(label.clone(), size, &[run], None)
                .width
        })
        .fold(px(0.), Pixels::max)
}

/// The view: the editor, the layer over its gutter, the panel of a group.
struct GutterProbe {
    editor: Entity<EditorState>,
    gutter: Entity<Gutter>,
}

impl Render for GutterProbe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let popup = self.gutter.read(cx).popup;
        div()
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .child(Editor::new(&self.editor).appearance(false).size_full())
            .child(GutterElement {
                gutter: self.gutter.clone(),
                built: Vec::new(),
            })
            .children(popup.map(|(group, at)| panel(&self.gutter, group, at, cx)))
    }
}

/// The panel of a group (GIT-1): its old text, Revert, Show Diff.
fn panel(gutter: &Entity<Gutter>, ix: usize, at: Point<Pixels>, cx: &App) -> AnyElement {
    let state = gutter.read(cx);
    let Some(group) = state.groups.get(ix).cloned() else {
        return div().into_any_element();
    };
    let old: Vec<SharedString> = patch::lines(&state.base)[group.old.clone()]
        .iter()
        .take(12)
        .map(|line| SharedString::from(line.trim_end().to_owned()))
        .collect();
    let theme = cx.theme();
    let revert = gutter.downgrade();
    let shown = gutter.downgrade();
    let button = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded_sm()
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .child(label)
    };
    deferred(
        anchored().position(at).snap_to_window().child(
            v_flex()
                .id("group-panel")
                .occlude()
                .min_w(px(360.))
                .p_2()
                .gap_1()
                .bg(theme.popover)
                .text_color(theme.popover_foreground)
                .border_1()
                .border_color(theme.border)
                .rounded_md()
                .shadow_md()
                .child(
                    h_flex()
                        .gap_2()
                        .child(button("revert", "Revert").on_click(move |_, window, cx| {
                            let _ = revert.update(cx, |gutter, cx| gutter.revert(ix, window, cx));
                        }))
                        .child(button("show-diff", "Show Diff").on_click(move |_, _, cx| {
                            let _ = shown.update(cx, |gutter, _| {
                                gutter
                                    .stats
                                    .borrow_mut()
                                    .clicks
                                    .push(format!("show diff {ix}"));
                            });
                        })),
                )
                .child(
                    v_flex()
                        .font_family(theme.mono_font_family.clone())
                        .text_size(theme.mono_font_size)
                        .when(old.is_empty(), |this| this.child("(added lines)"))
                        .children(
                            old.into_iter()
                                .map(|line| div().bg(theme.danger.opacity(0.12)).child(line)),
                        ),
                ),
        ),
    )
    .with_priority(1)
    .into_any_element()
}

/// Draws over the strip of the gutter: the blame column, two columns of marks, the bar of git. Laid out after
/// the editor in the same frame, so the lines, the scroll and the folds are those of this frame.
struct GutterElement {
    gutter: Entity<Gutter>,
    built: Vec<AnyElement>,
}

impl Element for GutterElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("gutter-layer".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: gpui_kit::Position::Absolute,
            inset: gpui_kit::Edges {
                top: px(0.).into(),
                left: px(0.).into(),
                ..Default::default()
            },
            size: gpui_kit::Size {
                width: relative(1.).into(),
                height: relative(1.).into(),
            },
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let began = Instant::now();
        self.built.clear();
        let gutter = self.gutter.read(cx);
        let stats = gutter.stats.clone();
        let editor = gutter.editor.read(cx);
        let (Some(rows), Some(line_height)) = (editor.visible_row_range(), editor.line_height())
        else {
            return;
        };
        let display = editor.display_map();
        let text = editor.text();
        let first = display.display_row_to_buffer_line(rows.start);
        let last = display.display_row_to_buffer_line(rows.end.saturating_sub(1).max(rows.start));
        let left = editor.input_bounds().origin.x;
        let top_of = |line: usize| -> Option<Bounds<Pixels>> {
            let start = text.line_start_offset(line.min(text.lines_len().saturating_sub(1)));
            editor.range_to_bounds(&(start..start))
        };
        // The bottom of a line: the last row of a wrapped one.
        let bottom_of = |line: usize| -> Option<Pixels> {
            let line = line.min(text.lines_len().saturating_sub(1));
            let end = text.line_end_offset(line);
            editor
                .range_to_bounds(&(end..end))
                .map(|bounds| bounds.bottom())
        };
        // The fold a hidden line is in: its first line is the row that shows it.
        let shown_line = |line: usize| -> usize {
            if !display.is_buffer_line_hidden(line) {
                return line;
            }
            display
                .folded_ranges()
                .iter()
                .find(|fold| fold.start_line < line && line <= fold.end_line)
                .map_or(line, |fold| fold.start_line)
        };
        let mut items: Vec<(Bounds<Pixels>, AnyElement)> = Vec::new();
        let mut first_drawn = None;
        let theme = cx.theme();

        // Blame: the text of the line, its click.
        if gutter.blame {
            for line in first..=last {
                if display.is_buffer_line_hidden(line) {
                    continue;
                }
                let Some(row) = top_of(line) else { continue };
                first_drawn.get_or_insert((line, row.origin.y));
                let label = gutter.authors.get(line).cloned().unwrap_or_default();
                let place = Bounds::new(
                    point(left, row.origin.y),
                    size(gutter.blame_width - BLAME_GAP, line_height),
                );
                let weak = self.gutter.downgrade();
                let element = div()
                    .id(("blame", line))
                    .size_full()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(theme.mono_font_size * 0.85)
                    .line_height(line_height)
                    .text_color(theme.muted_foreground)
                    .cursor_pointer()
                    .block_mouse_except_scroll()
                    .hover(|this| this.text_color(theme.foreground))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = weak.update(cx, |gutter, _| {
                            gutter
                                .stats
                                .borrow_mut()
                                .clicks
                                .push(format!("blame of line {}", line + 1));
                        });
                    })
                    .child(label)
                    .into_any_element();
                stats.borrow_mut().blames.push((line, place));
                items.push((place, element));
            }
        }

        // Marks of inheritance: two columns, as the product draws them; here on every declaration.
        let marks_left = left + gutter.blame_width;
        for line in first..=last {
            if display.is_buffer_line_hidden(line) {
                continue;
            }
            let is_declaration = text
                .slice_line(line)
                .to_string()
                .starts_with("export function");
            if !is_declaration {
                continue;
            }
            let Some(row) = top_of(line) else { continue };
            for column in [0usize, 1] {
                if column == 1 && line % 3 == 0 {
                    continue;
                }
                let place = Bounds::new(
                    point(
                        marks_left + SLOT * column as f32 + px(1.),
                        row.origin.y + (line_height - px(12.)) / 2.,
                    ),
                    size(px(12.), px(12.)),
                );
                let fill = if column == 0 {
                    theme.success
                } else {
                    theme.info
                };
                let element = div()
                    .size_full()
                    .rounded(px(if column == 0 { 6. } else { 3. }))
                    .border_2()
                    .border_color(fill)
                    .into_any_element();
                items.push((place, element));
            }
        }

        // The bars of git: the rows of each group on the screen; a group in a fold marks the row of the fold.
        if gutter.git {
            let bar_left = marks_left + MARKS + px(1.);
            let from = gutter
                .groups
                .partition_point(|group| group.new.end.max(group.new.start + 1) <= first);
            for (ix, group) in gutter.groups.iter().enumerate().skip(from) {
                if group.new.start > last + 1 {
                    break;
                }
                let kind = kind(group);
                let place = if kind == Kind::Deleted {
                    // A boundary: a small mark between the lines.
                    let line = shown_line(group.new.start.min(last));
                    let Some(row) = top_of(line) else { continue };
                    let y = if group.new.start > last {
                        row.bottom()
                    } else {
                        row.origin.y
                    };
                    Bounds::new(
                        point(bar_left - px(1.), y - px(3.)),
                        size(BAR + px(2.), px(6.)),
                    )
                } else {
                    let (start, end) = (shown_line(group.new.start), shown_line(group.new.end - 1));
                    let top = top_of(start.max(first)).map(|row| row.origin.y);
                    let bottom = bottom_of(end.min(last));
                    let (Some(top), Some(bottom)) = (top, bottom) else {
                        continue;
                    };
                    Bounds::new(point(bar_left, top), size(BAR, (bottom - top).max(px(2.))))
                };
                let weak = self.gutter.downgrade();
                let at = point(place.right() + px(4.), place.origin.y);
                let element = div()
                    .id(("git-bar", ix))
                    .size_full()
                    .bg(color(kind, cx))
                    .cursor_pointer()
                    .block_mouse_except_scroll()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = weak.update(cx, |gutter, cx| {
                            gutter.popup = Some((ix, at));
                            gutter
                                .stats
                                .borrow_mut()
                                .clicks
                                .push(format!("bar of group {ix}"));
                            cx.notify();
                        });
                    })
                    .into_any_element();
                stats.borrow_mut().bars.push((ix, place));
                items.push((place, element));
            }
        }

        let count = items.len();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (place, mut element) in items {
                element.prepaint_as_root(place.origin, place.size.into(), window, cx);
                self.built.push(element);
            }
        });
        let mut stats = stats.borrow_mut();
        stats.overlay.push(began.elapsed());
        stats.elements = count;
        stats.first_drawn = first_drawn;
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for element in &mut self.built {
                element.paint(window, cx);
            }
        });
    }
}

pub struct Options {
    pub lines: usize,
    pub theme: ThemeMode,
    pub wrap: bool,
    pub fold: bool,
    pub blame: bool,
    pub git: bool,
    pub keys: usize,
    pub picture: Option<PathBuf>,
}

/// A long tail on some lines, for the soft wrap.
fn long_tails(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for (number, line) in text.split_inclusive('\n').enumerate() {
        if number % 25 == 3 {
            out.push_str(line.trim_end_matches('\n'));
            out.push_str(" /* ");
            out.push_str(&"длинный хвост строки ".repeat(12));
            out.push_str("*/\n");
        } else {
            out.push_str(line);
        }
    }
    out
}

pub fn run(options: Options) {
    gpui_kit::platform::application().run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(options.theme, None, cx);
        let mut base = texts::typescript(options.lines);
        if options.wrap {
            base = long_tails(&base);
        }
        let groups = (options.lines / 50).clamp(20, 200);
        let current = texts::changed(&base, &texts::plan(options.lines, groups, 5));
        let rss_start = rss_kib();
        let (wrap, git, blame) = (options.wrap, options.git, options.blame);
        let opened = gpui_kit::open_window(frames::options(cx), cx, move |window, cx| {
            let editor = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("typescript")
                    .line_number(true)
                    .folding(true)
                    .soft_wrap(wrap)
                    .default_value(current)
            });
            let gutter = cx.new(|cx| Gutter::new(editor.clone(), base, git, blame, window, cx));
            let observed = gutter.clone();
            cx.new(|cx| {
                cx.observe(&observed, |_, _, cx| cx.notify()).detach();
                GutterProbe { editor, gutter }
            })
        });
        let (window, probe) = opened.expect("the window opens");
        cx.spawn(async move |cx| {
            measure(window, probe, rss_start, options, cx).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

async fn measure(
    window: AnyWindowHandle,
    probe: Entity<GutterProbe>,
    rss_start: u64,
    options: Options,
    cx: &mut AsyncApp,
) {
    let (editor, gutter) = cx.read_entity(&probe, |probe, _| {
        (probe.editor.clone(), probe.gutter.clone())
    });
    let stats = cx.read_entity(&gutter, |gutter, _| gutter.stats.clone());
    let first = frame_after(window, cx, |_, _| {}).await;
    println!(
        "{} lines, wrap {}, git {}, blame {}: first frame {} ms, memory {:.1} → {:.1} MiB",
        options.lines,
        options.wrap,
        options.git,
        options.blame,
        ms(first),
        rss_start as f64 / 1024.,
        rss_kib() as f64 / 1024.
    );
    // The first comparison and the parse of the editor.
    frames::pause(cx, 1500).await;
    {
        let stats = stats.borrow();
        let groups = cx.read_entity(&gutter, |gutter, _| gutter.groups.len());
        println!(
            "first comparison: {} ms in the background, {groups} groups; blame column {}",
            stats.diffs.first().map_or("-".into(), |d| ms(*d)),
            cx.read_entity(&gutter, |gutter, _| format!(
                "{:.0} px",
                f32::from(gutter.blame_width)
            ))
        );
    }
    if options.fold {
        // Fold the candidates that hold a group of changes.
        let folded = cx.update_window(window, |_, _, cx| {
            let groups = gutter.read(cx).groups.clone();
            editor.update(cx, |editor, cx| {
                let candidates = editor.fold_candidates().to_vec();
                let mut folded = Vec::new();
                for candidate in candidates.iter().take(400) {
                    let holds = groups.iter().any(|group| {
                        group.new.start > candidate.start_line
                            && group.new.start <= candidate.end_line
                    });
                    if holds && folded.len() < 3 {
                        editor.set_folded(candidate.start_line, true, cx);
                        folded.push(candidate.start_line + 1);
                    }
                }
                (candidates.len(), folded)
            })
        });
        println!("folds: {folded:?} (candidates, folded lines)");
    }
    frame_after(window, cx, |_, _| {}).await;
    if let Some(file) = &options.picture {
        frames::pause(cx, 300).await;
        frames::picture(file);
    }

    // The scroll: the frame, the overlay, and whether the overlay drew with the layout of that frame.
    let center = cx
        .update_window(window, |_, window, _| window.bounds().size)
        .map(|size| point(size.width / 2., size.height / 2.))
        .unwrap_or_default();
    stats.borrow_mut().overlay.clear();
    let mut times = Vec::new();
    let mut same = 0;
    let mut other = 0;
    for _ in 0..200 {
        times.push(
            frame_after(window, cx, move |window, cx| {
                frames::scroll(window, cx, center, px(37.))
            })
            .await,
        );
        let drawn = stats.borrow().first_drawn;
        if let Some((line, y)) = drawn {
            let now = cx.read_entity(&editor, |editor, _| {
                let start = editor.text().line_start_offset(line);
                editor
                    .range_to_bounds(&(start..start))
                    .map(|bounds| bounds.origin.y)
            });
            if now == Some(y) {
                same += 1;
            } else {
                other += 1;
            }
        }
    }
    let mut overlay = std::mem::take(&mut stats.borrow_mut().overlay);
    println!(
        "scroll 200 frames by 37 px: draw ms p50/p95/p99/max {}; overlay prepaint {}; {} elements; overlay row = editor row after the frame: {same}, not: {other}",
        frames::percentiles(&mut times),
        frames::percentiles(&mut overlay),
        stats.borrow().elements
    );

    // A click on the first bar on the screen: the panel; a click on Revert in it. From the top of the file,
    // where the first groups are.
    let top = editor.clone();
    frame_after(window, cx, move |_, cx| {
        top.update(cx, |editor, cx| {
            editor.set_scroll_offset(point(px(0.), px(0.)), cx)
        })
    })
    .await;
    stats.borrow_mut().bars.clear();
    stats.borrow_mut().blames.clear();
    frame_after(window, cx, |_, _| {}).await;
    let bar = stats.borrow().bars.first().copied();
    let around = cx.read_entity(&editor, |editor, _| editor.visible_row_range());
    let groups_near = cx.read_entity(&gutter, |gutter, _| gutter.groups.len());
    println!(
        "before the click: rows {around:?}, {} bars drawn, {groups_near} groups",
        stats.borrow().bars.len()
    );
    let near = cx.read_entity(&gutter, |gutter, cx| {
        let editor = gutter.editor.read(cx);
        let rows = editor.visible_row_range().unwrap_or_default();
        gutter
            .groups
            .iter()
            .filter(|group| group.new.end + 5 >= rows.start && group.new.start <= rows.end + 5)
            .map(|group| {
                let start = editor.text().line_start_offset(group.new.start);
                (
                    group.clone(),
                    editor.range_to_bounds(&(start..start)).map(|b| b.origin.y),
                )
            })
            .collect::<Vec<_>>()
    });
    println!("groups near: {near:?}");
    let cursor_before = cx.read_entity(&editor, |editor, _| editor.cursor());
    if let Some((ix, place)) = bar {
        frame_after(window, cx, move |window, cx| {
            frames::click(window, cx, place.center())
        })
        .await;
        frame_after(window, cx, |_, _| {}).await;
        let cursor_after = cx.read_entity(&editor, |editor, _| editor.cursor());
        let popup = cx.read_entity(&gutter, |gutter, _| gutter.popup);
        println!("click on bar {ix}: panel {popup:?}, caret {cursor_before} → {cursor_after}");
        if let Some(file) = &options.picture {
            frames::pause(cx, 300).await;
            frames::picture(&file.with_file_name(format!(
                "{}-panel.png",
                file.file_stem().and_then(|stem| stem.to_str()).unwrap_or("gutter")
            )));
        }
    }
    // Revert from the panel: the button is the first child of the panel, right of the bar.
    if let Some((ix, place)) = bar {
        let before = cx.read_entity(&editor, |editor, _| editor.text().len());
        let groups_before = cx.read_entity(&gutter, |gutter, _| gutter.groups.len());
        let button = point(place.right() + px(4.) + px(30.), place.origin.y + px(18.));
        frame_after(window, cx, move |window, cx| {
            frames::click(window, cx, button)
        })
        .await;
        frames::pause(cx, 200).await;
        frame_after(window, cx, |_, _| {}).await;
        let after = cx.read_entity(&editor, |editor, _| editor.text().len());
        let groups_after = cx.read_entity(&gutter, |gutter, _| gutter.groups.len());
        println!(
            "click on Revert of group {ix}: text {before} → {after} bytes, groups {groups_before} → {groups_after}"
        );
    }
    let blame = stats.borrow().blames.first().copied();
    if let Some((line, place)) = blame {
        frame_after(window, cx, move |window, cx| {
            frames::click(window, cx, place.center())
        })
        .await;
        let cursor_after = cx.read_entity(&editor, |editor, _| editor.cursor());
        println!(
            "click on the blame of line {}: caret {cursor_before} → {cursor_after}",
            line + 1
        );
    }

    // Typing in the middle of the file: the cost of an edit on the main thread and the lag of the marks.
    if options.keys > 0 {
        cx.update_window(window, |_, window, cx| {
            let focus = editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            editor.update(cx, |editor, cx| {
                let line = editor.text().lines_len() / 2;
                let offset = editor.text().line_start_offset(line);
                editor.set_selected_range(offset..offset, cx);
            });
        })
        .ok();
        {
            let mut stats = stats.borrow_mut();
            stats.on_edit.clear();
            stats.diffs.clear();
            stats.lag.clear();
        }
        let line = "const значение = compute(42, \"текст\");\n";
        let mut handled = Vec::new();
        let mut drawn = Vec::new();
        let seen = Rc::new(std::cell::Cell::new(Duration::ZERO));
        for character in line.chars().cycle().take(options.keys) {
            frames::pause(cx, 30 + (handled.len() as u64 * 7) % 20).await;
            let keyed = seen.clone();
            let took = frame_after(window, cx, move |window, cx| {
                let began = Instant::now();
                window.dispatch_keystroke(keystroke(character), cx);
                keyed.set(began.elapsed());
            })
            .await;
            handled.push(seen.get());
            drawn.push(took);
        }
        frames::pause(cx, 1000).await;
        let mut stats = stats.borrow_mut();
        let (mut on_edit, mut diffs, mut lag) = (
            stats.on_edit.clone(),
            stats.diffs.clone(),
            stats.lag.clone(),
        );
        println!(
            "typing {} keys: keystroke handled ms {}; frame ms {}; our edit handler ms {}; comparisons {} ms {}; marks lag ms {}",
            options.keys,
            frames::percentiles(&mut handled),
            frames::percentiles(&mut drawn),
            frames::percentiles(&mut on_edit),
            diffs.len(),
            frames::percentiles(&mut diffs),
            frames::percentiles(&mut lag)
        );
        let _ = &mut stats;
    }
    for click in stats.borrow().clicks.iter() {
        println!("click: {click}");
    }
    println!("memory at the end: {:.1} MiB", rss_kib() as f64 / 1024.);
}

fn keystroke(character: char) -> gpui_kit::Keystroke {
    let (key, key_char) = match character {
        '\n' => ("enter".to_owned(), None),
        ' ' => ("space".to_owned(), Some(" ".to_owned())),
        other => (other.to_lowercase().to_string(), Some(other.to_string())),
    };
    gpui_kit::Keystroke {
        modifiers: gpui_kit::Modifiers::default(),
        key,
        key_char,
    }
}
