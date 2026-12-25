//! Move To and dragging of tool windows (U1), two windows on one side (U2), docs/decisions/0188.

use rune::Runtime;
use webcyclone_core::api::tool_windows::Dock;

use super::{command, key, near, opened, plugin, with_t};
use crate::{
    editor::code_view::menu::{self, Line},
    look, menus,
    shell::{
        Focus, frame, history,
        moving::{GAP_KEY, MAXIMIZE, PLACE_KEY},
        places::Slot,
        stripes,
    },
    testing::{click, rect, settle, wait_until},
    tool_windows::{MOVE_TO, submenu_key, title_key},
    window::State,
};

const LEFT: Slot = Slot::first(Dock::Left);
const LEFT_BELOW: Slot = Slot::second(Dock::Left);
const RIGHT: Slot = Slot::first(Dock::Right);

fn ids(rt: &Runtime<State>, slot: Slot) -> Vec<String> {
    let windows = rt.state.shell.places.windows(slot).iter();
    windows.map(|window| window.id.clone()).collect()
}

fn slot_of(rt: &Runtime<State>, window: &str) -> Option<Slot> {
    rt.state.shell.places.slot_of(window)
}

/// The menu of the right button on the button of a window: its titles and items, a check as `*`.
fn menu_of(rt: &mut Runtime<State>, window: &str) -> Vec<String> {
    let (x, y) = rt.find(&stripes::button_key(window)).expect("the button");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt, 2);
    let menu = menu::opened(&rt.state).expect("the menu");
    let lines = menu.lines.iter().map(|line| match line {
        Line::Separator => "—".to_owned(),
        Line::Title(title) => format!("[{title}]"),
        Line::Item(item) if item.is_checked => format!("*{}", item.title),
        Line::Item(item) => item.title.clone(),
    });
    lines.collect()
}

fn chooses(rt: &mut Runtime<State>, title: &str) {
    let menu = menu::opened(&rt.state).expect("the menu");
    let at = menu.items().position(|item| item.title == title);
    click(rt, &menu::item_key(at.expect(title)));
    settle(rt, 40);
}

/// Presses the button at a point and moves the pointer in steps to another one, without letting it go.
fn drag(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_down(from.0, from.1);
    for step in 1..=4 {
        let part = step as f32 / 4.;
        rt.pointer_move(
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        );
        settle(rt, 1);
    }
}

fn drop_at(rt: &mut Runtime<State>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    settle(rt, 40);
    assert_eq!(rt.state.shell.target, None);
    assert!(rt.find(GAP_KEY).is_none() && rt.find(PLACE_KEY).is_none());
}

/// U1, UI-22: the menu of the button says where the window is and moves it; Hide is there only while it is seen.
#[test]
fn u1_the_menu_of_the_button_moves_the_window() {
    let project = with_t();
    let mut rt = opened(&project);
    let places = [
        "Left Top",
        "Left Bottom",
        "Bottom Left",
        "Bottom Right",
        "Right Top",
        "Right Bottom",
    ];
    let mut expected = vec!["Hide".to_owned(), "—".into(), "[Move To]".into()];
    expected.push("*Left Top".into());
    expected.extend(places[1..].iter().map(|it| it.to_string()));
    let modes = [
        "—",
        "[View Mode]",
        "*Dock Pinned",
        "Dock Unpinned",
        "Undock",
        "Float",
        "Window",
        "—",
        "Show Tool Window Names",
    ];
    expected.extend(modes.map(str::to_owned));
    assert_eq!(menu_of(&mut rt, "t.left"), expected);
    chooses(&mut rt, "Right Bottom");
    let below = Slot::second(Dock::Right);
    assert_eq!(slot_of(&rt, "t.left"), Some(below));
    assert_eq!(rt.state.shell.shown, ["t.right", "t.left"]);
    let button = rect(&rt, &stripes::button_key("t.left"));
    let column = rect(&rt, stripes::RIGHT_KEY);
    assert!(button[0] >= column[0], "its button goes with it");
    assert!(rt.find(&stripes::halves_key("stripe-right-top")).is_some());

    // A hidden one has no Hide, and stays hidden.
    let lines = menu_of(&mut rt, "t.left2");
    assert_eq!(lines[..2], ["[Move To]", "*Left Top"]);
    chooses(&mut rt, "Bottom Right");
    assert_eq!(slot_of(&rt, "t.left2"), Some(Slot::second(Dock::Bottom)));
    assert!(!rt.state.shell.places.is_shown("t.left2"));
    let button = rect(&rt, &stripes::button_key("t.left2"));
    assert!(button[0] >= column[0] && button[1] > column[1] + column[3] / 2.);

    menu_of(&mut rt, "t.right");
    chooses(&mut rt, "Hide");
    assert_eq!(rt.state.shell.shown, ["t.left"]);
}

/// U1, UI-28: the menu "⋮" of every window has where it stands, its size and Hide; an item moves this window, and the focus
/// stays in it.
#[test]
fn u1_the_menu_of_the_title_moves_the_window() {
    let project = with_t();
    let mut rt = opened(&project);
    click(&mut rt, &crate::tool_windows::options_key("t.left"));
    settle(&mut rt, 2);
    let lines = rt.state.tool_windows.menu("t.left").expect("the menu");
    fn shown(lines: &[menus::Line]) -> String {
        let lines = lines.iter().map(|line| match line {
            menus::Line::Separator => "|".to_owned(),
            menus::Line::Item(item) if item.is_checked == Some(true) => format!("*{}", item.title),
            menus::Line::Item(item) => item.title.clone(),
            menus::Line::Submenu { title, lines, .. } => format!("{title}({})", shown(lines)),
        });
        lines.collect::<Vec<_>>().join(", ")
    }
    assert_eq!(
        shown(&lines),
        "Move To(*Left Top, Left Bottom, Bottom Left, Bottom Right, Right Top, Right Bottom), \
         View Mode(*Dock Pinned, Dock Unpinned, Undock, Float, Window), Resize(Stretch Tool Window, Shrink Tool Window, |, Maximize Tool Window), |, Hide"
    );
    click(&mut rt, &submenu_key("t.left", MOVE_TO));
    settle(&mut rt, 2);
    let item = "ui.move-tool-window-bottom-left";
    click(&mut rt, &crate::tool_windows::menu_item_key("t.left", item));
    wait_until(&mut rt, "the window at the bottom", |s| {
        s.shell.places.slot_of("t.left") == Some(Slot::first(Dock::Bottom))
    });
    settle(&mut rt, 40);
    assert!(rt.state.shell.places.is_shown("t.left"));
    assert!(rt.state.shell.places.has_focus("t.left"));
    key(&mut rt, rune::Key::Escape);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
}

/// U1: a command moves the window that has the focus, or had it last.
#[test]
fn u1_a_command_moves_the_active_window() {
    let project = with_t();
    let mut rt = opened(&project);
    command(&mut rt, "ui.move-tool-window-right-top");
    let before = [history::WINDOW, "t.right"];
    assert_eq!(ids(&rt, RIGHT), before, "no window had the focus");
    click(&mut rt, &title_key("t.left"));
    settle(&mut rt, 2);
    assert!(rt.state.shell.places.has_focus("t.left"));
    command(&mut rt, "ui.move-tool-window-right-top");
    assert_eq!(ids(&rt, RIGHT), [history::WINDOW, "t.right", "t.left"]);
    assert_eq!(rt.state.shell.shown, ["t.left"]);
    let frame = rect(&rt, frame::place_key(Dock::Right));
    let title = rect(&rt, &title_key("t.left"));
    assert!(title[0] >= frame[0], "its content is there");
}

/// U1, UI-23: a button that is dragged goes between two others, which a line shows; under the last one of the first half it
/// goes into the second one.
#[test]
fn u1_a_button_is_dragged_along_the_stripe() {
    let project = with_t();
    let mut rt = opened(&project);
    let from = rt.find(&stripes::button_key("t.left2")).unwrap();
    let [x, y, width, height] = rect(&rt, &stripes::button_key("t.left"));
    let to = (x + width / 2., y + height * 0.2);
    drag(&mut rt, from, to);
    let mark = rect(&rt, GAP_KEY);
    let middle = mark[1] + mark[3] / 2.;
    assert!(near(middle, y - look::STRIPE_GAP / 2.), "{mark:?} over {y}");
    let place = rect(&rt, PLACE_KEY);
    assert!(place[0] < 60. && place[1] < 60., "where the window goes");
    drop_at(&mut rt, to);
    assert_eq!(ids(&rt, LEFT)[..2], ["t.left2", "t.left"]);
    assert_eq!(
        rt.state.shell.shown,
        ["t.left", "t.right"],
        "a drag is no press"
    );

    let from = rt.find(&stripes::button_key("t.left2")).unwrap();
    let last = ids(&rt, LEFT).last().expect("the windows").clone();
    let last = rect(&rt, &stripes::button_key(&last));
    let to = (from.0, last[1] + last[3] + 20.);
    drag(&mut rt, from, to);
    drop_at(&mut rt, to);
    assert_eq!(ids(&rt, LEFT_BELOW), ["t.left2"]);
    let line = rect(&rt, &stripes::halves_key("stripe-top"))[1];
    assert!(line < rect(&rt, &stripes::button_key("t.left2"))[1]);
}

/// U1, UI-23: the title of a window that is dragged to an edge moves it there; in the middle, over the editors, nothing
/// happens.
#[test]
fn u1_the_title_is_dragged_to_an_edge() {
    let project = with_t();
    let mut rt = opened(&project);
    let title = rect(&rt, &title_key("t.left"));
    let from = (title[0] + 30., title[1] + title[3] / 2.);
    let (width, height) = crate::window::SIZE;
    let middle = (width / 2., height * 0.3);
    drag(&mut rt, from, middle);
    assert!(rt.find(PLACE_KEY).is_none());
    drop_at(&mut rt, middle);
    assert_eq!(slot_of(&rt, "t.left"), Some(LEFT));

    let corner = (width - 120., height - 80.);
    drag(&mut rt, from, corner);
    let place = rect(&rt, PLACE_KEY);
    assert!(place[0] > width / 2. - 60. && place[1] > height / 2.);
    drop_at(&mut rt, corner);
    assert_eq!(slot_of(&rt, "t.left"), Some(Slot::second(Dock::Bottom)));
    assert!(rt.state.shell.places.is_shown("t.left"));
}

/// U2: two windows of a side are one above the other, the line between them moves, and each fills the side when it is alone.
#[test]
fn u2_two_windows_share_a_side() {
    let project = with_t();
    let mut rt = opened(&project);
    let whole = rect(&rt, frame::place_key(Dock::Left));
    menu_of(&mut rt, "t.left2");
    chooses(&mut rt, "Left Bottom");
    click(&mut rt, &stripes::button_key("t.left2"));
    wait_until(&mut rt, "the second window", |s| {
        s.shell.places.is_shown("t.left2")
    });
    settle(&mut rt, 40);
    let above = rect(&rt, frame::place_key(Dock::Left));
    let below = rect(&rt, frame::slot_key(LEFT_BELOW));
    assert!(near(above[1], whole[1]) && near(above[2], whole[2]));
    assert!(near(above[1] + above[3] + look::ISLAND_GAP, below[1]));
    assert!(near(below[1] + below[3], whole[1] + whole[3]));
    assert!((above[3] - below[3]).abs() < 2., "the halves are alike");

    let line = rt.find(frame::line_key(Dock::Left)).expect("the line");
    let to = (line.0, line.1 + 100.);
    drag(&mut rt, line, to);
    rt.pointer_up(to.0, to.1);
    settle(&mut rt, 40);
    let moved = rect(&rt, frame::place_key(Dock::Left));
    assert!((moved[3] - above[3] - 100.).abs() < 2., "{moved:?}");

    // The window with the focus hides alone, and the other one gets the whole side.
    click(&mut rt, &title_key("t.left"));
    settle(&mut rt, 2);
    rt.update(|s, _| super::super::run_command(s, &plugin::toggle("t.left")));
    wait_until(&mut rt, "only the second window", |s| {
        s.shell.shown == ["t.left2", "t.right"]
    });
    settle(&mut rt, 40);
    let alone = rect(&rt, frame::slot_key(LEFT_BELOW));
    assert!(near(alone[1], whole[1]) && near(alone[3], whole[3]));
}

/// U2, UI-2: the edge of a side hides both of its halves, and the focus leaves the one that had it.
#[test]
fn u2_the_edge_of_a_side_hides_both_halves() {
    let project = with_t();
    let mut rt = opened(&project);
    rt.update(|s, tx| {
        crate::shell::moving::move_window(s, "t.left2", LEFT_BELOW, None, tx);
        let moved = s.shell.places.show("t.left2", true);
        crate::shell::move_focus(s, moved, tx);
        s.shell.sync_shown();
    });
    settle(&mut rt, 40);
    assert!(rt.state.shell.places.has_focus("t.left2"));
    let edge = rt.find(frame::edge_key(Dock::Left)).expect("the edge");
    drag(&mut rt, edge, (10., edge.1));
    rt.pointer_up(10., edge.1);
    settle(&mut rt, 40);
    assert_eq!(rt.state.shell.shown, ["t.right"]);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
}

/// U3, UI-29: the window with the focus fills the room between the stripes, wherever it stands; what is under it stays as wide
/// as it was, and Escape brings the text back.
#[test]
fn u3_a_maximized_window_fills_the_room() {
    let project = with_t();
    let mut rt = opened(&project);
    let editors = rect(&rt, frame::EDITORS_KEY);
    let (left, right) = (rect(&rt, stripes::LEFT_KEY), rect(&rt, stripes::RIGHT_KEY));
    // The springs come to rest within a part of a point.
    let is_back = |rt: &Runtime<State>, dock: Dock, before: [f32; 4]| {
        let card = rect(rt, frame::place_key(dock));
        let mut sides = card.into_iter().zip(before);
        assert!(
            sides.all(|(now, was)| near(now, was)),
            "{card:?}, {before:?}"
        );
    };
    for (window, dock) in [("t.left", Dock::Left), ("t.right", Dock::Right)] {
        let before = rect(&rt, frame::place_key(dock));
        click(&mut rt, &title_key(window));
        settle(&mut rt, 2);
        command(&mut rt, MAXIMIZE);
        let card = rect(&rt, frame::place_key(dock));
        assert!(
            near(card[0], left[0] + left[2] + look::ISLAND_MARGIN),
            "{card:?}"
        );
        assert!(
            near(card[0] + card[2], right[0] - look::ISLAND_MARGIN),
            "{card:?}"
        );
        assert!(near(card[3], before[3]), "{card:?}");
        assert_eq!(rt.state.shell.shown, [window]);
        assert_eq!(rect(&rt, frame::EDITORS_KEY), editors);
        // The title is the one of the maximized window: a press there leaves it so.
        click(&mut rt, &title_key(window));
        settle(&mut rt, 2);
        assert_eq!(rt.state.shell.places.maximized(), Some(window));
        key(&mut rt, rune::Key::Escape);
        settle(&mut rt, 40);
        is_back(&rt, dock, before);
        assert_eq!(rt.state.shell.shown, ["t.left", "t.right"]);
    }
    rt.update(|s, _| super::super::run_command(s, &plugin::toggle("t.bottom")));
    wait_until(&mut rt, "the window at the bottom", |s| {
        s.shell.places.has_focus("t.bottom")
    });
    settle(&mut rt, 40);
    let side = rect(&rt, frame::place_key(Dock::Left));
    let bottom = rect(&rt, frame::place_key(Dock::Bottom));
    command(&mut rt, MAXIMIZE);
    let card = rect(&rt, frame::place_key(Dock::Bottom));
    assert!(near(card[0], side[0]) && near(card[1], side[1]), "{card:?}");
    assert!(near(card[1] + card[3], bottom[1] + bottom[3]), "{card:?}");
    command(&mut rt, MAXIMIZE);
    is_back(&rt, Dock::Bottom, bottom);
    assert!(rt.state.shell.places.has_focus("t.bottom"));
}
