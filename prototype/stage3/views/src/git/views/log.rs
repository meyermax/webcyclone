//! The log with the graph (GIT-6): a native view in the tool window Git at the bottom.
//!
//! The history comes by parts from the background: the list grows while the rest is laid out, nothing waits
//! (AR-4). The list is `uniform_list`: only the rows in sight are made, each with its graph cell painted on
//! a canvas, so 50 thousand commits cost as much as 30.

use std::{
    ops::Range,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AppContext as _, Bounds, ClickEvent, Context, FocusHandle, Focusable, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder, Pixels, Render,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    UniformListScrollHandle, Window,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectPageDown, SelectPageUp, SelectUp,
    },
    canvas,
    component::{ActiveTheme as _, h_flex, scroll::ScrollableElement as _, v_flex},
    div, fill, hsla, point,
    prelude::FluentBuilder as _,
    px, size, uniform_list,
};
use rust_i18n::t;

use crate::{
    git::DIFF,
    graph::{
        self, Shown,
        history::{History, RefKind, Shape, generate},
        layout::{EdgeKind, Graph, Layout},
    },
    view_api::ViewHost,
};

pub const ROW_HEIGHT: Pixels = px(22.);
const COLUMN: Pixels = px(12.);
/// Wider graphs are cut: the reference collapses long edges instead (report, risks).
const MAX_COLUMNS: u16 = 32;
const PAGE: usize = 20;

/// How the edges are painted: everything as paths, or the vertical ones as rectangles and only the slanted
/// ones as paths. The probe measures both (report, question 2).
pub static PATHS_ONLY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Branch(String),
    Author(u16),
}

enum Loaded {
    History(Arc<History>),
    Part(Graph),
    Done(Duration),
}

pub struct LogView {
    focus: FocusHandle,
    host: Rc<dyn ViewHost>,
    history: Option<Arc<History>>,
    refs: Vec<Range<u32>>,
    /// The graph of all commits, as far as it is laid out.
    all: Graph,
    /// The filtered part, when there is a filter.
    part: Option<Arc<Shown>>,
    filter: Filter,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// The files of the selected commit, for the panel at the right.
    changes: Option<(u32, Vec<(char, String)>)>,
    /// How long laying out all commits took, when it is done.
    pub laid_out: Option<Duration>,
    pub started: Instant,
}

impl LogView {
    pub fn new(shape: Shape, host: Rc<dyn ViewHost>, cx: &mut Context<Self>) -> Self {
        let (send, receive) = async_channel::unbounded();
        // The part of the plugin without GPUI: in the product git gives the commits and the plugin lays
        // them out in its background task.
        cx.background_spawn(async move {
            let history = Arc::new(generate(shape));
            let began = Instant::now();
            if send.send(Loaded::History(history.clone())).await.is_err() {
                return;
            }
            let mut layout = Layout::compact();
            for start in (0..history.len()).step_by(1000) {
                for commit in start..(start + 1000).min(history.len()) {
                    layout.push(commit as u32, history.parents(commit));
                }
                if send.send(Loaded::Part(layout.take())).await.is_err() {
                    return;
                }
            }
            let _ = send.send(Loaded::Done(began.elapsed())).await;
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(loaded) = receive.recv().await {
                let alive = this.update(cx, |this, cx| {
                    match loaded {
                        Loaded::History(history) => {
                            this.refs = history.refs_by_commit();
                            this.history = Some(history);
                        }
                        Loaded::Part(part) => this.all.append(part),
                        Loaded::Done(time) => this.laid_out = Some(time),
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
        Self {
            focus: cx.focus_handle(),
            host,
            history: None,
            refs: Vec::new(),
            all: Graph::default(),
            part: None,
            filter: Filter::All,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            changes: None,
            laid_out: None,
            started: Instant::now(),
        }
    }

    pub fn row_count(&self) -> usize {
        match &self.part {
            Some(part) => part.len(),
            None => self.all.rows.len(),
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn scroll(&self) -> &UniformListScrollHandle {
        &self.scroll
    }

    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    /// The place in the history of a row.
    fn commit_at(&self, row: usize) -> Option<u32> {
        match &self.part {
            Some(part) => part.commits.get(row).copied(),
            None => (row < self.all.rows.len()).then_some(row as u32),
        }
    }

    fn graph(&self) -> Option<&Graph> {
        match &self.part {
            Some(part) => part.graph.as_ref(),
            None => Some(&self.all),
        }
    }

    /// Filters the list; the time it took is returned for the report. The part is made here, in the main
    /// thread: 50 thousand commits take milliseconds (report); the product would do it in the background.
    pub fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) -> Duration {
        let began = Instant::now();
        self.part = match (&filter, &self.history) {
            (Filter::All, _) | (_, None) => None,
            (Filter::Branch(name), Some(history)) => {
                graph::head_of(history, name).map(|head| Arc::new(graph::branch(history, head)))
            }
            (Filter::Author(author), Some(history)) => {
                Some(Arc::new(graph::author(history, *author)))
            }
        };
        self.filter = filter;
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
        began.elapsed()
    }

    pub fn select(&mut self, row: usize, strategy: ScrollStrategy, cx: &mut Context<Self>) {
        let count = self.row_count();
        if count == 0 {
            return;
        }
        self.selected = row.min(count - 1);
        self.scroll.scroll_to_item(self.selected, strategy);
        cx.notify();
    }

    fn move_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        let row = self.selected.saturating_add_signed(delta);
        self.select(row, ScrollStrategy::Nearest, cx);
    }

    /// Cmd+D and Enter: the diff of the first file of the selected commit, in an editor tab.
    pub fn show_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(commit) = self.commit_at(self.selected) else {
            return;
        };
        let Some(history) = &self.history else {
            return;
        };
        let changes = history.changes(commit as usize);
        let Some((_, path)) = changes.first() else {
            return;
        };
        let key = format!("{}:{path}", history.hash(commit as usize));
        self.host.open_tab(DIFF, &key, window, cx);
    }

    /// The files of the selected commit and its hash. In the product they come from git in the background;
    /// here they are made of the place, at once.
    fn changes_of_selected(&mut self) -> Option<(String, Vec<(char, String)>)> {
        let commit = self.commit_at(self.selected)?;
        let history = self.history.as_ref()?;
        if self.changes.as_ref().is_none_or(|(at, _)| *at != commit) {
            self.changes = Some((commit, history.changes(commit as usize)));
        }
        let (at, changes) = self.changes.as_ref()?;
        Some((history.hash(*at as usize), changes.clone()))
    }

    fn render_row(&self, row: usize, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let history = self.history.as_ref()?;
        let commit = self.commit_at(row)? as usize;
        let theme = cx.theme();
        let selected = row == self.selected;
        let graph_cell = self.graph().map(|graph| {
            let edges: Vec<_> = graph.edges(row).to_vec();
            let through: Vec<_> = graph.through(row).collect();
            let node = graph.rows[row];
            // As wide as the lanes of this row: the message starts after them.
            let widest = edges.iter().map(|edge| edge.from.max(edge.to));
            let widest = widest.chain(through.iter().map(|&(column, _)| column));
            let width = widest.fold(node.column, u16::max).min(MAX_COLUMNS - 1) + 1;
            let colors = lane_colors();
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_row(
                        bounds,
                        node.column,
                        node.color,
                        &edges,
                        &through,
                        &colors,
                        window,
                    );
                },
            )
            .w(COLUMN * width as f32 + px(4.))
            .h_full()
            .flex_none()
        });
        let refs = self.refs.get(commit).cloned().unwrap_or(0..0);
        let labels = history.refs[refs.start as usize..refs.end as usize]
            .iter()
            .map(|reference| {
                let color = match reference.kind {
                    RefKind::Head => theme.primary,
                    RefKind::Local => theme.success,
                    RefKind::Remote => theme.muted_foreground,
                    RefKind::Tag => theme.warning,
                };
                div()
                    .flex_none()
                    .px_1()
                    .mr_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(color)
                    .text_color(color)
                    .text_xs()
                    .child(SharedString::from(reference.name.clone()))
            });
        let info = &history.commits[commit];
        Some(
            h_flex()
                .id(row)
                .h(ROW_HEIGHT)
                .w_full()
                .pr_2()
                .text_sm()
                .when(selected, |row| row.bg(theme.list_active))
                .when(!selected, |row| {
                    let hover = theme.list_hover;
                    row.hover(move |row| row.bg(hover))
                })
                .children(graph_cell)
                .children(labels)
                .child(
                    div()
                        .ml_1()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(history.message(commit)),
                )
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .child(SharedString::from(
                            history.authors[info.author as usize].clone(),
                        )),
                )
                .child(
                    div()
                        .w(px(130.))
                        .flex_none()
                        .whitespace_nowrap()
                        .text_color(theme.muted_foreground)
                        .child(date(info.time)),
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.select(row, ScrollStrategy::Nearest, cx);
                    if event.click_count() == 2 {
                        this.show_diff(window, cx);
                    }
                }))
                .into_any_element(),
        )
    }
}

impl Focusable for LogView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.row_count();
        let loading = self.laid_out.is_none();
        let rows = cx.processor(|this, rows: Range<usize>, _, cx| {
            rows.filter_map(|row| this.render_row(row, cx))
                .collect::<Vec<_>>()
        });
        let theme = cx.theme().clone();
        let filter_label = match &self.filter {
            Filter::All => t!("log.filter_all").to_string(),
            Filter::Branch(name) => t!("log.filter_branch", name = name).to_string(),
            Filter::Author(author) => {
                let name = self
                    .history
                    .as_ref()
                    .map(|history| history.authors[*author as usize].clone())
                    .unwrap_or_default();
                t!("log.filter_author", name = name).to_string()
            }
        };
        let status = if loading {
            t!("log.loading", count = count).to_string()
        } else {
            t!("log.count", count = count).to_string()
        };
        let toolbar = h_flex()
            .h(px(28.))
            .px_2()
            .gap_3()
            .border_b_1()
            .border_color(theme.border)
            .text_sm()
            .child(
                div()
                    .id("filter")
                    .cursor_pointer()
                    .child(filter_label)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let next = match this.filter {
                            Filter::All => Filter::Branch("HEAD".into()),
                            Filter::Branch(_) => Filter::Author(3),
                            Filter::Author(_) => Filter::All,
                        };
                        this.set_filter(next, cx);
                    })),
            )
            .child(div().text_color(theme.muted_foreground).child(status));
        let changes = self.changes_of_selected().map(|(hash, changes)| {
            let rows = changes.iter().map(|(status, path)| {
                let color = status_color(*status, &theme);
                h_flex()
                    .h(px(20.))
                    .gap_2()
                    .child(div().w(px(12.)).text_color(color).child(status.to_string()))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(color)
                            .child(path.clone()),
                    )
            });
            v_flex()
                .w(px(300.))
                .flex_none()
                .h_full()
                .border_l_1()
                .border_color(theme.border)
                .px_2()
                .text_sm()
                .child(
                    div()
                        .h(px(24.))
                        .text_color(theme.muted_foreground)
                        .child(t!("log.changes_of", hash = hash).to_string()),
                )
                .children(rows.collect::<Vec<_>>())
        });
        v_flex()
            .id("git-log")
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.move_by(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.move_by(1, cx)))
            .on_action(
                cx.listener(|this, _: &SelectPageUp, _, cx| this.move_by(-(PAGE as isize), cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectPageDown, _, cx| this.move_by(PAGE as isize, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectFirst, _, cx| this.select(0, ScrollStrategy::Top, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                this.select(usize::MAX, ScrollStrategy::Bottom, cx);
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.show_diff(window, cx)))
            .child(toolbar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("log-list")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                uniform_list("log-rows", count, rows)
                                    .track_scroll(&self.scroll)
                                    .size_full(),
                            )
                            .vertical_scrollbar(&self.scroll),
                    )
                    .children(changes),
            )
    }
}

/// Paints the graph of one row: lanes through it, lines into and out of its commit, the commit.
fn paint_row(
    bounds: Bounds<Pixels>,
    column: u16,
    color: u16,
    edges: &[crate::graph::layout::Edge],
    through: &[(u16, u16)],
    colors: &[Hsla; 8],
    window: &mut Window,
) {
    let x = |column: u16| bounds.left() + COLUMN * column as f32 + COLUMN / 2. + px(2.);
    let (top, bottom) = (bounds.top(), bounds.bottom());
    let middle = top + (bottom - top) / 2.;
    let width = px(1.5);
    let paths_only = PATHS_ONLY.load(Ordering::Relaxed);
    let max = MAX_COLUMNS;
    let lanes = through
        .iter()
        .map(|&(column, color)| crate::graph::layout::Edge {
            kind: EdgeKind::Through,
            from: column,
            to: column,
            color,
        });
    for edge in edges.iter().copied().chain(lanes) {
        if edge.from >= max || edge.to >= max {
            continue;
        }
        let color = colors[edge.color as usize % colors.len()];
        let (from, to) = match edge.kind {
            EdgeKind::Through => (point(x(edge.from), top), point(x(edge.to), bottom)),
            EdgeKind::Into => (point(x(edge.from), top), point(x(edge.to), middle)),
            EdgeKind::Out => (point(x(edge.from), middle), point(x(edge.to), bottom)),
        };
        if from.x == to.x && !paths_only {
            let rect = Bounds::new(
                point(from.x - width / 2., from.y),
                size(width, to.y - from.y),
            );
            window.paint_quad(fill(rect, color));
            continue;
        }
        let mut path = PathBuilder::stroke(width);
        path.move_to(from);
        path.line_to(to);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
    if column < max {
        let radius = px(3.5);
        let center = point(x(column), middle);
        let dot = Bounds::new(
            point(center.x - radius, center.y - radius),
            size(radius * 2., radius * 2.),
        );
        window.paint_quad(fill(dot, colors[color as usize % colors.len()]).corner_radii(radius));
    }
}

fn lane_colors() -> [Hsla; 8] {
    [
        hsla(0.58, 0.7, 0.55, 1.),
        hsla(0.33, 0.6, 0.45, 1.),
        hsla(0.08, 0.8, 0.55, 1.),
        hsla(0.78, 0.5, 0.6, 1.),
        hsla(0.0, 0.7, 0.55, 1.),
        hsla(0.5, 0.7, 0.4, 1.),
        hsla(0.14, 0.8, 0.45, 1.),
        hsla(0.9, 0.6, 0.55, 1.),
    ]
}

pub fn status_color(status: char, theme: &gpui_kit::component::theme::Theme) -> Hsla {
    match status {
        'A' => theme.success,
        'D' => theme.muted_foreground,
        'R' | 'M' => theme.info,
        _ => theme.danger,
    }
}

/// `2026-11-30 14:05`, UTC, without a date crate: the days since 1970 into a civil date.
fn date(seconds: i64) -> SharedString {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60
    )
    .into()
}
