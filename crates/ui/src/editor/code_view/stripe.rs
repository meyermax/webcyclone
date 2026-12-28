//! The stripe at the right edge (E17, ED-108, NV-106, NV-107, docs/decisions/0180): the whole text on the height of the
//! editor, with a mark for each problem, note, usage, change and line with something found. The pointer over a mark shows what it says, a press goes
//! there. The changes are drawn by [`changes_view::ruler`], the rest is one drawing, so that ten thousand marks cost a
//! frame what a few do.

use std::ops::Range;

use rune::{Align, Color, Cursor, El, PointerEvent, Shape, Side, TextStyle, Tx, col, el, text};
use rust_i18n::t;
use webcyclone_core::api::{diagnostics::Severity, themes::ColorRole};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::rows::Rows;
use crate::{
    editor::{
        Tab, bookmarks, changes_view, find,
        language::problems,
        sight,
        splits::{tabs::problems_of, view::enter_tab},
        take_focus,
        view::PAD_Y,
    },
    icons::Tone,
    surface,
    window::State,
};

pub const STRIPE: &str = "editor-stripe";
/// What a mark under the pointer says.
pub const SAID: &str = "editor-stripe-said";

/// The marks, then the ones of the changes at the very edge.
const MARKS: f32 = 8.;
pub const WIDTH: f32 = MARKS + changes_view::RULER_WIDTH;
/// The least height of a mark, and how near to one the pointer has to be.
const LEAST: f32 = 4.;
const NEAR: f32 = 2.;
/// How many problems and how many lines of the code the popup shows, and how wide it is at most.
const MESSAGES: usize = 5;
const LINES: usize = 8;
const POPUP: f32 = 560.;

/// What a mark is of: the ones below are drawn over the ones above and are the first under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Change,
    /// What a plugin marks (PL-8), in the color it says.
    Plugin(ColorRole),
    Usage,
    /// A usage that writes the name.
    Written,
    /// What Find in the file found.
    Found,
    /// A line that the person marked (N39).
    Bookmark,
    Todo,
    Weak,
    Warning,
    Error,
}

impl Kind {
    fn color(self, look: &Look) -> Color {
        match self {
            Self::Change => Color::TRANSPARENT,
            Self::Plugin(color) => look.color(color),
            Self::Usage => look.muted(),
            Self::Written => Tone::Pink.color(look.dark),
            Self::Found => Tone::Teal.color(look.dark),
            Self::Bookmark => Tone::Yellow.color(look.dark),
            Self::Todo => Tone::Blue.color(look.dark),
            Self::Weak => look.color(ColorRole::Info),
            Self::Warning => look.color(ColorRole::Warning),
            Self::Error => look.color(ColorRole::Error),
        }
    }
}

/// A mark: its lines, from zero, and what it is among the ones of its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub kind: Kind,
    pub lines: Range<usize>,
    index: usize,
}

/// The mark under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Over {
    tab: u64,
    marks: Vec<Mark>,
    /// Where the popup hangs, in the points of the window.
    at: [f32; 2],
}

/// Every mark of a tab: the less important first, the ones of a kind in the order of the text.
pub(in crate::editor) fn marks(s: &State, tab: &Tab) -> Vec<Mark> {
    let mark = |kind, lines, index| Mark { kind, lines, index };
    let groups = tab.changes.groups().iter().enumerate();
    let mut marks: Vec<Mark> = groups
        .map(|(index, group)| mark(Kind::Change, group.new.clone(), index))
        .collect();
    let of_plugins = tab.parts.plugin_marks.of_the_ruler().enumerate();
    marks.extend(
        of_plugins.map(|(index, (line, color))| mark(Kind::Plugin(color), line..line + 1, index)),
    );
    let of_the_tab = &tab.parts.code_view;
    let usages = of_the_tab.usages.shown(tab.version).iter();
    let usages = usages.zip(of_the_tab.usages.lines(tab.version));
    marks.extend(usages.enumerate().map(|(index, (usage, line))| {
        let kind = match usage.is_written {
            true => Kind::Written,
            false => Kind::Usage,
        };
        mark(kind, *line..line + 1, index)
    }));
    let found = of_the_tab.found.of(tab);
    // The lines may be the ones of a longer text, until the search has its answer.
    let found = found.iter().filter(|(line, _)| *line < tab.lines);
    marks.extend(found.map(|(line, index)| mark(Kind::Found, *line..line + 1, *index)));
    let lines = bookmarks::margin::of(s, tab);
    let lines = lines.keys().enumerate();
    marks.extend(lines.map(|(index, line)| mark(Kind::Bookmark, *line..line + 1, index)));
    let todos = of_the_tab.todos.iter().enumerate();
    marks.extend(todos.map(|(index, todo)| mark(Kind::Todo, todo.line..todo.line + 1, index)));
    let problems = problems_of(&s.editor, tab).found().iter().enumerate();
    marks.extend(problems.filter_map(|(index, (found, _))| {
        let kind = match found.severity {
            Severity::Error => Kind::Error,
            Severity::Warning => Kind::Warning,
            Severity::Information => Kind::Weak,
            Severity::Hint => return None,
        };
        let line = (found.range.start.line as usize).min(tab.lines.saturating_sub(1));
        Some(mark(kind, line..line + 1, index))
    }));
    marks.sort_by_key(|mark| (mark.kind, mark.lines.start));
    marks
}

/// How high the whole text is, and the part of the edge that stands for it.
fn heights(rows: &Rows, line: f32, viewport: f32) -> (f32, f32) {
    let content = 2. * PAD_Y + rows.count() as f32 * line;
    match viewport > 0. {
        true => (content, content.min(viewport)),
        false => (content, content),
    }
}

/// The marks of a tab but the ones of the changes, and what the pointer does with all of them. Nothing without a mark: the
/// text has its place then.
pub(in crate::editor) fn stripe(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    line: f32,
    viewport: f32,
) -> Option<El> {
    let marks = marks(s, tab);
    if marks.is_empty() {
        return None;
    }
    let (content, edge) = heights(rows, line, viewport);
    let place = |mark: &Mark| {
        changes_view::mark_at_the_edge(&rows.of_lines(&mark.lines), line, content, edge, LEAST)
    };
    // The marks of a kind that touch are one.
    let mut runs: Vec<(Kind, f32, f32)> = Vec::new();
    for mark in marks.iter().filter(|mark| mark.kind != Kind::Change) {
        let (top, height) = place(mark);
        match runs.last_mut() {
            Some((kind, _, bottom)) if *kind == mark.kind && top <= *bottom => {
                *bottom = bottom.max(top + height);
            }
            _ => runs.push((mark.kind, top, top + height)),
        }
    }
    let mut drawn = Shape::with_capacity(runs.len()).view_box(1., edge);
    for (kind, top, bottom) in runs {
        drawn = drawn.rect([0., top, 1., bottom - top], kind.color(&s.look));
    }
    let id = tab.id;
    let is_over = s.editor.parts.code_view.over_the_stripe.is_some();
    let stripe = el()
        .key(STRIPE)
        .pin(None, Some(0.), Some(0.), None)
        .w(WIDTH)
        .h(content)
        .max_h_frac(1.)
        .role("button")
        .label(t!("editor.code_view.stripe").into_owned())
        .preserve_focus_on_press(true)
        .cursor(match is_over {
            true => Cursor::Pointer,
            false => Cursor::Default,
        })
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(at) = tx.press_point() {
                press(s, id, at.y, at.h);
            }
        })
        .on_pointer_move_local(move |s: &mut State, at: PointerEvent, tx: &mut Tx| {
            let marks = under(s, id, at.y, at.h);
            let over = &mut s.editor.parts.code_view.over_the_stripe;
            let was = over.as_ref().map(|over| &over.marks);
            if was.map_or(&[][..], |marks| &marks[..]) == marks {
                tx.live_only();
                return;
            }
            *over = (!marks.is_empty()).then_some(Over {
                tab: id,
                marks,
                at: [at.window_x - at.x, at.window_y],
            });
        })
        .on_hover_change(|s: &mut State, over, _: &mut Tx| {
            if !over {
                s.editor.parts.code_view.over_the_stripe = None;
            }
        })
        .child(
            el().pin(Some(0.), Some(0.), None, Some(0.))
                .w(MARKS)
                .a11y_hidden()
                .shape(drawn),
        );
    Some(stripe)
}

/// The marks at a place of the stripe, `edge` high, the most important first.
fn under(s: &State, id: u64, y: f32, edge: f32) -> Vec<Mark> {
    let Some(tab) = s.editor.tab(id) else {
        return Vec::new();
    };
    let line = s.code_font.style().line_px();
    let rows = tab.rows();
    let (content, edge) = heights(&rows, line, edge);
    let is_there = |mark: &Mark| {
        let lines = rows.of_lines(&mark.lines);
        let (top, height) = changes_view::mark_at_the_edge(&lines, line, content, edge, LEAST);
        (top - NEAR..=top + height + NEAR).contains(&y)
    };
    let mut marks = marks(s, tab);
    marks.retain(is_there);
    marks.reverse();
    marks
}

/// A press goes to the most important mark there.
fn press(s: &mut State, id: u64, y: f32, edge: f32) {
    let marks = under(s, id, y, edge);
    let Some(mark) = marks.first() else {
        return;
    };
    let Some(tab) = s.editor.tab(id) else {
        return;
    };
    let problem = || {
        let found = problems_of(&s.editor, tab).found().get(mark.index);
        found.map(|(_, range)| range.start)
    };
    let of_the_tab = &tab.parts.code_view;
    let to = match mark.kind {
        Kind::Change => Some(match mark.lines.start < tab.lines {
            true => tab.start_of(mark.lines.start),
            false => tab.snapshot.len(),
        }),
        Kind::Usage | Kind::Written => {
            let usage = of_the_tab.usages.shown(tab.version).get(mark.index);
            usage.map(|usage| usage.range.start)
        }
        Kind::Found => {
            let matches = find::panel(tab).and_then(|panel| panel.session.matches(&tab.snapshot));
            let found = matches.and_then(|matches| matches.get(mark.index));
            found.map(|found| found.start)
        }
        Kind::Bookmark | Kind::Plugin(_) => Some(tab.start_of(mark.lines.start)),
        Kind::Todo => of_the_tab
            .todos
            .get(mark.index)
            .map(|todo| todo.range.start),
        Kind::Weak | Kind::Warning | Kind::Error => problem(),
    };
    enter_tab(&mut s.editor, id);
    let Some(tab) = s.editor.tab_mut(id) else {
        return;
    };
    if let Some(to) = to {
        tab.select(to, to);
        take_focus(&mut s.editor);
        sight::want(&mut s.editor, id);
        s.editor.touched();
    }
}

/// What the marks under the pointer say: the messages of the problems, the note, or the lines of the code.
fn said(s: &State, tab: &Tab, marks: &[Mark]) -> (Vec<String>, Vec<String>) {
    let Some(first) = marks.first() else {
        return (Vec::new(), Vec::new());
    };
    let line_of = |line: usize| {
        let start = tab.start_of(line);
        let text = tab.snapshot[start..].split('\n').next();
        text.unwrap_or_default().trim_end().to_owned()
    };
    match first.kind {
        Kind::Weak | Kind::Warning | Kind::Error => {
            let found = problems_of(&s.editor, tab).found();
            let problems = marks.iter().filter(|mark| mark.kind >= Kind::Weak);
            let said = problems.filter_map(|mark| found.get(mark.index));
            let said = said.map(|(found, _)| problems::message_of(found));
            (said.take(MESSAGES).collect(), Vec::new())
        }
        Kind::Todo => {
            let todos = marks.iter().filter(|mark| mark.kind == Kind::Todo);
            let todos = todos.filter_map(|mark| tab.parts.code_view.todos.get(mark.index));
            let said = todos.map(|todo| todo.text.clone());
            (said.take(MESSAGES).collect(), Vec::new())
        }
        Kind::Bookmark => {
            let line = first.lines.start;
            let said = bookmarks::margin::of(s, tab);
            let said = said.get(&line).map(bookmarks::tooltip_of);
            (said.into_iter().collect(), vec![line_of(line)])
        }
        Kind::Usage | Kind::Written | Kind::Found | Kind::Plugin(_) => {
            (Vec::new(), vec![line_of(first.lines.start)])
        }
        Kind::Change => {
            let group = tab.changes.groups().get(first.index);
            let said = group.map(changes_view::label).into_iter().collect();
            let lines = first.lines.clone().take(LINES).map(line_of);
            (said, lines.collect())
        }
    }
}

/// The popup of the mark under the pointer, beside the stripe.
pub fn overlay(s: &State) -> Option<El> {
    let over = s.editor.parts.code_view.over_the_stripe.as_ref()?;
    let tab = s.editor.tab(over.tab)?;
    let (messages, lines) = said(s, tab, &over.marks);
    let mark = over.marks.first()?;
    let around = crate::editor::kinds::lens::lens(s, tab, &mark.lines);
    if messages.is_empty() && lines.is_empty() && around.is_none() {
        return None;
    }
    let look = &s.look;
    let code = s.code_font.style();
    let messages = messages.into_iter().map(|message| {
        text(message)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text())
    });
    let has_lines = !lines.is_empty();
    let lines = lines.into_iter().map(|line| {
        text(line)
            .font(code)
            .color(look.text())
            .h(code.line_px())
            .truncate()
    });
    let [x, y] = over.at;
    let card = surface::card(look.popup(), look)
        .key(SAID)
        .role("tooltip")
        .max_w(POPUP)
        .px(10.)
        .py(8.)
        .gap(4.)
        .children(messages)
        .children(around.or_else(|| has_lines.then(|| col().children(lines))))
        .instant_changes()
        .anchored_rect([x, y, 0., 0.], Side::Left, Align::Center, 6.)
        .anchored_margin(8.);
    Some(card)
}
