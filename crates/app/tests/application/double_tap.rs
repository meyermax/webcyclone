//! NAV-6: a double tap of Shift in the application. The gestures of probe A of step 1 of stage 2, with the
//! real recognizer, keymap, bridge and places to focus. The default keymaps bind `shift shift` to Search
//! Everywhere (step 8, `search.rs`); here a keymap file binds it to a command of the test, which is stronger.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{
    AppContext as _, Capslock, InputEvent as _, Modifiers, ModifiersChangedEvent, MouseButton,
    ScrollDelta, ScrollEvent, TestAppContext, point, px, test::TestEventExt as _,
};
use webcyclone_core::{DOUBLE_TAP_INTERVAL_SETTING, api::values::Value};

use crate::support::{
    FILE, HAS_TREE, Log, Place, Profile, Running, TREE, command, take, user_binding,
};

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..NONE
};

const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
    function: false,
};

impl Running {
    fn modifiers(&self, modifiers: Modifiers) {
        self.update(|window, cx| window.change_modifiers(modifiers, cx));
        self.settle();
    }

    fn wait(&self, milliseconds: u64) {
        let executor = self.cx.borrow().executor();
        executor.advance_clock(Duration::from_millis(milliseconds));
        self.settle();
    }

    fn tap(&self) {
        self.modifiers(SHIFT);
        self.wait(50);
        self.modifiers(NONE);
        self.wait(50);
    }

    fn double_tap(&self) {
        self.tap();
        self.tap();
    }
}

/// The default keymaps bind `shift shift` to Search Everywhere (step 8); a test of what no binding does takes
/// it away.
const WITHOUT_SEARCH_EVERYWHERE: &str =
    "[[unbind]]\ncommand = \"ui.search-everywhere\"\nkeys = \"shift shift\"\n";

/// An application whose keymap file binds `shift shift`, with the commands `test.one` and `test.two`; the
/// latter works only in a tool window.
fn start(keymap: &str, cx: &TestAppContext) -> (Running, Log) {
    let profile = Profile::new();
    std::fs::write(profile.keymap(), keymap).unwrap();
    // One application goes to every place.
    for place in Place::all() {
        place.prepare(&profile, cx);
    }
    let running = profile.start(cx);
    let log = running.register(vec![
        command("test.one", None),
        command("test.two", Some("tool-window")),
    ]);
    (running, log)
}

fn bound(context: Option<&str>, command: &str) -> String {
    let binding = user_binding("shift shift", command);
    match context {
        Some(context) => format!("{binding}context = \"{context}\"\n"),
        None => binding,
    }
}

/// The gesture works wherever the focus is: in the window, in an editor, in a tree, in the palette.
#[gpui_kit::test]
fn nav_6_a_double_shift_runs_its_command_wherever_the_focus_is(cx: &mut TestAppContext) {
    let (running, log) = start(&bound(None, "test.one"), cx);
    running.tap();
    assert_eq!(take(&log), [""; 0], "one tap");
    running.wait(1000);
    running.double_tap();
    assert_eq!(take(&log), ["test.one"], "in the window");

    for place in Place::all() {
        place.go(&running);
        running.double_tap();
        assert_eq!(take(&log), ["test.one"], "{place:?}");
    }

    running.open_palette();
    running.double_tap();
    assert_eq!(take(&log), ["test.one"], "in the palette");
    assert_eq!(running.messages(), [""; 0]);
}

/// The binding has a context, as any other: the one of the place where the focus is runs.
#[gpui_kit::test]
fn nav_6_a_double_shift_runs_the_binding_of_the_place(cx: &mut TestAppContext) {
    let keymap = bound(Some("editor"), "test.one") + &bound(Some("tool-window"), "test.two");
    let (running, log) = start(&keymap, cx);
    running.open_file(FILE);
    running.double_tap();
    assert_eq!(take(&log), ["test.one"]);
    if HAS_TREE {
        running.focus_tool_window(TREE);
        running.double_tap();
        assert_eq!(take(&log), ["test.two"]);
    }
    running.open_palette();
    running.double_tap();
    assert_eq!(take(&log), [""; 0], "the palette has neither");
}

/// A command that is not available leaves the keys to the next binding; no element hears of a key that does
/// not exist, and nothing is typed.
#[gpui_kit::test]
fn nav_6_a_double_shift_that_runs_nothing_types_nothing(cx: &mut TestAppContext) {
    let keymap = bound(None, "test.two") + WITHOUT_SEARCH_EVERYWHERE;
    let (running, log) = start(&keymap, cx);
    running.open_file(FILE);
    let text = |running: &Running| {
        let tab = running.tab(FILE).expect("the file is open");
        let cx = running.cx.borrow();
        cx.read(|cx| tab.read(cx).editor().read(cx).value())
    };
    let before = text(&running);
    running.double_tap();
    assert_eq!(take(&log), [""; 0]);
    assert_eq!(text(&running), before);

    // Without a binding at all the key of the double tap is not even dispatched.
    let (running, log) = start(WITHOUT_SEARCH_EVERYWHERE, cx);
    running.open_file(FILE);
    let heard: Rc<RefCell<Vec<String>>> = Rc::default();
    let observer = {
        let heard = heard.clone();
        running.cx.borrow_mut().update(|cx| {
            cx.observe_keystrokes(move |event, _, _| {
                heard.borrow_mut().push(event.keystroke.key.clone());
            })
        })
    };
    running.double_tap();
    assert_eq!(take(&log), [""; 0]);
    assert_eq!(text(&running), before);
    assert_eq!(running.messages(), [""; 0]);
    let heard = heard.borrow().clone();
    assert!(
        !heard.iter().any(|key| key.starts_with("double")),
        "{heard:?}"
    );
    drop(observer);
}

type Gesture = fn(&Running);

/// What a user does with Shift that is not a double tap. All of them take less than the interval.
const OTHER_GESTURES: [(&str, Gesture); 11] = [
    ("typing of capital letters", |running| {
        for key in ["a", "b"] {
            running.modifiers(SHIFT);
            running.update(|window, cx| window.key_down(key, false, cx));
            running.update(|window, cx| window.key_up(key, cx));
            running.modifiers(NONE);
        }
    }),
    ("Shift with arrows", |running| {
        for _ in 0..2 {
            running.modifiers(SHIFT);
            running.update(|window, cx| window.key_down("right", false, cx));
            running.modifiers(NONE);
        }
    }),
    ("a letter between the taps", |running| {
        running.tap();
        running.update(|window, cx| window.key_down("a", false, cx));
        running.tap();
    }),
    ("clicks with Shift", |running| {
        for _ in 0..2 {
            running.modifiers(SHIFT);
            let position = point(px(700.), px(300.));
            running.update(|window, cx| window.pointer_down(position, MouseButton::Left, cx));
            running.update(|window, cx| window.pointer_up(position, MouseButton::Left, cx));
            running.modifiers(NONE);
        }
    }),
    ("a button pressed between the taps", |running| {
        running.tap();
        let position = point(px(700.), px(300.));
        running.update(|window, cx| window.pointer_down(position, MouseButton::Left, cx));
        running.tap();
        running.update(|window, cx| window.pointer_up(position, MouseButton::Left, cx));
    }),
    ("a button released between the taps", |running| {
        let position = point(px(700.), px(300.));
        running.update(|window, cx| window.pointer_down(position, MouseButton::Left, cx));
        running.tap();
        running.update(|window, cx| window.pointer_up(position, MouseButton::Left, cx));
        running.tap();
    }),
    ("the wheel with Shift", |running| {
        for _ in 0..2 {
            running.modifiers(SHIFT);
            running.update(|window, cx| {
                let event = ScrollEvent {
                    position: point(px(700.), px(300.)),
                    delta: ScrollDelta::Pixels(point(px(0.), px(10.))),
                    modifiers: SHIFT,
                    ..ScrollEvent::default()
                };
                window.dispatch_event(event.to_platform_input(), cx);
            });
            running.modifiers(NONE);
        }
    }),
    ("capital letters through an input method", |running| {
        // The method takes the key down, GPUI hears of the key up only.
        for key in ["a", "b"] {
            running.modifiers(SHIFT);
            running.update(|window, cx| window.key_up(key, cx));
            running.modifiers(NONE);
        }
    }),
    ("Caps Lock between the taps", |running| {
        running.tap();
        for on in [true, false] {
            running.update(|window, cx| {
                let event = ModifiersChangedEvent {
                    modifiers: NONE,
                    capslock: Capslock { on },
                };
                window.dispatch_event(event.to_platform_input(), cx);
            });
        }
        running.tap();
    }),
    ("Shift held for long, then a tap", |running| {
        running.modifiers(SHIFT);
        running.wait(3000);
        running.modifiers(NONE);
        running.tap();
    }),
    ("two slow taps", |running| {
        running.tap();
        running.wait(600);
        running.tap();
    }),
];

#[gpui_kit::test]
fn nav_6_other_uses_of_shift_are_not_a_double_tap(cx: &mut TestAppContext) {
    let (running, log) = start(&bound(None, "test.one"), cx);
    for place in Place::all() {
        for (name, gesture) in OTHER_GESTURES {
            place.go(&running);
            gesture(&running);
            assert_eq!(take(&log), [""; 0], "{name} in {place:?}");
            running.wait(5000);
        }
        // And the gesture itself still works there.
        place.go(&running);
        running.double_tap();
        assert_eq!(take(&log), ["test.one"], "{place:?}");
    }
}

/// The interval is a setting of the core, read when the modifiers change.
#[gpui_kit::test]
fn nav_6_the_interval_is_a_setting(cx: &mut TestAppContext) {
    let slow = |running: &Running| {
        running.modifiers(SHIFT);
        running.wait(300);
        running.modifiers(NONE);
        running.wait(300);
        running.modifiers(SHIFT);
        running.wait(100);
        running.modifiers(NONE);
    };
    let profile = Profile::new();
    std::fs::write(profile.keymap(), bound(None, "test.one")).unwrap();
    std::fs::write(profile.settings(), "[ui]\ndouble-tap-interval = 800\n").unwrap();
    let running = profile.start(cx);
    let log = running.register(vec![command("test.one", None)]);
    assert_eq!(
        running.setting(DOUBLE_TAP_INTERVAL_SETTING),
        Value::from(800)
    );
    slow(&running);
    assert_eq!(take(&log), ["test.one"], "700 ms of 800");

    std::fs::write(profile.settings(), "[ui]\ndouble-tap-interval = 600\n").unwrap();
    running.read_files_again();
    running.wait(5000);
    slow(&running);
    assert_eq!(take(&log), [""; 0], "700 ms of 600");

    // Out of the range: the closest end of it.
    std::fs::write(profile.settings(), "[ui]\ndouble-tap-interval = 5\n").unwrap();
    running.read_files_again();
    running.wait(5000);
    running.double_tap();
    assert_eq!(take(&log), [""; 0], "200 ms of 100");
    std::fs::write(profile.settings(), "[ui]\ndouble-tap-interval = 5000\n").unwrap();
    running.read_files_again();
    running.wait(5000);
    slow(&running);
    assert_eq!(take(&log), ["test.one"], "700 ms of 2000");
}

/// UI-4: Find Action shows the shortcut as the modifier twice.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn nav_6_find_action_shows_a_double_shift(cx: &mut TestAppContext) {
    let (running, _log) = start(&bound(None, "test.one"), cx);
    running.open_palette();
    running.type_text("Test.one");
    assert_eq!(running.shown_shortcut("Test.one").as_deref(), Some("⇧ ⇧"));
}

/// The release may go to another window: a change of the active window starts over.
#[gpui_kit::test]
fn nav_6_the_taps_have_to_be_in_one_window(cx: &mut TestAppContext) {
    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    let (running, log) = start(&bound(None, "test.one"), cx);
    running.update(|window, _| window.activate_window());
    running.open_file(FILE);
    running.double_tap();
    assert_eq!(take(&log), ["test.one"]);

    running.tap();
    let other = running.cx.borrow_mut().update(|cx| {
        let options = gpui_kit::WindowOptions::default();
        let opened = gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Blank));
        opened.unwrap().0
    });
    let activate = |window: gpui_kit::AnyWindowHandle, running: &Running| {
        let mut cx = running.cx.borrow_mut();
        cx.update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
    };
    activate(other, &running);
    activate(running.app.window, &running);
    // The focus does not count for the recognizer, it only lets the modifiers reach it.
    running.open_file(FILE);
    running.tap();
    assert_eq!(take(&log), [""; 0]);
    running.double_tap();
    assert_eq!(take(&log), ["test.one"], "and then it works again");
}
