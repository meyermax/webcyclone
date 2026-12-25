//! How the old version beside a text is drawn: its bar, its lines with their numbers and colors, the arrows of the
//! changes, and the grounds of the changed lines of the text itself.

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc, sync::Arc};

use rune::{
    Color, Cursor, El, GrowthSpec, Shape, Span, TextHighlight, TextStyle, Tx, col, el, row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        icons::{ActionIcon, Icon},
        themes::ColorRole,
    },
    line_changes::{Base, Group, Kind, words},
};
use webcyclone_view_api::{Glyph, Look, UI_TEXT_SIZE};

use super::scrolled;
use crate::{
    color_schemes,
    editor::{
        Tab, changes, changes_view, code, code_view::rows::Rows, splits::view::enter_tab,
        view::PAD_Y, words::rows_in_sight,
    },
    icons, scroll_bars,
    surface::{self, Face},
    window::State,
};

/// How much of the color of its kind a changed line has over the ground, and a changed word over the line, as in the tab
/// of a difference.
const LINE_TINT: f32 = 0.12;
const WORD_TINT: f32 = 0.3;
/// The room before a number, after it, and the lane of the arrows.
const PAD: f32 = 8.;
const LANE: f32 = 24.;
const BAR: f32 = 28.;
/// The most signs of a line that are drawn: a line of a minified file is a megabyte.
const LONGEST: usize = 10_000;
/// How many changed words are painted at once.
const WORDS: usize = 500;

pub const PREVIOUS: &str = "beside-previous";
pub const NEXT: &str = "beside-next";
pub const CLOSE: &str = "beside-close";

/// The key of the old side of a tab.
pub fn side_key(id: u64) -> String {
    format!("beside-{id}")
}

/// The key of its viewport.
pub fn scroll_key_of_the_old(id: u64) -> String {
    format!("beside-scroll-{id}")
}

/// The key of a line of it, from zero.
pub fn line_key(line: usize) -> String {
    format!("beside-line-{line}")
}

/// The key of the arrow of a change, by its place among the changes.
pub fn arrow_key(change: usize) -> String {
    format!("beside-change-{change}")
}

/// The bar over both texts: what is at the left and at the right, the way from change to change and how many there are.
pub(in crate::editor) fn bar(s: &State, tab: &Tab) -> Option<El> {
    if !tab.parts.beside.is_open {
        return None;
    }
    let (look, id) = (&s.look, tab.id);
    let small = |words: String, color: Color| {
        text(words)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(color)
            .truncate()
            .shrink()
    };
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
                enter_tab(&mut s.editor, id);
                changes::go_to_change(&mut s.editor, forward);
            })
            .child(icons::element(&Icon::Action(icon), look.dark, 16.))
    };
    let old = match tab.changes.base() {
        Some(base) if !base.revision().is_empty() => {
            t!("editor.beside.revision", revision = base.revision())
        }
        Some(_) => t!("editor.beside.old"),
        None if tab.changes.is_asking() => t!("editor.beside.comparing"),
        None => t!("editor.beside.nothing"),
    };
    let count = tab.changes.groups().len();
    let count = match count {
        1 => t!("editor.beside.changes_one"),
        _ => t!("editor.beside.changes", count = count),
    };
    let close = surface::button(
        CLOSE,
        t!("editor.beside.close").into_owned(),
        Face::Plain,
        look,
        rune::TxHandler::new(move |s: &mut State, _: &mut Tx| {
            if let Some(tab) = s.editor.tab_mut(id) {
                tab.parts.beside.put(false);
            }
        }),
    );
    let half = || {
        row()
            .grow(1.)
            .flex_basis(0.)
            .min_w(0.)
            .h_full()
            .center_y()
            .px(PAD)
            .gap(4.)
    };
    let bar = row()
        .key("beside-bar")
        .role("toolbar")
        .label(t!("editor.beside.bar").into_owned())
        .w_full()
        .h(BAR)
        .shrink_by(0.)
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., 1., 0.], look.border())
        .child(half().child(small(old.into_owned(), look.muted())))
        .child(
            half()
                .child(small(t!("editor.beside.now").into_owned(), look.text()).grow(1.))
                .child(small(count.into_owned(), look.muted()))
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
                ))
                .child(surface::small(close).keyboard_focus_only()),
        );
    Some(bar)
}

/// The text of a tab with its old version at the left, when that is open. The text is in the same place of the tree
/// whether it is or not, so it keeps its focus.
pub(in crate::editor) fn around(s: &State, tab: &Tab, body: El) -> El {
    let old = tab.parts.beside.is_open.then(|| {
        old_side(s, tab)
            .grow(1.)
            .flex_basis(0.)
            .min_w(0.)
            .h_full()
            .border_sides([0., 1., 0., 0.], s.look.border())
    });
    // With a key: the bars over the text come and go, and what has none is another element after them, which forgets where
    // it was scrolled to.
    row()
        .key(format!("editor-sides-{}", tab.id))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .children(old)
        .child(body.flex_basis(0.).min_w(0.).h_full())
}

/// What a line of the old text has to do with a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Of {
    change: usize,
    /// The line is gone or another one; else the lines that came are beside it.
    is_changed: bool,
    /// The arrow of the change is at the line.
    has_arrow: bool,
    /// The lines came after it, at the end of the text, and not before it.
    is_after: bool,
}

/// The changes at a line of the old text, which has `count` lines: at most two, lines that came before the last one and
/// after it.
fn changes_at(groups: &[Group], at: usize, count: usize) -> impl Iterator<Item = Of> {
    let next = groups.partition_point(|group| group.old.end <= at);
    let changed = groups.get(next).filter(|group| group.old.contains(&at));
    let changed = changed.map(|group| Of {
        change: next,
        is_changed: true,
        has_arrow: group.old.start == at,
        is_after: false,
    });
    let came = |change: usize, is_after: bool| Of {
        change,
        is_changed: false,
        has_arrow: true,
        is_after,
    };
    let is_here = |change: &usize| groups[*change].old == (at..at);
    let before = next.checked_sub(1).filter(is_here);
    let last = groups.len().checked_sub(1);
    let last = last.filter(|last| at + 1 == count && groups[*last].old == (count..count));
    let before = before.map(|change| came(change, false));
    let after = last.map(|change| came(change, true));
    changed.into_iter().chain(before).chain(after)
}

/// The colors of the tokens of some bytes of a text, from their start.
fn colors(kinds: &[(Range<usize>, u8)], palette: &[Color], bytes: &Range<usize>) -> Vec<Span> {
    let first = kinds.partition_point(|(range, _)| range.end <= bytes.start);
    let there = kinds[first..].iter();
    let there = there.take_while(|(range, _)| range.start < bytes.end);
    let spans = there.filter_map(|(range, kind)| {
        let color = palette.get(*kind as usize)?;
        let start = range.start.max(bytes.start) - bytes.start;
        Some(Span::new(start, range.end.min(bytes.end) - bytes.start).color(*color))
    });
    spans.collect()
}

/// The same spans with a ground under some words: pieces that do not overlap, as Rune wants them.
fn with_grounds(spans: Vec<Span>, words: &[Range<usize>], ground: Color) -> Vec<Span> {
    if words.is_empty() {
        return spans;
    }
    let mut edges: Vec<usize> = words
        .iter()
        .flat_map(|word| [word.start, word.end])
        .collect();
    let of = |span: &Span| span.start as usize..span.end as usize;
    edges.extend(spans.iter().flat_map(|span| [of(span).start, of(span).end]));
    edges.sort_unstable();
    edges.dedup();
    let pieces = edges.windows(2).filter_map(|edge| {
        let (start, end) = (edge[0], edge[1]);
        let color = spans
            .iter()
            .find(|span| of(span).start <= start && end <= of(span).end);
        let color = color.and_then(|span| span.color);
        let is_word = words
            .iter()
            .any(|word| word.start <= start && end <= word.end);
        if color.is_none() && !is_word {
            return None;
        }
        let mut piece = Span::new(start, end);
        if let Some(color) = color {
            piece = piece.color(color);
        }
        Some(if is_word { piece.bg(ground, 0.) } else { piece })
    });
    pieces.collect()
}

/// What the rows of the old text are built with.
struct Old {
    base: Arc<Base>,
    /// The text of now.
    now: Arc<str>,
    groups: Rc<[Group]>,
    kinds: Rc<[(Range<usize>, u8)]>,
    palette: Vec<Color>,
    /// The words of a change that the text of now does not have, once a row of it was built.
    gone: RefCell<HashMap<usize, Rc<[Range<usize>]>>>,
    id: u64,
    style: TextStyle,
    numbers: f32,
    look: Look,
}

impl Old {
    /// By the bytes of the old text.
    fn gone(&self, change: usize) -> Rc<[Range<usize>]> {
        let mut known = self.gone.borrow_mut();
        let made = || {
            let group = &self.groups[change];
            if group.kind() != Kind::Modified {
                return Rc::default();
            }
            let old = self.base.lines(group.old.clone());
            let start = self.base.start_of(group.old.start);
            let gone = words::gone(old, changes::lines_of(&self.now, &group.new));
            let gone = gone.into_iter();
            gone.map(|word| start + word.start..start + word.end)
                .collect()
        };
        known.entry(change).or_insert_with(made).clone()
    }

    fn row(&self, at: usize) -> El {
        let look = &self.look;
        let (removed, added) = (look.color(ColorRole::Error), look.color(ColorRole::Success));
        let words = self.base.lines(at..at + 1).trim_end_matches(['\n', '\r']);
        let words = &words[..words.floor_char_boundary(LONGEST)];
        let start = self.base.start_of(at);
        let bytes = start..start + words.len();
        let of: Vec<Of> = changes_at(&self.groups, at, self.base.line_count()).collect();
        let changed = of.iter().find(|of| of.is_changed);
        let gone = changed.map(|of| self.gone(of.change)).unwrap_or_default();
        let gone: Vec<Range<usize>> = gone
            .iter()
            .filter(|word| word.start < bytes.end && word.end > bytes.start)
            .map(|word| word.start.max(start) - start..word.end.min(bytes.end) - start)
            .collect();
        let spans = colors(&self.kinds, &self.palette, &bytes);
        let number = text((at + 1).to_string())
            .font(self.style)
            .color(color_schemes::line_number(look));
        let number = row()
            .w(self.numbers)
            .pr(PAD)
            .justify_end()
            .shrink_by(0.)
            .child(number)
            .a11y_hidden();
        let arrows = row().w(LANE).h_full().shrink_by(0.).children(
            of.iter()
                .filter(|of| of.has_arrow)
                .map(|of| self.arrow(of.change)),
        );
        let words = text(words.to_owned())
            .font(self.style)
            .color(look.text())
            .nowrap()
            .selectable(true)
            .spans(with_grounds(spans, &gone, removed.alpha(WORD_TINT)));
        let mut line = row()
            .h(self.style.line_px())
            .w_full()
            .child(number)
            .child(arrows)
            .child(words);
        if changed.is_some() {
            line = line.fill(removed.alpha(LINE_TINT));
        }
        // Where the lines that came are.
        let came = of.iter().filter(|of| !of.is_changed).map(|of| {
            let (top, bottom) = match of.is_after {
                false => (Some(0.), None),
                true => (None, Some(0.)),
            };
            el().pin(Some(0.), top, Some(0.), bottom).h(1.).fill(added)
        });
        line.children(came.collect::<Vec<_>>())
    }

    /// Takes a change back; with Cmd its old lines come after the new ones.
    fn arrow(&self, change: usize) -> El {
        let id = self.id;
        let look = &self.look;
        let title = t!("editor.beside.revert");
        let label = format!("{title}: {}", changes_view::label(&self.groups[change]));
        el().key(arrow_key(change))
            .role("button")
            .label(label)
            .help(format!("{title}\n{}", t!("editor.beside.append")))
            .grow(1.)
            .h_full()
            .center()
            .radius(4.)
            .hover(look.hover())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let mods = tx.mods();
                match mods.cmd || mods.ctrl {
                    true => changes::append(&mut s.editor, id, change),
                    false => changes::revert(&mut s.editor, id, &[change]),
                }
            })
            .child(icons::glyph(Glyph::Revert).element(look.dark, 12., Some(look.muted())))
    }
}

fn old_side(s: &State, tab: &Tab) -> El {
    let look = color_schemes::on_code(&s.look);
    let look: &Look = &look;
    let id = tab.id;
    let side = col()
        .key(side_key(id))
        .role("region")
        .label(t!("editor.beside.old").into_owned())
        .fill(look.editor_card());
    let Some(base) = tab.changes.base().cloned() else {
        return side;
    };
    let style = s.code_font.style_of(tab.lines);
    let digit = rune::text::advance("0", style);
    let count = base.line_count();
    let numbers = (count.max(1).ilog10() + 1) as f32 * digit + 2. * PAD;
    let groups: Rc<[Group]> = tab.changes.groups().into();
    let places = groups
        .iter()
        .map(|Group { old, new }| [old.start, old.end, new.start, new.end]);
    let kinds: Rc<[(Range<usize>, u8)]> = tab.parts.beside.kinds().into();
    let version = (
        (tab.version, kinds.len(), places.collect::<Vec<_>>()),
        (look.id.clone(), look.dark),
        style,
    );
    let longest = tab.parts.beside.longest().min(LONGEST);
    let width = numbers + LANE + longest as f32 * digit + PAD;
    let old = Old {
        base,
        now: tab.snapshot.clone(),
        groups,
        kinds,
        palette: (code::code_colors().palette)(look),
        gone: RefCell::default(),
        id,
        style,
        numbers,
        look: look.clone(),
    };
    let lines = col()
        .key(format!("beside-lines-{id}"))
        .w(width)
        .min_w_frac(1.)
        .pt(PAD_Y)
        .pb(PAD_Y)
        .growth(GrowthSpec::default())
        .selection_group(true)
        .selection_color(look.color(ColorRole::Selection))
        .virtual_rows(
            count,
            style.line_px(),
            |_: &State, at| line_key(at).into(),
            move |_: &State, at| old.row(at),
        )
        .virtual_rows_version(&version);
    let viewport = col()
        .key(scroll_key_of_the_old(id))
        .w_full()
        .h_full()
        .scroll_xy()
        .no_scroll_anchor()
        .on_scroll_offset(scrolled(tab, &s.bell))
        .child(lines);
    side.child(scroll_bars::both(viewport, 0., look))
}

/// The grounds of the changed lines of the text while its old version is beside it: one drawing for all of them. Where
/// lines are gone is a line between two others.
pub(in crate::editor) fn grounds(tab: &Tab, rows: &Rows, look: &Look, line: f32) -> Option<El> {
    if !tab.parts.beside.is_open || tab.changes.groups().is_empty() {
        return None;
    }
    let groups = tab.changes.groups();
    let height = 2. * PAD_Y + rows.count() as f32 * line;
    let mut grounds = Shape::with_capacity(groups.len()).view_box(1., height);
    for group in groups {
        let of = rows.of_lines(&group.new);
        let top = PAD_Y + of.start as f32 * line;
        grounds = match group.kind() {
            Kind::Deleted => grounds.rect([0., top, 1., 1.], look.color(ColorRole::Error)),
            Kind::Added | Kind::Modified => {
                let color = look.color(ColorRole::Success).alpha(LINE_TINT);
                grounds.rect([0., top, 1., of.len() as f32 * line], color)
            }
        };
    }
    let grounds = el()
        .key(format!("beside-grounds-{}", tab.id))
        .pin(Some(0.), Some(0.), Some(0.), None)
        .h(height)
        .a11y_hidden()
        .shape(grounds);
    Some(grounds)
}

/// The words of the changed lines in sight that the old version does not have.
pub(in crate::editor) fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    // Between a key and the next frame the text is newer than its changes.
    if !tab.parts.beside.is_open || tab.edit.text.len() != tab.snapshot.len() {
        return Vec::new();
    }
    let rows = tab.rows();
    let line = s.code_font.style().line_px();
    let shown = rows_in_sight(tab, &rows, line, s.editor.height.points_of(tab.id));
    let last = rows.count().saturating_sub(1);
    let (first, last) = (
        rows.line_at(shown.start.min(last)).0,
        rows.line_at(shown.end.min(last)).0,
    );
    let ground = s.look.color(ColorRole::Success).alpha(WORD_TINT);
    let groups = tab.changes.groups().iter();
    let modified = groups.filter(|group| {
        group.kind() == Kind::Modified && group.new.start <= last && group.new.end > first
    });
    let came = modified.flat_map(|group| {
        let start = tab.start_of(group.new.start);
        let new = tab.changes.new_text(group, &tab.snapshot);
        let came = words::gone(new, tab.changes.old_text(group)).into_iter();
        came.map(move |word| start + word.start..start + word.end)
    });
    came.take(WORDS)
        .map(|word| TextHighlight::new(word, ground).pad(0.))
        .collect()
}
