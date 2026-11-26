//! UI-2: the buttons of the tool windows at the edges of the window, windows that are not open at the
//! start, the sizes of the places by the mouse and by the keys, the focus back to the editor.

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    TestAppContext, point, px,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::{
    Keys,
    api::{
        icons::{ActionIcon, Icon},
        tool_windows::{ContentKind, Location, ToolWindow, TreeNode},
    },
};
use webcyclone_ui::{
    DETAIL_ID, FOCUS_EDITOR, RESIZE_STEP, SHRINK_TOOL_WINDOW, STRETCH_TOOL_WINDOW,
    stripes::{LEFT_STRIPE_ID, RIGHT_STRIPE_ID, tool_window_button_id, tooltip_text},
    tool_window_element_id,
};

use crate::{
    harness::{self, Shell},
    sample::{Answer, LIST, TEXT, TOP, TREE, list, text, toggled, tool_window, tree},
};

fn three_sides() -> Vec<webcyclone_core::api::manifest::Contribution> {
    let tree = ToolWindow {
        icon: Some(Icon::Action(ActionIcon::Project)),
        ..toggled(tree())
    };
    vec![tree.into(), toggled(list()).into(), toggled(text()).into()]
}

fn open(test: &str, cx: &mut TestAppContext) -> Shell {
    let shell = harness::open_project(test, three_sides(), |_| {}, cx);
    std::fs::write(shell.project.join("a.ts"), "let a;\n").unwrap();
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    shell
}

impl Shell {
    fn button(&self, id: &str, cx: &mut TestAppContext) -> ElementSnapshot {
        self.update(cx, |window, _| window.find(tool_window_button_id(id)))
    }

    fn width(&self, id: &str, cx: &mut TestAppContext) -> gpui_kit::Pixels {
        self.panel(id, cx).expect("shown").bounds().size.width
    }
}

/// The left column has the windows of the left side at the top and the ones of the bottom below; the
/// right column the ones of the right side. A button names its window.
#[gpui_kit::test]
fn ui2_every_tool_window_has_a_button_at_its_edge(cx: &mut TestAppContext) {
    let shell = open("buttons", cx);
    let (left, right) = shell.update(cx, |window, _| {
        (
            window.find(LEFT_STRIPE_ID).bounds(),
            window.find(RIGHT_STRIPE_ID).bounds(),
        )
    });
    let [tree, list, text] = [TREE, LIST, TEXT].map(|id| shell.button(id, cx));
    assert!(left.contains(&tree.bounds().center()) && left.contains(&text.bounds().center()));
    assert!(right.contains(&list.bounds().center()));
    assert!(
        tree.bounds().bottom() < text.bounds().top(),
        "the bottom ones below"
    );
    assert!(
        text.bounds().bottom() > left.center().y,
        "at the bottom of the column"
    );
    assert_eq!(tree.label(), Some("Sample Tree"));
    assert_eq!(list.label(), Some("Sample List"));
    for button in [&tree, &list, &text] {
        assert_eq!(button.checked(), Some(true), "the windows are shown");
    }

    // A window that is gone takes its button along; a side without windows has no column.
    shell.registry.withdraw_all("sample").unwrap();
    shell.settle(cx);
    let right = shell.update(cx, |window, _| window.try_find(RIGHT_STRIPE_ID));
    assert!(right.is_none());
    let buttons = shell.update(cx, |window, _| window.try_find(tool_window_button_id(TREE)));
    assert!(buttons.is_none());
}

/// The button does what the command of its window does, and says whether the window is shown.
#[gpui_kit::test]
fn ui2_a_button_runs_the_command_of_its_window(cx: &mut TestAppContext) {
    let shell = open("button-command", cx);
    for (id, command) in [
        (TREE, "sample.toggle-tree"),
        (LIST, "sample.toggle-list"),
        (TEXT, "sample.toggle-text"),
    ] {
        shell.update(cx, |window, cx| window.click(tool_window_button_id(id), cx));
        shell.settle(cx);
        assert!(shell.is_focused(id, cx), "{id}: shown with the focus");
        shell.update(cx, |window, cx| window.click(tool_window_button_id(id), cx));
        shell.settle(cx);
        assert!(shell.panel(id, cx).is_none(), "{id}: hidden");
        assert_eq!(shell.button(id, cx).checked(), Some(false), "{id}");
        assert_eq!(shell.sample.take_commands(), [command, command]);
        // The same command from elsewhere: the button follows.
        shell.command(command, cx);
        shell.sample.take_commands();
        assert_eq!(shell.button(id, cx).checked(), Some(true), "{id}");
    }
}

/// The tooltip of a button has the title and the shortcut of the command, as the palette shows it.
#[test]
fn ui2_the_tooltip_of_a_button_has_the_title_and_the_shortcut() {
    let keys = Keys::parse("cmd-1").unwrap();
    let text = tooltip_text("Project", Some(&keys));
    assert!(text.starts_with("Project  "), "{text}");
    assert!(
        text.ends_with('1') && text.len() > "Project  1".len(),
        "{text}"
    );
    assert_eq!(tooltip_text("Project", None), "Project");
    let chord = Keys::parse("ctrl-k ctrl-p").unwrap();
    assert_eq!(
        tooltip_text("Problems", Some(&chord)).matches(' ').count(),
        3
    );
}

/// PL-9: a window that is not open at the start is behind the others and not asked, until it is shown;
/// then it is shown with the focus or without, as the plugin wants.
#[gpui_kit::test]
fn ui2_a_window_that_is_not_open_at_start_waits_to_be_shown(cx: &mut TestAppContext) {
    let usages = ToolWindow {
        open_at_start: false,
        title_key: "tool_windows.text".into(),
        ..toggled(tool_window(
            "sample.usages",
            Location::Bottom,
            ContentKind::Tree,
        ))
    };
    let tree = ToolWindow {
        open_at_start: false,
        title_key: "tool_windows.list".into(),
        ..tool_window("sample.second", Location::Left, ContentKind::Tree)
    };
    let contributions = vec![
        toggled(super::sample::tree()).into(),
        usages.into(),
        tree.into(),
    ];
    let shell = harness::open(contributions, |_| {}, cx);
    assert!(
        shell.panel("sample.usages", cx).is_none(),
        "a place of its own stays hidden"
    );
    assert!(
        shell.panel("sample.second", cx).is_none(),
        "behind the one in front"
    );
    assert!(shell.panel(TREE, cx).is_some());
    assert_eq!(
        shell.sample.take_log(),
        ["tree"],
        "only the one in sight is asked"
    );
    assert_eq!(shell.button("sample.usages", cx).checked(), Some(false));

    shell.service.show("sample.usages".into(), false).unwrap();
    shell.settle(cx);
    assert!(shell.panel("sample.usages", cx).is_some());
    assert!(!shell.is_focused("sample.usages", cx), "without the focus");
    assert_eq!(shell.sample.take_log(), ["tree"]);
    shell.service.show("sample.second".into(), true).unwrap();
    shell.settle(cx);
    assert!(shell.panel("sample.second", cx).is_some() && shell.is_focused("sample.second", cx));
    assert!(
        shell.panel(TREE, cx).is_none(),
        "one window of a place at a time"
    );
}

/// UI-2: Escape in a tool window gives the focus back to the editor; in the palette it closes the palette.
#[gpui_kit::test]
fn ui2_escape_in_a_tool_window_gives_the_focus_to_the_editor(cx: &mut TestAppContext) {
    let shell = open("escape", cx);
    for id in [TREE, LIST, TEXT] {
        shell.focus(id, cx);
        shell.press(&["escape"], cx);
        assert!(!shell.is_focused(id, cx), "{id}");
        let tab = shell.tab("a.ts", cx).unwrap();
        let editor = shell.update(cx, |window, cx| {
            let editor = tab.read(cx).editor().read(cx);
            gpui_kit::Focusable::focus_handle(editor, cx).is_focused(window)
        });
        assert!(editor, "{id}");
        assert!(shell.panel(id, cx).is_some(), "{id}: the window stays");
    }
    // Without a tab the window itself has it.
    shell.focus(TREE, cx);
    shell.command(FOCUS_EDITOR, cx);
    assert!(!shell.is_focused(TREE, cx));
}

/// UI-2: the keys make the place of the window with the focus bigger and smaller; not smaller than the
/// least size of the dock, not so big that the editors have no room.
#[gpui_kit::test]
fn ui2_the_keys_make_a_place_bigger_and_smaller(cx: &mut TestAppContext) {
    let shell = open("keys-resize", cx);
    for id in [TREE, LIST] {
        shell.focus(id, cx);
        let before = shell.width(id, cx);
        shell.command(STRETCH_TOOL_WINDOW, cx);
        assert_eq!(shell.width(id, cx), before + RESIZE_STEP, "{id}");
        shell.command(SHRINK_TOOL_WINDOW, cx);
        shell.command(SHRINK_TOOL_WINDOW, cx);
        assert_eq!(shell.width(id, cx), before - RESIZE_STEP, "{id}");
    }
    shell.focus(TEXT, cx);
    let height = shell.panel(TEXT, cx).unwrap().bounds().size.height;
    shell.command(STRETCH_TOOL_WINDOW, cx);
    let taller = shell.panel(TEXT, cx).unwrap().bounds().size.height;
    assert_eq!(taller, height + RESIZE_STEP);

    shell.focus(TREE, cx);
    for _ in 0..100 {
        shell.command(SHRINK_TOOL_WINDOW, cx);
    }
    let least = shell.width(TREE, cx);
    assert!(least > px(50.) && least < px(200.), "{least:?}");
    for _ in 0..100 {
        shell.command(STRETCH_TOOL_WINDOW, cx);
    }
    let editor = shell.update(cx, |window, _| {
        window.find(webcyclone_editor::EDITOR_TAB_ID).bounds()
    });
    assert!(
        editor.size.width >= px(200.),
        "the editors keep their room: {editor:?}"
    );
    // In the editor the keys change nothing.
    shell.run("editor.open-file", "path", "a.ts", cx).unwrap();
    let before = (shell.width(TREE, cx), shell.width(LIST, cx));
    shell.command(STRETCH_TOOL_WINDOW, cx);
    assert_eq!((shell.width(TREE, cx), shell.width(LIST, cx)), before);
}

/// UI-2: the edge of a place is dragged with the mouse.
#[gpui_kit::test]
fn ui2_the_edge_of_a_place_is_dragged_to_resize_it(cx: &mut TestAppContext) {
    let shell = open("mouse-resize", cx);
    let panel = shell.panel(TREE, cx).unwrap().bounds();
    let edge = shell.update(cx, |window, _| {
        window.find("resize-handle-left").bounds().center()
    });
    shell.update(cx, |window, cx| {
        window.drag(edge, edge + point(px(60.), px(0.)), cx)
    });
    shell.settle(cx);
    let wider = shell.width(TREE, cx);
    assert!(
        (wider - panel.size.width - px(60.)).abs() < px(3.),
        "{wider:?} {panel:?}"
    );
}

/// PL-9, UI-5: a node has its icon, its gray text after the label, and is expanded at once if the plugin
/// says so.
#[gpui_kit::test]
fn pl9_a_tree_node_has_its_icon_its_detail_and_starts_expanded(cx: &mut TestAppContext) {
    let nodes = vec![
        TreeNode {
            detail: Some("3 usages".into()),
            icon: Some(Icon::File("src/a.ts".into())),
            expandable: true,
            expanded: true,
            ..TreeNode::new("src/a.ts", "a.ts")
        },
        TreeNode::new("b", "b"),
    ];
    let usage = TreeNode {
        detail: Some("line 3".into()),
        ..TreeNode::new("src/a.ts:3", "let a = 1;")
    };
    let prepare = |sample: &super::sample::Sample| {
        sample.set(TREE, TOP, Answer::Nodes(nodes));
        sample.set(TREE, "src/a.ts", Answer::Nodes(vec![usage]));
    };
    let shell = harness::open(vec![tree().into()], prepare, cx);
    assert_eq!(shell.rows(TREE, cx), ["-a.ts", "let a = 1;", "b"]);
    let details = shell.update(cx, |window, _| {
        let panel = window.within(tool_window_element_id(TREE));
        let details = panel.find_all(DETAIL_ID).into_iter();
        details
            .map(|detail| detail.label().unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    });
    assert_eq!(details, ["3 usages", "line 3"]);
    // Collapsed by the user, it stays so after a refresh.
    let row = shell.row(TREE, "a.ts", cx).bounds();
    let chevron = point(row.left() + px(14.), row.center().y);
    shell.update(cx, |window, cx| {
        window.click_at(webcyclone_ui::MAIN_WINDOW_ID, chevron, cx)
    });
    shell.settle(cx);
    assert_eq!(shell.rows(TREE, cx), ["+a.ts", "b"]);
    shell.refresh(TREE, cx);
    assert_eq!(shell.rows(TREE, cx), ["+a.ts", "b"]);
}
