//! The rules of the places, without a window: the ones the window on GPUI of `main` had (`main_window.rs`,
//! `main_window/places.rs` and the tests of `crates/app/tests/shell/tool_windows.rs` there).

use webcyclone_core::api::tool_windows::Dock;

use super::*;

fn window(id: &str, dock: Dock, open_at_start: bool) -> Window {
    Window {
        id: id.into(),
        dock,
        open_at_start,
        third_party: false,
    }
}

/// Project and Structure at the left, Project open at the start; Terminal at the bottom, not; Notes at the right.
fn registry() -> Vec<Window> {
    vec![
        window("project", Dock::Left, true),
        window("structure", Dock::Left, false),
        window("terminal", Dock::Bottom, false),
        window("notes", Dock::Right, true),
    ]
}

const ROOM: Room = Room {
    width: 1200.,
    height: 760.,
};

fn synced() -> Places {
    let mut places = Places::default();
    places.sync(&registry(), 0.);
    places
}

/// RU-3, UI-2: a place has the windows of its side in the order of the registry, the first in front; the place opens
/// at the start when its first window says so; a place without windows is not shown.
#[test]
fn ru3_ui2_a_place_has_the_windows_of_its_side_and_opens_as_its_first_says() {
    let places = synced();
    let ids = |dock| -> Vec<&str> {
        places
            .windows(dock)
            .iter()
            .map(|window| window.id.as_str())
            .collect()
    };
    assert_eq!(ids(Dock::Left), ["project", "structure"]);
    assert_eq!(ids(Dock::Bottom), ["terminal"]);
    assert_eq!(places.shown(Dock::Left), Some("project"));
    assert_eq!(places.front(Dock::Bottom), Some("terminal"));
    assert!(!places.is_open(Dock::Bottom), "open-at-start is false");
    assert!(places.is_open(Dock::Right));
    assert_eq!(places.size(Dock::Left), look::SIDE_PLACE_WIDTH);
    assert_eq!(places.size(Dock::Bottom), look::BOTTOM_PLACE_HEIGHT);
    let empty = Places::default();
    assert!(!empty.is_open(Dock::Left));
}

/// RU-3, UI-2: show brings a window to the front and opens its place; the focus goes into it only when asked, and then
/// it is the last tool window with the focus.
#[test]
fn ru3_ui2_show_brings_a_window_to_the_front_and_opens_its_place() {
    let mut places = synced();
    assert_eq!(places.show("structure", false), None);
    assert_eq!(places.shown(Dock::Left), Some("structure"));
    assert_eq!(places.last(), None);
    assert_eq!(
        places.show("terminal", true),
        Some(MoveFocus::ToolWindow("terminal".into()))
    );
    assert!(places.is_open(Dock::Bottom));
    assert_eq!(places.last(), Some("terminal"));
    assert_eq!(places.show("nowhere", true), None, "an unknown window");
}

/// RU-3, UI-11: toggle hides a window that is shown with the focus, and shows one that is hidden or shown without the
/// focus; hiding sends the focus to the editors.
#[test]
fn ru3_ui11_toggle_hides_a_window_with_the_focus_and_shows_one_without() {
    let mut places = synced();
    // Shown, the focus elsewhere: shown again, with the focus.
    assert_eq!(
        places.toggle("project", true),
        Some(MoveFocus::ToolWindow("project".into()))
    );
    assert!(places.is_open(Dock::Left));
    places.focus_moved(Focus::ToolWindow("project".into()));
    assert_eq!(places.toggle("project", true), Some(MoveFocus::Editors));
    assert!(!places.is_open(Dock::Left));
    assert_eq!(places.front(Dock::Left), Some("project"), "the front stays");
    // Hidden: shown.
    places.focus_moved(Focus::Editors);
    places.toggle("project", false);
    assert!(places.is_open(Dock::Left));
    // Another window of the place: brought to the front, the place stays open.
    places.focus_moved(Focus::ToolWindow("project".into()));
    places.toggle("structure", true);
    assert_eq!(places.shown(Dock::Left), Some("structure"));
}

/// RU-3, UI-2: Hide Active Tool Window hides the window with the focus, else the one that had it last; the focus goes
/// to the editors only from the window that had it. Nothing is hidden when that window is hidden already.
#[test]
fn ru3_ui2_hide_active_hides_the_window_with_the_focus_or_the_last_one() {
    let mut places = synced();
    assert_eq!(places.hide_active(), None, "no window had the focus");
    assert!(places.is_open(Dock::Left));
    places.focus_moved(Focus::ToolWindow("project".into()));
    assert_eq!(places.hide_active(), Some(MoveFocus::Editors));
    assert!(!places.is_open(Dock::Left));
    places.show("project", false);
    places.focus_moved(Focus::Editors);
    assert_eq!(places.hide_active(), None, "the focus was not there");
    assert!(!places.is_open(Dock::Left), "but the last one is hidden");
    assert_eq!(places.hide_active(), None);
}

/// RU-3, UI-2: Hide All Tool Windows hides every shown place and, when none is shown, shows again the ones it hid —
/// not one the person hid before.
#[test]
fn ru3_ui2_hide_all_hides_the_shown_places_and_shows_them_again() {
    let mut places = synced();
    places.show("terminal", false);
    places.toggle("notes", false);
    places.focus_moved(Focus::ToolWindow("notes".into()));
    places.toggle("notes", false);
    assert!(!places.is_open(Dock::Right), "the person hid it");
    places.focus_moved(Focus::ToolWindow("terminal".into()));
    assert_eq!(places.hide_all(), Some(MoveFocus::Editors));
    assert!(SIDES.iter().all(|dock| !places.is_open(*dock)));
    places.focus_moved(Focus::Editors);
    assert_eq!(places.hide_all(), None);
    assert!(places.is_open(Dock::Left));
    assert!(places.is_open(Dock::Bottom));
    assert!(!places.is_open(Dock::Right), "hidden before Hide All");
}

/// RU-3, UI-2: Jump to Last Tool Window shows the window that had the focus last and gives it the focus again.
#[test]
fn ru3_ui2_jump_to_last_tool_window_shows_it_with_the_focus() {
    let mut places = synced();
    assert_eq!(places.jump_to_last(), None);
    places.focus_moved(Focus::ToolWindow("terminal".into()));
    places.focus_moved(Focus::Editors);
    places.hide_all();
    assert_eq!(
        places.jump_to_last(),
        Some(MoveFocus::ToolWindow("terminal".into()))
    );
    assert!(places.is_open(Dock::Bottom));
}

/// RU-3, UI-2: the keys stretch the place of the window with the focus by 24 points until the editors keep 240 beside
/// the other side place, and shrink it down to the smallest size; the size stays while the place is hidden.
#[test]
fn ru3_ui2_the_keys_stretch_and_shrink_the_place_with_the_focus() {
    let mut places = synced();
    assert!(!places.resize_focused(RESIZE_STEP, ROOM), "no focus");
    places.focus_moved(Focus::ToolWindow("project".into()));
    assert!(places.resize_focused(RESIZE_STEP, ROOM));
    assert_eq!(
        places.size(Dock::Left),
        look::SIDE_PLACE_WIDTH + RESIZE_STEP
    );
    // 1200 less the right place (280) less the editors (240).
    while places.resize_focused(RESIZE_STEP, ROOM) {}
    assert_eq!(places.size(Dock::Left), 1200. - 280. - EDITORS_AT_LEAST);
    while places.resize_focused(-RESIZE_STEP, ROOM) {}
    assert_eq!(places.size(Dock::Left), SMALLEST);
    places.toggle("project", false);
    assert!(!places.is_open(Dock::Left));
    places.toggle("project", false);
    assert_eq!(places.size(Dock::Left), SMALLEST, "kept while hidden");
    // A place bigger than the room allows stays as it is when stretched, and is drawn smaller.
    let small = Room {
        width: 700.,
        height: 500.,
    };
    places.focus_moved(Focus::ToolWindow("terminal".into()));
    places.show("terminal", true);
    assert!(places.drag_to(Dock::Bottom, 400., ROOM));
    assert!(!places.resize_focused(RESIZE_STEP, small));
    assert_eq!(places.size(Dock::Bottom), 400.);
    assert_eq!(
        places.drawn_size(Dock::Bottom, small),
        500. - EDITORS_AT_LEAST
    );
}

/// RU-3, UI-2: the edge drags a shown place within its bounds; a hidden place has no edge to drag.
#[test]
fn ru3_ui2_the_edge_drags_a_place_within_its_bounds() {
    let mut places = synced();
    assert!(places.drag_to(Dock::Left, 333., ROOM));
    assert_eq!(places.size(Dock::Left), 333.);
    assert!(places.drag_to(Dock::Left, 10., ROOM));
    assert_eq!(places.size(Dock::Left), SMALLEST);
    places.drag_to(Dock::Left, 5000., ROOM);
    assert_eq!(places.size(Dock::Left), places.most(Dock::Left, ROOM));
    assert!(!places.drag_to(Dock::Bottom, 300., ROOM), "hidden");
    assert!(!places.drag_to(Dock::Left, f32::NAN, ROOM));
}

/// RU-3, docs/decisions/0090: a window that comes again finds its place as the person left it, not as `open-at-start`
/// says; a place that lost its windows keeps its size and whether it was shown for the ones that come back.
#[test]
fn ru3_a_window_that_comes_again_finds_its_place_as_the_person_left_it() {
    let mut places = synced();
    places.focus_moved(Focus::ToolWindow("project".into()));
    places.drag_to(Dock::Left, 300., ROOM);
    places.toggle("project", false);
    assert!(!places.is_open(Dock::Left));
    // The plugin of the left windows goes away…
    let without: Vec<Window> = registry()
        .into_iter()
        .filter(|window| window.dock != Dock::Left)
        .collect();
    places.sync(&without, 1.);
    assert!(places.windows(Dock::Left).is_empty());
    let left = places.place_states();
    assert!(left.contains(&PlaceState {
        location: Dock::Left,
        is_open: false,
        size: 300.,
        front: Some("project".into()),
    }));
    // …and comes back much later: hidden, as the person left it, of the same size.
    places.sync(&registry(), 100.);
    assert!(!places.is_open(Dock::Left));
    assert_eq!(places.size(Dock::Left), 300.);
    // A new window opens its place at its first appearance.
    let mut more = registry();
    more.push(window("outline", Dock::Right, true));
    places.sync(&more, 101.);
    assert!(places.is_open(Dock::Right));
}

/// RU-3: a window that went while it was shown and comes back soon — its plugin was loaded again — is shown again;
/// the focus leaves a window that goes.
#[test]
fn ru3_a_window_that_comes_back_soon_is_shown_again() {
    let mut places = synced();
    places.show("structure", true);
    places.focus_moved(Focus::ToolWindow("structure".into()));
    let without: Vec<Window> = registry()
        .into_iter()
        .filter(|window| window.id != "structure")
        .collect();
    assert_eq!(places.sync(&without, 10.), Some(MoveFocus::Editors));
    assert_eq!(places.shown(Dock::Left), Some("project"));
    places.sync(&registry(), 12.);
    assert_eq!(places.shown(Dock::Left), Some("structure"));
    // Not when it comes back after WENT_SHOWN_FOR.
    places.sync(&without, 20.);
    places.sync(&registry(), 20. + WENT_SHOWN_FOR + 1.);
    assert_eq!(places.shown(Dock::Left), Some("project"));
}

/// RU-3, REL-3: the states of the places are put back as far as the windows are there; a front that is gone or in
/// another place is not taken, a size that is not one is not taken, a place hidden now sends the focus to the editors.
#[test]
fn ru3_rel3_places_are_put_back_as_far_as_their_windows_are_there() {
    let mut places = synced();
    places.focus_moved(Focus::ToolWindow("project".into()));
    let states = [
        PlaceState {
            location: Dock::Left,
            is_open: false,
            size: 320.,
            front: Some("terminal".into()),
        },
        PlaceState {
            location: Dock::Bottom,
            is_open: true,
            size: f32::NAN,
            front: Some("terminal".into()),
        },
    ];
    assert_eq!(
        places.restore(&states, &["old".into()]),
        Some(MoveFocus::Editors)
    );
    assert!(!places.is_open(Dock::Left));
    assert_eq!(
        places.front(Dock::Left),
        Some("project"),
        "terminal is not at the left"
    );
    assert_eq!(places.size(Dock::Left), 320.);
    assert!(places.is_open(Dock::Bottom));
    assert_eq!(places.size(Dock::Bottom), look::BOTTOM_PLACE_HEIGHT);
    assert_eq!(places.known().first().map(String::as_str), Some("old"));
}

/// RU-3: the model keeps at most KNOWN_WINDOWS ids of windows, the ones seen longest ago go first.
#[test]
fn ru3_the_known_windows_are_bounded() {
    let mut places = Places::default();
    let many: Vec<Window> = (0..KNOWN_WINDOWS + 5)
        .map(|at| window(&format!("w{at}"), Dock::Left, false))
        .collect();
    places.sync(&many, 0.);
    assert_eq!(places.known().len(), KNOWN_WINDOWS);
    assert_eq!(places.known().first().map(String::as_str), Some("w5"));
}
