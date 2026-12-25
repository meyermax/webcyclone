//! The arrows before the tests of a text (R13, RN-68, docs/decisions/0204): a press runs the test or the suite of the line,
//! the right button has the rest. The color and the sign of an arrow say how the test went the last time.

use std::{path::Path, rc::Rc};

use rune::{Cursor, El, PointerPress, TextStyle, Tx, el, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        icons::{ActionIcon, Icon},
        themes::ColorRole,
    },
    test_runs::{Found, State as Went, names},
};
use webcyclone_view_api::Look;

use super::{
    Button, Here,
    runs::{How, List},
};
use crate::{
    editor::{
        Tab,
        code_view::{
            menu::{Act, Item, Line, Menu, Place},
            rows::Rows,
        },
        splits::view::enter_tab,
        view::PAD_Y,
        words,
    },
    icons,
    window::State,
};

/// The width of the place of the arrows.
pub(in crate::editor) const LANE: f32 = 16.;
const PICTURE: f32 = 14.;
const SIGN: TextStyle = TextStyle::new(9., 700.);

pub fn mark_key(line: usize) -> String {
    format!("test-mark-{}", line + 1)
}

/// How the tests of a text went, by the last run that had them.
pub(super) fn how_they_went(list: &List, file: &Path, found: &[Found]) -> Vec<Option<Went>> {
    let of_a_test = |at: usize| {
        let names = names(found, at);
        let mut runs = list.runs.iter().collect::<Vec<_>>();
        runs.sort_by_key(|run| std::cmp::Reverse(run.id));
        runs.into_iter()
            .find_map(|run| run.results.state_of(file, &names))
    };
    (0..found.len()).map(of_a_test).collect()
}

/// The words of a state.
pub(super) fn said(state: Went) -> String {
    match state {
        Went::Running => t!("editor.tests.states.running"),
        Went::Passed => t!("editor.tests.states.passed"),
        Went::Failed => t!("editor.tests.states.failed"),
        Went::Skipped => t!("editor.tests.states.skipped"),
        Went::Todo => t!("editor.tests.states.todo"),
        Went::Stopped => t!("editor.tests.states.stopped"),
    }
    .into_owned()
}

/// The color of a state, and the sign that says the same without it.
pub(super) fn look_of(state: Option<Went>, look: &Look) -> (rune::Color, &'static str) {
    match state {
        Some(Went::Passed) => (look.color(ColorRole::Success), "✓"),
        Some(Went::Failed) => (look.color(ColorRole::Error), "!"),
        Some(Went::Running) => (look.accent(), ""),
        Some(Went::Skipped | Went::Todo) => (look.muted(), "–"),
        Some(Went::Stopped) => (look.muted(), "×"),
        None => (look.color(ColorRole::Success), ""),
    }
}

/// Where the arrows go: the left edge of their place, the height of a line and of the viewport.
pub(in crate::editor) struct Lane {
    pub left: f32,
    pub line: f32,
    pub height: f32,
}

/// The arrows of the lines in sight.
pub(in crate::editor) fn view(tab: &Tab, rows: &Rows, look: &Look, lane: &Lane) -> Vec<El> {
    let own = &tab.parts.test_runs;
    if !own.has_marks() {
        return Vec::new();
    }
    let (found, went): (Rc<Vec<Found>>, _) = (own.found.clone(), own.went.clone());
    let line = lane.line;
    let in_sight = words::rows_in_sight(tab, rows, line, lane.height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let is_seen = |at: usize| (first..=last).contains(&at) && !rows.is_hidden(at);
    let mut marks: Vec<El> = Vec::new();
    let mut before = None;
    for (place, one) in found.iter().enumerate() {
        let at = one.lines.start;
        // Two tests of one line have one arrow: the one of the first of them.
        if !is_seen(at) || before.replace(at) == Some(at) {
            continue;
        }
        let state = went.get(place).copied().flatten();
        let (color, sign) = look_of(state, look);
        let name = one.title();
        let name = match state {
            Some(state) => t!("editor.tests.marks.again", name = name, state = said(state)),
            None => t!("editor.tests.marks.run", name = name),
        }
        .into_owned();
        let here = Here {
            tab: tab.id,
            line: Some(at),
            how: How::Run,
        };
        let top = PAD_Y + rows.of(at) as f32 * line + (line - LANE) / 2.;
        let picture = icons::picture(&Icon::Action(ActionIcon::Run));
        let sign = text(sign).font(SIGN).color(color);
        let (pressed, asked) = (here.clone(), here);
        let mark = el()
            .key(mark_key(at))
            .pin(Some(lane.left), Some(top), None, None)
            .size(LANE, LANE)
            .role("button")
            .label(name.clone())
            .help(name)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| {
                enter_tab(&mut s.editor, pressed.tab);
                super::press(s, Button::Run(pressed.clone()));
            })
            .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
                enter_tab(&mut s.editor, asked.tab);
                s.editor.parts.code_view.menu =
                    Some(Menu::new(Place::At(at.x, at.y), lines(&asked)));
            })
            .child(
                picture
                    .element(look.dark, PICTURE, Some(color))
                    .a11y_hidden(),
            )
            .child(
                el().pin(None, None, Some(0.), Some(-2.))
                    .child(sign)
                    .a11y_hidden(),
            );
        marks.push(mark);
    }
    marks
}

/// The lines in sight that have code, each with a strip at the right of its number: whether the tests ran it (RN-82).
/// `root`: of the project, as the programs say it; `right`: the edge of the text.
pub(in crate::editor) fn coverage(
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    root: &Path,
    right: f32,
    lane: &Lane,
) -> Vec<El> {
    const WIDTH: f32 = 3.;
    let covered = tab.parts.test_runs.covered.as_ref();
    let covered = covered.filter(|(version, _)| *version == tab.version);
    let lines = covered.and_then(|(_, coverage)| coverage.0.get(&root.join(&tab.name)));
    let Some(lines) = lines else {
        return Vec::new();
    };
    let line = lane.line;
    let in_sight = words::rows_in_sight(tab, rows, line, lane.height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let there = lines.range(first as u32..=last as u32);
    let strips = there.filter_map(|(at, hits)| {
        let at = *at as usize;
        if rows.is_hidden(at) {
            return None;
        }
        let count = hits.count;
        let (role, words) = match (count, hits.is_partial) {
            (0, _) => (ColorRole::Error, t!("editor.tests.marks.missed")),
            (_, true) => (
                ColorRole::Warning,
                t!("editor.tests.marks.partly", count = count),
            ),
            _ => (
                ColorRole::Success,
                t!("editor.tests.marks.ran", count = count),
            ),
        };
        let words = words.into_owned();
        let top = PAD_Y + rows.of(at) as f32 * line;
        let strip = el()
            .key(coverage_key(at))
            .pin(Some(right - WIDTH), Some(top), None, None)
            .size(WIDTH, line)
            .fill(look.color(role))
            .role("img")
            .label(words.clone())
            .help(words);
        Some(strip)
    });
    strips.collect()
}

pub fn coverage_key(line: usize) -> String {
    format!("test-coverage-{}", line + 1)
}

/// The menu of an arrow.
fn lines(here: &Here) -> Vec<Line> {
    let item = |title: String, here: Here| {
        Line::Item(Item {
            title,
            is_checked: false,
            act: Act::Tests(Button::Run(here)),
        })
    };
    let with = |how: How| Here {
        how,
        ..here.clone()
    };
    let whole = Here {
        line: None,
        ..here.clone()
    };
    vec![
        item(
            t!("editor.tests.commands.run_row").into_owned(),
            here.clone(),
        ),
        item(
            t!("editor.tests.commands.debug_row").into_owned(),
            with(How::Debug),
        ),
        item(
            t!("editor.tests.commands.cover_row").into_owned(),
            with(How::Cover),
        ),
        Line::Separator,
        item(t!("editor.tests.commands.run_file").into_owned(), whole),
    ]
}
