//! Trees: the core draws the data of the plugin (PL-9, AR-5).

use std::time::Duration;

use gpui_kit::{ScrollDelta, TestAppContext, point, px, test::TestWindowExt as _};
use webcyclone_ui::tool_window_element_id;

use crate::{
    harness::{self, Shell},
    sample::{Answer, Sample, TOP, TREE, tree},
};

fn project(sample: &Sample) {
    sample.set(TREE, TOP, Answer::content(&["src/", "README.md"]));
    sample.set(TREE, "src/", Answer::content(&["src/ui/", "src/main.rs"]));
    sample.set(TREE, "src/ui/", Answer::content(&["src/ui/lib.rs"]));
}

fn open(prepare: impl FnOnce(&Sample), cx: &mut TestAppContext) -> Shell {
    let shell = harness::open(vec![tree().into()], prepare, cx);
    shell.focus(TREE, cx);
    shell
}

/// Clicks a row by its label.
fn click(shell: &Shell, label: &str, clicks: usize, cx: &mut TestAppContext) {
    let row = shell.row(TREE, label, cx);
    let id = row.path().last().expect("a row has an id").clone();
    shell.update(cx, |window, cx| {
        let mut tree = window.within(tool_window_element_id(TREE));
        match clicks {
            1 => tree.click(id, cx),
            _ => tree.double_click(id, cx),
        }
    });
    shell.settle(cx);
}

fn click_chevron(shell: &Shell, label: &str, cx: &mut TestAppContext) {
    let row = shell.row(TREE, label, cx);
    let id = row.path().last().expect("a row has an id").clone();
    shell.update(cx, |window, cx| {
        let mut tree = window.within(tool_window_element_id(TREE));
        tree.within(id).click("chevron", cx);
    });
    shell.settle(cx);
}

#[gpui_kit::test]
fn pl9_levels_are_asked_for_when_they_are_expanded(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    assert_eq!(shell.rows(TREE, cx), ["+src", "README.md"]);
    assert_eq!(shell.sample.take_log(), ["tree"]);

    shell.press(&["down", "right"], cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src*", "+ui", "main.rs", "README.md"]
    );
    let mut log = shell.sample.take_log();
    log.sort();
    assert_eq!(log, ["expanded src/", "selected src/", "tree src/"]);

    shell.press(&["left"], cx);
    assert_eq!(shell.rows(TREE, cx), ["+src*", "README.md"]);
    shell.press(&["right"], cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src*", "+ui", "main.rs", "README.md"]
    );
    assert_eq!(shell.sample.take_log(), ["expanded src/"], "loaded already");
}

#[gpui_kit::test]
fn ui2_a_deeper_level_is_drawn_further_to_the_right(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    shell.press(&["down", "right", "down", "right"], cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src", "-ui*", "lib.rs", "main.rs", "README.md"]
    );
    let rows = shell.content(TREE, cx);
    let top: Vec<_> = rows.iter().map(|row| row.bounds().top()).collect();
    assert!(top.is_sorted() && top[0] < top[4], "{top:?}");
    let chevron = |shell: &Shell, row: &str, cx: &mut TestAppContext| {
        let id = shell.row(TREE, row, cx).path().last().unwrap().clone();
        shell.update(cx, |window, _| {
            let mut tree = window.within(tool_window_element_id(TREE));
            tree.within(id).find("chevron").bounds().left()
        })
    };
    assert!(chevron(&shell, "src", cx) < chevron(&shell, "ui", cx));
}

#[gpui_kit::test]
fn pl9_enter_activates_the_selected_node(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    shell.press(&["enter"], cx);
    assert_eq!(shell.sample.take_log(), ["tree"], "nothing is selected");

    shell.press(&["down", "down", "enter"], cx);
    assert_eq!(
        shell.sample.take_log(),
        ["selected src/", "selected README.md", "activated README.md"]
    );
    shell.press(&["up", "enter"], cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src*", "+ui", "main.rs", "README.md"]
    );
    // Events come in their order, a request for content whenever there is a thread.
    let mut log = shell.sample.take_log();
    log.retain(|entry| entry != "tree src/");
    assert_eq!(log, ["selected src/", "activated src/", "expanded src/"]);
    shell.press(&["enter"], cx);
    assert_eq!(shell.rows(TREE, cx), ["+src*", "README.md"]);
}

#[gpui_kit::test]
fn pl9_a_click_selects_and_a_double_click_activates(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    shell.sample.take_log();
    click(&shell, "README.md", 1, cx);
    assert_eq!(shell.rows(TREE, cx), ["+src", "README.md*"]);
    assert_eq!(shell.sample.take_log(), ["selected README.md"]);
    click(&shell, "README.md", 2, cx);
    assert_eq!(shell.sample.take_log(), ["activated README.md"]);

    click(&shell, "src", 1, cx);
    assert_eq!(shell.rows(TREE, cx), ["+src*", "README.md"], "only selects");
    click(&shell, "src", 2, cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src*", "+ui", "main.rs", "README.md"]
    );
    let log = shell.sample.take_log();
    assert!(log.contains(&"activated src/".to_owned()), "{log:?}");
}

#[gpui_kit::test]
fn ui2_a_click_on_the_arrow_expands_and_does_not_select(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    click(&shell, "README.md", 1, cx);
    click_chevron(&shell, "src", cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src", "+ui", "main.rs", "README.md*"]
    );
    click_chevron(&shell, "src", cx);
    assert_eq!(shell.rows(TREE, cx), ["+src", "README.md*"]);
}

#[gpui_kit::test]
fn ui2_a_click_moves_the_focus_to_the_tree(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], project, cx);
    assert!(!shell.is_focused(TREE, cx));
    click(&shell, "README.md", 1, cx);
    assert!(shell.is_focused(TREE, cx));
}

#[gpui_kit::test]
fn pl9_a_refresh_keeps_what_is_expanded_and_selected(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    shell.press(&["down", "right", "down", "right", "down"], cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src", "-ui", "lib.rs*", "main.rs", "README.md"]
    );
    shell.sample.take_log();

    shell
        .sample
        .set(TREE, TOP, Answer::content(&["LICENSE", "src/"]));
    shell.sample.set(
        TREE,
        "src/ui/",
        Answer::content(&["src/ui/a.rs", "src/ui/lib.rs"]),
    );
    shell.refresh(TREE, cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["LICENSE", "-src", "-ui", "a.rs", "lib.rs*", "main.rs"]
    );
    assert_eq!(
        shell.sample.take_log(),
        ["tree", "tree src/", "tree src/ui/"]
    );
}

#[gpui_kit::test]
fn pl9_a_refresh_of_one_node_asks_for_its_level_only(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    shell.press(&["down", "right"], cx);
    shell.sample.take_log();
    shell
        .sample
        .set(TREE, "src/", Answer::content(&["src/new.rs"]));
    shell
        .service
        .refresh(TREE.into(), Some("src/".into()))
        .unwrap();
    shell.settle(cx);
    assert_eq!(shell.rows(TREE, cx), ["-src*", "new.rs", "README.md"]);
    assert_eq!(shell.sample.take_log(), ["tree src/"]);
}

/// Content that is being asked for again does not blink.
#[gpui_kit::test]
fn ar4_the_old_content_stays_while_the_plugin_works_on_the_new_one(cx: &mut TestAppContext) {
    let shell = open(project, cx);
    shell.sample.set(TREE, TOP, Answer::Hang);
    shell.refresh(TREE, cx);
    assert_eq!(shell.rows(TREE, cx), ["+src", "README.md"]);
    shell.press(&["down"], cx);
    assert_eq!(shell.rows(TREE, cx), ["+src*", "README.md"]);
}

#[gpui_kit::test]
fn ar4_a_level_that_is_loaded_has_a_place(cx: &mut TestAppContext) {
    let prepare = |sample: &Sample| {
        project(sample);
        sample.set(TREE, "src/", Answer::Hang);
    };
    let shell = open(prepare, cx);
    shell.press(&["down", "right"], cx);
    assert_eq!(shell.rows(TREE, cx), ["-src*", "Loading…", "README.md"]);
    shell.press(&["down"], cx);
    assert_eq!(shell.rows(TREE, cx), ["-src", "Loading…", "README.md*"]);
}

#[gpui_kit::test]
fn rel1_errors_and_timeouts_are_shown_in_the_window(cx: &mut TestAppContext) {
    let prepare = |sample: &Sample| {
        project(sample);
        sample.set(TREE, "src/", Answer::Error("the disk is gone"));
    };
    let shell = open(prepare, cx);
    shell.press(&["down", "right"], cx);
    let failed = "Cannot show the content: the disk is gone";
    assert_eq!(shell.rows(TREE, cx), ["-src*", failed, "README.md"]);

    shell.sample.set(TREE, "src/", Answer::Panic);
    shell.press(&["left", "right"], cx);
    let failed = "Cannot show the content: the handler panicked: the sample panics";
    assert_eq!(shell.rows(TREE, cx), ["-src*", failed, "README.md"]);

    shell.sample.set(TREE, "src/", Answer::Hang);
    shell.press(&["left", "right"], cx);
    cx.executor().advance_clock(Duration::from_millis(4_999));
    shell.settle(cx);
    assert_eq!(shell.rows(TREE, cx), ["-src*", "Loading…", "README.md"]);
    cx.executor().advance_clock(Duration::from_millis(1));
    shell.settle(cx);
    let timeout = "The plugin did not answer in time";
    assert_eq!(shell.rows(TREE, cx), ["-src*", timeout, "README.md"]);

    // It is asked again and works again.
    project(&shell.sample);
    shell.press(&["left", "right"], cx);
    assert_eq!(
        shell.rows(TREE, cx),
        ["-src*", "+ui", "main.rs", "README.md"]
    );
    assert_eq!(shell.registry.stats("sample").unwrap().errors, 3);
}

#[gpui_kit::test]
fn rel1_a_window_without_content_says_why(cx: &mut TestAppContext) {
    let broken = |sample: &Sample| sample.set(TREE, TOP, Answer::Error("broken"));
    let shell = open(broken, cx);
    assert_eq!(shell.rows(TREE, cx), ["Cannot show the content: broken"]);

    // Shown again it is asked again.
    shell.sample.set(TREE, TOP, Answer::content(&[]));
    shell.toggle(TREE, cx);
    shell.toggle(TREE, cx);
    assert_eq!(shell.rows(TREE, cx), ["Nothing to show"]);

    shell.sample.set(TREE, TOP, Answer::Hang);
    shell.refresh(TREE, cx);
    assert_eq!(shell.rows(TREE, cx), ["Nothing to show"]);
    cx.executor().advance_clock(Duration::from_secs(5));
    shell.settle(cx);
    assert_eq!(shell.rows(TREE, cx), ["The plugin did not answer in time"]);
    project(&shell.sample);
    shell.refresh(TREE, cx);
    assert_eq!(shell.rows(TREE, cx), ["+src", "README.md"]);
}

/// The view follows the selection, not the mouse.
#[gpui_kit::test]
fn ui2_expanding_with_the_mouse_does_not_scroll(cx: &mut TestAppContext) {
    let directories = (0..200).map(|number| format!("d{number}/"));
    let directories: Vec<String> = directories.collect();
    let prepare = |sample: &Sample| {
        sample.set(TREE, TOP, Answer::Content(directories));
        sample.set(TREE, "d100/", Answer::content(&["file"]));
    };
    let shell = open(prepare, cx);
    shell.press(&["down"], cx);
    shell.update(cx, |window, cx| {
        let delta = ScrollDelta::Pixels(point(px(0.), px(-24. * 90.)));
        window.scroll(tool_window_element_id(TREE), delta, cx);
    });
    shell.settle(cx);
    assert!(
        !shell.rows(TREE, cx).contains(&"+d0*".to_owned()),
        "out of view"
    );
    click_chevron(&shell, "d100", cx);
    let rows = shell.rows(TREE, cx);
    let expanded = rows.iter().position(|row| row == "-d100");
    assert_eq!(rows[expanded.expect("still in view") + 1], "file");
}

/// Risk 1 of the plan: a level of 100 thousand nodes.
#[gpui_kit::test]
fn ar4_only_the_visible_rows_of_a_big_level_are_drawn(cx: &mut TestAppContext) {
    let files = (0..100_000).map(|number| format!("big/file-{number}.ts"));
    let files: Vec<String> = files.collect();
    let prepare = |sample: &Sample| {
        sample.set(TREE, TOP, Answer::content(&["big/", "end"]));
        sample.set(TREE, "big/", Answer::Content(files));
    };
    let shell = open(prepare, cx);
    shell.press(&["down", "right"], cx);

    let rows = shell.rows(TREE, cx);
    assert_eq!(rows[..3], ["-big*", "file-0.ts", "file-1.ts"]);
    assert!(rows.len() < 100, "{} rows are drawn", rows.len());
    let count = cx.update(|cx| {
        let panel = shell.main_window.read(cx).tool_window(TREE, cx).unwrap();
        panel.read(cx).row_count()
    });
    assert_eq!(count, 100_002);

    // The selection goes out of view and the view follows it.
    for _ in 0..60 {
        shell.update(cx, |window, cx| window.press("down", cx));
    }
    shell.settle(cx);
    let rows = shell.rows(TREE, cx);
    assert!(rows.contains(&"file-59.ts*".to_owned()), "{rows:?}");
    assert!(!rows.contains(&"-big".to_owned()), "{rows:?}");
}
