//! What the person chose for all the tool windows (U54, docs/decisions/0188).

use rune::Runtime;
use webcyclone_core::api::tool_windows::Dock;

use super::{command, near, opened, plugin, with_t};
use crate::{
    look,
    shell::{
        frame::{EDITORS_KEY, line_key, place_key, slot_key},
        moving::MAXIMIZE,
        options::{HIDE_BOTTOM, HIDE_SIDES, TOGGLE_BARS, TOGGLE_NAMES},
        places::{NAMES_WIDTH, Slot},
        stripes,
    },
    testing::{TestProject, click, rect, settle, wait_until},
    tool_windows::title_key,
    window::State,
};

/// A project with these settings of the person.
fn with(settings: &str) -> TestProject {
    with_t().settings(settings)
}

fn show(rt: &mut Runtime<State>, window: &str) {
    rt.update(|s, _| {
        s.shell.places.show(window, false);
        s.shell.sync_shown();
    });
    settle(rt, 40);
}

/// U54, UI-33: the names are under the icons, the column is wider and its edge moves both; a window that is dragged still
/// goes where its line is.
#[test]
fn u54_the_buttons_have_names() {
    let project = with_t();
    let mut rt = opened(&project);
    let without = rect(&rt, &stripes::button_key("t.left2"));
    assert!(rt.find(&stripes::name_key("t.left")).is_none());
    command(&mut rt, TOGGLE_NAMES);
    wait_until(&mut rt, "the names", |s| s.shell.places.options.has_names);
    settle(&mut rt, 40);
    let (left, right) = (rect(&rt, stripes::LEFT_KEY), rect(&rt, stripes::RIGHT_KEY));
    assert!(near(left[2], NAMES_WIDTH) && near(right[2], NAMES_WIDTH));
    let button = rect(&rt, &stripes::button_key("t.left2"));
    let name = rect(&rt, &stripes::name_key("t.left2"));
    assert!(button[2] > without[2] && button[3] > without[3]);
    assert!(name[1] > button[1] + without[3] / 2. && name[1] + name[3] <= button[1] + button[3]);
    assert!(name[0] >= button[0] && name[0] + name[2] <= button[0] + button[2] + 0.5);

    let edge = rt.find(stripes::edge_key(Dock::Left)).expect("the edge");
    rt.pointer_down(edge.0, edge.1);
    rt.pointer_move(edge.0 + 10., edge.1);
    rt.pointer_move(edge.0 + 30., edge.1);
    rt.pointer_up(edge.0 + 30., edge.1);
    settle(&mut rt, 40);
    let (left, right) = (rect(&rt, stripes::LEFT_KEY), rect(&rt, stripes::RIGHT_KEY));
    assert!(near(left[2], NAMES_WIDTH + 30.), "{left:?}");
    assert!(near(right[2], left[2]));
    let card = rect(&rt, place_key(Dock::Left));
    assert!(near(card[0], left[2] + look::ISLAND_MARGIN), "{card:?}");
    let kept = rt.state.shell.places.arrangement();
    assert_eq!(kept.names_width, Some(NAMES_WIDTH + 30.));
}

/// U54, UI-34: without the columns the cards have their room, and a window is still opened by its command.
#[test]
fn u54_the_buttons_are_hidden() {
    let project = with_t();
    let mut rt = opened(&project);
    let before = rect(&rt, EDITORS_KEY);
    command(&mut rt, TOGGLE_BARS);
    wait_until(&mut rt, "no buttons", |s| !s.shell.places.options.has_bars);
    settle(&mut rt, 40);
    assert!(rt.find(stripes::LEFT_KEY).is_none() && rt.find(stripes::RIGHT_KEY).is_none());
    let card = rect(&rt, place_key(Dock::Left));
    assert!(near(card[0], look::ISLAND_MARGIN), "{card:?}");
    let after = rect(&rt, EDITORS_KEY);
    assert!(near(after[2], before[2] + look::STRIPE_WIDTH * 2.));
    let room = rt.state.shell.room.get();
    assert!(near(room.width, crate::window::SIZE.0 - look::ISLAND_GAP));
    crate::shell::run_command(&rt.state, &plugin::toggle("t.bottom"));
    wait_until(&mut rt, "the window at the bottom", |s| {
        s.shell.places.is_shown("t.bottom")
    });
}

/// U54, UI-32: in the widescreen layout the sides go down to the status bar and the bottom is as wide as the editors; a
/// window of the bottom that is maximized still has all the room.
#[test]
fn u54_the_sides_have_the_corners() {
    let usual = with_t();
    let mut rt = opened(&usual);
    show(&mut rt, "t.bottom");
    let (side, bottom) = (
        rect(&rt, place_key(Dock::Left)),
        rect(&rt, place_key(Dock::Bottom)),
    );
    assert!(side[1] + side[3] < bottom[1], "the bottom has the corners");

    let project = with("ui.widescreen-tool-windows = true\n");
    let mut rt = opened(&project);
    show(&mut rt, "t.bottom");
    let (side, bottom) = (
        rect(&rt, place_key(Dock::Left)),
        rect(&rt, place_key(Dock::Bottom)),
    );
    let editors = rect(&rt, EDITORS_KEY);
    assert!(near(side[1] + side[3], bottom[1] + bottom[3]));
    assert!(near(bottom[0], editors[0]) && near(bottom[2], editors[2]));
    assert!(near(editors[1] + editors[3] + look::ISLAND_GAP, bottom[1]));

    click(&mut rt, &title_key("t.bottom"));
    settle(&mut rt, 2);
    command(&mut rt, MAXIMIZE);
    let card = rect(&rt, place_key(Dock::Bottom));
    let right = rect(&rt, stripes::RIGHT_KEY);
    assert!(near(card[0], side[0]) && near(card[1], side[1]), "{card:?}");
    assert!(near(card[0] + card[2], right[0] - look::ISLAND_MARGIN));
    assert!(near(card[1] + card[3], side[1] + side[3]), "{card:?}");
}

/// U54, UI-32: two windows of the left side stand beside one another, and the line between them moves along the side.
#[test]
fn u54_two_windows_beside_one_another() {
    let project = with("ui.side-by-side-left = true\n");
    let mut rt = opened(&project);
    let alone = rect(&rt, place_key(Dock::Left));
    rt.update(|s, _| {
        let below = Slot::second(Dock::Left);
        s.shell.places.move_to("t.left2", below, None);
    });
    show(&mut rt, "t.left2");
    let first = rect(&rt, place_key(Dock::Left));
    let second = rect(&rt, slot_key(Slot::second(Dock::Left)));
    assert!(near(first[1], second[1]) && near(first[3], second[3]));
    assert!(near(first[3], alone[3]), "as high as one");
    assert!(near(first[0] + first[2] + look::ISLAND_GAP, second[0]));
    assert!((first[2] - second[2]).abs() < 2. && (first[2] - alone[2]).abs() < 4.);

    let line = rt.find(line_key(Dock::Left)).expect("the line");
    rt.pointer_down(line.0, line.1);
    rt.pointer_move(line.0 + 10., line.1);
    rt.pointer_move(line.0 + 50., line.1);
    rt.pointer_up(line.0 + 50., line.1);
    settle(&mut rt, 40);
    let moved = rect(&rt, place_key(Dock::Left));
    assert!((moved[2] - first[2] - 50.).abs() < 2., "{moved:?}");
}

/// U54, UI-35: the commands hide the sides, or the bottom.
#[test]
fn u54_the_commands_hide_the_sides_or_the_bottom() {
    let project = with_t();
    let mut rt = opened(&project);
    show(&mut rt, "t.bottom");
    assert_eq!(rt.state.shell.shown, ["t.left", "t.bottom", "t.right"]);
    command(&mut rt, HIDE_SIDES);
    assert_eq!(rt.state.shell.shown, ["t.bottom"]);
    show(&mut rt, "t.left");
    command(&mut rt, HIDE_BOTTOM);
    assert_eq!(rt.state.shell.shown, ["t.left"]);
}
