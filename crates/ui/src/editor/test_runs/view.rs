//! How the tool window Tests is drawn (R14, RN-73, docs/decisions/0204): its buttons and how the run goes, the tree of the
//! tests at the left, and what the selected one says at the right. Each run has a tab in the title of the window.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Link, LinkPaint, PointerPress, ScrollPos, ScrollSpec,
    Span, TextStyle, Tx, TxHandler, col, el, row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        errors::ApiError,
        icons::{ActionIcon, Icon},
        themes::ColorRole,
    },
    test_runs::{Attachment, Counts, Order, Results, Row, State as Went, place_in},
};
use webcyclone_view_api::{
    ContentTab, ContentTabs, Look, NativeView, NativeViews, Says as _, UI_TEXT_SIZE, ViewHost,
    not_open,
};

use super::{
    margin::{look_of, said},
    plugin::{self, Parts, WINDOW},
    runs::Run,
    shown::{Line, Shown, Status, status_of},
};
use crate::{
    editor::{
        code_view::{
            menu::{self, Menu, Place},
            settings::is_on,
        },
        find::view::picture_button,
    },
    icons, scroll_bars, surface,
    window::State,
};

/// The keys of the elements.
pub const TREE: &str = "tests-tree";
pub const OUTPUT: &str = "tests-output";
pub const STATUS: &str = "tests-status";
const NOTHING: &str = "tests-nothing";

/// The key of the row of a node.
pub fn row_key(node: usize) -> String {
    format!("test-row-{node}")
}

/// The key of a line of the output.
pub fn line_key(at: usize) -> String {
    format!("test-line-{at}")
}

/// The key of the button of a command.
pub fn button_key(command: &str) -> String {
    format!("button-{command}")
}

const BAR: f32 = 32.;
const ROW: f32 = 24.;
const INDENT: f32 = 16.;
const ARROW: f32 = 16.;
const PROGRESS: f32 = 2.;
/// How much of the window the tree has.
const SHARE: f32 = 0.4;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);
/// The longest line that is drawn.
const LONGEST: usize = 2_000;

pub(super) fn views(parts: Parts, shown: Rc<RefCell<Shown>>) -> NativeViews {
    let mut views = NativeViews::new();
    views.add(WINDOW, move |_| {
        Box::new(View {
            parts: parts.clone(),
            host: RefCell::default(),
            shown: shown.clone(),
            drawn: Cell::new(None),
            place: Rc::default(),
        })
    });
    views
}

/// Where the tree is: how far it is scrolled, and how high it is.
#[derive(Default)]
struct Scrolled {
    y: Cell<f32>,
    height: Cell<f32>,
}

struct View {
    parts: Parts,
    /// The window, for the keys of the commands.
    host: RefCell<Option<Rc<dyn ViewHost>>>,
    shown: Rc<RefCell<Shown>>,
    /// The version of the rows and the lines, and the one of the runs, that were drawn last.
    drawn: Cell<Option<(u64, u64)>>,
    place: Rc<Scrolled>,
}

impl NativeView for View {
    fn title(&self) -> String {
        t!("editor.tests.title").into_owned()
    }

    fn view(&self, look: &Look) -> El {
        let list = self.parts.runs.lock();
        let mut shown = self.shown.borrow_mut();
        shown.update(&list, super::shows(&self.parts.settings));
        self.drawn.set(Some((shown.version, list.version)));
        let root = col().w_full().h_full().min_h(0.).font(TEXT);
        let Some(run) = list.shown() else {
            let nothing = t!("editor.tests.nothing").into_owned();
            let nothing = text(nothing)
                .key(NOTHING)
                .role("status")
                .color(look.muted())
                .wrap();
            return root.child(col().w_full().padding(12.).child(nothing));
        };
        let sides = row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .child(
                col()
                    .flex_basis(0.)
                    .grow(SHARE)
                    .min_w(0.)
                    .h_full()
                    .child(self.tree(run, &shown, look)),
            )
            .child(el().w(1.).h_full().shrink_by(0.).fill(look.border()))
            .child(
                col()
                    .flex_basis(0.)
                    .grow(1. - SHARE)
                    .min_w(0.)
                    .h_full()
                    .child(output(&shown, look)),
            );
        root.child(self.bar(run, look))
            .child(progress(run, look))
            .child(sides)
    }

    fn poll(&self, _: f64) -> bool {
        let list = self.parts.runs.lock();
        let mut shown = self.shown.borrow_mut();
        shown.update(&list, super::shows(&self.parts.settings));
        self.drawn.get() != Some((shown.version, list.version))
    }

    fn settle(&self, tx: &mut Tx) {
        let mut shown = self.shown.borrow_mut();
        let height = self.place.height.get();
        if height <= 0. {
            return;
        }
        let Some(row) = shown.go.take().and_then(|node| shown.row_of(node)) else {
            return;
        };
        let (top, y) = (row as f32 * ROW, self.place.y.get());
        if top < y {
            tx.scroll_to_y(TREE, top);
        } else if top + ROW > y + height {
            tx.scroll_to_y(TREE, top + ROW - height);
        }
    }

    fn content_tabs(&self) -> Option<ContentTabs> {
        let list = self.parts.runs.lock();
        let shown = list.shown()?.id;
        let tabs = list.runs.iter().map(|run| ContentTab {
            id: run.id.to_string(),
            label: run.title.clone(),
        });
        Some(ContentTabs {
            tabs: tabs.collect(),
            selected: shown.to_string(),
        })
    }

    fn select_tab(&self, id: &str) -> Result<(), ApiError> {
        let run = id.parse().map_err(|_| not_open(&format!("tab {id}")))?;
        self.parts.runs.show(run);
        Ok(())
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        *self.host.borrow_mut() = Some(host);
    }

    fn focus_key(&self) -> Option<String> {
        Some(TREE.into())
    }
}

/// Runs a command of the window, as its keys do.
fn command(id: &'static str) -> TxHandler {
    TxHandler::new(move |s: &mut State, tx: &mut Tx| {
        let done = super::run(s, id, &[], tx);
        if let Some(Err(error)) = done {
            crate::shell::said(s, error);
        }
    })
}

impl View {
    fn bar(&self, run: &Run, look: &Look) -> El {
        let settings = &self.parts.settings;
        let button = |id: &'static str, icon: ActionIcon, is_ready: bool| {
            let picture = icons::picture(&Icon::Action(icon));
            let button =
                picture_button(&button_key(id), title(id), None, picture, look, command(id));
            button.help(self.tooltip(id)).disabled(!is_ready)
        };
        // Turns something on: the pressed one has a ground.
        let switch = |id: &'static str, picture: icons::Picture, is_on: bool| {
            let key = button_key(id);
            let button = picture_button(&key, title(id), None, picture, look, command(id));
            let button = button.help(self.tooltip(id)).says_checked(is_on);
            match is_on {
                true => button.fill(look.button_on()),
                false => button,
            }
        };
        let is_over = run.is_over();
        let has_failed = run.results.counts(None).failed > 0;
        let shows = super::shows(settings);
        let buttons = row()
            .key("tests-bar")
            .role("toolbar")
            .label(t!("editor.tests.window.bar").into_owned())
            .shrink()
            .min_w(0.)
            .gap(2.)
            .center_y()
            .clip_x()
            .child(button(plugin::RERUN, ActionIcon::Run, true))
            .child(button(plugin::STOP, ActionIcon::Stop, !is_over))
            .child(button(
                plugin::RERUN_FAILED,
                ActionIcon::Refresh,
                has_failed && is_over,
            ))
            .child(switch(plugin::REPEAT, icons::auto_test(), run.repeats))
            .child(line_between(look))
            .child(button(
                plugin::PREVIOUS_FAILED,
                ActionIcon::Previous,
                has_failed,
            ))
            .child(button(plugin::NEXT_FAILED, ActionIcon::Next, has_failed))
            .child(button(plugin::EXPAND_ALL, ActionIcon::ExpandAll, true))
            .child(button(plugin::COLLAPSE_ALL, ActionIcon::CollapseAll, true))
            .child(line_between(look))
            .child(switch(
                plugin::SHOW_PASSED,
                icons::passed(),
                is_on(settings, plugin::HAS_PASSED),
            ))
            .child(switch(
                plugin::SHOW_IGNORED,
                icons::ignored(),
                is_on(settings, plugin::HAS_IGNORED),
            ))
            .child(switch(
                plugin::SORT_BY_NAME,
                icons::sort_by_name(),
                shows.order == Order::Name,
            ))
            .child(switch(
                plugin::SORT_BY_DURATION,
                icons::sort_by_time(),
                shows.order == Order::Duration,
            ));
        let buttons = match run.report {
            Some(_) => {
                let picture = icons::file_picture("report.html");
                let key = button_key(plugin::SHOW_REPORT);
                let (title, shows) = (title(plugin::SHOW_REPORT), command(plugin::SHOW_REPORT));
                let button = picture_button(&key, title, None, picture, look, shows);
                buttons
                    .child(line_between(look))
                    .child(button.help(self.tooltip(plugin::SHOW_REPORT)))
            }
            None => buttons,
        };
        let words = status_words(run);
        // How long it took is only shown: a reader of the screen says how the tests went.
        let shown = match run.is_over() {
            true => {
                let time = time_of(run.time().as_secs_f64() * 1_000.);
                format!("{words} · {time}")
            }
            false => words.clone(),
        };
        let status = text(shown)
            .key(STATUS)
            .role("status")
            .label(words)
            .font(SMALL)
            .color(look.panel_text())
            .truncate();
        row()
            .w_full()
            .h(BAR)
            .shrink_by(0.)
            .px(8.)
            .gap(12.)
            .center_y()
            .child(buttons)
            .child(el().grow(1.).min_w(0.).child(status))
            .child(button(plugin::CLOSE_TAB, ActionIcon::Close, true).shrink_by(0.))
    }

    /// The title of a command with its keys.
    fn tooltip(&self, command: &str) -> String {
        let host = self.host.borrow();
        let keys = host.as_ref().and_then(|host| host.shortcut(command));
        match keys {
            Some(keys) => format!("{}  {keys}", title(command)),
            None => title(command),
        }
    }

    fn tree(&self, run: &Run, shown: &Shown, look: &Look) -> El {
        let rows = shown.rows.clone();
        let count = rows.len();
        let results = Rc::new(Drawn::of(run, &rows));
        let (selected, closed) = (shown.selected, Rc::new(shown.closed.clone()));
        let (named, look_of_rows) = (rows.clone(), look.clone());
        let content = col()
            .key("tests-tree-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                ROW,
                move |_: &State, at| {
                    named
                        .get(at)
                        .map_or_else(|| "none".to_owned(), |row| format!("node-{}", row.node))
                        .into()
                },
                move |_: &State, at| match (rows.get(at), results.0.get(at)) {
                    (Some(row), Some(node)) => {
                        let is_closed = closed.contains(&row.node);
                        let is_selected = selected == Some(row.node);
                        tree_row(*row, node, is_closed, is_selected, &look_of_rows)
                    }
                    _ => el().h(ROW),
                },
            )
            .virtual_rows_version((shown.version, look.id.clone(), look.dark));
        let (scrolled, measured) = (self.place.clone(), self.place.clone());
        let viewport = col()
            .key(TREE)
            .role("tree")
            .label(t!("editor.tests.window.tree").into_owned())
            .w_full()
            .h_full()
            .focusable(true)
            .no_focus_ring()
            .scroll(ScrollSpec::default())
            .on_scroll_offset(move |at: ScrollPos| scrolled.y.set(at.offset[1]))
            .on_layout_any(move |[_, _, _, height], _: &mut Tx| measured.height.set(height))
            .on_key(on_key)
            .child(content);
        scroll_bars::down(viewport, look)
    }
}

fn line_between(look: &Look) -> El {
    el().w(1.)
        .h(16.)
        .mx(4.)
        .shrink_by(0.)
        .fill(look.border())
        .a11y_hidden()
}

/// The keys of the tree.
fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    let own = s.editor.parts.test_runs.shown.clone();
    match &event.key {
        Key::Up => own.borrow_mut().step(-1),
        Key::Down => own.borrow_mut().step(1),
        Key::Left | Key::Right => {
            let is_opened = event.key == Key::Right;
            step_across(s, is_opened);
        }
        Key::Enter => {
            super::run(s, plugin::OPEN_SOURCE, &[], tx);
        }
        _ => return false,
    }
    true
}

/// Left closes a group, or goes to the one a row is in; Right opens a group, or goes into it.
fn step_across(s: &mut State, is_opened: bool) {
    let own = s.editor.parts.test_runs.shown.clone();
    let mut shown = own.borrow_mut();
    let Some(project) = &s.project else {
        return;
    };
    let list = project.tests.runs.lock();
    let node = shown.selected.and_then(|at| {
        let node = list.shown()?.results.node(at)?;
        Some((at, node))
    });
    let Some((at, node)) = node else {
        return;
    };
    let has_rows = !node.children.is_empty();
    let is_closed = shown.closed.contains(&at);
    match (is_opened, has_rows && is_closed, node.parent) {
        (true, true, _) => shown.toggle(at),
        (true, false, _) if has_rows => shown.step(1),
        (false, false, _) if has_rows => shown.toggle(at),
        (false, _, Some(parent)) => {
            shown.select(Some(parent));
            shown.go = Some(parent);
        }
        _ => {}
    }
}

/// What the rows say, so that they are drawn without the runs.
struct Drawn(Vec<DrawnNode>);

struct DrawnNode {
    name: String,
    state: Went,
    time: Option<String>,
    has_rows: bool,
}

impl Drawn {
    fn of(run: &Run, rows: &[Row]) -> Self {
        let results: &Results = &run.results;
        let nodes = rows.iter().filter_map(|row| {
            let node = results.node(row.node)?;
            let name = match node.names.last() {
                Some(name) => name.replace('\n', " "),
                None => {
                    let directory = &run.what.package.directory;
                    let path = node.file.strip_prefix(directory).unwrap_or(&node.file);
                    path.to_string_lossy().into_owned()
                }
            };
            Some(DrawnNode {
                name,
                state: results.state(row.node),
                time: results.milliseconds(row.node).map(time_of),
                has_rows: !node.children.is_empty(),
            })
        });
        Self(nodes.collect())
    }
}

/// How long something took, as short as it is said.
fn time_of(milliseconds: f64) -> String {
    match milliseconds {
        short if short < 1_000. => {
            let number = short.round().to_string();
            t!("editor.tests.window.milliseconds", number = number)
        }
        long => {
            let seconds = format!("{:.1}", long / 1_000.);
            t!("editor.tests.window.time", seconds = seconds)
        }
    }
    .into_owned()
}

fn tree_row(row_of: Row, node: &DrawnNode, is_closed: bool, is_selected: bool, look: &Look) -> El {
    let at = row_of.node;
    let (color, sign) = look_of(Some(node.state), look);
    let sign = match sign {
        "" => "…",
        sign => sign,
    };
    let arrow = match node.has_rows {
        true => el()
            .key(format!("{}-arrow", row_key(at)))
            .size(ARROW, ARROW)
            .center()
            .on_press(move |s: &mut State, _: &mut Tx| {
                s.editor.parts.test_runs.shown.borrow_mut().toggle(at);
            })
            .child(icons::chevron(!is_closed).element(look.dark, 12., Some(look.muted()))),
        false => el().size(ARROW, ARROW),
    };
    let label = format!("{}, {}", node.name, said(node.state));
    let time = node.time.clone().unwrap_or_default();
    let shown = row()
        .key(row_key(at))
        .role("treeitem")
        .label(label)
        .says_selected(is_selected)
        .w_full()
        .h(ROW)
        .pl(4. + row_of.depth as f32 * INDENT)
        .pr(12.)
        .gap(4.)
        .center_y()
        .fill(surface::row_ground(is_selected, look))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.focus(TREE, false);
            s.editor.parts.test_runs.shown.borrow_mut().select(Some(at));
            if tx.press_clicks() == 2 {
                super::run(s, plugin::OPEN_SOURCE, &[], tx);
            }
        })
        .on_secondary_press(move |s: &mut State, press: PointerPress, tx: &mut Tx| {
            s.editor.parts.test_runs.shown.borrow_mut().select(Some(at));
            open_menu(s, (press.x, press.y), tx);
        })
        .child(arrow.a11y_hidden())
        .child(
            el().w(12.)
                .center()
                .shrink_by(0.)
                .child(text(sign).font(TextStyle::new(12., 700.)).color(color))
                .a11y_hidden(),
        )
        .child(
            text(node.name.clone())
                .font(TEXT)
                .color(look.panel_text())
                .truncate()
                .grow(1.)
                .min_w(0.)
                .a11y_hidden(),
        )
        .child(
            text(time)
                .font(SMALL)
                .color(look.muted())
                .nowrap()
                .shrink_by(0.),
        );
    // The key of a virtual row is the one of the list.
    row().w_full().h(ROW).child(shown)
}

/// The menu of the selected row.
fn open_menu(s: &mut State, (x, y): (f32, f32), tx: &mut Tx) {
    let items = [
        plugin::RERUN_SELECTED,
        plugin::DEBUG_SELECTED,
        plugin::DEBUG_FAILED,
        plugin::UPDATE_SNAPSHOTS,
        plugin::OPEN_SOURCE,
        plugin::OPEN_FAILURE,
        plugin::SHOW_DIFFERENCE,
    ];
    let mut lines: Vec<_> = items.map(|id| menu::command(title(id), id)).into();
    let has_a_trace = s.project.as_ref().is_some_and(|project| {
        let list = project.tests.runs.lock();
        let selected = s.editor.parts.test_runs.shown.borrow().selected;
        let node = selected.and_then(|at| list.shown()?.results.node(at));
        node.is_some_and(|node| node.attachments.iter().any(Attachment::is_trace))
    });
    if has_a_trace {
        lines.push(menu::command(title(plugin::SHOW_TRACE), plugin::SHOW_TRACE));
    }
    let menu = Menu::new(Place::At(x, y), lines);
    menu::open_of_window(s, WINDOW, menu, tx);
}

/// The title of a command, for its button and for the menus.
fn title(command: &str) -> String {
    match command {
        plugin::RERUN => t!("editor.tests.commands.rerun"),
        plugin::STOP => t!("editor.tests.commands.stop"),
        plugin::RERUN_FAILED => t!("editor.tests.commands.rerun_failed"),
        plugin::RERUN_SELECTED => t!("editor.tests.commands.rerun_selected"),
        plugin::DEBUG_SELECTED => t!("editor.tests.commands.debug_selected"),
        plugin::DEBUG_FAILED => t!("editor.tests.commands.debug_failed"),
        plugin::REPEAT => t!("editor.tests.commands.repeat"),
        plugin::NEXT_FAILED => t!("editor.tests.commands.next_failed"),
        plugin::PREVIOUS_FAILED => t!("editor.tests.commands.previous_failed"),
        plugin::EXPAND_ALL => t!("editor.tests.commands.expand_all"),
        plugin::COLLAPSE_ALL => t!("editor.tests.commands.collapse_all"),
        plugin::SHOW_PASSED => t!("editor.tests.commands.show_passed"),
        plugin::SHOW_IGNORED => t!("editor.tests.commands.show_ignored"),
        plugin::SORT_BY_NAME => t!("editor.tests.commands.sort_by_name"),
        plugin::SORT_BY_DURATION => t!("editor.tests.commands.sort_by_duration"),
        plugin::UPDATE_SNAPSHOTS => t!("editor.tests.commands.update_snapshots"),
        plugin::OPEN_SOURCE => t!("editor.tests.commands.open_source"),
        plugin::OPEN_FAILURE => t!("editor.tests.commands.open_failure"),
        plugin::CLOSE_TAB => t!("editor.tests.commands.close_tab"),
        plugin::SHOW_REPORT => t!("editor.tests.commands.show_report"),
        plugin::SHOW_TRACE => t!("editor.tests.commands.show_trace"),
        _ => t!("editor.tests.commands.show_difference"),
    }
    .into_owned()
}

/// How the run goes, in words.
fn status_words(run: &Run) -> String {
    let ended = |counts: Counts| {
        let mut words = match counts.failed {
            0 => t!("editor.tests.window.passed", passed = counts.passed),
            failed => t!(
                "editor.tests.window.failed",
                failed = failed,
                passed = counts.passed
            ),
        }
        .into_owned();
        if counts.ignored > 0 {
            words += &t!("editor.tests.window.ignored", ignored = counts.ignored);
        }
        match run
            .coverage
            .as_ref()
            .and_then(|coverage| coverage.percent())
        {
            Some(percent) => {
                let covered = t!("editor.tests.window.covered", percent = percent);
                format!("{words} · {covered}")
            }
            None => words,
        }
    };
    match status_of(run) {
        Status::Starting => t!("editor.tests.window.starting").into_owned(),
        Status::Running(counts) => {
            let done = counts.all() - counts.running;
            let mut words = t!("editor.tests.window.running", done = done).into_owned();
            if counts.failed > 0 {
                let failed = t!(
                    "editor.tests.window.failed",
                    failed = counts.failed,
                    passed = counts.passed
                );
                words = format!("{words} · {failed}");
            }
            words
        }
        Status::Over(counts) => ended(counts),
        Status::Stopped(counts) => t!("editor.tests.window.stopped").into_owned() + &ended(counts),
        Status::Nothing(Some(code)) => {
            t!("editor.tests.window.no_results", code = code).into_owned()
        }
        Status::Nothing(None) => t!("editor.tests.window.killed").into_owned(),
    }
}

/// The line under the buttons: green while everything passes, red from the first failure on.
fn progress(run: &Run, look: &Look) -> El {
    let counts = run.results.counts(None);
    let color = match status_of(run) {
        Status::Nothing(_) => look.color(ColorRole::Error),
        _ if counts.failed > 0 => look.color(ColorRole::Error),
        Status::Over(_) => look.color(ColorRole::Success),
        Status::Stopped(_) => look.muted(),
        Status::Starting | Status::Running(_) => look.accent(),
    };
    el().key("tests-progress")
        .w_full()
        .h(PROGRESS)
        .shrink_by(0.)
        .fill(color)
        .a11y_hidden()
}

/// What the selected test says, or what the program wrote.
fn output(shown: &Shown, look: &Look) -> El {
    let lines = shown.lines.clone();
    if lines.is_empty() {
        let nothing = t!("editor.tests.window.no_output").into_owned();
        let nothing = text(nothing).color(look.muted()).font(TEXT);
        return col().w_full().padding(12.).child(nothing);
    }
    let style = TextStyle::new(look.code_size, 400.)
        .mono()
        .lh(look.code_line);
    let digit = rune::text::advance("0", style);
    let widest = lines.iter().map(|line| match line {
        Line::Plain(words) => words.chars().count(),
        Line::Title(words) | Line::Message(words) => words.chars().count(),
        Line::Attached(file) => {
            file.name.chars().count() + 2 + file.path.to_string_lossy().chars().count()
        }
        _ => 0,
    });
    let widest = widest.max().unwrap_or(0).min(LONGEST) as f32;
    let (count, colors) = (lines.len(), look.clone());
    let content = col()
        .key("tests-output-lines")
        .w(widest * digit + 24.)
        .min_w_frac(1.)
        .growth(GrowthSpec::default())
        .selection_group(true)
        .selection_color(look.color(ColorRole::Selection))
        .virtual_rows(
            count,
            look.code_line,
            |_: &State, at| format!("line-{at}").into(),
            move |_: &State, at| match lines.get(at) {
                Some(line) => output_line(at, line, style, &colors),
                None => el(),
            },
        )
        .virtual_rows_version((shown.version, look.id.clone(), look.dark));
    let viewport = col()
        // Another test is read from its first line.
        .key(OUTPUT)
        .role("region")
        .label(t!("editor.tests.window.output").into_owned())
        .w_full()
        .h_full()
        .scroll_xy()
        .child(content);
    scroll_bars::both(viewport, 0., look)
}

fn output_line(at: usize, line: &Line, style: TextStyle, look: &Look) -> El {
    let words = |words: &str, color: Color| {
        let words = match words.char_indices().nth(LONGEST) {
            Some((end, _)) => &words[..end],
            None => words,
        };
        text(words.to_owned())
            .font(style)
            .color(color)
            .nowrap()
            .selectable(true)
    };
    // A part of a line that does something when it is pressed; the line is selected as the others are.
    let linked = |line: El, range: Range<usize>| {
        let color = look.color(ColorRole::Link);
        let link = Link::new(range.clone(), line_key(at));
        line.spans(vec![Span::new(range.start, range.end).color(color)])
            .link(link.hover(LinkPaint::new().underline(color)))
    };
    let shown = row().px(8.).h(style.line_px()).w_full();
    let muted = |title: String| words(&title, look.muted());
    let error = look.color(ColorRole::Error);
    match line {
        Line::Empty => shown,
        Line::Title(title) => {
            let bold = TextStyle {
                weight: 700.,
                ..style
            };
            shown.child(words(title, look.panel_text()).font(bold))
        }
        Line::Message(message) => shown.child(words(message, error)),
        Line::Expected => shown.child(muted(t!("editor.tests.window.expected").into_owned())),
        Line::Actual => shown.child(muted(t!("editor.tests.window.actual").into_owned())),
        Line::Difference(node, failure) => {
            let (node, failure) = (*node, *failure);
            let title = t!("editor.tests.window.difference");
            let line = linked(words(&title, look.panel_text()), 0..title.len());
            shown.child(line.on_link(move |s: &mut State, _, _: &mut Tx| {
                super::show_difference(s, node, failure);
            }))
        }
        Line::Attached(file) => {
            let title = format!("{}: {}", file.name, file.path.display());
            let from = file.name.len() + 2;
            let line = linked(words(&title, look.panel_text()), from..title.len());
            let file = file.clone();
            shown.child(line.on_link(move |s: &mut State, _, _: &mut Tx| {
                super::show_attached(s, &file);
            }))
        }
        Line::Snapshot(node) => {
            let node = *node;
            let title = t!("editor.tests.window.update_snapshot");
            let line = linked(words(&title, look.panel_text()), 0..title.len());
            shown.child(line.on_link(move |s: &mut State, _, _: &mut Tx| {
                super::update_snapshot(s, node);
            }))
        }
        Line::Plain(plain) => {
            let line = words(plain, look.panel_text());
            let place = place_in(plain).filter(|place| place.range.end <= LONGEST);
            let Some(place) = place else {
                return shown.child(line);
            };
            let line = linked(line, place.range.clone());
            shown.child(line.on_link(move |s: &mut State, _, _: &mut Tx| {
                super::open_written(s, &place);
            }))
        }
    }
}
