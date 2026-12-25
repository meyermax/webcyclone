//! How the changes of a document are drawn (GIT-1, RS-2, docs/decisions/0054, 0163): the strip before the numbers of the
//! lines with a bar for each group of changed lines and a short mark between two lines for a deletion, the marks at the
//! right edge of the editor, and the panel of a change with its old lines, Revert and Show Diff.

use std::{ops::Range, rc::Rc};

use rune::{
    Align, Color, Cursor, El, GrowthSpec, Shape, Side, Span, TextStyle, Tx, TxHandler, col, el,
    row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        icons::{ActionIcon, Icon},
        themes::ColorRole,
    },
    line_changes::{Group, Kind, words},
};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{
    Tab,
    changes::{self, PANEL_LINES},
    code_view::{rows::Rows, settings::is_on},
    view::{PAD_Y, scroll_key},
};
use crate::{
    icons,
    surface::{self, Face},
    window::State,
};

/// The width of the strip and of a bar in it.
pub const STRIP: f32 = 6.;
const BAR: f32 = 3.;
/// The height of the mark of a deletion, on the boundary of two lines.
const DELETION: f32 = 6.;
/// The room between a bar and its panel.
const PANEL_GAP: f32 = 4.;
const PANEL_WIDTH: (f32, f32) = (320., 720.);

/// The keys of the panel of a change and of its buttons.
pub const PANEL: &str = "change-panel";
pub const REVERT: &str = "change-revert";
pub const SHOW_DIFF: &str = "change-show-diff";
pub const COPY: &str = "change-copy";
pub const PREVIOUS: &str = "change-previous";
pub const NEXT: &str = "change-next";

/// Whether the changed lines have their marks at all, and whether the ones with other spaces only have a color of their
/// own (GT-135).
pub const HIGHLIGHTED: &str = "editor.highlight-changes";
pub const OF_SPACES: &str = "editor.highlight-whitespace-changes";

/// The key of the bar of a group, by its place among the groups.
pub fn bar_key(group: usize) -> String {
    format!("change-{group}")
}

/// The key of the marks at the right edge of the editor.
pub const RULER: &str = "change-marks";

/// How many marks the right edge has at most.
pub const RULER_MARKS: usize = 400;
/// The width of the marks and the least height of one.
pub(super) const RULER_WIDTH: f32 = 4.;
const RULER_LEAST: f32 = 6.;

/// How the marks are drawn, by the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Marks {
    /// The changes of the spaces have a color of their own.
    of_spaces: bool,
}

impl Marks {
    /// `None`: nobody wants the marks. Show Diff, Next Change and Revert are there all the same.
    pub(super) fn of(settings: Option<&SettingsStore>) -> Option<Self> {
        let Some(settings) = settings else {
            return Some(Self { of_spaces: false });
        };
        is_on(settings, HIGHLIGHTED).then(|| Self {
            of_spaces: is_on(settings, OF_SPACES),
        })
    }

    fn color(self, tab: &Tab, group: &Group, look: &Look) -> Color {
        match self.of_spaces && tab.changes.is_of_spaces(group) {
            true => look.color(ColorRole::VcsIgnored),
            false => color(group.kind(), look),
        }
    }
}

pub(super) fn color(kind: Kind, look: &Look) -> Color {
    look.color(match kind {
        Kind::Added => ColorRole::VcsAdded,
        Kind::Modified => ColorRole::VcsModified,
        Kind::Deleted => ColorRole::VcsDeleted,
    })
}

/// What a reader of the screen hears of a bar and the title of its panel: what changed, in which lines (from one).
pub(super) fn label(group: &Group) -> String {
    let (first, last) = (group.new.start + 1, group.new.end.max(group.new.start + 1));
    let label = match (group.kind(), first == last) {
        (Kind::Added, true) => t!("editor.changes.added_one", line = first),
        (Kind::Added, false) => t!("editor.changes.added", first = first, last = last),
        (Kind::Modified, true) => t!("editor.changes.modified_one", line = first),
        (Kind::Modified, false) => t!("editor.changes.modified", first = first, last = last),
        (Kind::Deleted, _) => t!("editor.changes.deleted", line = first),
    };
    label.into_owned()
}

/// A piece of the strip from the top to the bottom: a group, or the lines between two of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Piece {
    pub(super) height: f32,
    pub(super) group: Option<usize>,
}

/// The pieces of the strip of a text with these rows, each `line` high: from the top of the first line of a group to the
/// bottom of its last one. What a fold hides is beside the row of the fold.
pub(super) fn pieces(groups: &[Group], line: f32, rows: &Rows) -> Vec<Piece> {
    let mut pieces = Vec::with_capacity(groups.len() * 2 + 1);
    let mut at = 0.;
    for (index, group) in groups.iter().enumerate() {
        let of = rows.of_lines(&group.new);
        let top_of = |row: usize| PAD_Y + row as f32 * line;
        let (top, bottom) = match group.kind() {
            Kind::Deleted => {
                let middle = top_of(of.start);
                (middle - DELETION / 2., middle + DELETION / 2.)
            }
            Kind::Added | Kind::Modified => (top_of(of.start), top_of(of.end)),
        };
        let top = f32::max(top, at);
        let bottom = f32::max(bottom, top);
        pieces.push(Piece {
            height: top - at,
            group: None,
        });
        pieces.push(Piece {
            height: bottom - top,
            group: Some(index),
        });
        at = bottom;
    }
    pieces
}

/// The strip of a document, before the numbers of its lines: nothing without a provider of version control. Rune builds
/// How the mark of a group looks: its kind and its color.
type Drawn = (Kind, [u32; 4]);

/// the pieces in sight only, so a file with thousands of changes costs a frame what one with a few does.
pub(super) fn strip(
    tab: &Tab,
    rows: &Rows,
    marks: Option<Marks>,
    look: &Look,
    line: f32,
) -> Option<El> {
    let marks = marks?;
    if !tab.changes.is_on() {
        return None;
    }
    let id = tab.id;
    let groups: Rc<[Group]> = tab.changes.groups().into();
    let pieces: Rc<[Piece]> = pieces(&groups, line, rows).into();
    let colors: Rc<[Color]> = groups
        .iter()
        .map(|group| marks.color(tab, group, look))
        .collect();
    let version: Vec<(u32, Option<Drawn>)> = pieces
        .iter()
        .map(|piece| {
            let of = |index: usize| {
                let Color { r, g, b, a } = colors[index];
                (groups[index].kind(), [r, g, b, a].map(f32::to_bits))
            };
            (piece.height.to_bits(), piece.group.map(of))
        })
        .collect();
    let heights = pieces.clone();
    let named = pieces.clone();
    // As high as the text, so that a text scrolled sideways goes under it at every line.
    let strip = el()
        .key(format!("editor-changes-{id}"))
        .w(STRIP)
        .h(2. * PAD_Y + rows.count() as f32 * line);
    if groups.is_empty() {
        return Some(strip.a11y_hidden());
    }
    let bars = col()
        .key(format!("editor-change-bars-{id}"))
        .w(STRIP)
        .instant_changes()
        .growth(GrowthSpec::default())
        .virtual_rows(
            pieces.len(),
            line,
            move |_: &State, at| match named[at].group {
                Some(group) => bar_key(group).into(),
                None => format!("unchanged-{at}").into(),
            },
            move |_: &State, at| {
                let Piece { height, group } = pieces[at];
                let Some(index) = group else {
                    return el().w(STRIP).h(height).a11y_hidden();
                };
                let group = &groups[index];
                let kind = group.kind();
                let color = colors[index];
                // A deletion is a short mark, a little wider than a bar.
                let (left, width) = match kind {
                    Kind::Deleted => (0., BAR + 2.),
                    Kind::Added | Kind::Modified => (1., BAR),
                };
                el().w(STRIP)
                    .h(height)
                    .role("button")
                    .label(label(group))
                    .cursor(Cursor::Pointer)
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut State, tx: &mut Tx| pressed(s, id, index, tx))
                    .child(
                        el().pin(Some(left), Some(0.), None, Some(0.))
                            .w(width)
                            .fill(color)
                            .a11y_hidden(),
                    )
            },
        )
        .virtual_rows_version(&version)
        .virtual_row_heights(move |_: &State, at| heights[at].height)
        .virtual_row_heights_version(&version);
    Some(strip.child(bars))
}

/// A press on the bar of a group opens its panel, or closes it.
fn pressed(s: &mut State, id: u64, group: usize, tx: &mut Tx) {
    super::splits::view::enter_tab(&mut s.editor, id);
    let Some(tab) = s.editor.tab_mut(id) else {
        return;
    };
    let bar = tx.press_point().map_or([0.; 4], |at| {
        [at.window_x - at.x, at.window_y - at.y, at.w, at.h]
    });
    tab.changes.toggle_panel(group, bar);
}

/// The lines of the marks at the right edge: groups closer than a part of the text
/// are one mark, as they are one pixel anyway; a mark of groups of different kinds is a modified one.
pub fn ruler_runs(groups: &[Group], lines: usize) -> Vec<(Range<usize>, Kind)> {
    let near = (lines / RULER_MARKS).max(1);
    let mut runs: Vec<(Range<usize>, Kind)> = Vec::new();
    for group in groups {
        let kind = group.kind();
        match runs.last_mut() {
            Some((run, run_kind)) if group.new.start <= run.end + near => {
                run.end = run.end.max(group.new.end);
                if *run_kind != kind {
                    *run_kind = Kind::Modified;
                }
            }
            _ => runs.push((group.new.clone(), kind)),
        }
    }
    runs
}

/// Where a mark of the rows `run` is at an edge `edge` points high that shows a text `content` points high: its top and
/// its height. A short mark grows around its middle and stays at the edge.
pub(super) fn ruler_mark(run: &Range<usize>, line: f32, content: f32, edge: f32) -> (f32, f32) {
    mark_at_the_edge(run, line, content, edge, RULER_LEAST)
}

/// [`ruler_mark`] with a least height of its own.
pub(super) fn mark_at_the_edge(
    run: &Range<usize>,
    line: f32,
    content: f32,
    edge: f32,
    least: f32,
) -> (f32, f32) {
    let at = |of: usize| (PAD_Y + of as f32 * line) / content * edge;
    let (top, bottom) = (at(run.start), at(run.end));
    let height = (bottom - top).max(least);
    let top = (top + (bottom - top - height) / 2.).clamp(0., (edge - height).max(0.));
    (top, height)
}

/// The marks of the changes at the right edge of the editor: one drawing, over the whole text. A text shorter than the
/// viewport (`viewport` points high, zero while it is not known) has its marks beside its lines.
pub(super) fn ruler(tab: &Tab, rows: &Rows, look: &Look, line: f32, viewport: f32) -> Option<El> {
    let groups = tab.changes.groups();
    if groups.is_empty() {
        return None;
    }
    let content = 2. * PAD_Y + rows.count() as f32 * line;
    let edge = if viewport > 0. {
        content.min(viewport)
    } else {
        content
    };
    let mut marks = Shape::with_capacity(groups.len().min(RULER_MARKS)).view_box(1., edge);
    for (run, kind) in ruler_runs(groups, tab.lines) {
        let (top, height) = ruler_mark(&rows.of_lines(&run), line, content, edge);
        marks = marks.rect([0., top, 1., height], color(kind, look));
    }
    let ruler = el()
        .key(RULER)
        .pin(None, Some(0.), Some(0.), None)
        .w(RULER_WIDTH)
        .h(content)
        .max_h_frac(1.)
        .a11y_hidden()
        .shape(marks);
    Some(ruler)
}

/// The panel of the change whose bar the person pressed: over everything, beside its bar. A press elsewhere closes it,
/// and Escape, and an edit.
pub(crate) fn panel(s: &State) -> Option<El> {
    let look = &s.look;
    let tab = s.editor.front()?;
    let id = tab.id;
    let (index, group, bar) = tab.changes.panel()?;
    let code = s.code_font.style();
    let old = tab.changes.old_text(group);
    let new = tab.changes.new_text(group, &tab.snapshot);
    let count = old.split_inclusive('\n').count();
    let button = |key: &'static str, label: String, press: TxHandler| {
        surface::small(surface::button(key, label, Face::Plain, look, press))
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
    };
    let small = |words: String| {
        text(words)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.muted())
    };
    let title = label(group);
    let arrow = |key: &'static str, label: String, icon: ActionIcon, forward: bool| {
        el().key(key)
            .role("button")
            .label(label.clone())
            .help(label)
            .size(22., 22.)
            .center()
            .radius(4.)
            .hover(look.hover())
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| {
                changes::turn_the_panel(&mut s.editor, id, forward);
            })
            .child(icons::element(&Icon::Action(icon), look.dark, 16.))
    };
    let head = row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(
            text(title.clone())
                .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                .color(look.text())
                .grow(1.),
        )
        .child(arrow(
            PREVIOUS,
            t!("editor.changes.previous").into_owned(),
            ActionIcon::Previous,
            false,
        ))
        .child(arrow(
            NEXT,
            t!("editor.changes.next").into_owned(),
            ActionIcon::Next,
            true,
        ));
    let mut acts = row().gap(8.).child(button(
        REVERT,
        t!("editor.changes.revert").into_owned(),
        TxHandler::new(move |s: &mut State, _: &mut Tx| {
            changes::revert(&mut s.editor, id, &[index]);
        }),
    ));
    if changes::has_diff(&s.editor) {
        acts = acts.child(button(
            SHOW_DIFF,
            t!("editor.changes.show_diff").into_owned(),
            TxHandler::new(move |s: &mut State, _: &mut Tx| {
                changes::show_diff(&mut s.editor, id, index);
            }),
        ));
    }
    if !old.is_empty() {
        let copied = old.to_owned();
        acts = acts.child(button(
            COPY,
            t!("editor.changes.copy").into_owned(),
            TxHandler::new(move |_: &mut State, tx: &mut Tx| tx.copy(copied.clone())),
        ));
    }
    let mut lines = col().w_full();
    if group.old.is_empty() {
        lines = lines.child(small(t!("editor.changes.nothing_before").into_owned()));
    }
    let removed = look.color(ColorRole::Error).alpha(0.12);
    // The words that the new lines do not have.
    let gone = match new.is_empty() {
        true => Vec::new(),
        false => words::gone(old, new),
    };
    let word = look.color(ColorRole::Error).alpha(0.3);
    let mut start = 0;
    for line in old.split_inclusive('\n').take(PANEL_LINES) {
        let shown = line.trim_end_matches(['\n', '\r']);
        let end = start + shown.len();
        let inside = gone
            .iter()
            .map(|range| range.start.max(start)..range.end.min(end))
            .filter(|range| range.start < range.end)
            .map(|range| Span::new(range.start - start, range.end - start).bg(word, 0.));
        lines = lines.child(
            row().w_full().h(code.line_px()).fill(removed).child(
                text(shown.to_owned())
                    .font(code)
                    .color(look.text())
                    .spans(inside.collect::<Vec<_>>())
                    .truncate(),
            ),
        );
        start += line.len();
    }
    if count > PANEL_LINES {
        let more = count - PANEL_LINES;
        lines = lines.child(small(
            t!("editor.changes.more_lines", count = more).into_owned(),
        ));
    }
    let panel = col()
        .key(PANEL)
        .role("dialog")
        .label(title)
        .min_w(PANEL_WIDTH.0)
        .max_w(PANEL_WIDTH.1)
        .padding(8.)
        .gap(4.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.border())
        .shadow(
            8.,
            24.,
            Color::BLACK.alpha(if look.dark { 0.45 } else { 0.16 }),
        )
        .anchored(bar_key(index), Side::Right, Align::Start, PANEL_GAP)
        .anchored_in(scroll_key(id))
        .on_escape(move |s: &mut State, _tx: &mut Tx| close(s, id))
        .on_any_press(move |s: &mut State, _button, at, _tx: &mut Tx| {
            let inside = (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y);
            let [x, y, w, h] = bar;
            // A press on the bar itself closes the panel as its own press.
            let on_the_bar =
                (x..=x + w).contains(&at.window_x) && (y..=y + h).contains(&at.window_y);
            if !inside && !on_the_bar {
                close(s, id);
            }
        })
        .child(head)
        .child(acts)
        .child(lines);
    Some(panel)
}

fn close(s: &mut State, id: u64) {
    if let Some(tab) = s.editor.tab_mut(id) {
        tab.changes.close_panel();
    }
}
