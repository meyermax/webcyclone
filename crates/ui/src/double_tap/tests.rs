//! The recognizer without windows: the gestures of probe A. The gestures in a window are in
//! `crates/app/tests/commands/double_tap.rs`.
//!
//! Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.

use std::time::{Duration, Instant};

use gpui_kit::{Capslock, Modifiers};
use webcyclone_core::Keys;

use super::{Input, Modifier, Recognizer, key};
use crate::commands::{gpui_keys, keystrokes};

const INTERVAL: Duration = Duration::from_millis(500);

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

/// One step of a gesture.
enum Step {
    Held(Modifiers),
    CapsLock(Modifiers, bool),
    Other,
}
use Step::{CapsLock, Held, Other};

/// Each step comes so many milliseconds after the previous one.
fn run_with(interval: Duration, steps: &[(u64, Step)]) -> Vec<Modifier> {
    let mut recognizer = Recognizer::default();
    let mut now = Instant::now();
    let mut recognized = Vec::new();
    for (after, step) in steps {
        now += Duration::from_millis(*after);
        let input = match step {
            Held(modifiers) => Input::Modifiers(*modifiers, Capslock { on: false }),
            CapsLock(modifiers, on) => Input::Modifiers(*modifiers, Capslock { on: *on }),
            Other => Input::Other,
        };
        recognized.extend(recognizer.feed(input, now, interval));
    }
    recognized
}

fn run(steps: &[(u64, Step)]) -> Vec<Modifier> {
    run_with(INTERVAL, steps)
}

/// Press, release, press, release: four delays.
fn taps(modifiers: Modifiers, delays: [u64; 4]) -> Vec<Modifier> {
    let [first, second, third, fourth] = delays;
    run(&[
        (first, Held(modifiers)),
        (second, Held(NONE)),
        (third, Held(modifiers)),
        (fourth, Held(NONE)),
    ])
}

#[test]
fn nav_6_two_taps_in_time_are_a_double_tap_of_any_one_modifier() {
    assert_eq!(taps(SHIFT, [0, 80, 120, 80]), [Modifier::Shift]);
    assert_eq!(
        taps(Modifiers::control(), [0, 80, 120, 80]),
        [Modifier::Ctrl]
    );
    assert_eq!(taps(Modifiers::alt(), [0, 80, 120, 80]), [Modifier::Alt]);
    assert_eq!(
        taps(Modifiers::command(), [0, 80, 120, 80]),
        [Modifier::Cmd]
    );
    assert_eq!(taps(Modifiers::function(), [0, 80, 120, 80]), []);
}

/// The whole gesture has to fit, the bound is inclusive.
#[test]
fn nav_6_the_interval_is_from_the_first_press_to_the_second_release() {
    assert_eq!(taps(SHIFT, [0, 100, 300, 100]), [Modifier::Shift]);
    assert_eq!(taps(SHIFT, [0, 100, 300, 101]), []);
    assert_eq!(taps(SHIFT, [0, 100, 401, 10]), [], "a slow second press");
    assert_eq!(taps(SHIFT, [0, 501, 10, 10]), [], "held the first time");
    assert_eq!(taps(SHIFT, [0, 10, 10, 501]), [], "held the second time");
    assert_eq!(taps(SHIFT, [0, 0, 0, 0]), [Modifier::Shift]);
}

/// The setting gives the interval at every step.
#[test]
fn nav_6_the_interval_is_a_parameter() {
    let steps = [
        (0, Held(SHIFT)),
        (100, Held(NONE)),
        (300, Held(SHIFT)),
        (200, Held(NONE)),
    ];
    assert_eq!(
        run_with(Duration::from_millis(600), &steps),
        [Modifier::Shift]
    );
    assert_eq!(run_with(Duration::from_millis(599), &steps), []);
}

/// A tap that comes too late starts over, and a recognized one does not count again.
#[test]
fn nav_6_a_late_tap_is_the_first_one_of_the_next_pair() {
    let late = [
        (0, Held(SHIFT)),
        (50, Held(NONE)),
        (450, Held(SHIFT)),
        (50, Held(NONE)),
        (100, Held(SHIFT)),
        (50, Held(NONE)),
    ];
    assert_eq!(run(&late), [Modifier::Shift]);
    let three = [0, 1, 2].map(|_| [(50, Held(SHIFT)), (50, Held(NONE))]);
    assert_eq!(run(three.as_flattened()), [Modifier::Shift], "three taps");
    let four = [0, 1, 2, 3].map(|_| [(50, Held(SHIFT)), (50, Held(NONE))]);
    assert_eq!(run(four.as_flattened()).len(), 2, "four taps");
}

#[test]
fn nav_6_anything_else_in_between_spoils_it() {
    let steps = || {
        [
            (50, Held(SHIFT)),
            (50, Held(NONE)),
            (50, Held(SHIFT)),
            (50, Held(NONE)),
        ]
    };
    for at in 1..4 {
        let mut gesture = Vec::from(steps());
        gesture.insert(at, (0, Other));
        assert_eq!(run(&gesture), [], "another input before step {at}");
    }
    for (at, held) in [(1, true), (2, false), (3, true)] {
        let modifiers = if held { SHIFT } else { NONE };
        let mut gesture = Vec::from(steps());
        gesture.insert(at, (0, CapsLock(modifiers, true)));
        gesture.insert(at + 1, (0, CapsLock(modifiers, false)));
        assert_eq!(run(&gesture), [], "Caps Lock before step {at}");
    }
    // Before and after it nothing matters.
    for at in [0, 4] {
        let mut gesture = Vec::from(steps());
        gesture.insert(at, (0, Other));
        assert_eq!(run(&gesture), [Modifier::Shift], "another input at {at}");
    }
}

/// The state of Caps Lock itself is not an input, its change is.
#[test]
fn nav_6_caps_lock_may_be_on_all_the_time() {
    let steps = [
        (0, CapsLock(SHIFT, true)),
        (50, CapsLock(NONE, true)),
        (50, CapsLock(SHIFT, true)),
        (50, CapsLock(NONE, true)),
    ];
    assert_eq!(run(&steps), [Modifier::Shift]);
}

#[test]
fn nav_6_other_modifiers_spoil_it() {
    let both = SHIFT | Modifiers::command();
    let command = Modifiers::command();
    for held in [
        // On top of the first or the second press.
        [SHIFT, both, SHIFT, NONE, SHIFT, NONE],
        [SHIFT, NONE, SHIFT, both, SHIFT, NONE],
        // Below it.
        [command, both, command, both, command, NONE],
        // In between.
        [SHIFT, NONE, command, NONE, SHIFT, NONE],
        // Rolled from one to the other.
        [SHIFT, NONE, command, both, SHIFT, NONE],
        // All at once.
        [both, NONE, both, NONE, both, NONE],
        [SHIFT, NONE, both, NONE, NONE, NONE],
    ] {
        let steps = held.map(|modifiers| (10, Held(modifiers)));
        assert_eq!(run(&steps), [], "{held:?}");
    }
}

/// A tap of another modifier is the first one of a pair of its own.
#[test]
fn nav_6_a_double_tap_of_one_modifier_follows_a_tap_of_another() {
    let control = Modifiers::control();
    let held = [SHIFT, NONE, control, NONE, control, NONE];
    let steps = held.map(|modifiers| (10, Held(modifiers)));
    assert_eq!(run(&steps), [Modifier::Ctrl]);
}

/// A platform may report the same modifiers twice, macOS drops such events itself.
#[test]
fn nav_6_a_report_that_changes_nothing_is_ignored() {
    let steps = [
        (0, Held(SHIFT)),
        (10, Held(SHIFT)),
        (10, Held(NONE)),
        (10, Held(NONE)),
        (10, Held(SHIFT)),
        (10, Held(SHIFT)),
        (10, Held(NONE)),
    ];
    assert_eq!(run(&steps), [Modifier::Shift]);
}

/// The keys of a keymap file name the double tap; GPUI binds the key that the recognizer dispatches, and
/// Find Action shows the modifier twice.
#[test]
fn nav_6_the_keys_of_a_keymap_file_name_the_double_tap() {
    let keys = |text: &str| Keys::parse(text).unwrap();
    for (text, modifier, bound) in [
        ("shift shift", Modifier::Shift, "doubleshift"),
        ("ctrl ctrl", Modifier::Ctrl, "doublectrl"),
        ("alt alt", Modifier::Alt, "doublealt"),
        ("cmd cmd", Modifier::Cmd, "doublecmd"),
    ] {
        assert_eq!(Modifier::of(&keys(text)), Some(modifier));
        assert_eq!(gpui_keys(&keys(text)), bound);
        assert_eq!(key(modifier), bound);
        let shown = keystrokes(&keys(text));
        let name = text.split(' ').next().unwrap();
        assert_eq!(shown.len(), 2, "{text}");
        assert!(
            shown.iter().all(|keystroke| keystroke.key == name),
            "{text}"
        );
        assert!(
            shown.iter().all(|keystroke| keystroke.modifiers == NONE),
            "{text}"
        );
    }
    for text in ["cmd-shift-a", "ctrl-k ctrl-s", "shift-a"] {
        assert_eq!(Modifier::of(&keys(text)), None, "{text}");
        assert_eq!(gpui_keys(&keys(text)), text);
    }
}

/// UI-4: Find Action shows the keystrokes of a binding one after another, as the keymap file has them.
#[cfg(target_os = "macos")]
#[test]
fn nav_6_the_component_that_shows_keys_knows_modifiers_by_their_names_in_a_keymap_file() {
    use gpui_kit::component::kbd::Kbd;

    let keys = Keys::parse("shift shift").unwrap();
    let shown: Vec<_> = keystrokes(&keys).iter().map(Kbd::format).collect();
    assert_eq!(shown, ["⇧", "⇧"]);
    for (text, shown) in [("ctrl ctrl", "⌃"), ("alt alt", "⌥"), ("cmd cmd", "⌘")] {
        let keys = Keys::parse(text).unwrap();
        assert_eq!(Kbd::format(&keystrokes(&keys)[0]), shown);
    }
}
