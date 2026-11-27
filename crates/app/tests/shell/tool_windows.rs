//! The extension point "tool windows" and the service `tool-windows` (UI-2).

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    Pixels, Point, Role, TestAppContext,
    component::dock::ToggleZoom,
    point, px,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use webcyclone_core::{
    TrustLevel,
    api::tool_windows::{ContentKind, Location, ToolWindow},
};
use webcyclone_editor::EDITOR_TAB_ID;
use webcyclone_ui::{
    MAIN_WINDOW_ID,
    status_bar::STATUS_BAR_ID,
    stripes::{LEFT_STRIPE_ID, RIGHT_STRIPE_ID, tool_window_button_id},
};

use crate::{
    harness::{self, Shell},
    sample::{self, Answer, LIST, TEXT, TOP, TREE, list, text, toggled, tool_window, tree},
};

pub fn open_with_file(test: &str, cx: &mut TestAppContext) -> Shell {
    let contributions = vec![tree().into(), list().into(), text().into()];
    let shell = harness::open_project(test, contributions, |_| {}, cx);
    std::fs::write(shell.project.join("a.ts"), "let a;\n").unwrap();
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    shell
}

/// The columns of buttons are at the edges of the window, the status bar at its bottom, the places of the
/// tool windows between them and the editors.
#[gpui_kit::test]
fn ui2_tool_windows_are_placed_around_the_editor(cx: &mut TestAppContext) {
    let shell = open_with_file("placement", cx);
    let left = shell.panel(TREE, cx).expect("on the left").bounds();
    let right = shell.panel(LIST, cx).expect("on the right").bounds();
    let bottom = shell.panel(TEXT, cx).expect("at the bottom").bounds();
    let (editor, window, [left_stripe, right_stripe, status_bar]) =
        shell.update(cx, |window, _| {
            let editor = window.find(EDITOR_TAB_ID).bounds();
            let edges = [LEFT_STRIPE_ID, RIGHT_STRIPE_ID, STATUS_BAR_ID];
            let edges = edges.map(|id| window.find(id).bounds());
            (editor, window.find(MAIN_WINDOW_ID).bounds(), edges)
        });
    assert_eq!(left_stripe.left(), window.left());
    assert_eq!(left.left(), left_stripe.right());
    assert!(left.right() <= editor.left(), "{left:?} {editor:?}");
    assert!(editor.right() <= right.left(), "{editor:?} {right:?}");
    assert_eq!(right.right(), right_stripe.left());
    assert_eq!(right_stripe.right(), window.right());
    assert!(editor.bottom() <= bottom.top(), "{editor:?} {bottom:?}");
    assert_eq!(bottom.bottom(), status_bar.top());
    assert_eq!(status_bar.bottom(), window.bottom());
    assert!(left_stripe.bottom() <= status_bar.top() && right_stripe.bottom() <= status_bar.top());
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

    sample::contribute_toggle(&shell.registry);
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
    sample::contribute_toggle(&shell.registry);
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

/// Find Usages shows its window again and again: it must not hide it.
#[gpui_kit::test]
fn pl9_a_plugin_shows_its_window_with_the_focus_or_without(cx: &mut TestAppContext) {
    let shell = open_with_file("show", cx);
    let show = |focus, cx: &mut TestAppContext| {
        shell.service.show(TREE.into(), focus).unwrap();
        shell.settle(cx);
    };
    let editor = |cx: &mut TestAppContext| !shell.is_focused(TREE, cx);
    show(false, cx);
    assert!(shell.panel(TREE, cx).is_some() && editor(cx));
    shell.toggle(TREE, cx);
    shell.toggle(TREE, cx);
    assert!(shell.panel(TREE, cx).is_none(), "hidden");
    show(false, cx);
    assert!(shell.panel(TREE, cx).is_some(), "shown");
    assert!(editor(cx), "the user goes on typing");
    for _ in 0..2 {
        show(true, cx);
        assert!(shell.panel(TREE, cx).is_some());
        assert!(shell.is_focused(TREE, cx));
    }
    show(false, cx);
    assert!(shell.is_focused(TREE, cx), "the focus is not taken away");
    let error = shell
        .service
        .show("sample.absent".into(), true)
        .unwrap_err();
    assert_eq!(error.code, "tool-windows.unknown");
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

/// The button of a window runs its command: it shows the window with the focus, and hides it when it has
/// the focus. The focus goes back to the editor.
#[gpui_kit::test]
fn ui2_a_place_hidden_with_the_mouse_gives_the_focus_back(cx: &mut TestAppContext) {
    let contributions = [tree(), list(), text()].map(|window| toggled(window).into());
    let shell = harness::open_project("mouse", contributions.into(), |_| {}, cx);
    std::fs::write(shell.project.join("a.ts"), "let a;\n").unwrap();
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    for id in [TREE, LIST, TEXT] {
        let button = tool_window_button_id(id);
        shell.focus(id, cx);
        shell.update(cx, |window, cx| window.click(button.clone(), cx));
        shell.settle(cx);
        assert!(shell.panel(id, cx).is_none(), "{id}");
        assert!(
            !shell.is_focused(id, cx),
            "{id}: the focus is in what is shown"
        );
        assert!(is_editor_focused(&shell, "a.ts", cx), "{id}");
        shell.update(cx, |window, cx| window.click(button.clone(), cx));
        shell.settle(cx);
        assert!(
            shell.panel(id, cx).is_some() && shell.is_focused(id, cx),
            "{id}"
        );
        // Without the focus in it the button gives it the focus, as the command does.
        shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
        shell.update(cx, |window, cx| window.click(button.clone(), cx));
        shell.settle(cx);
        assert!(
            shell.panel(id, cx).is_some() && shell.is_focused(id, cx),
            "{id}"
        );
    }
    let name = |id: &str| format!("sample.toggle-{}", id.trim_start_matches("sample."));
    let expected: Vec<_> = [TREE, LIST, TEXT]
        .iter()
        .flat_map(|id| [name(id), name(id), name(id)])
        .collect();
    assert_eq!(shell.sample.take_commands(), expected);
}

fn is_editor_focused(shell: &Shell, path: &str, cx: &mut TestAppContext) -> bool {
    let tab = shell.tab(path, cx).expect("it is open");
    shell.update(cx, |window, cx| {
        let editor = tab.read(cx).editor().read(cx);
        gpui_kit::Focusable::focus_handle(editor, cx).is_focused(window)
    })
}

/// The edge of a place is dragged until it closes. The tabs of the bottom stay, and with them the focus
/// would.
#[gpui_kit::test]
fn ui2_a_place_closed_by_its_edge_gives_the_focus_back(cx: &mut TestAppContext) {
    let shell = open_with_file("edge", cx);
    shell.focus(TEXT, cx);
    let panel = shell.panel(TEXT, cx).unwrap().bounds();
    // Above the panel there are the tabs.
    let edge = point(panel.center().x, panel.top() - px(31.));
    let end = point(edge.x, panel.bottom() - px(2.));
    shell.update(cx, |window, cx| window.drag(edge, end, cx));
    shell.settle(cx);
    assert!(shell.panel(TEXT, cx).is_none());
    assert!(!shell.is_focused(TEXT, cx));
}

/// The tabs in the order they are on the screen.
fn tabs(shell: &Shell, cx: &mut TestAppContext) -> Vec<ElementSnapshot> {
    let mut tabs = shell.update(cx, |window, _| window.find_all_by_role(Role::Tab));
    tabs.retain(ElementSnapshot::visible);
    tabs.sort_by(|a, b| f32::from(a.bounds().left()).total_cmp(&b.bounds().left().into()));
    tabs
}

fn click(shell: &Shell, at: Point<Pixels>, cx: &mut TestAppContext) {
    shell.update(cx, |window, cx| window.click_at(MAIN_WINDOW_ID, at, cx));
    shell.settle(cx);
}

#[gpui_kit::test]
fn ui3_a_click_on_a_tab_brings_it_to_the_front(cx: &mut TestAppContext) {
    let shell = harness::open_project("tab-clicks", Vec::new(), |_| {}, cx);
    let files = ["a.ts", "b.ts", "c.ts"];
    for file in files {
        std::fs::write(shell.project.join(file), "let a;\n").unwrap();
        shell.run("editor.open-file", "path", file, cx).unwrap();
    }
    let places = tabs(&shell, cx);
    assert_eq!(places.len(), files.len());
    for index in [0, 2, 1] {
        click(&shell, places[index].bounds().center(), cx);
        let editor = shell.update(cx, |window, _| window.find(EDITOR_TAB_ID));
        assert_eq!(editor.label(), Some(files[index]));
        let selected = tabs(&shell, cx).into_iter();
        let selected: Vec<_> = selected.map(|tab| tab.selected()).collect();
        let expected = (0..files.len()).map(|tab| Some(tab == index));
        assert_eq!(selected, expected.collect::<Vec<_>>());
    }
}

/// A place shows one window at a time, the titles of the others are tabs above it; the button of one that
/// is not in front brings it there, also when the place is hidden.
#[gpui_kit::test]
fn ui2_a_click_on_a_tab_of_the_hidden_bottom_shows_it(cx: &mut TestAppContext) {
    let second = tool_window("sample.second", Location::Bottom, ContentKind::Text);
    let second = ToolWindow {
        title_key: "tool_windows.text".into(),
        ..toggled(second)
    };
    let contributions = vec![toggled(text()).into(), second.into()];
    let shell = harness::open(contributions, |_| {}, cx);
    assert!(shell.panel(TEXT, cx).is_some());
    let strip = tabs(&shell, cx);
    assert_eq!(strip.len(), 2, "both titles are above the place");
    click(&shell, strip[1].bounds().center(), cx);
    assert!(shell.panel("sample.second", cx).is_some());
    assert!(shell.panel(TEXT, cx).is_none());

    shell.focus("sample.second", cx);
    let button = tool_window_button_id("sample.second");
    shell.update(cx, |window, cx| window.click(button.clone(), cx));
    shell.settle(cx);
    assert!(shell.panel("sample.second", cx).is_none(), "hidden");
    assert!(tabs(&shell, cx).is_empty(), "a hidden place takes no room");
    shell.update(cx, |window, cx| {
        window.click(tool_window_button_id(TEXT), cx)
    });
    shell.settle(cx);
    assert!(shell.panel(TEXT, cx).is_some() && shell.is_focused(TEXT, cx));
    assert!(shell.panel("sample.second", cx).is_none());
}

#[gpui_kit::test]
fn ui3_the_tab_in_front_is_scrolled_into_view(cx: &mut TestAppContext) {
    let shell = harness::open_project("many-tabs", Vec::new(), |_| {}, cx);
    for number in 0..30 {
        let file = format!("a-file-with-a-long-name-{number:02}.ts");
        std::fs::write(shell.project.join(&file), "let a;\n").unwrap();
        shell.run("editor.open-file", "path", &file, cx).unwrap();
    }
    let in_front = |shell: &Shell, cx: &mut TestAppContext| {
        // The bar scrolls after it was measured.
        shell.settle(cx);
        let window = shell.update(cx, |window, _| window.find(MAIN_WINDOW_ID).bounds());
        let tabs = tabs(shell, cx).into_iter();
        let mut selected = tabs.filter(|tab| tab.selected() == Some(true));
        let tab = selected.next().expect("it is in view").bounds();
        assert!(selected.next().is_none());
        // The line at the left of the first tab is cut off.
        assert!(tab.left() >= window.left() - px(1.) && tab.right() <= window.right());
    };
    in_front(&shell, cx);
    let first = "a-file-with-a-long-name-00.ts";
    shell.run("editor.open-file", "path", first, cx).unwrap();
    in_front(&shell, cx);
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

/// UI-4: gpui-kit has an action for it that the registry does not have.
#[gpui_kit::test]
fn ui4_a_panel_does_not_fill_the_window(cx: &mut TestAppContext) {
    let shell = open_with_file("zoom", cx);
    let sizes = |shell: &Shell, cx: &mut TestAppContext| {
        let panels = [TREE, LIST, TEXT].map(|id| shell.panel(id, cx).unwrap().bounds());
        let editor = shell.update(cx, |window, _| window.find(EDITOR_TAB_ID).bounds());
        (panels, editor)
    };
    let before = sizes(&shell, cx);
    for id in [TREE, LIST, TEXT] {
        shell.focus(id, cx);
        shell.update(cx, |window, cx| {
            window.dispatch_action(Box::new(ToggleZoom), cx)
        });
        shell.settle(cx);
        assert_eq!(sizes(&shell, cx), before, "{id}");
    }
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    shell.update(cx, |window, cx| {
        window.dispatch_action(Box::new(ToggleZoom), cx)
    });
    shell.settle(cx);
    assert_eq!(sizes(&shell, cx), before, "the editor");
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

/// `tool-windows.select` (PL-9, NAV-3, UI-2): the plugin selects a row far down a list, which is scrolled
/// into sight; the focus stays where it is, and the plugin is not told what it did itself. A window of text
/// and an unknown one are refused.
#[gpui_kit::test]
fn pl9_a_plugin_selects_a_row_and_it_is_in_sight(cx: &mut TestAppContext) {
    let many: Vec<String> = (0..300).map(|number| format!("row{number}")).collect();
    let prepare = move |sample: &sample::Sample| {
        sample.set(LIST, TOP, Answer::Content(many.clone()));
    };
    let shell = harness::open(vec![list().into(), text().into()], prepare, cx);
    shell.focus(LIST, cx);
    shell.sample.take_log();
    assert!(
        !shell.rows(LIST, cx).contains(&"row250".to_owned()),
        "out of sight"
    );
    shell.focus(TEXT, cx);
    shell.service.select(LIST.into(), "row250".into()).unwrap();
    shell.settle(cx);
    assert!(shell.is_focused(TEXT, cx), "the focus stays");
    shell.toggle(LIST, cx);
    shell.settle(cx);
    let row = shell.row(LIST, "row250", cx);
    assert_eq!(row.selected(), Some(true));
    assert!(row.visible(), "in sight");
    assert_eq!(shell.sample.take_log(), [""; 0], "the plugin is not told");

    let error = shell.service.select(TEXT.into(), "a".into()).unwrap_err();
    assert_eq!(error.code, "tool-windows.wrong-content");
    let error = shell
        .service
        .select("sample.unknown".into(), "a".into())
        .unwrap_err();
    assert_eq!(error.code, "tool-windows.unknown");
}
