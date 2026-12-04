//! Lists and texts (PL-9, AR-5).

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use webcyclone_core::api::tool_windows::TreeNode;
use webcyclone_ui::tool_window_element_id;

use crate::{
    harness::{self, Shell},
    sample::{Answer, LIST, Sample, TEXT, TOP, list, text, tree},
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

/// The selected row and where it is among the rows of the list.
fn selected(shell: &Shell, labels: &[String], cx: &mut TestAppContext) -> (String, usize) {
    let rows = shell.rows(LIST, cx);
    let row = rows
        .iter()
        .find(|row| row.ends_with('*'))
        .expect("a selected row in sight");
    let label = row.trim_end_matches('*').to_owned();
    let at = labels.iter().position(|shown| *shown == label).expect(row);
    (label, at)
}

/// UI-2 (docs/decisions/0052): Page Down and Page Up move the selection of a list by the rows in sight, less
/// the one that stays; Home and End go to its ends. The selected row stays in sight.
#[gpui_kit::test]
fn ui2_page_keys_move_through_a_long_list(cx: &mut TestAppContext) {
    let ids: Vec<String> = (0..100)
        .map(|number| format!("npm/task-{number:02}"))
        .collect();
    let labels: Vec<String> = (0..100).map(|number| format!("task-{number:02}")).collect();
    let tasks = |sample: &Sample| sample.set(LIST, TOP, Answer::Content(ids.clone()));
    let shell = harness::open(vec![list().into()], tasks, cx);
    shell.focus(LIST, cx);
    shell.press(&["down"], cx);
    assert_eq!(selected(&shell, &labels, cx).1, 0);
    shell.press(&["pagedown"], cx);
    let (_, page) = selected(&shell, &labels, cx);
    let shown = shell.rows(LIST, cx).len();
    assert!(page >= 1 && page < shown, "{page} rows of {shown} in sight");
    shell.press(&["pagedown"], cx);
    assert_eq!(selected(&shell, &labels, cx).1, 2 * page);
    shell.press(&["end"], cx);
    assert_eq!(selected(&shell, &labels, cx).0, "task-99");
    shell.press(&["pageup"], cx);
    assert_eq!(selected(&shell, &labels, cx).1, 99 - page);
    shell.press(&["home"], cx);
    assert_eq!(selected(&shell, &labels, cx).0, "task-00");
    shell.press(&["pageup"], cx);
    assert_eq!(selected(&shell, &labels, cx).0, "task-00");
    let log = shell.sample.take_log();
    assert_eq!(
        log.iter()
            .filter(|event| event.starts_with("selected"))
            .count(),
        6
    );
}

/// The same keys scroll a text, which has no selection.
#[gpui_kit::test]
fn ui2_page_keys_scroll_a_text(cx: &mut TestAppContext) {
    let lines: Vec<String> = (0..300).map(|number| format!("line {number}")).collect();
    let log = |sample: &Sample| sample.set(TEXT, TOP, Answer::Content(lines.clone()));
    let shell = harness::open(vec![text().into()], log, cx);
    shell.focus(TEXT, cx);
    let first = |shell: &Shell, cx: &mut TestAppContext| shell.rows(TEXT, cx)[0].clone();
    assert_eq!(first(&shell, cx), "line 0");
    shell.press(&["end"], cx);
    assert_eq!(
        shell.rows(TEXT, cx).last().map(String::as_str),
        Some("line 299")
    );
    shell.press(&["home"], cx);
    assert_eq!(first(&shell, cx), "line 0");
    shell.press(&["pagedown"], cx);
    let after_a_page = first(&shell, cx);
    assert_ne!(after_a_page, "line 0");
    shell.press(&["pageup"], cx);
    assert_eq!(first(&shell, cx), "line 0");
}

/// PL-9, UI-1: a check box before a tree node or a list item (`tree-node.check`): the user checks it at once,
/// by a click or by Space on the selected one, and the plugin is told.
#[gpui_kit::test]
fn pl9_ui1_check_boxes_of_tree_nodes_and_list_items(cx: &mut TestAppContext) {
    let node = |id: &str, check| TreeNode {
        check,
        ..TreeNode::new(id, id)
    };
    let nodes = vec![
        node("a", Some(false)),
        node("b", Some(true)),
        node("c", None),
    ];
    for window in [tree(), list()] {
        let id = window.id.clone();
        let answer = |sample: &Sample| sample.set(&id, TOP, Answer::Nodes(nodes.clone()));
        let shell = harness::open(vec![window.into()], answer, cx);
        let checks = |shell: &Shell, cx: &mut TestAppContext| {
            shell.update(cx, |window, _| {
                let elements = window.within(tool_window_element_id(&id)).elements();
                let boxes = elements
                    .into_iter()
                    .filter(|element| element.role() == Some(Role::CheckBox));
                boxes
                    .map(|check| check.checked() == Some(true))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(checks(&shell, cx), [false, true], "{id}: none for `c`");
        shell.focus(&id, cx);
        shell.sample.take_log();
        shell.press(&["down", "space"], cx);
        assert_eq!(checks(&shell, cx), [true, true]);
        assert_eq!(shell.sample.take_log(), ["selected a", "checked a true"]);
        // A click selects the element too.
        let row = shell.row(&id, "b", cx).path().last().unwrap().clone();
        shell.update(cx, |window, cx| {
            let mut panel = window.within(tool_window_element_id(&id));
            panel.within(row).click("check", cx);
        });
        shell.settle(cx);
        assert_eq!(checks(&shell, cx), [true, false]);
        assert_eq!(shell.sample.take_log(), ["selected b", "checked b false"]);
        // Space on an element without one does nothing.
        shell.press(&["down", "space"], cx);
        assert_eq!(shell.sample.take_log(), ["selected c"]);
    }
}
