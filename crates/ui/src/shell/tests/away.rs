//! The View Mode of the tool windows: the windows of the system some of them have (U25), and the ones that lie over the
//! editors or hide by themselves (U54), docs/decisions/0188.

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::tool_windows::Dock;

use super::{near, opened, plugin, with_t};
use crate::{
    shell::{
        Focus,
        frame::{EDITORS_KEY, edge_key, place_key},
        places::{Arrangement, Shown, ViewMode},
    },
    testing::{
        SAMPLE_WINDOW, TestProject, click, element, headless, open_file, press_keys, rect,
        register_sample, sample_views, settle, type_text, wait_until,
    },
    tool_windows::title_key,
    window::{self, State},
};

const FLOAT: &str = "ui.tool-window-float";

/// The keys of the windows of the tool windows.
fn windows(rt: &Runtime<State>) -> Vec<String> {
    let keys = rt.shared_window_keys();
    keys.into_iter().map(str::to_owned).collect()
}

/// Frames of every window of the project.
fn frames(rt: &mut Runtime<State>, count: usize) {
    for _ in 0..count {
        rt.frame(1. / 60.);
        for key in windows(rt) {
            rt.with_window(&key, |own| own.frame(1. / 60.));
        }
    }
}

fn command(rt: &mut Runtime<State>, command: &str) {
    rt.update(|s, tx| {
        let ran = window::run_command(s, command, Vec::new(), tx);
        assert_eq!(ran, Ok(()), "{command}");
    });
    frames(rt, 40);
}

/// A project whose tool window `t.left` floats and has the focus, and the key of its window.
fn floating(rt: &mut Runtime<State>) -> String {
    rt.window_focus(true);
    click(rt, &title_key("t.left"));
    settle(rt, 2);
    command(rt, FLOAT);
    let keys = windows(rt);
    assert_eq!(keys.len(), 1, "{keys:?}");
    keys[0].clone()
}

fn is_drawn_in(rt: &mut Runtime<State>, window: &str) -> bool {
    let found = rt.with_window(window, |own| own.find(&title_key("t.left")).is_some());
    found.expect("the window")
}

/// U25, UI-27: Float takes the tool window with the focus out of its place into a window of its own; Window keeps the
/// window it has; Dock Pinned puts it back.
#[test]
fn u25_a_tool_window_has_a_window_of_its_own() {
    let project = with_t();
    let mut rt = opened(&project);
    let own = floating(&mut rt);
    assert!(is_drawn_in(&mut rt, &own));
    assert!(rt.find(&title_key("t.left")).is_none());
    assert!(rt.find(place_key(Dock::Left)).is_none(), "its place closed");
    assert_eq!(rt.state.shell.shown, ["t.right", "t.left"]);
    assert_eq!(rt.focused_window_key(), Some(own.as_str()));
    assert!(rt.state.shell.places.has_focus("t.left"));

    command(&mut rt, "ui.tool-window-window");
    assert_eq!(windows(&rt), [own.as_str()], "the same window");
    command(&mut rt, "ui.tool-window-dock-pinned");
    assert!(windows(&rt).is_empty());
    assert!(rt.find(&title_key("t.left")).is_some());
    assert!(rt.state.shell.places.has_focus("t.left"));
    assert_ne!(rt.focused_window_key(), Some(own.as_str()));
}

/// UI-14 (docs/decisions/0155): a word that nobody gave a color has the one of the text of the theme, light or dark, in the
/// window of the project and in the one of a tool window. Rune draws it white otherwise.
#[test]
fn ui14_a_word_without_a_color_has_the_one_of_the_theme() {
    let color = |rt: &Runtime<State>| element(rt, "sample-view").text_color;
    for dark in [false, true] {
        let project = TestProject::new().with_plugins(register_sample, sample_views);
        let mut rt = headless(State::opening(project.startup(), None), false);
        wait_until(&mut rt, "the project is open", |s| s.project.is_some());
        window::set_dark(&mut rt.state, dark);
        settle(&mut rt, 2);
        assert_eq!(rt.state.look.dark, dark);
        let expected = Some(rt.state.look.text());
        assert_eq!(color(&rt), expected, "dark: {dark}");

        rt.window_focus(true);
        click(&mut rt, &title_key(SAMPLE_WINDOW));
        settle(&mut rt, 2);
        command(&mut rt, FLOAT);
        let keys = windows(&rt);
        assert_eq!(keys.len(), 1, "{keys:?}");
        let apart = rt.with_window(&keys[0], |own| color(own));
        assert_eq!(apart, Some(expected), "in its own window, dark: {dark}");
    }
}

/// U25: the person closes the window: the tool window is hidden and keeps its mode, so its button opens a window again.
#[test]
fn u25_a_window_that_is_closed_hides_its_tool_window() {
    let project = with_t();
    let mut rt = opened(&project);
    let own = floating(&mut rt);
    assert!(rt.request_close_window(&own));
    frames(&mut rt, 5);
    assert!(windows(&rt).is_empty());
    assert!(!rt.state.shell.places.is_shown("t.left"));
    assert_eq!(rt.state.shell.places.mode("t.left"), ViewMode::Float);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);

    crate::shell::run_command(&rt.state, &plugin::toggle("t.left"));
    wait_until(&mut rt, "the tool window", |s| {
        s.shell.places.is_shown("t.left")
    });
    frames(&mut rt, 5);
    let again = windows(&rt);
    assert_eq!(again.len(), 1);
    assert!(is_drawn_in(&mut rt, &again[0]));
    assert_eq!(rt.focused_window_key(), Some(again[0].as_str()));
}

/// U25: Cmd+W, which closes a tab of the editors in the window of the project, closes the window here.
#[test]
fn u25_the_keys_of_a_tab_close_the_window() {
    let project = with_t().file("a.txt", "one");
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    let own = floating(&mut rt);
    rt.with_window(&own, |own| press_keys(own, "cmd-w"));
    frames(&mut rt, 5);
    assert!(windows(&rt).is_empty());
    assert!(!rt.state.shell.places.is_shown("t.left"));
    let front = rt.state.editor.front().map(|tab| tab.name.clone());
    assert_eq!(front.as_deref(), Some("a.txt"), "the tab stays");
}

/// U25: a key in the window of a tool window: Escape goes to the text, and a palette opens in the window of the project,
/// which comes to the front and hears what is typed next.
#[test]
fn u25_the_keys_of_the_window_of_a_tool_window() {
    let project = with_t();
    let mut rt = opened(&project);
    let own = floating(&mut rt);
    rt.with_window(&own, |own| press_keys(own, "cmd-shift-a"));
    frames(&mut rt, 10);
    assert!(rt.state.palettes.open.is_some(), "Find Action");
    assert_ne!(rt.focused_window_key(), Some(own.as_str()));
    type_text(&mut rt, "float");
    let palette = rt.state.palettes.open.as_ref().expect("the palette");
    assert_eq!(palette.query.text, "float");
    press_keys(&mut rt, "escape");
    frames(&mut rt, 10);

    rt.with_window(&own, |own| {
        own.window_focus(true);
        own.frame(1. / 60.);
    });
    frames(&mut rt, 5);
    assert!(rt.state.shell.places.has_focus("t.left"));
    rt.with_window(&own, |own| {
        own.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::NONE,
        });
    });
    frames(&mut rt, 5);
    assert_eq!(*rt.state.shell.places.focus(), Focus::Editors);
    assert_ne!(rt.focused_window_key(), Some(own.as_str()));
    assert_eq!(windows(&rt), [own], "it stays open");
}

/// U40, U25: the program is in front while the window of a tool window is, and is not when that one loses the focus, though
/// the window of the project got no frame meanwhile.
#[test]
fn u40_a_window_of_a_tool_window_counts_as_the_program() {
    let project = with_t();
    let mut rt = opened(&project);
    let own = floating(&mut rt);
    let is_in_front = |rt: &Runtime<State>| {
        let project = rt.state.project.as_ref().expect("the project");
        project.signals.is_in_front()
    };
    assert_eq!(rt.focused_window_key(), Some(own.as_str()));
    assert!(is_in_front(&rt));
    rt.with_window(&own, |own| own.window_focus(false));
    assert!(!is_in_front(&rt), "the person went to another program");
    rt.window_focus(true);
    assert!(is_in_front(&rt));
}

/// U25, REL-3: a window that opens with the project does not take the focus from it.
#[test]
fn u25_a_window_that_was_open_does_not_take_the_focus() {
    let project = with_t();
    let mut rt = opened(&project);
    rt.window_focus(true);
    let front = rt.focused_window_key().map(str::to_owned);
    rt.update(|s, _| {
        s.shell.places.arrange(&Arrangement {
            modes: vec![Shown {
                id: "t.right".into(),
                mode: ViewMode::Window,
                is_open: true,
                bounds: Some([30., 40., 420., 330.]),
            }],
            ..Arrangement::default()
        });
        s.shell.sync_shown();
    });
    frames(&mut rt, 5);
    assert_eq!(windows(&rt).len(), 1);
    assert_eq!(rt.focused_window_key().map(str::to_owned), front);
}

/// U54, UI-26: an undocked window lies over the editors, which keep their room, and goes when the text gets the focus;
/// one that is only not pinned takes the room and goes too.
#[test]
fn u54_a_window_over_the_editors() {
    let project = with_t();
    let mut rt = opened(&project);
    rt.window_focus(true);
    let docked = rect(&rt, EDITORS_KEY);
    click(&mut rt, &title_key("t.left"));
    settle(&mut rt, 2);
    command(&mut rt, "ui.tool-window-dock-unpinned");
    assert_eq!(rect(&rt, EDITORS_KEY), docked, "beside the editors");

    command(&mut rt, "ui.tool-window-undock");
    let editors = rect(&rt, EDITORS_KEY);
    let card = rect(&rt, place_key(Dock::Left));
    assert!(editors[0] < docked[0] && editors[2] > docked[2]);
    assert!(near(card[0], editors[0]) && near(card[3], editors[3]));
    assert!(rt.find(edge_key(Dock::Left)).is_some(), "it is resized");

    let (x, y) = (editors[0] + editors[2] - 20., editors[1] + 40.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 40);
    assert!(!rt.state.shell.places.is_shown("t.left"));
    assert_eq!(rect(&rt, EDITORS_KEY), editors, "the text did not move");
}
