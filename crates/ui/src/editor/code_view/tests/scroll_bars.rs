//! The bars of the text and of the trees in the window (E18).

use rune::{Runtime, ScrollBars};

use crate::{
    editor::{
        code_view::stripe::STRIPE,
        tests::{open, window},
        view::scroll_key,
    },
    testing::{TestProject, rect, settle, wait_until},
    tool_windows::{
        rows_key,
        sample::{self, SampleLog, Size, TABLE, TREE},
    },
    window::State,
};

/// The bars of a viewport, as rune-kit calls them.
const DOWN: &str = "scroll-bar";
const ACROSS: &str = "scroll-bar-x";

/// Where the thumb of a bar of a viewport is; `None`: everything is in sight.
fn thumb(rt: &Runtime<State>, viewport: &str, bar: &str) -> Option<[f32; 4]> {
    let path = format!("{viewport}-scroll-area/{bar}/thumb-slot/thumb");
    let mut elements = rt.elements().into_iter();
    let thumb = elements.find(|element| element.path.ends_with(&path))?;
    let [_, _, width, height] = thumb.rect;
    (width > 0. && height > 0.).then_some(thumb.rect)
}

/// The window with a file in front, on a system that always shows the bars.
fn started(text: &str) -> (TestProject, Runtime<State>, String) {
    let project = TestProject::new().file("a.ts", text);
    let mut rt = window(&project);
    rt.set_system_scroll_bars(ScrollBars::Always);
    open(&mut rt, "a.ts");
    settle(&mut rt, 30);
    let viewport = scroll_key(rt.state.editor.front().unwrap().id);
    (project, rt, viewport)
}

/// Drags the middle of a place by so many points.
fn drag(rt: &mut Runtime<State>, [x, y, width, height]: [f32; 4], by: (f32, f32)) {
    let (x, y) = (x + width / 2., y + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1. / 60.);
    for step in 1..=4_u8 {
        let part = f32::from(step) / 4.;
        rt.pointer_move(x + by.0 * part, y + by.1 * part);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x + by.0, y + by.1);
    settle(rt, 30);
}

/// ED-112: a long text with a long line has a bar down, before the marks at the right edge, and one to the side; the thumbs
/// scroll the text.
#[test]
fn e18_ed112_the_text_has_a_bar_down_and_one_to_the_side() {
    let text = format!("{}\n{}", "x".repeat(600), "line;\n".repeat(400));
    let (_project, mut rt, viewport) = started(&text);
    let place = rect(&rt, &viewport);
    let down = thumb(&rt, &viewport, DOWN).expect("a bar down");
    let across = thumb(&rt, &viewport, ACROSS).expect("a bar to the side");
    let marks = rect(&rt, STRIPE);
    let middle = place[0] + place[2] / 2.;
    assert!(
        down[0] > middle && down[0] + down[2] <= marks[0] + 0.5,
        "{down:?} before {marks:?}"
    );
    let bottom = place[1] + place[3];
    assert!(
        across[1] + across[3] <= bottom && across[1] > bottom - 20.,
        "{across:?} at {bottom}"
    );
    assert_eq!(rt.scroll_offset_f64(&viewport), Some((0., 0.)));
    drag(&mut rt, down, (0., 60.));
    let (x, y) = rt.scroll_offset_f64(&viewport).unwrap();
    assert!(x == 0. && y > 200., "{x} {y}");
    let moved = thumb(&rt, &viewport, DOWN).unwrap();
    assert!((moved[1] - down[1] - 60.).abs() < 2., "{moved:?}");
    drag(&mut rt, across, (60., 0.));
    let (x, after) = rt.scroll_offset_f64(&viewport).unwrap();
    assert!(x > 60. && after == y, "{x} {after}");
}

/// ED-112: what is in sight whole has no bar; a long line gives the text the lower one only.
#[test]
fn e18_ed112_a_text_in_sight_has_no_bar() {
    let (_project, rt, viewport) = started("a\nb\n");
    assert_eq!(thumb(&rt, &viewport, DOWN), None);
    assert_eq!(thumb(&rt, &viewport, ACROSS), None);
    let (_project, rt, viewport) = started(&"x".repeat(600));
    assert_eq!(thumb(&rt, &viewport, DOWN), None);
    assert!(thumb(&rt, &viewport, ACROSS).is_some());
}

/// E18: the trees and the tables of the tool windows have a bar, which scrolls them.
#[test]
fn e18_the_trees_and_the_tables_have_a_bar() {
    for window in [TREE, TABLE] {
        let (_project, mut rt, _) = started("a\n");
        let project = rt.state.project.clone().unwrap();
        let size = Size {
            top: 100,
            ..Size::default()
        };
        let log = SampleLog::default();
        let errors = sample::register(&project.registry, &project.host, size, log);
        assert!(errors.is_empty(), "{errors:?}");
        let windows = &project.host.tool_windows;
        windows.show(window.into(), false).expect("shown");
        let rows = rows_key(window);
        wait_until(&mut rt, "the rows", |s| {
            s.tool_windows.rows(window).len() > 90
        });
        settle(&mut rt, 30);
        let place = rect(&rt, &rows);
        let bar = thumb(&rt, &rows, DOWN).unwrap_or_else(|| panic!("a bar in {window}"));
        assert!(bar[0] >= place[0] && bar[0] + bar[2] <= place[0] + place[2] + 0.5);
        drag(&mut rt, bar, (0., 40.));
        assert!(rt.scroll_offset_f64(&rows).unwrap().1 > 40., "{window}");
    }
}
