//! The extension point "tool windows" and the service `tool-windows` (UI-2).

use std::{cell::Cell, rc::Rc};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    App, KeyBinding, TestAppContext, actions, component::dock::ToggleZoom, point, px,
    test::TestWindowExt as _,
};
use webcyclone_core::{
    TrustLevel,
    api::tool_windows::{ContentKind, Location, ToolWindow},
};
use webcyclone_editor::EDITOR_TAB_ID;
use webcyclone_ui::MAIN_WINDOW_ID;

use crate::{
    harness::{self, Shell},
    sample::{self, Answer, LIST, TEXT, TOP, TREE, list, text, tool_window, tree},
};

actions!(
    shell_tests,
    [InMainWindow, InTree, InAnyToolWindow, InEditor]
);

fn open_with_file(test: &str, cx: &mut TestAppContext) -> Shell {
    let contributions = vec![tree().into(), list().into(), text().into()];
    let shell = harness::open_project(test, contributions, |_| {}, cx);
    std::fs::write(shell.project.join("a.ts"), "let a;\n").unwrap();
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    shell
}

#[gpui_kit::test]
fn ui2_tool_windows_are_placed_around_the_editor(cx: &mut TestAppContext) {
    let shell = open_with_file("placement", cx);
    let left = shell.panel(TREE, cx).expect("on the left").bounds();
    let right = shell.panel(LIST, cx).expect("on the right").bounds();
    let bottom = shell.panel(TEXT, cx).expect("at the bottom").bounds();
    let (editor, window) = shell.update(cx, |window, _| {
        let editor = window.find(EDITOR_TAB_ID).bounds();
        (editor, window.find(MAIN_WINDOW_ID).bounds())
    });
    assert_eq!(left.left(), window.left());
    assert!(left.right() <= editor.left(), "{left:?} {editor:?}");
    assert!(editor.right() <= right.left(), "{editor:?} {right:?}");
    assert_eq!(right.right(), window.right());
    assert!(editor.bottom() <= bottom.top(), "{editor:?} {bottom:?}");
    assert_eq!(bottom.bottom(), window.bottom());
    assert!(left.right() <= bottom.left() && bottom.right() <= right.left());
    for panel in [left, right, bottom, editor] {
        assert!(panel.size.width > px(100.), "{panel:?}");
        assert!(panel.size.height > px(100.), "{panel:?}");
    }
}

/// QA-4: the title is a text of the plugin.
#[gpui_kit::test]
fn ui2_a_panel_has_the_title_of_the_contribution(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], |_| {}, cx);
    let panel = shell.panel(TREE, cx).expect("it is shown");
    assert_eq!(panel.label(), Some("Sample Tree"));
}

#[gpui_kit::test]
fn ui2_a_panel_appears_and_disappears_with_its_contribution(cx: &mut TestAppContext) {
    let shell = open_with_file("contributions", cx);
    let editor = |shell: &Shell, cx: &mut TestAppContext| {
        shell.update(cx, |window, _| window.find(EDITOR_TAB_ID).bounds())
    };
    let around = editor(&shell, cx);
    shell.registry.withdraw_all("sample").unwrap();
    shell.settle(cx);
    for id in [TREE, LIST, TEXT] {
        assert!(shell.panel(id, cx).is_none(), "{id}");
    }
    let alone = editor(&shell, cx);
    assert!(alone.left() < around.left() && alone.right() > around.right());
    assert!(alone.bottom() > around.bottom(), "the place is given back");

    let contribution = shell.registry.contribute("sample", list()).unwrap();
    shell.settle(cx);
    assert!(shell.panel(LIST, cx).is_some());
    assert!(shell.panel(TREE, cx).is_none());
    assert_eq!(editor(&shell, cx).right(), around.right(), "the same place");
    shell.registry.withdraw(contribution).unwrap();
    shell.settle(cx);
    assert!(shell.panel(LIST, cx).is_none());
}

/// AR-1: nothing of a plugin stays.
#[gpui_kit::test]
fn ar1_the_panels_of_a_plugin_disappear_with_it(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into(), text().into()], |_| {}, cx);
    shell.focus(TREE, cx);
    shell.registry.unregister("sample").unwrap();
    shell.settle(cx);
    assert!(shell.panel(TREE, cx).is_none() && shell.panel(TEXT, cx).is_none());
    let error = shell.service.toggle(TREE.into()).unwrap_err();
    assert_eq!(error.code, "tool-windows.unknown");

    // Another plugin takes the place; the window is alive.
    let plugin = sample::plugin(shell.sample.clone(), vec![tree().into()]);
    shell
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .unwrap();
    shell.settle(cx);
    assert!(shell.panel(TREE, cx).is_some());
}

#[gpui_kit::test]
fn ui2_a_panel_that_is_replaced_is_a_new_one(cx: &mut TestAppContext) {
    let prepare = |sample: &sample::Sample| sample.set(TREE, TOP, Answer::content(&["a"]));
    let shell = harness::open(vec![tree().into()], prepare, cx);
    assert_eq!(shell.rows(TREE, cx), ["a"]);

    shell.registry.withdraw_all("sample").unwrap();
    let there = tool_window(TREE, Location::Right, ContentKind::List);
    shell.registry.contribute("sample", there).unwrap();
    shell.settle(cx);
    let panel = shell.panel(TREE, cx).expect("it is shown");
    assert!(panel.bounds().left() > px(700.), "on the right");
    assert_eq!(shell.sample.take_log(), ["tree", "list"]);
}

#[gpui_kit::test]
fn ui2_a_new_panel_does_not_cover_the_one_in_front(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], |_| {}, cx);
    let list = tool_window(LIST, Location::Left, ContentKind::List);
    shell.registry.contribute("sample", list).unwrap();
    shell.settle(cx);
    assert!(shell.panel(TREE, cx).is_some());
    assert!(shell.panel(LIST, cx).is_none(), "behind the other one");
    assert_eq!(shell.sample.take_log(), ["tree"], "and it is not asked");

    shell.toggle(LIST, cx);
    assert!(shell.panel(LIST, cx).is_some() && shell.panel(TREE, cx).is_none());
    assert!(shell.is_focused(LIST, cx));
    assert_eq!(shell.sample.take_log(), ["list"]);
}

#[gpui_kit::test]
fn ui2_toggle_focuses_a_shown_window_and_hides_a_focused_one(cx: &mut TestAppContext) {
    let shell = open_with_file("toggle", cx);
    for id in [TREE, LIST, TEXT] {
        assert!(!shell.is_focused(id, cx), "the editor has the focus");
        shell.toggle(id, cx);
        assert!(
            shell.panel(id, cx).is_some() && shell.is_focused(id, cx),
            "{id}"
        );
        shell.toggle(id, cx);
        assert!(shell.panel(id, cx).is_none(), "{id}");
        let tab = shell.tab("a.ts", cx).expect("it is open");
        let is_editor_focused = shell.update(cx, |window, cx| {
            let editor = tab.read(cx).editor().read(cx);
            gpui_kit::Focusable::focus_handle(editor, cx).is_focused(window)
        });
        assert!(is_editor_focused, "the focus goes back to the editor");
        shell.toggle(id, cx);
        assert!(
            shell.panel(id, cx).is_some() && shell.is_focused(id, cx),
            "{id}"
        );
        shell.toggle(id, cx);
    }
}

#[gpui_kit::test]
fn ui2_repeated_toggles_are_all_done_in_their_order(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into(), list().into()], |_| {}, cx);
    shell.service.toggle(TREE.into()).unwrap(); // focus
    shell.service.toggle(TREE.into()).unwrap(); // hide
    shell.service.toggle(LIST.into()).unwrap(); // focus
    shell.settle(cx);
    assert!(shell.panel(TREE, cx).is_none());
    assert!(shell.is_focused(LIST, cx));
    shell.service.toggle(TREE.into()).unwrap(); // show
    shell.service.toggle(TREE.into()).unwrap(); // hide
    shell.service.toggle(TREE.into()).unwrap(); // show
    shell.settle(cx);
    assert!(shell.panel(TREE, cx).is_some() && shell.is_focused(TREE, cx));
}

/// Whatever put the focus there: the user does not see the window, so toggle shows it.
#[gpui_kit::test]
fn ui2_toggle_shows_a_hidden_window_that_has_the_focus(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], |_| {}, cx);
    shell.focus(TREE, cx);
    shell.toggle(TREE, cx);
    assert!(shell.panel(TREE, cx).is_none());
    shell.focus(TREE, cx);
    shell.toggle(TREE, cx);
    assert!(shell.panel(TREE, cx).is_some() && shell.is_focused(TREE, cx));
}

/// Without an editor the focus goes to the window itself, so key bindings still work.
#[gpui_kit::test]
fn ui2_the_window_has_the_focus_when_nothing_else_has(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], |_| {}, cx);
    let presses = count_presses::<InMainWindow>(cx);
    let pressed = |shell: &Shell, cx: &mut TestAppContext| {
        shell.press(&["f9"], cx);
        presses.take()
    };
    cx.update(|cx| cx.bind_keys([KeyBinding::new("f9", InMainWindow, Some("MainWindow"))]));
    assert_eq!(pressed(&shell, cx), 1, "at the start");
    shell.toggle(TREE, cx);
    assert_eq!(pressed(&shell, cx), 1, "in a tool window");
    shell.toggle(TREE, cx);
    assert_eq!(pressed(&shell, cx), 1, "after it is hidden");
    shell.toggle(TREE, cx);
    shell.registry.unregister("sample").unwrap();
    shell.settle(cx);
    assert_eq!(pressed(&shell, cx), 1, "after it is gone");
}

fn count_presses<A: gpui_kit::Action>(cx: &mut TestAppContext) -> Rc<Cell<usize>> {
    let presses = Rc::new(Cell::new(0));
    let counted = presses.clone();
    cx.update(|cx: &mut App| {
        cx.on_action(move |_: &A, _| counted.set(counted.get() + 1));
    });
    presses
}

#[gpui_kit::test]
fn ui2_conditions_of_key_bindings_see_where_the_focus_is(cx: &mut TestAppContext) {
    let shell = open_with_file("contexts", cx);
    let main_window = count_presses::<InMainWindow>(cx);
    let any = count_presses::<InAnyToolWindow>(cx);
    let in_tree = count_presses::<InTree>(cx);
    let editor = count_presses::<InEditor>(cx);
    let only_tree = "ToolWindow && tool_window == sample_tree && content == tree";
    cx.update(|cx| {
        cx.bind_keys([
            KeyBinding::new("f6", InMainWindow, Some("MainWindow")),
            KeyBinding::new("f7", InAnyToolWindow, Some("ToolWindow")),
            KeyBinding::new("f8", InTree, Some(only_tree)),
            KeyBinding::new("f9", InEditor, Some("Editor")),
        ]);
    });
    let pressed = |shell: &Shell, cx: &mut TestAppContext| {
        shell.press(&["f6", "f7", "f8", "f9"], cx);
        [&main_window, &any, &in_tree, &editor].map(|presses| presses.take())
    };
    assert_eq!(pressed(&shell, cx), [1, 0, 0, 1], "in the editor");
    shell.focus(TREE, cx);
    assert_eq!(pressed(&shell, cx), [1, 1, 1, 0], "in the tree");
    shell.focus(TEXT, cx);
    assert_eq!(pressed(&shell, cx), [1, 1, 0, 0], "in another tool window");
}

#[gpui_kit::test]
fn ui2_a_dock_closed_with_the_mouse_gives_the_focus_back(cx: &mut TestAppContext) {
    let shell = open_with_file("mouse", cx);
    shell.focus(TREE, cx);
    shell.update(cx, |window, cx| window.click("toggle-dock:Left", cx));
    shell.settle(cx);
    assert!(shell.panel(TREE, cx).is_none());
    assert!(!shell.is_focused(TREE, cx), "the focus is in what is shown");
    shell.toggle(TREE, cx);
    assert!(shell.panel(TREE, cx).is_some() && shell.is_focused(TREE, cx));
}

/// Rearranging panels comes later; what cannot be put back must not be moved.
#[gpui_kit::test]
fn ui2_panels_are_not_dragged(cx: &mut TestAppContext) {
    let shell = open_with_file("drag", cx);
    // The only panel of a dock is never dragged, so there are two.
    let second = tool_window("sample.second", Location::Left, ContentKind::Text);
    let second = ToolWindow {
        title_key: "tool_windows.text".into(),
        ..second
    };
    shell.registry.contribute("sample", second).unwrap();
    shell.settle(cx);
    let panel = shell.panel(TREE, cx).unwrap().bounds();
    let editor = shell.update(cx, |window, _| window.find(EDITOR_TAB_ID).bounds());
    let tab = point(panel.left() + px(20.), panel.top() - px(16.));
    shell.update(cx, |window, cx| window.drag(tab, editor.center(), cx));
    shell.settle(cx);
    assert_eq!(shell.panel(TREE, cx).expect("still shown").bounds(), panel);
    assert_eq!(cx.update(|cx| shell.main_window.read(cx).tab_count(cx)), 1);
}

#[gpui_kit::test]
fn ui2_a_panel_that_fills_the_window_gives_it_back(cx: &mut TestAppContext) {
    let shell = open_with_file("zoom", cx);
    let zoom = |shell: &Shell, cx: &mut TestAppContext| {
        let size = shell.panel(TREE, cx).unwrap().bounds().size;
        shell.focus(TREE, cx);
        shell.update(cx, |window, cx| {
            window.dispatch_action(Box::new(ToggleZoom), cx)
        });
        shell.settle(cx);
        let zoomed = shell.panel(TREE, cx).unwrap().bounds().size;
        assert!(zoomed.width > size.width, "it fills the window");
    };
    std::fs::write(shell.project.join("b.ts"), "let b;").unwrap();
    for file in ["a.ts", "b.ts"] {
        zoom(&shell, cx);
        shell.run("editor.open-file", "path", file, cx).unwrap();
        let editor = shell.update(cx, |window, _| window.find(EDITOR_TAB_ID));
        assert!(editor.visible() && editor.label() == Some(file));
    }

    zoom(&shell, cx);
    shell.toggle(LIST, cx);
    assert!(shell.panel(LIST, cx).is_some() && shell.is_focused(LIST, cx));

    zoom(&shell, cx);
    shell.toggle(TREE, cx);
    assert!(shell.panel(TREE, cx).is_none());
    assert!(shell.update(cx, |window, _| window.find(EDITOR_TAB_ID).visible()));
}

#[gpui_kit::test]
fn pl9_a_hidden_window_is_not_asked(cx: &mut TestAppContext) {
    let prepare = |sample: &sample::Sample| {
        sample.set(TREE, TOP, Answer::content(&["a"]));
        sample.set(TEXT, TOP, Answer::content(&["line"]));
    };
    let shell = harness::open(vec![tree().into(), text().into()], prepare, cx);
    let log = shell.sample.take_log();
    assert_eq!(log.len(), 2, "{log:?}");

    for id in [TREE, TEXT] {
        shell.focus(id, cx);
        shell.toggle(id, cx);
        shell.sample.set(id, TOP, Answer::content(&["b"]));
        shell.refresh(id, cx);
        shell.refresh(id, cx);
    }
    assert!(shell.sample.take_log().is_empty(), "nobody sees it");
    shell.toggle(TREE, cx);
    shell.toggle(TEXT, cx);
    assert_eq!(
        shell.sample.take_log(),
        ["tree", "text"],
        "once, when shown"
    );
    assert_eq!(shell.rows(TREE, cx), ["b"]);
    assert_eq!(shell.rows(TEXT, cx), ["b"]);

    // What did not change is not asked for again.
    for id in [TREE, TREE, TEXT, TEXT] {
        shell.toggle(id, cx);
    }
    shell.toggle(TREE, cx);
    shell.toggle(TREE, cx);
    assert!(shell.sample.take_log().is_empty());
}

#[gpui_kit::test]
fn pl9_repeated_refreshes_are_joined(cx: &mut TestAppContext) {
    let contributions = vec![tree().into(), list().into(), text().into()];
    let shell = harness::open(contributions, |_| {}, cx);
    shell.sample.take_log();
    for _ in 0..100 {
        for id in [TREE, LIST, TEXT] {
            shell.service.refresh(id.into(), None).unwrap();
        }
        shell
            .service
            .refresh(TREE.into(), Some("a/".into()))
            .unwrap();
    }
    shell.settle(cx);
    let mut log = shell.sample.take_log();
    log.sort();
    assert_eq!(log, ["list", "text", "tree"]);

    // One while the plugin is busy with the previous one, however many come.
    shell.sample.set(TEXT, TOP, Answer::Hang);
    for _ in 0..10 {
        shell.refresh(TEXT, cx);
    }
    assert_eq!(shell.sample.take_log(), ["text"]);
    shell.sample.set(TEXT, TOP, Answer::content(&["new"]));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(5));
    shell.settle(cx);
    assert_eq!(shell.sample.take_log(), ["text"], "what came meanwhile");
    assert_eq!(shell.rows(TEXT, cx), ["new"]);
}

/// AG-6: the error says what to do.
#[gpui_kit::test]
fn ag6_the_service_rejects_what_it_cannot_do(cx: &mut TestAppContext) {
    let shell = harness::open(vec![list().into()], |_| {}, cx);
    let unknown = || "sample.unknown".to_owned();
    let error = shell.service.toggle(unknown()).unwrap_err();
    assert_eq!(error.code, "tool-windows.unknown");
    assert_eq!(error.place, "tool window sample.unknown");
    let error = shell.service.refresh(unknown(), None).unwrap_err();
    assert_eq!(error.code, "tool-windows.unknown");
    let error = shell
        .service
        .refresh(LIST.into(), Some("a".into()))
        .unwrap_err();
    assert_eq!(error.code, "tool-windows.wrong-content");
    assert_eq!(error.place, "plugin sample, tool window sample.list");
}

#[gpui_kit::test]
fn rel1_a_request_about_a_window_that_is_gone_is_ignored(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], |_| {}, cx);
    shell.service.toggle(TREE.into()).unwrap();
    shell.service.refresh(TREE.into(), None).unwrap();
    shell.registry.unregister("sample").unwrap();
    shell.settle(cx);
    assert!(shell.panel(TREE, cx).is_none());
    assert!(shell.update(cx, |window, _| window.find(MAIN_WINDOW_ID).visible()));
}

/// The service outlives the window: it belongs to the plugins.
#[gpui_kit::test]
fn rel1_the_service_works_without_a_window(cx: &mut TestAppContext) {
    let shell = harness::open(vec![tree().into()], |_| {}, cx);
    shell.update(cx, |window, _| window.remove_window());
    cx.run_until_parked();
    shell.service.toggle(TREE.into()).unwrap();
    shell.service.refresh(TREE.into(), None).unwrap();
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    let error = shell.calls.run_command(
        "editor.open-file",
        vec![webcyclone_core::api::commands::Argument::new(
            "path", "a.ts",
        )],
    );
    let error = harness::result(error.unwrap(), cx).unwrap_err();
    assert_eq!(error.code, "editor.no-window");
}
