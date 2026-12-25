//! The arrows before the tests of a text (R13, RN-68, docs/decisions/0204), and which of its lines the tests ran. The color and the
//! sign of an arrow say how the test went the last time; what a press does is the same for everything that runs
//! (`runs::margin`).

use std::{path::Path, rc::Rc};

use rune::{El, el};
use rust_i18n::t;
use webcyclone_core::{
    api::themes::ColorRole,
    test_runs::{Found, State as Went, names},
};
use webcyclone_view_api::Look;

use super::runs::List;
use crate::editor::{
    Tab,
    code_view::rows::Rows,
    runs::margin::{Lane, arrow, in_sight},
    view::PAD_Y,
};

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
pub(in crate::editor) fn said(state: Went) -> String {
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
pub(in crate::editor) fn look_of(state: Option<Went>, look: &Look) -> (rune::Color, &'static str) {
    match state {
        Some(Went::Passed) => (look.color(ColorRole::Success), "✓"),
        Some(Went::Failed) => (look.color(ColorRole::Error), "!"),
        Some(Went::Running) => (look.accent(), ""),
        Some(Went::Skipped | Went::Todo) => (look.muted(), "–"),
        Some(Went::Stopped) => (look.muted(), "×"),
        None => (look.color(ColorRole::Success), ""),
    }
}

/// The arrows of the lines in sight.
pub(in crate::editor) fn view(tab: &Tab, rows: &Rows, look: &Look, lane: &Lane) -> Vec<El> {
    let own = &tab.parts.test_runs;
    if !own.has_marks() {
        return Vec::new();
    }
    let (found, went): (Rc<Vec<Found>>, _) = (own.found.clone(), own.went.clone());
    let in_sight = in_sight(tab, rows, lane);
    let is_seen = |at: usize| in_sight.contains(&at) && !rows.is_hidden(at);
    let mut marks: Vec<El> = Vec::new();
    let mut before = None;
    for (place, one) in found.iter().enumerate() {
        let at = one.lines.start;
        // Two tests of one line have one arrow: the one of the first of them.
        if !is_seen(at) || before.replace(at) == Some(at) {
            continue;
        }
        let state = went.get(place).copied().flatten();
        marks.push(arrow(tab.id, rows, look, lane, at, state, &one.title()));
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
    let in_sight = in_sight(tab, rows, lane);
    let there = lines.range(*in_sight.start() as u32..=*in_sight.end() as u32);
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
