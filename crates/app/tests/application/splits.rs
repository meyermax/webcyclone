//! UI-3: the editor tabs in splits, with the documents of the application. Commands and the mouse make the
//! same splits (docs/decisions/0016); a tab keeps its document wherever it goes.
//!
//! Shapes are written as `EditorLayout::shape` prints them: `[a.ts b.ts*!] | [c.ts*]`, `|` side by side,
//! `/` one above the other, `*` the tab in front of its split, `!` the current one.

use gpui_kit::{
    MouseButton, Pixels, Point, TestAppContext, point, px,
    test::{TestEventExt as _, TestWindowExt as _},
};
use webcyclone_editor::{CLOSE_OTHER_TABS, CLOSE_TAB, CONFLICT_BAR_ID, DISCARD_CHANGES_ID};
use webcyclone_ui::{
    MAIN_WINDOW_ID, MOVE_TO_NEXT_SPLIT, NEXT_SPLIT, SPLIT_AND_MOVE_DOWN, SPLIT_AND_MOVE_LEFT,
    SPLIT_AND_MOVE_RIGHT, SPLIT_AND_MOVE_UP,
    editor_area::{EDITOR_AREA_ID, close_tab_id, editor_tab_id, editor_view_id},
    look::{ISLAND_GAP, ISLAND_MARGIN},
    status_bar::STATUS_BAR_ID,
    tool_window_element_id,
};

use crate::support::{FILE, HAS_TREE, Place, Profile, Running, TREE};

/// The documents save themselves only where a test says so: leaving a tab would save it.
fn start(files: &[&str], cx: &TestAppContext) -> Running {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    for file in files {
        std::fs::write(profile.project().join(file), format!("// {file}\n")).unwrap();
    }
    let running = profile.start(cx);
    for file in files {
        running.open_file(file);
    }
    running
}

impl Running {
    fn run(&self, command: &str) {
        self.execute(command, Vec::new());
    }

    fn bounds(&self, id: impl Into<gpui_kit::ElementId>) -> gpui_kit::Bounds<Pixels> {
        let id = id.into();
        self.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    }

    fn tab_bounds(&self, name: &str) -> gpui_kit::Bounds<Pixels> {
        self.bounds(editor_tab_id(name))
    }

    /// Takes a tab with the mouse and drops it.
    fn drag(&self, name: &str, to: Point<Pixels>) {
        let from = self.tab_bounds(name).center();
        self.take(from, to);
        self.update(|window, cx| window.pointer_up(to, MouseButton::Left, cx));
        self.settle();
    }

    /// Presses the button and moves.
    fn take(&self, from: Point<Pixels>, to: Point<Pixels>) {
        self.update(|window, cx| window.pointer_down(from, MouseButton::Left, cx));
        // The first move starts the drag, the next ones find the place.
        for position in [from + point(px(5.), px(0.)), to, to] {
            self.update(|window, cx| {
                window.pointer_move(position, Some(MouseButton::Left), cx);
                window.render_frame(cx);
            });
        }
    }

    fn is_dragging(&self) -> bool {
        self.update(|_, cx| cx.has_active_drag())
    }

    /// The editor of the split with a tab: the editor of the tab in front there.
    fn content(&self, name: &str) -> gpui_kit::Bounds<Pixels> {
        self.bounds(editor_view_id(name))
    }

    fn focused_document(&self) -> Option<String> {
        self.update(|window, cx| {
            let tabs = self.app.tabs.read(cx);
            let documents = tabs.documents().into_iter();
            let mut focused = documents.filter(|(_, document)| {
                let editor = document.read(cx).editor().read(cx);
                gpui_kit::Focusable::focus_handle(editor, cx).is_focused(window)
            });
            focused.next().map(|(name, _)| name.to_owned())
        })
    }
}

#[gpui_kit::test]
fn ui3_commands_split_the_editors_and_move_tabs_between_splits(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts", "c.ts"], cx);
    assert_eq!(running.layout(), "[a.ts b.ts c.ts*!]");

    running.run(SPLIT_AND_MOVE_RIGHT);
    assert_eq!(running.layout(), "[a.ts b.ts*] | [c.ts*!]");
    assert_eq!(running.focused_document().as_deref(), Some("c.ts"));

    // A file opens where the focus is; what is in front elsewhere stays there.
    std::fs::write(running.project().join("d.ts"), "").unwrap();
    running.open_file("d.ts");
    assert_eq!(running.layout(), "[a.ts b.ts*] | [c.ts d.ts*!]");

    running.run(SPLIT_AND_MOVE_DOWN);
    assert_eq!(running.layout(), "[a.ts b.ts*] | ([c.ts*] / [d.ts*!])");
    running.run(NEXT_SPLIT);
    assert_eq!(running.layout(), "[a.ts b.ts*!] | ([c.ts*] / [d.ts*])");
    assert_eq!(running.focused_document().as_deref(), Some("b.ts"));
    running.run(MOVE_TO_NEXT_SPLIT);
    assert_eq!(running.layout(), "[a.ts*] | ([c.ts b.ts*!] / [d.ts*])");
    assert_eq!(running.focused_document().as_deref(), Some("b.ts"));

    running.run(SPLIT_AND_MOVE_LEFT);
    assert_eq!(
        running.layout(),
        "[a.ts*] | (([b.ts*!] | [c.ts*]) / [d.ts*])"
    );
    running.open_file("a.ts");
    std::fs::write(running.project().join("e.ts"), "").unwrap();
    running.open_file("e.ts");
    running.run(SPLIT_AND_MOVE_UP);
    assert_eq!(
        running.layout(),
        "([e.ts*!] / [a.ts*]) | (([b.ts*] | [c.ts*]) / [d.ts*])"
    );
}

/// The only tab of a split would leave nothing behind: it stays. Moving to the next split makes one on
/// the right when there is none, as long as the tab is not alone.
#[gpui_kit::test]
fn ui3_the_only_tab_of_a_split_is_not_split_off(cx: &mut TestAppContext) {
    let running = start(&["a.ts"], cx);
    for command in [
        SPLIT_AND_MOVE_RIGHT,
        SPLIT_AND_MOVE_LEFT,
        SPLIT_AND_MOVE_UP,
        SPLIT_AND_MOVE_DOWN,
        MOVE_TO_NEXT_SPLIT,
        NEXT_SPLIT,
    ] {
        running.run(command);
        assert_eq!(running.layout(), "[a.ts*!]", "{command}");
    }
    std::fs::write(running.project().join("b.ts"), "").unwrap();
    running.open_file("b.ts");
    running.run(MOVE_TO_NEXT_SPLIT);
    assert_eq!(running.layout(), "[a.ts*] | [b.ts*!]");
    running.run(MOVE_TO_NEXT_SPLIT);
    assert_eq!(
        running.layout(),
        "[a.ts b.ts*!]",
        "the split it left goes away"
    );
}

/// The only tab of a split keeps its split as it is, with the size the user gave it.
#[gpui_kit::test]
fn ui3_the_only_tab_of_a_split_keeps_its_size(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts", "c.ts"], cx);
    running.run(SPLIT_AND_MOVE_LEFT);
    assert_eq!(running.layout(), "[c.ts*!] | [a.ts b.ts*]");
    let (left, right) = (running.content("c.ts"), running.content("b.ts"));
    let edge = point((left.right() + right.left()) / 2., left.center().y);
    running.update(|window, cx| window.drag(edge, edge + point(px(120.), px(0.)), cx));
    running.settle();
    let wider = running.content("c.ts");
    assert!(
        wider.size.width > left.size.width + px(100.),
        "{wider:?} {left:?}"
    );
    for command in [SPLIT_AND_MOVE_RIGHT, SPLIT_AND_MOVE_DOWN] {
        running.open_file("c.ts");
        running.run(command);
        assert_eq!(running.layout(), "[c.ts*!] | [a.ts b.ts*]", "{command}");
        assert_eq!(running.content("c.ts"), wider, "{command}");
    }
}

#[gpui_kit::test]
fn ui3_a_split_without_tabs_goes_away_and_the_focus_goes_on(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts"], cx);
    running.run(SPLIT_AND_MOVE_RIGHT);
    assert_eq!(running.layout(), "[a.ts*] | [b.ts*!]");
    running.run(CLOSE_TAB);
    assert_eq!(running.layout(), "[a.ts*!]");
    assert_eq!(running.focused_document().as_deref(), Some("a.ts"));
    running.run(CLOSE_TAB);
    assert_eq!(running.layout(), "");
    running.open_file("b.ts");
    assert_eq!(running.layout(), "[b.ts*!]");
}

#[gpui_kit::test]
fn ui3_a_tab_is_dragged_to_another_place_in_its_bar(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts", "c.ts"], cx);
    let over = running.tab_bounds("c.ts").center();
    running.drag("a.ts", over);
    assert_eq!(
        running.layout(),
        "[b.ts a.ts*! c.ts]",
        "before the one under the pointer"
    );
    let over = running.tab_bounds("b.ts").center();
    running.drag("c.ts", over);
    assert_eq!(running.layout(), "[c.ts*! b.ts a.ts]");
    let bar = running.tab_bounds("a.ts");
    running.drag("c.ts", point(bar.right() + px(40.), bar.center().y));
    assert_eq!(running.layout(), "[b.ts a.ts c.ts*!]", "to the end");
}

#[gpui_kit::test]
fn ui3_a_tab_is_dragged_into_the_bar_of_another_split(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts", "c.ts"], cx);
    running.run(SPLIT_AND_MOVE_RIGHT);
    assert_eq!(running.layout(), "[a.ts b.ts*] | [c.ts*!]");

    let over = running.tab_bounds("c.ts").center();
    running.drag("a.ts", over);
    assert_eq!(running.layout(), "[b.ts*] | [a.ts*! c.ts]");
    assert_eq!(running.focused_document().as_deref(), Some("a.ts"));

    // The last one takes its split along.
    let over = running.tab_bounds("a.ts").center();
    running.drag("b.ts", over);
    assert_eq!(running.layout(), "[b.ts*! a.ts c.ts]");
    assert_eq!(running.focused_document().as_deref(), Some("b.ts"));
}

#[gpui_kit::test]
fn ui3_a_tab_is_dropped_into_the_middle_of_another_split(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts", "c.ts"], cx);
    running.run(SPLIT_AND_MOVE_RIGHT);
    let middle = running.content("c.ts").center();
    running.drag("a.ts", middle);
    assert_eq!(running.layout(), "[b.ts*] | [c.ts a.ts*!]");
    assert_eq!(running.focused_document().as_deref(), Some("a.ts"));
}

#[gpui_kit::test]
fn ui3_a_tab_is_dropped_at_an_edge_and_makes_a_split_there(cx: &mut TestAppContext) {
    for (edge, expected) in [
        ("left", "[a.ts*!] | [b.ts c.ts*]"),
        ("right", "[b.ts c.ts*] | [a.ts*!]"),
        ("top", "[a.ts*!] / [b.ts c.ts*]"),
        ("bottom", "[b.ts c.ts*] / [a.ts*!]"),
    ] {
        let running = start(&["a.ts", "b.ts", "c.ts"], cx);
        let content = running.content("c.ts");
        let center = content.center();
        let target = match edge {
            "left" => point(content.left() + px(20.), center.y),
            "right" => point(content.right() - px(20.), center.y),
            "top" => point(center.x, content.top() + px(20.)),
            _ => point(center.x, content.bottom() - px(20.)),
        };
        // A tab behind the current one: it becomes the current one where it lands.
        running.drag("a.ts", target);
        assert_eq!(running.layout(), expected, "{edge}");
        assert_eq!(
            running.focused_document().as_deref(),
            Some("a.ts"),
            "{edge}"
        );
    }
}

/// The commands and the mouse make the same splits (docs/decisions/0016).
#[gpui_kit::test]
fn ui3_the_mouse_and_the_commands_make_the_same_splits(cx: &mut TestAppContext) {
    let [by_mouse, by_command] = [(); 2].map(|()| start(&["a.ts", "b.ts", "c.ts"], cx));
    let content = by_mouse.content("c.ts");
    by_mouse.drag("c.ts", point(content.right() - px(20.), content.center().y));
    by_command.run(SPLIT_AND_MOVE_RIGHT);
    assert_eq!(by_mouse.layout(), by_command.layout());
    assert_eq!(by_mouse.state(), by_command.state());
}

/// The dock of the window does not own the tab and is locked: a tool window takes no tab.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn ui3_a_tab_is_not_dropped_among_the_tool_windows(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts"], cx);
    let target = running.bounds(tool_window_element_id(TREE)).center();
    let from = running.tab_bounds("a.ts").center();
    running.take(from, target);
    running.update(|window, cx| window.pointer_up(target, MouseButton::Left, cx));
    running.settle();
    assert_eq!(running.layout(), "[a.ts b.ts*!]");
    assert!(!running.is_dragging());
    assert_eq!(
        running.focused_document().as_deref(),
        Some("b.ts"),
        "the focus stays"
    );
}

/// GPUI itself lets go of a drag only with the button.
#[gpui_kit::test]
fn ui3_escape_gives_up_a_drag(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts"], cx);
    let from = running.tab_bounds("a.ts").center();
    let content = running.content("b.ts");
    let edge = point(content.right() - px(20.), content.center().y);
    running.take(from, edge);
    assert!(running.is_dragging());
    running.update(|window, cx| window.press("escape", cx));
    assert!(!running.is_dragging());
    running.update(|window, cx| window.pointer_up(edge, MouseButton::Left, cx));
    running.settle();
    assert_eq!(running.layout(), "[a.ts b.ts*!]");
    assert_eq!(running.focused_document().as_deref(), Some("b.ts"));
}

#[gpui_kit::test]
fn ui3_the_only_tab_there_is_cannot_be_dragged(cx: &mut TestAppContext) {
    let running = start(&["a.ts"], cx);
    let from = running.tab_bounds("a.ts").center();
    running.update(|window, cx| window.pointer_down(from, MouseButton::Left, cx));
    for step in [5., 30., 60.] {
        let position = from + point(px(step), px(step));
        running.update(|window, cx| window.pointer_move(position, Some(MouseButton::Left), cx));
    }
    assert!(!running.is_dragging());
}

/// The close button and the middle button of a tab run `editor.close-tab` with its name: the tab in
/// front of another split closes, the focus stays where it is, a document with changes asks.
#[gpui_kit::test]
fn ui3_the_close_button_and_the_middle_button_close_their_tab(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts", "c.ts"], cx);
    running.run(SPLIT_AND_MOVE_RIGHT);
    running.update(|window, cx| window.click(close_tab_id("a.ts"), cx));
    running.settle();
    assert_eq!(running.layout(), "[b.ts*] | [c.ts*!]");
    assert_eq!(running.focused_document().as_deref(), Some("c.ts"));

    let middle = running.tab_bounds("b.ts").center();
    running.update(|window, cx| {
        window.pointer_down(middle, MouseButton::Middle, cx);
        window.pointer_up(middle, MouseButton::Middle, cx);
    });
    running.settle();
    assert_eq!(running.layout(), "[c.ts*!]");

    // With changes that are not saved, the layer of documents asks first.
    running.type_text("// mine\n");
    running.update(|window, cx| window.click(close_tab_id("c.ts"), cx));
    running.settle();
    assert_eq!(running.layout(), "[c.ts*!]", "the question is open");
    assert!(running.dialog().unwrap().contains("c.ts"));
    running.update(|window, cx| window.click(DISCARD_CHANGES_ID, cx));
    running.settle();
    assert_eq!(running.layout(), "");
}

/// The other tabs of the split of the current one close; the ones with changes are asked about one after
/// another, and "Cancel" keeps the rest: the next question of another close does not go on with them.
#[gpui_kit::test]
fn ui3_close_other_tabs_closes_the_rest_of_the_split(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts", "c.ts", "d.ts", "e.ts", "f.ts"], cx);
    running.run(SPLIT_AND_MOVE_RIGHT);
    assert_eq!(running.layout(), "[a.ts b.ts c.ts d.ts e.ts*] | [f.ts*!]");
    for file in ["a.ts", "c.ts", "d.ts"] {
        running.open_file(file);
        running.type_text("// mine\n");
    }
    running.open_file("b.ts");
    running.run(CLOSE_OTHER_TABS);
    // The one without changes is gone at once, the ones with them ask one by one.
    let question = |running: &Running| running.dialog().unwrap_or_default();
    assert!(
        question(&running).contains("d.ts"),
        "{}",
        question(&running)
    );
    assert_eq!(running.layout(), "[a.ts b.ts*! c.ts d.ts] | [f.ts*]");
    running.update(|window, cx| window.click(DISCARD_CHANGES_ID, cx));
    running.settle();
    assert!(
        question(&running).contains("c.ts"),
        "{}",
        question(&running)
    );
    assert_eq!(running.layout(), "[a.ts b.ts*! c.ts] | [f.ts*]");
    running.update(|window, cx| window.click(webcyclone_editor::KEEP_OPEN_ID, cx));
    running.settle();
    assert_eq!(running.dialog(), None);
    assert_eq!(
        running.layout(),
        "[a.ts b.ts*! c.ts] | [f.ts*]",
        "the rest stays"
    );
    assert_eq!(running.focused_document().as_deref(), Some("b.ts"));

    // Another close asks about its own document only.
    running.type_text("// mine\n");
    running.run(CLOSE_TAB);
    assert!(question(&running).contains("b.ts"));
    running.update(|window, cx| window.click(DISCARD_CHANGES_ID, cx));
    running.settle();
    assert_eq!(running.dialog(), None, "nothing goes on after Cancel");
    assert_eq!(running.layout(), "[a.ts c.ts*!] | [f.ts*]");
}

/// A tab keeps its document: the mark of changes, the bar of a conflict with the disk, the text.
#[gpui_kit::test]
fn ui3_the_mark_of_changes_and_the_bar_of_a_conflict_go_with_the_tab(cx: &mut TestAppContext) {
    // `src/main.ts` has changes and a conflict there.
    let running = Place::Editor.start(&Profile::new(), cx);
    let has_bar = |running: &Running| {
        running.update(|window, _| {
            let view = editor_view_id(FILE);
            window.try_find(view.clone()).is_some()
                && window.within(view).try_find(CONFLICT_BAR_ID).is_some()
        })
    };
    let title = |running: &Running| {
        running.update(|window, _| window.find(editor_tab_id(FILE)).label().map(str::to_owned))
    };
    assert!(has_bar(&running));
    let before = running.documents();
    running.run(SPLIT_AND_MOVE_DOWN);
    assert_eq!(
        running.layout(),
        "([src/notes.txt src/before.txt src/after.txt*] / [src/main.ts*!]) | [src/third.txt*]"
    );
    assert!(has_bar(&running), "the bar is in the tab");
    assert_eq!(
        running.documents(),
        before,
        "with its changes and its conflict"
    );
    assert_eq!(title(&running).as_deref(), Some(FILE));
}

/// Where the area is: in the center, between the places of the tool windows, above the status bar; a card apart from
/// them by the gap and from the edge and the status bar by its band (UI-16).
#[gpui_kit::test]
fn ui3_the_editor_area_fills_the_center(cx: &mut TestAppContext) {
    let running = start(&["a.ts", "b.ts"], cx);
    let area = running.bounds(EDITOR_AREA_ID);
    let window = running.bounds(MAIN_WINDOW_ID);
    let status_bar = running.bounds(STATUS_BAR_ID);
    assert_eq!(
        area.right() + ISLAND_MARGIN,
        window.right(),
        "no tool window on the right: {area:?}"
    );
    assert_eq!(
        area.bottom() + ISLAND_MARGIN,
        status_bar.top(),
        "{area:?} {status_bar:?}"
    );
    if HAS_TREE {
        let tree = running.bounds(tool_window_element_id(TREE));
        assert_eq!(area.left(), tree.right() + ISLAND_GAP, "{area:?} {tree:?}");
    }
    running.run(SPLIT_AND_MOVE_RIGHT);
    let (left, right) = (running.content("a.ts"), running.content("b.ts"));
    assert!(area.contains(&left.center()) && area.contains(&right.center()));
    assert!(left.right() <= right.left());
    let half = area.size.width / 2.;
    assert!(
        (left.size.width - half).abs() < px(20.),
        "{left:?} {area:?}"
    );
}
