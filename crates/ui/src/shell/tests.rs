//! The tests of the shell (RU-3, RU-8): on `rune::Runtime` without a window, with the core on a temporary project
//! (`crate::testing`) and the plugins of `plugin`. The names keep the requirement of `main` the test carries over
//! (`ui2_`, `ui11_`, `pl9_`…) after the one of stage R.

mod plugin;

use std::sync::atomic::Ordering;

use rune::{Color, Key, KeyEvent, Mods, Runtime};
use webcyclone_core::{
    HIDES_AFTER, ShownOperation, ShownText,
    api::{
        errors::ApiError,
        notifications::Notifications as _,
        status_bar::{Status, StatusBar as _, StatusLevel},
        texts::{Message as Text, MessageArgument},
        tool_windows::Dock,
    },
};

use super::{
    Focus, cards,
    frame::{self, EDITORS_KEY, edge_key, glow_key, place_key},
    places::{self, EDITORS_AT_LEAST, RESIZE_STEP},
    status_bar, stripes, title_bar,
};
use crate::{
    look, plugin as ui,
    testing::{TestProject, click, element, headless, open_file, rect, settle, wait_until},
    window::{self, State},
};

/// The window of a project with the plugin `t`, as it opened.
fn opened(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 2);
    rt
}

fn with_t() -> TestProject {
    TestProject::new().with_plugins(plugin::register, |_, _| (Vec::new(), Vec::new()))
}

/// Runs a command of the window as the plugin `ui` would ask it, and lets the springs settle.
fn command(rt: &mut Runtime<State>, command: &str) {
    rt.update(|s, tx| {
        let ran = window::run_command(s, command, Vec::new(), tx);
        assert_eq!(ran, Ok(()), "{command}");
    });
    settle(rt, 40);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    settle(rt, 2);
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

/// RU-3: the underlay is one system material, with the tint of the theme as a layer of its own above it; without the
/// material (the scene `flat`) the underlay is the flat color of the theme and no native view is asked for.
#[test]
fn ru3_the_underlay_is_one_system_material_with_the_tint_above_it() {
    let project = TestProject::new();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 2);
    assert_eq!(
        rt.system_materials().len(),
        1,
        "one material under every island"
    );
    assert!(
        rt.presented("underlay-tint").is_some(),
        "the tint lies over the material"
    );
    rt.update(|s, _| s.material = false);
    settle(&mut rt, 2);
    assert_eq!(rt.system_materials().len(), 0);
    assert!(rt.presented("underlay-tint").is_none());
}

/// RU-3: the appearance of the window follows the theme, so that the material is not dark under a light theme.
#[test]
fn ru3_the_window_asks_the_appearance_of_its_theme() {
    let project = TestProject::new();
    let mut rt = headless(State::opening(project.startup(), None), false);
    settle(&mut rt, 1);
    assert_eq!(rt.state.scheme_dark, Some(false));
    rt.update(|s, _| s.look = crate::theme::Look::standard(true));
    settle(&mut rt, 1);
    assert_eq!(rt.state.scheme_dark, Some(true));
}

/// RU-3, UI-5 (the owner on question 1 of R0): without a theme in the settings the window looks as the system does, a
/// window without a project too; when the system changes, the window changes with it, its appearance too. The first frame
/// on a dark system is not light.
#[test]
fn ru3_ui5_without_a_theme_the_window_follows_the_appearance_of_the_system() {
    let project = TestProject::new();
    for state in [
        State::opening(project.startup(), None),
        State::without_project(None),
    ] {
        let mut rt = headless(state, true);
        assert!(
            rt.find("status-bar").is_none(),
            "the first frame waits for the look of the dark system"
        );
        settle(&mut rt, 1);
        assert!(rt.find("status-bar").is_some());
        assert!(rt.state.look.dark);
        assert_eq!(rt.state.scheme_dark, Some(true));
        rt.set_system_dark(false);
        settle(&mut rt, 2);
        assert!(!rt.state.look.dark, "the system became light");
        assert_eq!(rt.state.scheme_dark, Some(false));
        rt.set_system_dark(true);
        settle(&mut rt, 2);
        assert!(rt.state.look.dark, "and dark again");
        assert_eq!(rt.state.scheme_dark, Some(true));
    }
    // On a light system the first frame is the window.
    let rt = headless(State::without_project(None), false);
    assert!(rt.find("status-bar").is_some());
}

/// RU-9: the look of a scene stays, whatever the system is: the pictures of a scene are the same on every computer.
#[test]
fn ru9_the_look_of_a_scene_does_not_follow_the_system() {
    let project = TestProject::new();
    let mut state = State::opening(project.startup(), None);
    crate::window::set_dark(&mut state, false);
    let mut rt = headless(state, true);
    assert!(rt.find("status-bar").is_some(), "no frame waits");
    settle(&mut rt, 3);
    assert!(!rt.state.look.dark);
    assert_eq!(rt.state.scheme_dark, Some(false));
}

/// RU-5, UI-2: Escape in a tool window gives the focus to the text of the document in front, so that the next letter is
/// typed into it.
#[test]
fn ru5_ui2_escape_in_a_tool_window_goes_back_to_the_text() {
    let project = with_t().file("a.txt", "one");
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    click(&mut rt, place_key(Dock::Left));
    assert!(rt.state.shell.places.has_focus("t.left"));
    key(&mut rt, Key::Escape);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    key(&mut rt, Key::Text("x".into()));
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.text, "xone");
}

/// RU-2, UI-8: a window without a project has the button that opens one.
#[test]
fn ru2_a_window_without_a_project_offers_to_open_one() {
    let mut rt = headless(State::without_project(None), false);
    settle(&mut rt, 1);
    assert!(rt.find("open-project").is_some());
    assert!(rt.find("islands").is_none());
    // Without a way to open a project the button does nothing.
    click(&mut rt, "open-project");
    assert!(rt.state.project.is_none());
}

/// UI-8: a dialog that cannot be shown says so — under the button of the window without a project, in a card over a
/// project —, with another way to open one, and the button asks again. Before, the button did nothing at all.
#[test]
fn ru2_ui8_a_dialog_that_cannot_be_shown_says_so() {
    let refuse = |rt: &mut Runtime<State>| {
        rt.update(frame::open_project);
        settle(rt, 1);
        assert!(rt.file_dialog().is_some(), "it is asked for");
        rt.refuse_file_dialog("no dialogs here");
        settle(rt, 2);
    };
    let says = |error: &ApiError| {
        let said = crate::messages::error_line(error);
        for text in ["no dialogs here", "open -a WebCyclone"] {
            assert!(said.contains(text), "{text}: {said}");
        }
    };
    let mut rt = headless(State::without_project(Some(|_| unreachable!())), false);
    settle(&mut rt, 1);
    refuse(&mut rt);
    says(rt.state.open_error.as_ref().expect("under the button"));
    click(&mut rt, "open-project");
    assert!(rt.file_dialog().is_some(), "it asks again");

    let project = with_t();
    let mut rt = opened(&project);
    rt.state.opening = Some(|_| unreachable!());
    refuse(&mut rt);
    let card = rt.state.shell.messages.last().expect("a card");
    says(&card.errors[0]);
}

/// RU-3, UI-16, UI-2: the cards lie between the stripes with a band of 3 and gaps of 6, the side places of their sizes
/// with the band, the bottom place across the width between the stripes and the side places above it; a hidden place
/// takes no room.
#[test]
fn ru3_ui16_ui2_the_places_lie_around_the_editors_with_their_bands_and_gaps() {
    let project = with_t();
    let mut rt = opened(&project);
    let (width, height) = window::SIZE;
    let (margin, gap) = (look::ISLAND_MARGIN, look::ISLAND_GAP);
    let top = look::TITLE_BAR_HEIGHT + margin;
    let bottom = height - look::STATUS_BAR_HEIGHT - margin;
    assert_eq!(rect(&rt, stripes::LEFT_KEY)[2], look::STRIPE_WIDTH);
    let left = rect(&rt, place_key(Dock::Left));
    assert!(near(left[0], look::STRIPE_WIDTH + margin), "{left:?}");
    assert!(
        near(left[1], top) && near(left[1] + left[3], bottom),
        "{left:?}"
    );
    assert!(near(left[2], look::SIDE_PLACE_WIDTH - gap), "{left:?}");
    let editors = rect(&rt, EDITORS_KEY);
    assert!(near(editors[0], left[0] + left[2] + gap), "{editors:?}");
    let right = rect(&rt, place_key(Dock::Right));
    assert!(
        near(right[0] + right[2], width - look::STRIPE_WIDTH - margin),
        "{right:?}"
    );
    assert!(
        near(editors[0] + editors[2] + gap, right[0]),
        "{editors:?} {right:?}"
    );
    assert!(
        rt.find(place_key(Dock::Bottom)).is_none(),
        "hidden: no room"
    );
    // The bottom place: across the width between the stripes, the side places and the editors above it.
    rt.update(|s, tx| {
        let moved = s.shell.places.show("t.bottom", false);
        super::move_focus(s, moved, tx);
        s.shell.sync_shown();
    });
    settle(&mut rt, 60);
    let place = rect(&rt, place_key(Dock::Bottom));
    assert!(near(place[0], look::STRIPE_WIDTH + margin), "{place:?}");
    assert!(
        near(place[0] + place[2], width - look::STRIPE_WIDTH - margin),
        "{place:?}"
    );
    assert!(near(place[1] + place[3], bottom), "{place:?}");
    assert!(near(place[3], look::BOTTOM_PLACE_HEIGHT - gap), "{place:?}");
    let left = rect(&rt, place_key(Dock::Left));
    let editors = rect(&rt, EDITORS_KEY);
    assert!(
        near(left[1] + left[3] + gap, place[1]),
        "{left:?} {place:?}"
    );
    assert!(near(editors[1] + editors[3] + gap, place[1]), "{editors:?}");
    // Hidden, the left place gives its room to the editors.
    rt.update(|s, _| {
        s.shell.places.hide_place(Dock::Left);
        s.shell.sync_shown();
    });
    settle(&mut rt, 60);
    let editors = rect(&rt, EDITORS_KEY);
    assert!(near(editors[0], look::STRIPE_WIDTH + margin), "{editors:?}");
}

/// RU-3, UI-16: every card is clipped by Rune to its rounded corners, of the radius of 0142; nothing covers its
/// corners, as the squares of the color of the underlay did on GPUI.
#[test]
fn ru3_ui16_every_card_is_clipped_to_its_rounded_corners() {
    let project = with_t();
    let rt = opened(&project);
    for key in [place_key(Dock::Left), place_key(Dock::Right), EDITORS_KEY] {
        let card = element(&rt, key);
        assert!(card.clips, "{key} clips what it shows");
        assert_eq!(card.radius, look::ISLAND_RADIUS, "{key}");
    }
    let corners = rt.elements().into_iter().filter(|element| {
        element
            .key
            .as_deref()
            .is_some_and(|key| key.contains("corner"))
    });
    assert_eq!(corners.count(), 0, "no covers of the corners");
}

/// RU-3, UI-2, UI-19: the left stripe has the windows of the left at the top with "…" after them and the ones of the
/// bottom at its bottom; the right stripe the ones of the right; the windows of a third-party plugin come after a line.
#[test]
fn ru3_ui2_ui19_every_window_has_a_button_at_its_edge_and_a_line_parts_third_party_ones() {
    let project = TestProject::new()
        .with_plugins(plugin::register_with_acme, |_, _| (Vec::new(), Vec::new()));
    let rt = opened(&project);
    let s = &rt.state;
    assert!(
        s.shell.cards.not_used.is_empty(),
        "{:?}",
        s.shell.cards.not_used
    );
    assert_eq!(
        stripes::order(s, Dock::Left),
        ["t.left", "t.left2", "acme.tools.left"]
    );
    assert_eq!(
        stripes::order(s, Dock::Bottom),
        ["t.bottom", "acme.tools.bottom"]
    );
    assert_eq!(stripes::order(s, Dock::Right), ["t.right"]);
    let y = |key: &str| rect(&rt, key)[1];
    let more = y(stripes::MORE_KEY);
    let line = y(&stripes::separator_key("stripe-top"));
    assert!(
        y(&stripes::button_key("t.left2")) < line
            && line < y(&stripes::button_key("acme.tools.left"))
    );
    assert!(
        y(&stripes::button_key("acme.tools.left")) < more,
        "… ends the top group"
    );
    assert!(
        more < y(&stripes::button_key("t.bottom")),
        "the bottom group is below"
    );
    assert!(rt.find(&stripes::separator_key("stripe-bottom")).is_some());
    assert!(
        rt.find(&stripes::separator_key("stripe-right-top"))
            .is_none(),
        "no third party"
    );
    let right = rect(&rt, &stripes::button_key("t.right"));
    assert!(right[0] > window::SIZE.0 - look::STRIPE_WIDTH);
    // Without a window at the right there is no right stripe.
    let bare = TestProject::new().with_plugins(crate::testing::register_sample, |_, _| {
        (Vec::new(), Vec::new())
    });
    let rt = opened(&bare);
    assert!(rt.find(stripes::RIGHT_KEY).is_none());
}

/// RU-3, UI-14: the stripes are 40 wide, their buttons squares of 32 with icons of 20 in their middle, 4 from the top
/// of the stripe and 4 apart.
#[test]
fn ru3_ui14_the_stripes_have_square_buttons_with_big_icons_apart() {
    let project = with_t();
    let rt = opened(&project);
    let column = rect(&rt, stripes::LEFT_KEY);
    let first = rect(&rt, &stripes::button_key("t.left"));
    let second = rect(&rt, &stripes::button_key("t.left2"));
    assert_eq!(
        (first[2], first[3]),
        (look::STRIPE_BUTTON, look::STRIPE_BUTTON)
    );
    assert!(near(
        first[0] - column[0],
        (look::STRIPE_WIDTH - look::STRIPE_BUTTON) / 2.
    ));
    assert!(near(first[1] - column[1], look::STRIPE_GAP));
    assert!(near(second[1] - (first[1] + first[3]), look::STRIPE_GAP));
    let icon = rect(&rt, "stripe-icon-t.left");
    assert_eq!((icon[2], icon[3]), (look::STRIPE_ICON, look::STRIPE_ICON));
    assert!(near(
        icon[0] - first[0],
        (look::STRIPE_BUTTON - look::STRIPE_ICON) / 2.
    ));
    assert!(near(
        icon[1] - first[1],
        (look::STRIPE_BUTTON - look::STRIPE_ICON) / 2.
    ));
}

/// UI-19: a column keeps the buttons it has room for: the last ones of the bottom group go first, then the ones of the
/// top group, "…" stays; the line costs its height and a gap.
#[test]
fn ru3_ui19_a_column_keeps_the_buttons_it_has_room_for() {
    assert_eq!(stripes::fitting(None, (3, 3), (2, 2), true), (3, 2));
    // 3 gaps, 4 squares (3 and "…") with 3 gaps, 1 with none: 12 + 128 + 12 + 32.
    assert_eq!(stripes::fitting(Some(184.), (3, 3), (1, 1), true), (3, 1));
    assert_eq!(stripes::fitting(Some(183.), (3, 3), (1, 1), true), (3, 0));
    assert_eq!(stripes::fitting(Some(189.), (3, 2), (1, 1), true), (3, 1));
    assert_eq!(stripes::fitting(Some(188.), (3, 2), (1, 1), true), (3, 0));
    assert_eq!(stripes::fitting(Some(48.), (1, 1), (0, 0), true), (0, 0));
    assert_eq!(stripes::fitting(Some(84.), (1, 1), (0, 0), true), (1, 0));
    let project = with_t();
    let rt = opened(&project);
    assert_eq!(stripes::hidden(&rt.state, 1000.), Vec::<String>::new());
    assert_eq!(stripes::hidden(&rt.state, 100.), ["t.left2", "t.bottom"]);
}

/// UI-2: the tooltip of a button has the title and the shortcut two spaces after it.
#[test]
fn ru3_ui2_the_tooltip_of_a_button_has_the_title_and_the_shortcut() {
    let keys = |text: &str| webcyclone_core::Keys::parse(text).unwrap();
    assert_eq!(stripes::tooltip_text("Project", None), "Project");
    assert_eq!(
        stripes::tooltip_text("Project", Some(&keys("cmd-1"))),
        "Project  ⌘1"
    );
    assert_eq!(
        stripes::tooltip_text("Git", Some(&keys("ctrl-k ctrl-shift-p"))),
        "Git  ⌃K ⌃⇧P"
    );
}

/// RU-3, UI-11: the button of a window has three looks — no background while it is hidden, the color of a selected
/// row while it is shown without the focus, the accent of the theme with the focus in it; a reader of the screen hears
/// "checked" for a shown window.
#[test]
fn ru3_ui11_the_button_of_a_window_has_three_looks() {
    let project = with_t();
    let mut rt = opened(&project);
    let fill = |rt: &Runtime<State>, id: &str| element(rt, &stripes::button_key(id)).fill;
    let look = rt.state.look.clone();
    assert_eq!(fill(&rt, "t.bottom"), Color::TRANSPARENT, "hidden");
    assert_eq!(fill(&rt, "t.left"), look.selected_row(), "shown");
    assert_eq!(stripes::look_of(&rt.state, "t.left"), stripes::Look::Shown);
    let tree = crate::testing::tree_text(&rt);
    assert!(tree.contains("\"key\": \"stripe-button-t.left\""));
    rt.update(|s, tx| {
        let moved = s.shell.places.show("t.left", true);
        super::move_focus(s, moved, tx);
    });
    settle(&mut rt, 60);
    assert_eq!(fill(&rt, "t.left"), look.accent(), "with the focus");
    assert_eq!(
        fill(&rt, "t.right"),
        look.selected_row(),
        "the other shown one"
    );
    let focused: Vec<_> = super::places::SIDES
        .iter()
        .flat_map(|dock| rt.state.shell.places.windows(*dock).to_vec())
        .filter(|window| stripes::look_of(&rt.state, &window.id) == stripes::Look::Focused)
        .collect();
    assert_eq!(focused.len(), 1, "one button has the accent");
    command(&mut rt, ui::HIDE_ALL_TOOL_WINDOWS);
    assert_eq!(fill(&rt, "t.left"), Color::TRANSPARENT);
    assert_eq!(fill(&rt, "t.right"), Color::TRANSPARENT);
}

/// RU-3, UI-2: a button runs the toggle command of its window through the core: a hidden window is shown with the
/// focus; pressed again with the focus in it, the window hides and the focus goes to the editors.
#[test]
fn ru3_ui2_a_button_runs_the_command_of_its_window() {
    let project = with_t();
    let mut rt = opened(&project);
    click(&mut rt, &stripes::button_key("t.bottom"));
    wait_until(&mut rt, "the plugin shows its window", |s| {
        s.shell.places.is_shown("t.bottom")
    });
    settle(&mut rt, 4);
    assert!(
        rt.state.shell.places.has_focus("t.bottom"),
        "{:?}",
        rt.state.shell.places.focus()
    );
    assert!(
        element(&rt, place_key(Dock::Bottom)).focused,
        "Rune's focus is in the place"
    );
    assert_eq!(rt.state.shell.shown, ["t.left", "t.bottom", "t.right"]);
    click(&mut rt, &stripes::button_key("t.bottom"));
    wait_until(&mut rt, "the plugin hides its window", |s| {
        !s.shell.places.is_shown("t.bottom")
    });
    settle(&mut rt, 4);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    assert!(element(&rt, EDITORS_KEY).focused);
}

/// RU-3, UI-2: a press in a place gives it the focus, Escape there gives it to the editors and the window stays; Focus
/// Editor does the same.
#[test]
fn ru3_ui2_escape_in_a_tool_window_gives_the_focus_to_the_editors() {
    let project = with_t();
    let mut rt = opened(&project);
    click(&mut rt, place_key(Dock::Left));
    settle(&mut rt, 2);
    assert!(rt.state.shell.places.has_focus("t.left"));
    key(&mut rt, Key::Escape);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    assert!(rt.state.shell.places.is_shown("t.left"), "the window stays");
    click(&mut rt, place_key(Dock::Right));
    command(&mut rt, ui::FOCUS_EDITOR);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    assert!(element(&rt, EDITORS_KEY).focused);
}

/// RU-3, UI-2: Hide Active Tool Window hides the window with the focus, Jump to Last Tool Window brings it back with
/// the focus, Hide All Tool Windows hides every shown place and shows them again; the commands come through the core
/// as a key would run them.
#[test]
fn ru3_ui2_the_commands_of_the_places_hide_show_and_bring_back() {
    let project = with_t();
    let mut rt = opened(&project);
    click(&mut rt, place_key(Dock::Left));
    command(&mut rt, ui::HIDE_ACTIVE_TOOL_WINDOW);
    assert!(!rt.state.shell.places.is_open(Dock::Left));
    assert!(element(&rt, EDITORS_KEY).focused);
    command(&mut rt, ui::JUMP_TO_LAST_TOOL_WINDOW);
    assert!(rt.state.shell.places.has_focus("t.left"));
    assert!(element(&rt, place_key(Dock::Left)).focused);
    // Through the runner of the core, as a key runs it: the plugin `ui` asks the window.
    rt.update(|s, _| {
        let keys = super::context_keys(s);
        s.project
            .as_ref()
            .unwrap()
            .runner
            .run(ui::HIDE_ALL_TOOL_WINDOWS, &keys);
    });
    wait_until(&mut rt, "Hide All Tool Windows reaches the window", |s| {
        s.shell.shown.is_empty()
    });
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    command(&mut rt, ui::HIDE_ALL_TOOL_WINDOWS);
    assert_eq!(rt.state.shell.shown, ["t.left", "t.right"]);
}

/// RU-3, UI-2: Stretch and Shrink make the place with the focus 24 bigger and smaller, the editors keeping their room;
/// with the focus in the editors they change nothing.
#[test]
fn ru3_ui2_the_keys_make_a_place_bigger_and_smaller() {
    let project = with_t();
    let mut rt = opened(&project);
    let width = |rt: &Runtime<State>| rect(rt, place_key(Dock::Left))[2];
    let before = width(&rt);
    command(&mut rt, ui::STRETCH_TOOL_WINDOW);
    assert_eq!(width(&rt), before, "the focus is not in a place");
    click(&mut rt, place_key(Dock::Left));
    command(&mut rt, ui::STRETCH_TOOL_WINDOW);
    assert!(near(width(&rt), before + RESIZE_STEP), "{}", width(&rt));
    command(&mut rt, ui::SHRINK_TOOL_WINDOW);
    command(&mut rt, ui::SHRINK_TOOL_WINDOW);
    assert!(near(width(&rt), before - RESIZE_STEP), "{}", width(&rt));
    for _ in 0..60 {
        rt.update(|s, tx| {
            let _ = window::run_command(s, ui::STRETCH_TOOL_WINDOW, Vec::new(), tx);
        });
    }
    settle(&mut rt, 60);
    let editors = rect(&rt, EDITORS_KEY);
    assert!(
        editors[2] + look::ISLAND_GAP >= EDITORS_AT_LEAST - 1.,
        "{editors:?}"
    );
}

/// RU-3, UI-2: the edge of a place in the gap is dragged to resize it, the size follows the pointer; let go near the
/// stripe, the place hides and the focus leaves it.
#[test]
fn ru3_ui2_the_edge_of_a_place_is_dragged_to_resize_it() {
    let project = with_t();
    let mut rt = opened(&project);
    let before = rect(&rt, place_key(Dock::Left))[2];
    let (x, y) = rt
        .find(edge_key(Dock::Left))
        .expect("the edge of the left place");
    rt.pointer_down(x, y);
    for step in 1..=6 {
        rt.pointer_move(x + 10. * step as f32, y);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x + 60., y);
    settle(&mut rt, 10);
    let after = rect(&rt, place_key(Dock::Left))[2];
    assert!((after - before - 60.).abs() <= 3., "{before} → {after}");
    // The edge of the bottom place, dragged near the status bar, hides it.
    command(&mut rt, ui::FOCUS_EDITOR);
    click(&mut rt, &stripes::button_key("t.bottom"));
    wait_until(&mut rt, "the bottom place", |s| {
        s.shell.places.is_shown("t.bottom")
    });
    settle(&mut rt, 30);
    let (x, y) = rt
        .find(edge_key(Dock::Bottom))
        .expect("the edge of the bottom place");
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x, y + 20. * step as f32);
        rt.frame(1. / 60.);
    }
    rt.pointer_up(x, y + 200.);
    settle(&mut rt, 30);
    assert!(
        !rt.state.shell.places.is_open(Dock::Bottom),
        "let go near the stripe"
    );
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    assert_eq!(
        rt.state.shell.places.size(Dock::Bottom),
        look::BOTTOM_PLACE_HEIGHT,
        "the size it had"
    );
}

/// RU-3: the card with the focus glows with the accent; when the focus moves, the glow leaves one card and comes to
/// the other with a spring, without a frame where it jumps.
#[test]
fn ru3_the_glow_follows_the_focus_with_a_spring_without_a_jump() {
    let project = with_t();
    let mut rt = opened(&project);
    let ring =
        |rt: &Runtime<State>, key: &str| element(rt, key).border_color.map_or(0., |color| color.a);
    click(&mut rt, place_key(Dock::Left));
    settle(&mut rt, 60);
    let full = ring(&rt, place_key(Dock::Left));
    assert!(near(full, frame::RING_ALPHA), "{full}");
    assert!(rt.presented(&glow_key(place_key(Dock::Left))).is_some());
    rt.update(|s, tx| {
        let ran = window::run_command(s, ui::FOCUS_EDITOR, Vec::new(), tx);
        assert_eq!(ran, Ok(()));
    });
    rt.frame(1. / 60.);
    let mut left = vec![ring(&rt, place_key(Dock::Left))];
    let mut editors = vec![ring(&rt, EDITORS_KEY)];
    for _ in 0..40 {
        rt.frame(1. / 60.);
        left.push(ring(&rt, place_key(Dock::Left)));
        editors.push(ring(&rt, EDITORS_KEY));
    }
    assert!(left[0] > 0.05, "it fades, not snaps: {left:?}");
    assert!(
        left.windows(2).all(|pair| pair[1] <= pair[0] + 1e-4),
        "{left:?}"
    );
    assert!(
        editors.windows(2).all(|pair| pair[1] >= pair[0] - 1e-4),
        "{editors:?}"
    );
    assert!(near(*editors.last().unwrap(), frame::RING_ALPHA));
    assert!(*left.last().unwrap() < 0.02);
    // At rest the glow asks no frame.
    settle(&mut rt, 120);
    assert!(!rt.animating());
}

/// RU-8, UI-7: the items of plugins stand on their sides by their orders from the edge, among the ones of the editor
/// (encoding 10, line breaks 20, caret 30); a busy one pulses its mark on the clock of the renderer; None hides one; one
/// with a command runs it.
#[test]
fn ru8_ui7_the_items_of_the_status_bar_are_on_their_sides_by_their_order() {
    let project = with_t();
    let mut rt = opened(&project);
    rt.update(|s, _| {
        s.shell.status.document = Some(status_bar::DocumentStatus {
            line: 2,
            column: 4,
            selected: 3,
            carets: 1,
            encoding: "UTF-8".into(),
            line_breaks: "LF".into(),
        });
    });
    settle(&mut rt, 2);
    let x = |rt: &Runtime<State>, key: &str| rect(rt, key)[0];
    let server = status_bar::item_key("t.server");
    let near_item = status_bar::item_key("t.near");
    let west = status_bar::item_key("t.west");
    // From the edge: encoding 10, near 15, line breaks 20, caret 30, server 40.
    let order = [
        server.as_str(),
        status_bar::CARET_KEY,
        status_bar::LINE_BREAKS_KEY,
        near_item.as_str(),
        status_bar::ENCODING_KEY,
    ];
    let xs: Vec<f32> = order.iter().map(|key| x(&rt, key)).collect();
    assert!(
        xs.windows(2).all(|pair| pair[0] < pair[1]),
        "{order:?} {xs:?}"
    );
    assert!(x(&rt, &west) < 200., "the left side");
    let caret = crate::testing::element_text(&rt, status_bar::CARET_KEY).unwrap();
    assert!(caret.contains("2:4 (3 chars)"), "{caret}");
    // Every key changes the caret: a `status` would be read aloud each time.
    let role = |key: &str| {
        let elements = rt.elements().into_iter();
        let mut found = elements.filter(|element| element.key.as_deref() == Some(key));
        found.next().map(|element| element.role)
    };
    assert_eq!(role(status_bar::CARET_KEY), Some("group"));
    assert_eq!(role(&west), Some("status"));
    assert!(!rt.animating(), "nothing is busy: no frames");
    let status = |level| Status {
        text: Text {
            key: "server".into(),
            arguments: Vec::new(),
        },
        tooltip: None,
        level,
        command: None,
        icon: None,
    };
    let items = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .services
        .status_items
        .clone();
    items
        .update("t.server".into(), Some(status(StatusLevel::Busy)))
        .unwrap();
    wait_until(&mut rt, "the item is busy", |s| {
        s.shell
            .status
            .items
            .iter()
            .any(|item| item.level == StatusLevel::Busy)
    });
    settle(&mut rt, 10);
    assert!(rt.find(&status_bar::busy_key("t.server")).is_some());
    assert!(
        rt.animating(),
        "the mark pulses on the clock of the renderer"
    );
    items.update("t.server".into(), None).unwrap();
    wait_until(&mut rt, "the item is hidden", |s| {
        s.shell
            .status
            .items
            .iter()
            .all(|item| item.id != "t.server")
    });
    settle(&mut rt, 60);
    assert!(rt.find(&server).is_none());
    assert!(!rt.animating(), "at rest again");
    click(&mut rt, &near_item);
    wait_until(&mut rt, "the item runs its command", |s| {
        s.shell.places.is_shown("t.bottom")
    });
}

/// UI-7: the text of the caret: the place, the characters selected, the carets.
#[test]
fn ru8_ui7_the_caret_says_where_it_is_what_is_selected_and_how_many_carets() {
    let status = |selected, carets| status_bar::DocumentStatus {
        line: 12,
        column: 5,
        selected,
        carets,
        encoding: "UTF-8".into(),
        line_breaks: "LF".into(),
    };
    assert_eq!(status(0, 1).caret_text(), "12:5");
    assert_eq!(status(1, 1).caret_text(), "12:5 (1 char)");
    assert_eq!(status(23, 1).caret_text(), "12:5 (23 chars)");
    assert_eq!(status(0, 3).caret_text(), "3 carets");
    assert_eq!(status(12, 3).caret_text(), "3 carets (12 chars)");
}

fn notification_text(rt: &Runtime<State>, id: &str) -> Option<String> {
    crate::testing::element_text(rt, &cards::notification_key(id))
}

/// RU-8, PL-9: a notification is a card over the corner with its text; its button runs its command and hides it, the
/// cross only hides it; shown again it changes the same card; the cards spring in from the right.
#[test]
fn ru8_pl9_notifications_are_cards_with_buttons_that_run_commands() {
    let project = with_t();
    let mut rt = opened(&project);
    let store = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .services
        .notifications
        .clone();
    let count = |value: &str| MessageArgument {
        name: "count".into(),
        value: value.into(),
    };
    store.show("t.info".into(), vec![count("2")]).unwrap();
    store.show("t.install".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "the cards", |s| {
        s.shell.cards.notifications.len() == 2
    });
    rt.frame(1. / 60.);
    let key = cards::notification_key("t.install");
    let (early, early_opacity) = rt.presented(&key).expect("the card");
    settle(&mut rt, 60);
    let (late, late_opacity) = rt.presented(&key).unwrap();
    // From the right: the travel of its own spring, not only the fade every element has.
    assert!(
        early[0] > late[0] + 1.,
        "it springs in from the right: {early:?} → {late:?}"
    );
    assert!(early_opacity <= late_opacity);
    assert!(near(late_opacity, 1.));
    assert!(
        notification_text(&rt, "t.info")
            .unwrap()
            .contains("Pushed 2 commits")
    );
    let info = rect(&rt, &cards::notification_key("t.info"));
    assert!(info[1] < late[1], "the later one is lower");
    assert!(near(late[0] + late[2], window::SIZE.0 - 12.), "{late:?}");
    // Shown again: the same card, the new text.
    store.show("t.info".into(), vec![count("3")]).unwrap();
    wait_until(&mut rt, "the text changes", |s| {
        s.shell
            .cards
            .notifications
            .iter()
            .any(|shown| shown.text.contains('3'))
    });
    settle(&mut rt, 2);
    assert_eq!(rt.state.shell.cards.notifications.len(), 2);
    assert!(
        notification_text(&rt, "t.info")
            .unwrap()
            .contains("Pushed 3 commits")
    );
    // The button runs the command and hides the card; the cross only hides.
    let installs = plugin::INSTALLS.load(Ordering::SeqCst);
    click(&mut rt, &cards::action_key("t.install", 0));
    wait_until(&mut rt, "the command runs and the card goes", |s| {
        plugin::INSTALLS.load(Ordering::SeqCst) > installs
            && s.shell
                .cards
                .notifications
                .iter()
                .all(|shown| shown.id != "t.install")
    });
    click(
        &mut rt,
        &cards::close_key(&cards::notification_key("t.info")),
    );
    wait_until(&mut rt, "the cross hides it", |s| {
        s.shell.cards.notifications.is_empty()
    });
    assert_eq!(plugin::INSTALLS.load(Ordering::SeqCst), installs + 1);
    // It springs out: still drawn while it leaves, then gone.
    rt.frame(1. / 60.);
    settle(&mut rt, 90);
    assert!(rt.presented(&cards::notification_key("t.info")).is_none());
}

/// RU-8, PL-9: what only informs hides by itself after HIDES_AFTER on the clock of the window, while the pointer is not
/// over its card; the pointer stops its time and leaving starts it again in full; a warning stays.
#[test]
fn ru8_pl9_what_only_informs_hides_by_itself_unless_the_pointer_is_over_it() {
    let project = with_t();
    let mut rt = opened(&project);
    let store = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .services
        .notifications
        .clone();
    store.show("t.info".into(), Vec::new()).unwrap();
    store.show("t.install".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "the cards", |s| {
        s.shell.cards.notifications.len() == 2
    });
    settle(&mut rt, 30);
    let frames = (HIDES_AFTER.as_secs_f64() * 60.) as usize;
    let (x, y) = rt.find(&cards::notification_key("t.info")).unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt, frames + 60);
    assert_eq!(
        rt.state.shell.cards.notifications.len(),
        2,
        "the pointer stops its time"
    );
    rt.pointer_move(10., 400.);
    settle(&mut rt, frames - 60);
    assert_eq!(
        rt.state.shell.cards.notifications.len(),
        2,
        "its time starts again in full"
    );
    settle(&mut rt, 90);
    wait_until(&mut rt, "it hides by itself", |s| {
        s.shell
            .cards
            .notifications
            .iter()
            .all(|shown| shown.id != "t.info")
    });
    assert!(
        rt.state
            .shell
            .cards
            .notifications
            .iter()
            .any(|shown| shown.id == "t.install")
    );
}

fn error(name: &str) -> ApiError {
    ApiError {
        code: "test.error".into(),
        place: format!("place {name}"),
        message: format!("error {name}"),
        expected: "nothing".into(),
        fix: format!("fix {name}"),
        source: None,
    }
}

/// RU-8, REL-1: what is not used is one card for every message, the first error of each first, five named and how
/// many more; it stays until it is closed, and what was closed does not come back; a command that did not work is a
/// card of its own that hides by itself.
#[test]
fn ru8_rel1_what_is_not_used_is_one_card_and_a_failed_command_another() {
    let project = with_t();
    let mut rt = opened(&project);
    let messages = rt.state.project.as_ref().unwrap().messages.clone();
    messages.not_used(vec![error("a1"), error("a2"), error("a3")]);
    messages.not_used(vec![error("b1")]);
    messages.not_used(vec![error("c1"), error("c2"), error("c3")]);
    wait_until(&mut rt, "the card", |s| s.shell.cards.not_used.len() == 3);
    settle(&mut rt, 30);
    let text = crate::testing::element_text(&rt, cards::NOT_USED_KEY).unwrap();
    let a1 = text.find("error a1").unwrap();
    let b1 = text.find("error b1").unwrap();
    let c1 = text.find("error c1").unwrap();
    let a2 = text.find("error a2").unwrap();
    assert!(a1 < b1 && b1 < c1 && c1 < a2, "{text}");
    assert!(text.contains("And 2 more"), "{text}");
    assert_eq!(messages.on_screen().len(), 7, "what the person sees");
    // Not true any more: it leaves the card.
    messages.withdraw(vec![error("b1")]);
    wait_until(&mut rt, "b1 leaves", |s| s.shell.cards.not_used.len() == 2);
    // Closed: nothing of it comes back; a new error is a card of its own.
    click(&mut rt, &cards::close_key(cards::NOT_USED_KEY));
    assert!(rt.state.shell.cards.not_used.is_empty());
    assert!(messages.on_screen().is_empty());
    messages.not_used(vec![error("d1")]);
    wait_until(&mut rt, "a new card", |s| {
        !s.shell.cards.not_used.is_empty()
    });
    settle(&mut rt, 2);
    let text = crate::testing::element_text(&rt, cards::NOT_USED_KEY).unwrap();
    assert!(
        text.contains("error d1") && !text.contains("error a1"),
        "{text}"
    );
    // A command that failed: a card of its own, the same text replaces it, it hides by itself.
    messages.command_failed(error("f"));
    messages.command_failed(error("f"));
    wait_until(&mut rt, "the card of the command", |s| {
        s.shell.cards.commands.len() == 1
    });
    settle(&mut rt, (HIDES_AFTER.as_secs_f64() * 60.) as usize + 30);
    assert!(rt.state.shell.cards.commands.is_empty());
    assert!(
        !rt.state.shell.cards.not_used.is_empty(),
        "what is not used stays"
    );
}

/// RU-8, UI-10: an operation the core shows is the indicator at the right of the status bar with its title and its
/// bar — a segment that goes to and fro on the clock of the renderer, or the fraction done —, "+N" for the others; the
/// list opens by the indicator or Show Background Operations and has a button Stop for what can be stopped; nothing is
/// shown when nothing runs.
#[test]
fn ru8_ui10_the_operations_are_the_indicator_and_its_list() {
    let project = with_t();
    let mut rt = opened(&project);
    command(&mut rt, ui::SHOW_BACKGROUND_OPERATIONS);
    assert!(
        !rt.state.shell.status.list_open,
        "nothing runs: nothing opens"
    );
    let operations = rt.state.project.as_ref().unwrap().operations.clone();
    let text = |text: &str| {
        webcyclone_core::OperationText::Core(webcyclone_core::CoreText::Data(text.into()))
    };
    let first = operations.begin(text("Indexing"));
    let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopping = stopped.clone();
    first.set_stop(Some(std::sync::Arc::new(move || {
        stopping.store(true, Ordering::SeqCst)
    })));
    let second = operations.begin(text("Downloading"));
    wait_until(&mut rt, "the indicator", |s| {
        s.shell.status.operations.len() == 2
    });
    settle(&mut rt, 2);
    let indicator = crate::testing::element_text(&rt, status_bar::INDICATOR_KEY).unwrap();
    assert!(
        indicator.contains("Indexing") && indicator.contains("+1"),
        "{indicator}"
    );
    assert!(indicator.contains("In progress"), "{indicator}");
    assert!(rt.find(status_bar::GOING_ON_KEY).is_some());
    assert!(
        rt.animating(),
        "the segment moves on the clock of the renderer"
    );
    second.report(None, Some(0.4));
    first.fail();
    wait_until(&mut rt, "the other one", |s| {
        s.shell.status.operations.len() == 1
    });
    settle(&mut rt, 2);
    let indicator = crate::testing::element_text(&rt, status_bar::INDICATOR_KEY).unwrap();
    assert!(
        indicator.contains("40% done") && !indicator.contains('+'),
        "{indicator}"
    );
    let _ = stopped;
    let third = operations.begin(text("Building"));
    let stops = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = stops.clone();
    third.set_stop(Some(std::sync::Arc::new(move || {
        counting.fetch_add(1, Ordering::SeqCst);
    })));
    wait_until(&mut rt, "two again", |s| {
        s.shell.status.operations.len() == 2
    });
    click(&mut rt, status_bar::INDICATOR_KEY);
    wait_until(&mut rt, "the list opens", |s| s.shell.status.list_open);
    settle(&mut rt, 20);
    let list = crate::testing::element_text(&rt, status_bar::LIST_KEY).unwrap();
    assert!(
        list.contains("Downloading") && list.contains("Building"),
        "{list}"
    );
    let third_id = rt
        .state
        .shell
        .status
        .operations
        .iter()
        .find(|shown| shown.can_stop)
        .unwrap()
        .id;
    let other = rt
        .state
        .shell
        .status
        .operations
        .iter()
        .find(|shown| !shown.can_stop)
        .unwrap()
        .id;
    assert!(
        rt.find(&status_bar::stop_key(other)).is_none(),
        "only what can stop has Stop"
    );
    click(&mut rt, &status_bar::stop_key(third_id));
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    assert_eq!(
        rt.state.shell.status.operations.len(),
        1,
        "its row goes at once"
    );
    key(&mut rt, Key::Escape);
    assert!(!rt.state.shell.status.list_open, "Escape closes the list");
    drop(second);
    drop(third);
    wait_until(&mut rt, "nothing runs", |s| {
        s.shell.status.operations.is_empty()
    });
    settle(&mut rt, 60);
    assert!(rt.find(status_bar::INDICATOR_KEY).is_none());
    assert!(!rt.animating());
}

/// RU-8: the list of operations shows a whole operation of the store: its title, whose it is, what it does.
#[test]
fn ru8_ui10_the_list_says_what_an_operation_does_and_whose_it_is() {
    let project = with_t();
    let mut rt = opened(&project);
    rt.update(|s, _| {
        s.shell.status.operations = vec![ShownOperation {
            id: 7,
            title: ShownText::Text("Checking the links".into()),
            detail: Some(ShownText::Text("docs/a.md".into())),
            fraction: Some(0.25),
            can_stop: false,
            from: Some("Acme (acme)".into()),
            ended: false,
        }];
        super::status_bar::toggle_list(s);
    });
    settle(&mut rt, 20);
    let row = crate::testing::element_text(&rt, &status_bar::operation_key(7)).unwrap();
    for part in ["Checking the links", "25% done"] {
        assert!(row.contains(part), "{part}: {row}");
    }
    let list = crate::testing::element_text(&rt, status_bar::LIST_KEY).unwrap();
    assert!(list.contains("Checking the links"), "{list}");
    let elements = rt.elements();
    let texts: Vec<String> = elements
        .iter()
        .filter_map(|element| element.text.clone())
        .collect();
    assert!(texts.iter().any(|text| text == "docs/a.md"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Acme (acme)"), "{texts:?}");
}

/// RU-3, UI-9, UI-8: the button of the project names it; it opens the list with Open…, this project and the recent
/// ones with the focus in it, Escape closes it; a recent project opens in this window, and the project of the window
/// goes first in the list of recent projects of the person.
#[test]
fn ru3_ui9_the_button_of_the_project_opens_its_list_of_recent_projects() {
    let other = tempfile::tempdir().unwrap();
    let project = with_t();
    let recent = super::recent::RecentFile::of(Some(&project.paths()));
    recent.add(other.path()).unwrap();
    let mut rt = headless(
        State::opening(
            project.startup(),
            Some(crate::testing::startup_without_person),
        ),
        false,
    );
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    wait_until(&mut rt, "the list is read and written", |s| {
        s.shell.title.recent.len() == 2
    });
    let root = project.root().canonicalize().unwrap();
    assert_eq!(
        recent.read().unwrap().first(),
        Some(&root),
        "this one first"
    );
    let name = project
        .root()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let button = crate::testing::element_text(&rt, title_bar::BUTTON_KEY).unwrap();
    assert!(
        button.contains(&format!("Project {name}: open projects and recent ones")),
        "{button}"
    );
    click(&mut rt, title_bar::BUTTON_KEY);
    settle(&mut rt, 20);
    assert!(rt.state.shell.title.list.is_some());
    assert!(
        element(&rt, title_bar::OPEN_KEY).focused,
        "the focus is in the list"
    );
    let other_name = other
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let row = crate::testing::element_text(&rt, &title_bar::recent_key(0)).unwrap();
    assert!(row.contains(&other_name), "{row}");
    assert_eq!(title_bar::keys(&rt.state).len(), 3);
    key(&mut rt, Key::Escape);
    assert!(rt.state.shell.title.list.is_none(), "Escape closes it");
    click(&mut rt, title_bar::BUTTON_KEY);
    settle(&mut rt, 20);
    click(&mut rt, &title_bar::recent_key(0));
    wait_until(&mut rt, "the recent project opens in this window", |s| {
        s.project
            .as_ref()
            .is_some_and(|project| project.root == other.path())
    });
    assert!(rt.state.shell.title.list.is_none());
}

/// RU-3: a plugin reads and writes the clipboard of the system through the window.
#[test]
fn ru3_a_plugin_writes_and_reads_the_clipboard_through_the_window() {
    let project = with_t();
    let mut rt = opened(&project);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let (done, written) = async_channel::bounded(1);
    rt.update(|s, tx| {
        super::clipboard(
            s,
            webcyclone_core::ClipboardRequest::Write("from a plugin".into(), done),
            tx,
        )
    });
    settle(&mut rt, 2);
    assert_eq!(written.try_recv(), Ok(()));
    let (answer, read) = async_channel::bounded(1);
    rt.update(|s, tx| super::clipboard(s, webcyclone_core::ClipboardRequest::Read(answer), tx));
    settle(&mut rt, 10);
    assert_eq!(read.try_recv(), Ok(Some("from a plugin".into())));
}

/// RU-3: a tool window the registry takes away leaves its place, the room goes to the editors, the focus leaves it;
/// one that comes is placed by its side.
#[test]
fn ru3_ar1_the_places_follow_the_tool_windows_of_the_registry() {
    let project = with_t();
    let mut rt = opened(&project);
    click(&mut rt, place_key(Dock::Right));
    rt.update(|s, _| {
        let _ = s.project.as_ref().unwrap().registry.unregister("t");
    });
    wait_until(&mut rt, "the places follow", |s| s.shell.shown.is_empty());
    settle(&mut rt, 60);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    assert!(rt.find(place_key(Dock::Right)).is_none());
    assert!(rt.find(stripes::RIGHT_KEY).is_none());
    let editors = rect(&rt, EDITORS_KEY);
    assert!(
        near(editors[0], look::STRIPE_WIDTH + look::ISLAND_MARGIN),
        "{editors:?}"
    );
    assert!(
        near(
            editors[0] + editors[2],
            window::SIZE.0 - look::ISLAND_MARGIN
        ),
        "{editors:?}"
    );
}

/// UI-2: a plugin that registers its window and asks to show it at once has it shown: the request may reach the window
/// before the news of the registry (found when the stations R1 and R2 met: the scene `r2-kinds`).
#[test]
fn ru3_ui2_a_window_shown_right_after_it_was_registered_is_shown() {
    use crate::tool_windows::sample;

    let project = with_t();
    let mut rt = opened(&project);
    rt.update(|s, _| {
        let project = s.project.as_ref().expect("the project is open");
        let errors = sample::register(
            &project.registry,
            &project.host,
            sample::Size::default(),
            sample::SampleLog::default(),
        );
        assert!(errors.is_empty(), "{errors:?}");
    });
    rt.update(|s, tx| {
        let moves = [crate::tool_windows::Move::Show {
            window: sample::TABLE.into(),
            focus: false,
        }];
        assert!(super::tool_window_moves(s, &moves, tx));
        assert!(
            s.shell.places.is_shown(sample::TABLE),
            "the window is in front of its place at once"
        );
        assert!(s.shell.shown.iter().any(|id| id == sample::TABLE));
    });
}

/// The constants the tests above count with.
#[test]
fn ru3_the_places_keep_the_sizes_of_main() {
    assert_eq!(look::SIDE_PLACE_WIDTH, 280.);
    assert_eq!(look::BOTTOM_PLACE_HEIGHT, 200.);
    assert_eq!(places::RESIZE_STEP, 24.);
    assert_eq!(places::EDITORS_AT_LEAST, 240.);
}
