//! Lists and texts (PL-9, AR-5).

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_ui::tool_window_element_id;

use crate::{
    harness,
    sample::{Answer, LIST, Sample, TEXT, TOP, list, text},
};

#[gpui_kit::test]
fn pl9_a_list_is_shown_selected_and_activated(cx: &mut TestAppContext) {
    let tasks = |sample: &Sample| {
        sample.set(
            LIST,
            TOP,
            Answer::content(&["npm/build", "npm/lint", "npm/test"]),
        );
    };
    let shell = harness::open(vec![list().into()], tasks, cx);
    shell.focus(LIST, cx);
    assert_eq!(shell.rows(LIST, cx), ["build", "lint", "test"]);
    shell.press(&["down", "down", "enter"], cx);
    assert_eq!(shell.rows(LIST, cx), ["build", "lint*", "test"]);
    assert_eq!(
        shell.sample.take_log(),
        [
            "list",
            "selected npm/build",
            "selected npm/lint",
            "activated npm/lint"
        ]
    );

    // Nothing in a list can be expanded.
    shell.press(&["right", "left"], cx);
    assert_eq!(shell.rows(LIST, cx), ["build", "lint*", "test"]);
    let id = shell.row(LIST, "test", cx).path().last().unwrap().clone();
    shell.update(cx, |window, cx| {
        window
            .within(tool_window_element_id(LIST))
            .double_click(id, cx);
    });
    shell.settle(cx);
    assert_eq!(
        shell.sample.take_log(),
        ["selected npm/test", "activated npm/test"]
    );

    let tasks = ["npm/test", "npm/build", "npm/start"];
    shell.sample.set(LIST, TOP, Answer::content(&tasks));
    shell.refresh(LIST, cx);
    assert_eq!(
        shell.rows(LIST, cx),
        ["test*", "build", "start"],
        "by its id"
    );
    assert_eq!(shell.sample.take_log(), ["list"]);
}

#[gpui_kit::test]
fn rel1_a_list_that_cannot_be_loaded_says_why(cx: &mut TestAppContext) {
    let broken = |sample: &Sample| sample.set(LIST, TOP, Answer::Error("no package.json"));
    let shell = harness::open(vec![list().into()], broken, cx);
    assert_eq!(
        shell.rows(LIST, cx),
        ["Cannot show the content: no package.json"]
    );
}

#[gpui_kit::test]
fn pl9_a_text_is_shown_by_lines(cx: &mut TestAppContext) {
    let log = |sample: &Sample| {
        sample.set(TEXT, TOP, Answer::content(&["one", "", "три 👋"]));
    };
    let shell = harness::open(vec![text().into()], log, cx);
    assert_eq!(shell.rows(TEXT, cx), ["one", "", "три 👋"]);
    shell.sample.set(TEXT, TOP, Answer::content(&["two"]));
    shell.refresh(TEXT, cx);
    assert_eq!(shell.rows(TEXT, cx), ["two"]);
    assert_eq!(shell.sample.take_log(), ["text", "text"]);
    shell.focus(TEXT, cx);
    shell.press(&["down", "right", "enter"], cx);
    assert!(shell.sample.take_log().is_empty(), "a text has no elements");
}

#[gpui_kit::test]
fn rel1_a_text_that_cannot_be_loaded_says_why(cx: &mut TestAppContext) {
    let hangs = |sample: &Sample| sample.set(TEXT, TOP, Answer::Hang);
    let shell = harness::open(vec![text().into()], hangs, cx);
    assert_eq!(shell.rows(TEXT, cx), ["Loading…"]);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(5));
    shell.settle(cx);
    assert_eq!(shell.rows(TEXT, cx), ["The plugin did not answer in time"]);
    shell.sample.set(TEXT, TOP, Answer::content(&[]));
    shell.refresh(TEXT, cx);
    assert_eq!(shell.rows(TEXT, cx), ["Nothing to show"]);
}

#[gpui_kit::test]
fn ar4_only_the_visible_lines_of_a_big_text_are_drawn(cx: &mut TestAppContext) {
    let lines = (0..100_000).map(|number| format!("line {number}"));
    let lines: Vec<String> = lines.collect();
    let log = |sample: &Sample| sample.set(TEXT, TOP, Answer::Content(lines));
    let shell = harness::open(vec![text().into()], log, cx);
    let rows = shell.rows(TEXT, cx);
    assert_eq!(rows[..2], ["line 0", "line 1"]);
    assert!(rows.len() < 100, "{} lines are drawn", rows.len());
}
