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
            .windows(Slot::first(dock))
            .iter()
            .map(|window| window.id.as_str())
            .collect()
    };
    assert_eq!(ids(Dock::Left), ["project", "structure"]);
    assert_eq!(ids(Dock::Bottom), ["terminal"]);
    assert_eq!(places.shown(Slot::first(Dock::Left)), Some("project"));
    assert_eq!(places.front(Slot::first(Dock::Bottom)), Some("terminal"));
    assert!(!places.is_side_open(Dock::Bottom), "open-at-start is false");
    assert!(places.is_side_open(Dock::Right));
    assert_eq!(places.size(Dock::Left), look::SIDE_PLACE_WIDTH);
    assert_eq!(places.size(Dock::Bottom), look::BOTTOM_PLACE_HEIGHT);
    let empty = Places::default();
    assert!(!empty.is_side_open(Dock::Left));
}

/// RU-3, UI-2: show brings a window to the front and opens its place; the focus goes into it only when asked, and then
/// it is the last tool window with the focus.
#[test]
fn ru3_ui2_show_brings_a_window_to_the_front_and_opens_its_place() {
    let mut places = synced();
    assert_eq!(places.show("structure", false), None);
    assert_eq!(places.shown(Slot::first(Dock::Left)), Some("structure"));
    assert_eq!(places.last(), None);
    assert_eq!(
        places.show("terminal", true),
        Some(MoveFocus::ToolWindow("terminal".into()))
    );
    assert!(places.is_side_open(Dock::Bottom));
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
    assert!(places.is_side_open(Dock::Left));
    places.focus_moved(Focus::ToolWindow("project".into()));
    assert_eq!(places.toggle("project", true), Some(MoveFocus::Editors));
    assert!(!places.is_side_open(Dock::Left));
    assert_eq!(
        places.front(Slot::first(Dock::Left)),
        Some("project"),
        "the front stays"
    );
    // Hidden: shown.
    places.focus_moved(Focus::Editors);
    places.toggle("project", false);
    assert!(places.is_side_open(Dock::Left));
    // Another window of the place: brought to the front, the place stays open.
    places.focus_moved(Focus::ToolWindow("project".into()));
    places.toggle("structure", true);
    assert_eq!(places.shown(Slot::first(Dock::Left)), Some("structure"));
}

/// R20: a menu over a window takes the focus, and the person still works in the window; not in the editors, nor in a palette
/// that came over them.
#[test]
fn r20_a_window_is_used_under_its_menu() {
    let mut places = synced();
    let window = || Focus::ToolWindow("project".into());
    assert!(!places.is_used("project"));
    for (focus, is_used) in [
        (window(), true),
        (Focus::Elsewhere, true),
        (Focus::Elsewhere, true),
        (window(), true),
        (Focus::Editors, false),
        (Focus::Elsewhere, false),
    ] {
        places.focus_moved(focus.clone());
        assert_eq!(places.is_used("project"), is_used, "{focus:?}");
        assert!(!places.is_used("structure"));
    }
}

/// RU-3, UI-2: Hide Active Tool Window hides the window with the focus, else the one that had it last; the focus goes
/// to the editors only from the window that had it. Nothing is hidden when that window is hidden already.
#[test]
fn ru3_ui2_hide_active_hides_the_window_with_the_focus_or_the_last_one() {
    let mut places = synced();
    assert_eq!(places.hide_active(), None, "no window had the focus");
    assert!(places.is_side_open(Dock::Left));
    places.focus_moved(Focus::ToolWindow("project".into()));
    assert_eq!(places.hide_active(), Some(MoveFocus::Editors));
    assert!(!places.is_side_open(Dock::Left));
    places.show("project", false);
    places.focus_moved(Focus::Editors);
    assert_eq!(places.hide_active(), None, "the focus was not there");
    assert!(
        !places.is_side_open(Dock::Left),
        "but the last one is hidden"
    );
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
    assert!(!places.is_side_open(Dock::Right), "the person hid it");
    places.focus_moved(Focus::ToolWindow("terminal".into()));
    assert_eq!(places.hide_all(), Some(MoveFocus::Editors));
    assert!(SIDES.iter().all(|dock| !places.is_side_open(*dock)));
    places.focus_moved(Focus::Editors);
    assert_eq!(places.hide_all(), None);
    assert!(places.is_side_open(Dock::Left));
    assert!(places.is_side_open(Dock::Bottom));
    assert!(!places.is_side_open(Dock::Right), "hidden before Hide All");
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
    assert!(places.is_side_open(Dock::Bottom));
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
    assert!(!places.is_side_open(Dock::Left));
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
    assert!(!places.is_side_open(Dock::Left));
    // The plugin of the left windows goes away…
    let without: Vec<Window> = registry()
        .into_iter()
        .filter(|window| window.dock != Dock::Left)
        .collect();
    places.sync(&without, 1.);
    assert!(!places.has_windows(Dock::Left));
    let left = places.place_states();
    assert!(left.contains(&PlaceState {
        location: Dock::Left,
        is_open: false,
        size: 300.,
        front: Some("project".into()),
    }));
    // …and comes back much later: hidden, as the person left it, of the same size.
    places.sync(&registry(), 100.);
    assert!(!places.is_side_open(Dock::Left));
    assert_eq!(places.size(Dock::Left), 300.);
    // A new window opens its place at its first appearance.
    let mut more = registry();
    more.push(window("outline", Dock::Right, true));
    places.sync(&more, 101.);
    assert!(places.is_side_open(Dock::Right));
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
    assert_eq!(places.shown(Slot::first(Dock::Left)), Some("project"));
    places.sync(&registry(), 12.);
    assert_eq!(places.shown(Slot::first(Dock::Left)), Some("structure"));
    // Not when it comes back after WENT_SHOWN_FOR.
    places.sync(&without, 20.);
    places.sync(&registry(), 20. + WENT_SHOWN_FOR + 1.);
    assert_eq!(places.shown(Slot::first(Dock::Left)), Some("project"));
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
    assert!(!places.is_side_open(Dock::Left));
    assert_eq!(
        places.front(Slot::first(Dock::Left)),
        Some("project"),
        "terminal is not at the left"
    );
    assert_eq!(places.size(Dock::Left), 320.);
    assert!(places.is_side_open(Dock::Bottom));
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

fn ids(places: &Places, slot: Slot) -> Vec<&str> {
    let windows = places.windows(slot).iter();
    windows.map(|window| window.id.as_str()).collect()
}

const LEFT: Slot = Slot::first(Dock::Left);
const LEFT_BELOW: Slot = Slot::second(Dock::Left);
const RIGHT: Slot = Slot::first(Dock::Right);

/// U1: a window that is seen goes to another place in front of it, with its focus; the place it leaves closes and does not
/// show the next window. One that is hidden stays hidden, and what the other place shows stays in front.
#[test]
fn u1_a_window_moves_to_another_place_as_it_is() {
    let mut places = synced();
    places.focus_moved(Focus::ToolWindow("project".into()));
    let focus = places.move_to("project", RIGHT, None);
    assert_eq!(focus, Some(MoveFocus::ToolWindow("project".into())));
    assert_eq!(ids(&places, LEFT), ["structure"]);
    assert_eq!(ids(&places, RIGHT), ["notes", "project"]);
    assert_eq!(places.shown(RIGHT), Some("project"));
    assert_eq!(
        places.window("project").map(|it| it.dock),
        Some(Dock::Right)
    );
    assert!(!places.is_side_open(Dock::Left));
    assert_eq!(places.front(LEFT), Some("structure"));

    assert_eq!(places.move_to("structure", RIGHT, None), None);
    assert_eq!(places.shown(RIGHT), Some("project"), "structure is hidden");
    assert!(!places.has_windows(Dock::Left));
    assert_eq!(places.move_to("nowhere", RIGHT, None), None);
}

/// U1: a window goes before another one of its new place, and changes its order in its own; before itself nothing changes.
#[test]
fn u1_a_window_moves_before_another_one() {
    let mut places = synced();
    places.move_to("structure", LEFT, Some("project"));
    assert_eq!(ids(&places, LEFT), ["structure", "project"]);
    assert_eq!(
        places.shown(LEFT),
        Some("project"),
        "only the order changes"
    );
    places.move_to("structure", LEFT, None);
    assert_eq!(ids(&places, LEFT), ["project", "structure"]);
    places.move_to("structure", LEFT, Some("structure"));
    assert_eq!(ids(&places, LEFT), ["project", "structure"]);
    places.move_to("terminal", LEFT, Some("structure"));
    assert_eq!(ids(&places, LEFT), ["project", "terminal", "structure"]);
}

/// U1: a window stays where the person put it when its plugin goes and comes, also beside windows that come later.
#[test]
fn u1_a_moved_window_comes_back_to_its_new_place() {
    let mut places = synced();
    places.move_to("structure", RIGHT, Some("notes"));
    let without: Vec<Window> = registry()
        .into_iter()
        .filter(|window| window.id != "structure")
        .collect();
    places.sync(&without, 1.);
    assert_eq!(ids(&places, RIGHT), ["notes"]);
    // Another window is moved meanwhile: the one that is away keeps its place in the order.
    places.move_to("terminal", RIGHT, None);
    places.sync(&registry(), 100.);
    assert_eq!(ids(&places, LEFT), ["project"]);
    assert_eq!(ids(&places, RIGHT), ["notes", "terminal", "structure"]);
}

/// U2: the halves of a side are shown at once, each hides alone, and the edge of the side hides both.
#[test]
fn u2_two_windows_of_a_side_are_seen_at_once() {
    let mut places = synced();
    places.move_to("structure", LEFT_BELOW, None);
    places.show("structure", true);
    assert_eq!(places.shown(LEFT), Some("project"));
    assert_eq!(places.shown(LEFT_BELOW), Some("structure"));
    places.focus_moved(Focus::ToolWindow("structure".into()));
    assert_eq!(places.toggle("structure", true), Some(MoveFocus::Editors));
    assert_eq!(places.shown(LEFT), Some("project"), "the other half stays");
    assert_eq!(places.shown(LEFT_BELOW), None);
    places.show("structure", false);
    places.focus_moved(Focus::Editors);
    places.hide_all();
    assert!(!places.is_side_open(Dock::Left));
    places.hide_all();
    assert!(places.is_shown("project") && places.is_shown("structure"));
    assert!(places.hide_place(Dock::Left));
    assert!(!places.is_side_open(Dock::Left));
}

/// U2: the line between the halves stays within its bounds.
#[test]
fn u2_the_line_between_the_halves_has_bounds() {
    let mut places = synced();
    assert_eq!(places.share(Dock::Left), HALF);
    assert!(places.share_to(Dock::Left, 0.7));
    assert!(!places.share_to(Dock::Left, 0.7));
    places.share_to(Dock::Left, 0.);
    assert_eq!(places.share(Dock::Left), SMALLEST_SHARE);
    places.share_to(Dock::Left, 9.);
    assert_eq!(places.share(Dock::Left), 1. - SMALLEST_SHARE);
    assert!(!places.share_to(Dock::Left, f32::NAN));
    assert_eq!(places.share(Dock::Right), HALF);
}

/// U1, U2, REL-3: the next run has the windows where they were, whether their plugins come before the arrangement or after.
#[test]
fn u1_u2_the_next_run_has_the_windows_where_they_were() {
    let mut places = synced();
    places.move_to("structure", LEFT_BELOW, None);
    places.show("structure", false);
    places.move_to("notes", LEFT, Some("project"));
    places.share_to(Dock::Left, 0.3);
    let (kept, states) = (places.arrangement(), places.place_states());
    let known = places.known().to_vec();
    let is_the_same = |other: &Places| {
        for slot in SLOTS {
            assert_eq!(ids(other, slot), ids(&places, slot), "{slot:?}");
            assert_eq!(other.shown(slot), places.shown(slot), "{slot:?}");
        }
        assert_eq!(other.share(Dock::Left), 0.3);
    };
    let mut before = synced();
    before.arrange(&kept);
    before.restore(&states, &known);
    is_the_same(&before);
    let mut after = Places::default();
    after.arrange(&kept);
    after.restore(&states, &known);
    after.sync(&registry(), 0.);
    is_the_same(&after);
}

/// U1: a project where the person changed nothing opens its windows as before, and an arrangement that names a window twice
/// puts it where it is named first.
#[test]
fn u1_an_arrangement_without_changes_changes_nothing() {
    let mut places = synced();
    let before = places.clone();
    assert_eq!(places.arrangement(), Arrangement::default());
    places.arrange(&Arrangement::default());
    for slot in SLOTS {
        assert_eq!(ids(&places, slot), ids(&before, slot));
        assert_eq!(places.shown(slot), before.shown(slot));
    }
    let twice = vec!["project".to_owned(), "project".to_owned()];
    places.arrange(&Arrangement {
        orders: vec![(RIGHT, twice.clone()), (LEFT_BELOW, twice)],
        ..Arrangement::default()
    });
    assert_eq!(ids(&places, RIGHT), ["project", "notes"]);
    assert!(ids(&places, LEFT_BELOW).is_empty());
}

/// U1, REL-3: the window that was in front comes to the front though its plugin registers after another one of the place,
/// but not over a window that was shown meanwhile.
#[test]
fn u1_the_window_that_was_in_front_is_awaited() {
    let left = [PlaceState {
        location: Dock::Left,
        is_open: true,
        size: 300.,
        front: Some("structure".into()),
    }];
    let known = ["project".to_owned(), "structure".to_owned()];
    let project = [window("project", Dock::Left, true)];
    let mut places = Places::default();
    places.restore(&left, &known);
    places.sync(&project, 0.);
    assert_eq!(places.shown(LEFT), Some("project"));
    let mut shown = places.clone();
    places.sync(&registry(), 1.);
    assert_eq!(places.shown(LEFT), Some("structure"));
    shown.show("project", false);
    shown.sync(&registry(), 1.);
    assert_eq!(shown.shown(LEFT), Some("project"));
}

/// S7, UI-2, REL-3: the window that was in front is of a plugin that registers after the ones of the program: its place shows
/// no other window meanwhile, opens with it, and is kept for the next run when the plugin does not come. The person who
/// closes everything or shows another window has said what they want.
#[test]
fn s7_ui2_a_place_waits_for_the_window_of_a_late_plugin() {
    let bottom = Slot::first(Dock::Bottom);
    let left = PlaceState {
        location: Dock::Bottom,
        is_open: true,
        size: 300.,
        front: Some("board".into()),
    };
    let known = ["terminal".to_owned(), "board".to_owned()];
    let mut late = registry();
    late.push(window("board", Dock::Bottom, false));
    let restored = |left: &PlaceState| {
        let mut places = synced();
        places.restore(std::slice::from_ref(left), &known);
        assert_eq!(places.shown(bottom), None, "nobody asked for the terminal");
        places
    };
    let mut places = restored(&left);
    assert!(places.place_states().contains(&left), "for the next run");
    places.sync(&late, 1.);
    assert_eq!(places.shown(bottom), Some("board"));

    let mut places = restored(&left);
    places.hide_all();
    places.sync(&late, 1.);
    assert_eq!(places.shown(bottom), None);

    let mut places = restored(&left);
    places.show("terminal", false);
    places.sync(&late, 1.);
    assert_eq!(places.shown(bottom), Some("terminal"));

    let mut places = restored(&PlaceState {
        is_open: false,
        ..left
    });
    places.sync(&late, 1.);
    assert_eq!(places.shown(bottom), None, "it was hidden");
}

/// U3: the active window gets all the room and the focus; the command again, the text, another window and hiding give the
/// room back. A hidden window is not maximized.
#[test]
fn u3_a_window_has_all_the_room_until_the_person_goes_elsewhere() {
    let mut places = synced();
    assert_eq!(places.toggle_maximized(), None, "no window had the focus");
    places.focus_moved(Focus::ToolWindow("project".into()));
    places.focus_moved(Focus::Editors);
    let maximize = |places: &mut Places| {
        let focus = places.toggle_maximized();
        assert_eq!(focus, Some(MoveFocus::ToolWindow("project".into())));
        assert_eq!(places.maximized(), Some("project"));
        assert_eq!(places.seen(), ["project"]);
        places.focus_moved(Focus::ToolWindow("project".into()));
    };
    maximize(&mut places);
    assert!(!places.resize_focused(RESIZE_STEP, ROOM));
    assert_eq!(places.toggle_maximized(), None);
    assert_eq!(places.seen(), ["project", "notes"]);

    maximize(&mut places);
    places.focus_moved(Focus::Elsewhere);
    assert!(places.maximized().is_some(), "a palette takes the focus");
    places.focus_moved(Focus::Editors);
    assert_eq!(places.maximized(), None);

    maximize(&mut places);
    places.show("project", false);
    assert!(places.maximized().is_some());
    places.show("terminal", false);
    assert_eq!(places.maximized(), None);

    maximize(&mut places);
    places.hide("project");
    places.show("project", false);
    assert_eq!(places.maximized(), None, "it comes back as it was before");

    places.hide("project");
    assert_eq!(places.toggle_maximized(), None);
    assert_eq!(places.maximized(), None);
}

/// U25, UI-27: a tool window that has a window of the system leaves the front of its place, which closes, and keeps its
/// button; it is shown and hidden as any other one, and so are the others of its place.
#[test]
fn u25_a_window_of_the_system_leaves_the_place_to_the_others() {
    let mut places = synced();
    places.show("project", true);
    places.focus_moved(Focus::ToolWindow("project".into()));
    let focus = places.set_mode("project", ViewMode::Float);
    assert_eq!(focus, Some(MoveFocus::ToolWindow("project".into())));
    assert!(places.is_shown("project") && places.is_away("project"));
    assert!(!places.is_side_open(Dock::Left), "the place closes");
    assert_eq!(ids(&places, LEFT), ["project", "structure"]);
    assert_eq!(places.front(LEFT), Some("structure"));
    assert_eq!(places.seen(), ["notes", "project"]);

    places.show("structure", false);
    assert_eq!(places.shown(LEFT), Some("structure"));
    assert!(places.is_shown("project"), "both are seen");
    assert_eq!(places.hide("project"), Some(MoveFocus::Editors));
    assert!(!places.is_shown("project"));
    assert_eq!(places.shown(LEFT), Some("structure"));
    places.toggle("project", false);
    assert!(places.is_shown("project"));

    // Hide All is about the room of the editors; the size and the whole room are of the places.
    places.focus_moved(Focus::ToolWindow("project".into()));
    assert_eq!(places.hide_all(), None);
    assert_eq!(places.seen(), ["project"]);
    assert!(!places.resize_focused(RESIZE_STEP, ROOM));
    places.toggle_maximized();
    assert_eq!(places.maximized(), None);

    // Moved, it stays in its window; back in a place, it is in front there.
    places.move_to("project", RIGHT, None);
    assert!(places.is_shown("project") && !places.is_side_open(Dock::Right));
    places.set_mode("project", ViewMode::Pinned);
    assert_eq!(places.shown(RIGHT), Some("project"));
    assert!(places.away().next().is_none());
}

/// U25: a place whose only window has a window of the system is not open, whatever was said of it, and a hidden window
/// changes its mode without being shown.
#[test]
fn u25_a_place_without_a_window_to_show_is_not_open() {
    let mut places = synced();
    places.set_mode("terminal", ViewMode::Window);
    assert!(!places.is_shown("terminal"));
    let state = PlaceState {
        location: Dock::Bottom,
        is_open: true,
        size: 200.,
        front: Some("terminal".into()),
    };
    places.restore(&[state], &[]);
    assert!(!places.is_side_open(Dock::Bottom));
    assert_eq!(places.front(Slot::first(Dock::Bottom)), None);
    places.set_mode("terminal", ViewMode::Undocked);
    assert!(!places.is_shown("terminal"));
    places.show("terminal", false);
    assert!(places.is_over(Dock::Bottom));
}

/// U25, REL-3: the modes, the open windows and where they were are kept, also for a window whose plugin comes later.
#[test]
fn u25_the_modes_are_kept() {
    let mut places = synced();
    places.set_mode("project", ViewMode::Window);
    places.set_mode("structure", ViewMode::Unpinned);
    let bounds = [10., 20., 500., 400.];
    assert!(places.moved_away_to("project", bounds));
    assert!(!places.moved_away_to("project", bounds));
    let (kept, states) = (places.arrangement(), places.place_states());

    let mut next = Places::default();
    next.arrange(&kept);
    next.restore(&states, &[]);
    assert!(next.away().next().is_none(), "its plugin is not there yet");
    next.sync(&registry(), 0.);
    let away: Vec<_> = next.away().collect();
    assert_eq!(away.len(), 1);
    assert_eq!(
        (away[0].id.as_str(), away[0].bounds),
        ("project", Some(bounds))
    );
    assert!(!next.is_side_open(Dock::Left));
    assert_eq!(next.mode("structure"), ViewMode::Unpinned);
    // Where the window was is known when it gets one again.
    next.set_mode("project", ViewMode::Pinned);
    next.set_mode("project", ViewMode::Float);
    assert_eq!(next.away().next().and_then(|it| it.bounds), Some(bounds));
    next.arrange(&Arrangement::default());
    assert_eq!(next.mode("project"), ViewMode::Pinned);
}

/// U54, UI-25, UI-26: a window that is not pinned hides when the focus goes to something else, but not for a palette or a
/// menu over it; a pinned one stays.
#[test]
fn u54_a_window_that_is_not_pinned_hides_when_the_focus_leaves() {
    for mode in [ViewMode::Unpinned, ViewMode::Undocked] {
        let mut places = synced();
        places.set_mode("project", mode);
        let project = Focus::ToolWindow("project".into());
        places.focus_moved(project.clone());
        places.focus_moved(Focus::Elsewhere);
        assert!(places.is_shown("project"), "{mode:?}: a palette");
        places.focus_moved(project.clone());
        places.focus_moved(project.clone());
        assert!(places.is_shown("project"));
        places.focus_moved(Focus::Editors);
        assert!(!places.is_shown("project"), "{mode:?}: the text");
        // The focus is nowhere for a moment between a window and the text.
        places.show("project", false);
        places.focus_moved(project.clone());
        places.focus_moved(Focus::Elsewhere);
        places.focus_moved(Focus::Elsewhere);
        places.focus_moved(Focus::Editors);
        assert!(!places.is_shown("project"), "{mode:?}: the text at last");
        places.show("project", false);
        places.focus_moved(project);
        places.focus_moved(Focus::ToolWindow("notes".into()));
        assert!(!places.is_shown("project"), "{mode:?}: another window");
        assert!(places.is_shown("notes"));
    }
}

/// U54, UI-26: a side over the editors takes nothing of the room that the others share; one that is not pinned does.
#[test]
fn u54_a_side_over_the_editors_takes_no_room() {
    let mut places = synced();
    let docked = places.taken(Dock::Left, ROOM);
    assert!(docked > 0.);
    assert_eq!(docked, places.drawn_size(Dock::Left, ROOM));
    places.set_mode("project", ViewMode::Undocked);
    assert!(places.is_shown("project") && places.is_over(Dock::Left));
    assert_eq!(places.taken(Dock::Left, ROOM), 0.);
    places.set_mode("project", ViewMode::Unpinned);
    assert_eq!(places.taken(Dock::Left, ROOM), docked);
}

/// U12 with UI-2: a hidden window that came first, as Notifications does, does not keep the place of one that is open at the
/// start closed: neither for a new project, nor for one that had that window open before the first was there.
#[test]
fn u12_a_hidden_window_that_comes_first_leaves_the_place_to_the_one_of_the_start() {
    let bell = window("bell", Dock::Right, false);
    let own = window("own", Dock::Right, true);
    let late = window("late", Dock::Right, true);
    let mut places = Places::default();
    places.sync(std::slice::from_ref(&bell), 0.);
    assert!(!places.is_side_open(Dock::Right));
    places.sync(&[bell.clone(), own.clone()], 0.);
    assert_eq!(places.shown(RIGHT), Some("own"));
    places.sync(&[bell.clone(), own.clone(), late.clone()], 0.);
    assert_eq!(places.shown(RIGHT), Some("own"), "the first of them stays");

    // The person closed it before the other came.
    let mut places = Places::default();
    places.sync(std::slice::from_ref(&bell), 0.);
    places.show("bell", false);
    places.hide("bell");
    places.sync(&[bell.clone(), late], 0.);
    assert!(!places.is_side_open(Dock::Right));

    for was_open in [true, false] {
        let mut places = Places::default();
        let state = PlaceState {
            location: Dock::Right,
            is_open: was_open,
            size: 300.,
            front: Some("own".into()),
        };
        places.restore(&[state], &["own".into()]);
        places.sync(std::slice::from_ref(&bell), 0.);
        assert!(!places.is_side_open(Dock::Right), "nobody asked for it");
        places.sync(&[bell.clone(), own.clone()], 0.);
        assert_eq!(places.shown(RIGHT), was_open.then_some("own"));
    }
}

/// U54, UI-31: with the choice each window has the size it was given, and the side keeps its own for the others; without it
/// the size is of the side again.
#[test]
fn u54_a_window_has_a_size_of_its_own() {
    let mut places = synced();
    places.options.has_own_sizes = true;
    places.show("project", false);
    assert!(places.drag_to(Dock::Left, 420., ROOM));
    assert!(!places.drag_to(Dock::Left, 420., ROOM));
    places.show("structure", false);
    let usual = default_size(Dock::Left);
    assert_eq!(places.size(Dock::Left), usual, "it has none yet");
    places.focus_moved(Focus::ToolWindow("structure".into()));
    assert!(places.resize_focused(RESIZE_STEP, ROOM));
    assert_eq!(places.size(Dock::Left), usual + RESIZE_STEP);
    places.show("project", false);
    assert_eq!(places.size(Dock::Left), 420.);
    let states = places.place_states();
    assert!(states.iter().all(|state| state.size != 420.));

    let kept = places.arrangement();
    let mut next = synced();
    next.options.has_own_sizes = true;
    next.arrange(&kept);
    next.show("project", false);
    assert_eq!(next.size(Dock::Left), 420.);
    next.options.has_own_sizes = false;
    assert_eq!(next.size(Dock::Left), usual);
    next.arrange(&Arrangement::default());
    next.options.has_own_sizes = true;
    assert_eq!(next.size(Dock::Left), usual);
}

/// U54, UI-32: two windows beside one another have the width of one each, as far as the editors have their room.
#[test]
fn u54_two_windows_beside_one_another_are_twice_as_wide() {
    let mut places = synced();
    places.options.is_beside_left = true;
    places.hide("notes");
    let one = places.size(Dock::Left);
    places.move_to("structure", Slot::second(Dock::Left), None);
    places.show("project", false);
    assert_eq!(places.drawn_size(Dock::Left, ROOM), one);
    places.show("structure", true);
    places.focus_moved(Focus::ToolWindow("structure".into()));
    assert_eq!(places.drawn_size(Dock::Left, ROOM), one * 2.);
    assert_eq!(places.taken(Dock::Left, ROOM), one * 2.);
    assert!(places.drag_to(Dock::Left, one * 2. + 40., ROOM));
    assert_eq!(places.size(Dock::Left), one + 20.);
    assert!(places.drag_to(Dock::Left, 10., ROOM));
    assert_eq!(places.size(Dock::Left), SMALLEST);
    assert!(places.is_in_a_row(Dock::Bottom) && !places.is_in_a_row(Dock::Right));
}

/// U54, UI-35: Hide Side and Hide Bottom hide what is there, and the focus leaves only what is hidden.
#[test]
fn u54_the_sides_and_the_bottom_are_hidden_apart() {
    let mut places = synced();
    places.show("project", false);
    places.show("terminal", true);
    places.focus_moved(Focus::ToolWindow("terminal".into()));
    assert_eq!(places.hide_sides(&[Dock::Left, Dock::Right]), None);
    assert_eq!(places.seen(), ["terminal"]);
    let moved = places.hide_sides(&[Dock::Bottom]);
    assert_eq!(moved, Some(MoveFocus::Editors));
    assert!(places.seen().is_empty());
}
