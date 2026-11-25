//! Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Axis, Bounds, Entity, Focusable as _, MouseButton,
    Pixels, Point, TestAppContext, Window, WindowBounds, WindowOptions,
    component::{
        Placement,
        dock::{ClosePanel, DockPlacement, ToggleZoom, panel_handle},
    },
    point, px, size,
    test::{TestEventExt as _, TestWindowExt as _},
};

use super::{EditorArea, Layout, Shell, TOOL_WINDOW_DROP, ToolWindow, tab_id};

struct Probe<'a> {
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    cx: &'a mut TestAppContext,
}

fn probe<'a>(paths: &[&str], cx: &'a mut TestAppContext) -> Probe<'a> {
    let (window, shell) = cx.update(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..WindowOptions::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(window, cx))
        })
        .unwrap()
    });
    let mut probe = Probe { window, shell, cx };
    for path in paths {
        probe.area(|area, window, cx| area.open(path, window, cx));
    }
    probe
}

impl Probe<'_> {
    fn update<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let result = self.cx.update_window(self.window, |_, window, cx| {
            let result = f(window, cx);
            window.render_frame(cx);
            result
        });
        self.cx.run_until_parked();
        result.unwrap()
    }

    fn area<R>(
        &mut self,
        f: impl FnOnce(&mut EditorArea, &mut Window, &mut gpui_kit::Context<EditorArea>) -> R,
    ) -> R {
        let shell = self.shell.clone();
        self.update(|window, cx| {
            let area = shell.read(cx).editors().clone();
            area.update(cx, |area, cx| f(area, window, cx))
        })
    }

    /// `[a b*] | [c*]`: splits side by side, `/` is one above the other, `*` is the tab in front.
    fn shape(&mut self) -> String {
        let layout = self.area(|area, _, cx| area.layout(cx));
        shape(&layout)
    }

    fn current(&mut self) -> Option<String> {
        self.area(|area, _, cx| {
            let tab = area.current_tab(cx)?;
            Some(tab.read(cx).path().to_owned())
        })
    }

    /// The tab whose editor has the focus.
    fn focused(&mut self) -> Option<String> {
        self.area(|area, window, cx| {
            area.follow_focus(window, cx);
            let tab = area.current_tab(cx)?;
            let focus = tab.read(cx).focus_handle(cx);
            let has_focus = focus.is_focused(window);
            has_focus.then(|| tab.read(cx).path().to_owned())
        })
    }

    fn bounds(&mut self, id: &str) -> Bounds<Pixels> {
        let id = gpui_kit::SharedString::from(id.to_owned());
        self.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    }

    fn tab(&mut self, path: &str) -> Bounds<Pixels> {
        self.bounds(&tab_id(path))
    }

    /// The content of a split: below the bar, from the left edge of its first tab on.
    fn content(&mut self, path: &str) -> Bounds<Pixels> {
        let shell = self.shell.clone();
        let tab = self.tab(path);
        let area = self.update(|_, cx| {
            let editors = shell.read(cx).editors().read(cx);
            editors.dock.read(cx).bounds()
        });
        let top = tab.bottom() + px(10.);
        Bounds::from_corners(point(tab.left(), top), area.bottom_right())
    }

    /// Takes a tab with the mouse and drops it.
    fn drag(&mut self, path: &str, to: Point<Pixels>) {
        let from = self.tab(path).center();
        self.take(from, to);
        self.update(|window, cx| window.pointer_up(to, MouseButton::Left, cx));
    }

    /// Presses the button and moves.
    fn take(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.update(|window, cx| window.pointer_down(from, MouseButton::Left, cx));
        // The first move starts the drag, the next ones find the place.
        for position in [from + point(px(5.), px(0.)), to, to] {
            self.update(|window, cx| window.pointer_move(position, Some(MouseButton::Left), cx));
        }
    }
}

fn shape(layout: &Layout) -> String {
    match layout {
        Layout::Tabs { paths, active } => {
            let tabs = paths.iter().enumerate().map(|(index, path)| {
                let in_front = if index == *active { "*" } else { "" };
                format!("{path}{in_front}")
            });
            format!("[{}]", tabs.collect::<Vec<_>>().join(" "))
        }
        Layout::Split { axis, children } => {
            let children = children.iter().map(|(child, _)| match child {
                Layout::Tabs { .. } => shape(child),
                Layout::Split { .. } => format!("({})", shape(child)),
            });
            let separator = match axis {
                Axis::Horizontal => " | ",
                Axis::Vertical => " / ",
            };
            children.collect::<Vec<_>>().join(separator)
        }
    }
}

#[gpui_kit::test]
fn ui_3_commands_split_the_editors_and_move_tabs_between_splits(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b", "c"], cx);
    assert_eq!(probe.shape(), "[a b c*]");
    assert_eq!(probe.focused().as_deref(), Some("c"));

    assert!(probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx)));
    assert_eq!(probe.shape(), "[a b*] | [c*]");
    assert_eq!(probe.focused().as_deref(), Some("c"));

    // Files open where the focus is, what is in front elsewhere stays there.
    probe.area(|area, window, cx| area.open("d", window, cx));
    assert_eq!(probe.shape(), "[a b*] | [c d*]");
    probe.area(|area, window, cx| area.focus_next_split(window, cx));
    probe.area(|area, window, cx| area.open("a", window, cx));
    probe.area(|area, window, cx| area.focus_next_split(window, cx));
    probe.area(|area, window, cx| area.open("e", window, cx));
    assert_eq!(probe.shape(), "[a* b] | [c d e*]");
    probe.area(|area, window, cx| area.close_current(window, cx));
    probe.area(|area, window, cx| area.focus_next_split(window, cx));
    probe.area(|area, window, cx| area.open("b", window, cx));
    probe.area(|area, window, cx| area.focus_next_split(window, cx));
    assert_eq!(probe.shape(), "[a b*] | [c d*]");

    assert!(probe.area(|area, window, cx| area.split_and_move(Placement::Bottom, window, cx)));
    assert_eq!(probe.shape(), "[a b*] | ([c*] / [d*])");

    probe.area(|area, window, cx| area.focus_next_split(window, cx));
    assert_eq!(probe.focused().as_deref(), Some("b"));
    probe.area(|area, window, cx| area.move_to_next_split(window, cx));
    assert_eq!(probe.shape(), "[a*] | ([c b*] / [d*])");
    assert_eq!(probe.focused().as_deref(), Some("b"));

    assert!(probe.area(|area, window, cx| area.split_and_move(Placement::Left, window, cx)));
    assert_eq!(probe.shape(), "[a*] | (([b*] | [c*]) / [d*])");
}

/// In another split it opens once more, as one file may be in several.
#[gpui_kit::test]
fn ui_3_a_file_that_is_open_in_the_split_comes_to_the_front(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b"], cx);
    probe.area(|area, window, cx| area.open("a", window, cx));
    assert_eq!(probe.shape(), "[a* b]");
    assert_eq!(probe.focused().as_deref(), Some("a"));
    probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx));
    probe.area(|area, window, cx| area.open("b", window, cx));
    assert_eq!(probe.shape(), "[b*] | [a b*]");
}

/// There would be nothing left in the split it comes from.
#[gpui_kit::test]
fn ui_3_the_only_tab_of_a_split_is_not_split_off(cx: &mut TestAppContext) {
    let mut probe = probe(&["a"], cx);
    assert!(!probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx)));
    assert_eq!(probe.shape(), "[a*]");
}

#[gpui_kit::test]
fn ui_3_a_split_without_tabs_goes_away_and_the_last_tab_can_be_closed(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b"], cx);
    probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx));
    assert_eq!(probe.shape(), "[a*] | [b*]");
    probe.area(|area, window, cx| area.close_current(window, cx));
    assert_eq!(probe.shape(), "[a*]");
    assert_eq!(probe.current().as_deref(), Some("a"));
    assert_eq!(probe.focused().as_deref(), Some("a"), "the focus goes on");
    probe.area(|area, window, cx| area.close_current(window, cx));
    assert_eq!(probe.shape(), "");
    assert_eq!(probe.current(), None);
    probe.area(|area, window, cx| area.open("c", window, cx));
    assert_eq!(probe.shape(), "[c*]");
}

#[gpui_kit::test]
fn ui_3_a_tab_is_dragged_to_another_place_in_its_bar(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b", "c"], cx);
    let over = probe.tab("c").center();
    probe.drag("a", over);
    assert_eq!(
        probe.shape(),
        "[b a* c]",
        "before the one under the pointer"
    );
    let over = probe.tab("b").center();
    probe.drag("c", over);
    assert_eq!(probe.shape(), "[c* b a]");
    let bar = probe.bounds("tabs");
    probe.drag("c", point(bar.right() - px(5.), bar.center().y));
    assert_eq!(probe.shape(), "[b a c*]", "to the end");
}

#[gpui_kit::test]
fn ui_3_a_tab_is_dragged_into_the_bar_of_another_split(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b", "c"], cx);
    probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx));
    assert_eq!(probe.shape(), "[a b*] | [c*]");

    let over = probe.tab("c").center();
    probe.drag("a", over);
    assert_eq!(probe.shape(), "[b*] | [a* c]");
    assert_eq!(probe.focused().as_deref(), Some("a"));

    // The last one takes its split along.
    let over = probe.tab("a").center();
    probe.drag("b", over);
    assert_eq!(probe.shape(), "[b* a c]");
    assert_eq!(probe.focused().as_deref(), Some("b"));
}

#[gpui_kit::test]
fn ui_3_a_tab_is_dropped_into_the_middle_of_another_split(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b", "c"], cx);
    probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx));
    let middle = probe.content("c").center();
    probe.drag("a", middle);
    assert_eq!(probe.shape(), "[b*] | [c a*]");
    assert_eq!(probe.focused().as_deref(), Some("a"));
}

#[gpui_kit::test]
fn ui_3_a_tab_is_dropped_at_an_edge_and_makes_a_split_there(cx: &mut TestAppContext) {
    for (edge, expected) in [
        (Placement::Left, "[c*] | [a b*]"),
        (Placement::Right, "[a b*] | [c*]"),
        (Placement::Top, "[c*] / [a b*]"),
        (Placement::Bottom, "[a b*] / [c*]"),
    ] {
        let mut probe = probe(&["a", "b", "c"], cx);
        let content = probe.content("a");
        let center = content.center();
        let target = match edge {
            Placement::Left => point(content.left() + px(20.), center.y),
            Placement::Right => point(content.right() - px(20.), center.y),
            Placement::Top => point(center.x, content.top() + px(20.)),
            Placement::Bottom => point(center.x, content.bottom() - px(20.)),
        };
        probe.drag("c", target);
        assert_eq!(probe.shape(), expected, "{edge:?}");
        assert_eq!(probe.focused().as_deref(), Some("c"), "{edge:?}");
    }
}

/// The dock of the window does not own the tab, and it is locked, so it does not offer a place either.
#[gpui_kit::test]
fn ui_3_a_tab_is_not_dropped_among_the_tool_windows(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b"], cx);
    for tool_window in ["Project", "Problems"] {
        let target = probe.bounds(tool_window).center();
        let from = probe.tab("a").center();
        probe.take(from, target);
        let is_offered = probe.update(|window, _| window.try_find(TOOL_WINDOW_DROP).is_some());
        assert!(!is_offered, "{tool_window}");
        probe.update(|window, cx| window.pointer_up(target, MouseButton::Left, cx));
        assert_eq!(probe.shape(), "[a b*]", "{tool_window}");
        let is_dragging = probe.update(|_, cx| cx.has_active_drag());
        assert!(!is_dragging);
    }
}

#[gpui_kit::test]
fn ui_3_the_only_tab_there_is_cannot_be_dragged(cx: &mut TestAppContext) {
    let mut probe = probe(&["a"], cx);
    let from = probe.tab("a").center();
    probe.update(|window, cx| window.pointer_down(from, MouseButton::Left, cx));
    for step in [5., 30., 60.] {
        let position = from + point(px(step), px(step));
        probe.update(|window, cx| window.pointer_move(position, Some(MouseButton::Left), cx));
    }
    let is_dragging = probe.update(|_, cx| cx.has_active_drag());
    assert!(!is_dragging);
}

/// GPUI itself lets go of a drag only with the button, so Escape needs a line of our own.
#[gpui_kit::test]
fn ui_3_a_drag_can_be_given_up(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b"], cx);
    let from = probe.tab("a").center();
    let content = probe.content("a");
    let edge = point(content.right() - px(20.), content.center().y);
    probe.take(from, edge);
    probe.update(|window, cx| window.key_down("escape", false, cx));
    assert!(probe.update(|_, cx| cx.has_active_drag()), "Escape alone");
    assert!(probe.update(|window, cx| cx.stop_active_drag(window)));
    probe.update(|window, cx| window.pointer_up(edge, MouseButton::Left, cx));
    assert_eq!(probe.shape(), "[a b*]");
}

#[gpui_kit::test]
fn ui_3_the_layout_is_data_and_comes_back_the_same(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b", "c", "d"], cx);
    probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx));
    probe.area(|area, window, cx| area.open("e", window, cx));
    probe.area(|area, window, cx| area.split_and_move(Placement::Bottom, window, cx));
    let mut layout = probe.area(|area, _, cx| area.layout(cx));
    assert_eq!(shape(&layout), "[a b c*] | ([d*] / [e*])");
    let Layout::Split { children, .. } = &mut layout else {
        panic!("{layout:?}");
    };
    let sizes = children.iter().map(|(_, size)| *size);
    let width_without_the_tool_window = px(1000.);
    let half = Some(width_without_the_tool_window / 2.);
    assert_eq!(sizes.collect::<Vec<_>>(), [half, half]);
    children[0].1 = Some(px(700.));
    children[1].1 = Some(px(300.));

    let nothing = Layout::Tabs {
        paths: Vec::new(),
        active: 0,
    };
    probe.area(|area, window, cx| area.restore(&nothing, window, cx));
    assert_eq!(probe.shape(), "");
    probe.area(|area, window, cx| area.restore(&layout, window, cx));
    assert_eq!(probe.area(|area, _, cx| area.layout(cx)), layout);
}

/// Whatever the mouse does with a tab, the focus is in an editor after it: the bindings of the editor
/// do not work in a tab bar.
#[gpui_kit::test]
fn ui_3_the_focus_never_stays_in_a_tab_bar(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b", "c"], cx);
    probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx));
    assert_eq!(probe.focused().as_deref(), Some("c"));

    let target = probe.bounds("Project").center();
    probe.drag("a", target);
    assert_eq!(probe.focused().as_deref(), Some("c"), "a drop nowhere");

    let click = |probe: &mut Probe, path| {
        let tab = probe.tab(path).center();
        probe.update(|window, cx| window.pointer_move(tab, None, cx));
        probe.update(|window, cx| window.pointer_down(tab, MouseButton::Left, cx));
        probe.update(|window, cx| window.pointer_up(tab, MouseButton::Left, cx));
    };
    click(&mut probe, "b");
    assert_eq!(probe.focused().as_deref(), Some("b"), "in front already");
    click(&mut probe, "a");
    assert_eq!(probe.focused().as_deref(), Some("a"));
    assert_eq!(probe.shape(), "[a* b] | [c*]");
}

/// The reason for the dock in the dock. In one dock that is not locked a tool window takes tabs, and
/// nothing in the renderer can refuse a drop on the content.
#[gpui_kit::test]
fn ui_3_gap_in_one_unlocked_dock_a_tool_window_takes_editor_tabs(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b"], cx);
    let shell = probe.shell.clone();
    probe.update(|window, cx| {
        let dock = shell.read(cx).editors().read(cx).dock.clone();
        dock.update(cx, |dock, cx| {
            let tool_window = cx.new(|cx| ToolWindow {
                title: "Inside",
                focus: cx.focus_handle(),
            });
            let left = DockPlacement::Left;
            dock.add_panel_view(panel_handle(tool_window), left, Some(px(200.)), window, cx);
        });
    });
    let target = probe.bounds("Inside").center();
    probe.drag("a", target);
    assert_eq!(probe.shape(), "[b*]");
    let left = probe.update(|_, cx| {
        let dock = shell.read(cx).editors().read(cx).dock.read(cx);
        dock.layout(DockPlacement::Left).unwrap().panels().count()
    });
    assert_eq!(left, 2);
}

/// UI-4: the actions of the menu of gpui-kit have no handlers in our frames.
#[gpui_kit::test]
fn ui_3_the_actions_of_the_dock_that_are_not_commands_do_nothing(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b"], cx);
    let shell = probe.shell.clone();
    probe.update(|window, cx| window.dispatch_action(Box::new(ToggleZoom), cx));
    probe.update(|window, cx| window.dispatch_action(Box::new(ClosePanel), cx));
    assert_eq!(probe.shape(), "[a b*]");
    let is_zoomed = probe.update(|_, cx| {
        let shell = shell.read(cx);
        let editors = shell.editors().read(cx).dock.read(cx);
        editors.is_zoomed() || shell.dock().read(cx).is_zoomed()
    });
    assert!(!is_zoomed);
}

/// A drag does not select text in the editors it goes over.
#[gpui_kit::test]
fn ui_3_a_drag_over_an_editor_leaves_its_selection_alone(cx: &mut TestAppContext) {
    let mut probe = probe(&["a", "b", "c"], cx);
    probe.area(|area, window, cx| area.split_and_move(Placement::Right, window, cx));
    let middle = probe.content("c").center();
    probe.drag("a", middle);
    let selections = probe.area(|area, _, cx| {
        let tabs = area.tabs.keys().filter_map(|id| area.tab(*id, cx));
        let selections = tabs.map(|tab| {
            let editor = tab.read(cx).editor.read(cx);
            editor.selected_range()
        });
        selections.collect::<Vec<_>>()
    });
    assert!(selections.iter().all(|selection| selection.is_empty()));
}
