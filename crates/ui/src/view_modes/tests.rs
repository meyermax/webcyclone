//! U58: Distraction-Free, Zen and Presentation Mode in the window.

use rune::Runtime;
use webcyclone_core::api::{settings::Settings as _, tool_windows::Dock, values::Value};

use super::*;
use crate::{
    editor::{
        language::windows::{FIND_WINDOW, PROBLEMS_WINDOW},
        view::tab_key,
    },
    schemes::{PRESENTATION_SETTING, ZOOM_SETTING, line_key, zoom},
    shell::{status_widgets::BAR, stripes::button_key},
    testing::{TestProject, click, headless, open_file, press_keys, rect, settle, wait_until},
    window,
};

const TITLE_BAR: &str = "title-bar";

/// The window of a project with a text and the window Problems, which has the focus.
fn started() -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("a.ts", "one();\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    open_file(&mut rt, "a.ts");
    shows(&mut rt, PROBLEMS_WINDOW);
    assert!(is_shown(&rt, PROBLEMS_WINDOW));
    (project, rt)
}

fn shows(rt: &mut Runtime<State>, id: &str) {
    rt.update(|s, tx| {
        let moved = s.shell.places.show(id, true);
        shell::move_focus(s, moved, tx);
        s.shell.sync_shown();
    });
    settle(rt, 40);
}

fn is_shown(rt: &Runtime<State>, id: &str) -> bool {
    rt.state.shell.places.is_shown(id)
}

fn does(rt: &mut Runtime<State>, command: &str) {
    rt.update(|s, tx| {
        let ran = window::run_command(s, command, Vec::new(), tx);
        assert_eq!(ran, Ok(()), "{command}");
    });
    settle(rt, 40);
}

/// What the window asked of the full screen since the last look.
fn asked(rt: &mut Runtime<State>) -> String {
    format!("{:?}", rt.take_full_screen_request())
}

/// The title bar, the stripe, the tabs and the status bar, as they are there.
fn frame(rt: &Runtime<State>) -> [bool; 4] {
    let tab = tab_key(rt.state.editor.front().unwrap().id);
    let has = |key: &str| rt.find(key).is_some();
    [
        has(TITLE_BAR),
        has(&button_key(PROBLEMS_WINDOW)),
        has(&tab),
        rect(rt, BAR)[3] > 0.,
    ]
}

#[test]
fn u58_ui103_only_the_text_is_left_and_everything_comes_back() {
    let (_project, mut rt) = started();
    assert_eq!(frame(&rt), [true; 4]);
    does(&mut rt, DISTRACTION_FREE);
    assert_eq!(rt.state.view_modes.mode(), Mode::DistractionFree);
    // The buttons of the system are in the title bar.
    assert_eq!(frame(&rt), [true, false, false, false]);
    assert!(!is_shown(&rt, PROBLEMS_WINDOW));
    assert!(rt.state.editor.front().unwrap().edit.focused, "the text");
    assert_eq!(asked(&mut rt), "None", "the window keeps its size");
    // The next run has the window as it was.
    let kept = |rt: &Runtime<State>| {
        let states = rt.state.shell.places.place_states();
        let states = rt.state.view_modes.without_the_mode(states);
        let mut shown = states.into_iter().filter(|state| state.is_open);
        shown.any(|state| state.front.as_deref() == Some(PROBLEMS_WINDOW))
    };
    assert!(kept(&rt));
    does(&mut rt, DISTRACTION_FREE);
    assert_eq!(rt.state.view_modes.mode(), Mode::Normal);
    assert_eq!(frame(&rt), [true; 4]);
    assert!(is_shown(&rt, PROBLEMS_WINDOW));
    assert!(kept(&rt));
}

/// A window that is asked for in the mode is shown, and stays after it in the place of the one before.
#[test]
fn u58_ui103_a_tool_window_opens_in_the_mode() {
    let (_project, mut rt) = started();
    does(&mut rt, DISTRACTION_FREE);
    shows(&mut rt, FIND_WINDOW);
    assert!(is_shown(&rt, FIND_WINDOW));
    let dock = |rt: &Runtime<State>, id: &str| rt.state.shell.places.window(id).unwrap().dock;
    assert_eq!(dock(&rt, FIND_WINDOW), Dock::Bottom);
    assert_eq!(dock(&rt, PROBLEMS_WINDOW), Dock::Bottom);
    does(&mut rt, DISTRACTION_FREE);
    assert!(is_shown(&rt, FIND_WINDOW) && !is_shown(&rt, PROBLEMS_WINDOW));
}

#[test]
fn u58_ui102_zen_fills_the_screen_while_it_lasts() {
    let (_project, mut rt) = started();
    does(&mut rt, ZEN);
    assert_eq!(asked(&mut rt), "Some(Set(true))");
    // The buttons of the system are there until the window fills the screen.
    assert_eq!(frame(&rt), [true, false, false, false]);
    rt.set_full_screen(true);
    settle(&mut rt, 3);
    assert_eq!(frame(&rt), [false; 4]);
    // From one mode into another the windows of before are not forgotten.
    does(&mut rt, PRESENTATION);
    assert_eq!(asked(&mut rt), "None", "it fills the screen already");
    does(&mut rt, DISTRACTION_FREE);
    assert_eq!(asked(&mut rt), "Some(Set(false))");
    rt.set_full_screen(false);
    settle(&mut rt, 3);
    assert_eq!(rt.state.view_modes.mode(), Mode::DistractionFree);
    does(&mut rt, DISTRACTION_FREE);
    assert_eq!(asked(&mut rt), "None");
    assert_eq!(frame(&rt), [true; 4]);
    assert!(is_shown(&rt, PROBLEMS_WINDOW));
}

/// The green button and the keys of the system end the mode; a window that filled the screen before goes on doing so.
#[test]
fn u58_ui102_the_full_screen_of_the_system_and_of_the_mode() {
    let (_project, mut rt) = started();
    does(&mut rt, ZEN);
    rt.set_full_screen(true);
    settle(&mut rt, 3);
    asked(&mut rt);
    rt.set_full_screen(false);
    settle(&mut rt, 40);
    assert_eq!(rt.state.view_modes.mode(), Mode::Normal);
    assert_eq!(frame(&rt), [true; 4]);
    assert_eq!(asked(&mut rt), "None", "it is done");

    rt.set_full_screen(true);
    settle(&mut rt, 3);
    assert_eq!(frame(&rt), [true; 4], "the full screen alone hides nothing");
    does(&mut rt, ZEN);
    assert_eq!(asked(&mut rt), "None");
    assert_eq!(frame(&rt), [false; 4]);
    does(&mut rt, ZEN);
    assert_eq!(asked(&mut rt), "None", "it filled the screen before");
    assert_eq!(frame(&rt), [true; 4]);
}

#[test]
fn u58_ui104_a_presentation_is_bigger_and_has_a_size_of_its_own() {
    let (_project, mut rt) = started();
    let value = |s: &State, key: &str| {
        let project = s.project.as_ref().unwrap();
        project.settings.get(key.into()).unwrap()
    };
    does(&mut rt, PRESENTATION);
    assert_eq!(asked(&mut rt), "Some(Set(true))");
    assert_eq!(zoom(&rt.state), 1.75);
    assert!(!rt.state.view_modes.is_centered(), "from edge to edge");
    press_keys(&mut rt, "ctrl-alt-=");
    wait_until(&mut rt, "the next size", |s| zoom(s) == 2.);
    assert_eq!(value(&rt.state, PRESENTATION_SETTING), Value::Integer(200));
    assert_eq!(value(&rt.state, ZOOM_SETTING), Value::Integer(100));
    press_keys(&mut rt, "ctrl-alt-0");
    wait_until(&mut rt, "the first size", |s| zoom(s) == 1.75);
    does(&mut rt, PRESENTATION);
    assert_eq!(zoom(&rt.state), 1.);
}

/// UI-108: the modes are in Quick Switch Scheme.
#[test]
fn u58_ui108_the_modes_are_in_the_list_of_the_schemes() {
    let (_project, mut rt) = started();
    press_keys(&mut rt, "ctrl-`");
    settle(&mut rt, 3);
    assert_eq!(rt.state.schemes.titles().last(), Some(&"View Mode"));
    click(&mut rt, &line_key(3));
    settle(&mut rt, 3);
    let titles = ["Normal", "Distraction-Free", "Zen", "Presentation"];
    assert_eq!(rt.state.schemes.titles(), titles);
    assert_eq!(rt.state.schemes.highlighted(), Some("Normal"));
    press_keys(&mut rt, "down");
    settle(&mut rt, 3);
    assert_eq!(rt.state.view_modes.mode(), Mode::Normal, "only highlighted");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 40);
    assert_eq!(rt.state.view_modes.mode(), Mode::DistractionFree);
    assert!(!rt.state.schemes.is_open());
    assert!(!is_shown(&rt, PROBLEMS_WINDOW));
    press_keys(&mut rt, "ctrl-`");
    settle(&mut rt, 3);
    click(&mut rt, &line_key(3));
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.schemes.highlighted(),
        Some("Distraction-Free"),
        "the mode the window is in"
    );
}

/// UI-105: the action and its keys are said while it is switched on, for a few seconds.
#[test]
fn u58_ui105_the_actions_are_said_to_the_people_who_watch() {
    let (_project, mut rt) = started();
    let said = |rt: &Runtime<State>| {
        let there = rt.find(assistant::SAID_ID).is_some();
        there.then(|| {
            crate::testing::element(rt, assistant::SAID_ID)
                .label
                .unwrap()
        })
    };
    press_keys(&mut rt, "ctrl-`");
    press_keys(&mut rt, "ctrl-`");
    settle(&mut rt, 3);
    assert_eq!(said(&rt), None, "it is off");
    does(&mut rt, assistant::TOGGLE);
    wait_until(&mut rt, "it is on", assistant::is_on);
    press_keys(&mut rt, "ctrl-`");
    settle(&mut rt, 3);
    assert_eq!(said(&rt).as_deref(), Some("Quick Switch Scheme ⌃`"));
    press_keys(&mut rt, "ctrl-`");
    settle(&mut rt, 60 * 3);
    assert!(said(&rt).is_some(), "three seconds");
    settle(&mut rt, 60 * 2);
    assert_eq!(said(&rt), None, "five seconds");
    // The dots that say that the action asks something more are no part of its name.
    press_keys(&mut rt, "cmd-shift-a");
    settle(&mut rt, 3);
    let action = said(&rt).unwrap();
    assert!(action.starts_with("Find Action"), "{action}");
}
