//! Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.

use std::time::{Duration, Instant};

use gpui_kit::{
    Action, AnyWindowHandle, App, AppContext as _, Capslock, Context, Entity, FocusHandle,
    Focusable as _, Global, InputEvent as _, InteractiveElement as _, IntoElement, KeyBinding,
    KeyBindingContextPredicate, KeyDownEvent, Keystroke, Modifiers, ModifiersChangedEvent,
    MouseButton, ParentElement as _, Render, ScrollDelta, ScrollEvent, Styled as _, TestAppContext,
    Window, WindowOptions, actions,
    component::{
        WindowExt as _,
        input::{Editor, EditorState, Input as TextField, InputState},
        kbd::Kbd,
    },
    div, point, px,
    test::{TestEventExt as _, TestWindowExt as _},
};

use super::{INTERVAL, Input, Modifier, Recognizer, gpui_keys, init};

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers {
        control: false,
        alt: false,
        shift: false,
        platform: false,
        function: false,
    }
};

mod recognizer {
    use super::*;

    /// One step of a gesture: how long after the previous one, and what.
    enum Step {
        Held(Modifiers),
        CapsLock(Modifiers, bool),
        Other,
    }
    use Step::{CapsLock, Held, Other};

    const NONE: Modifiers = Modifiers {
        shift: false,
        ..SHIFT
    };

    fn run(steps: &[(u64, Step)]) -> Vec<Modifier> {
        let mut recognizer = Recognizer::new(INTERVAL);
        let mut now = Instant::now();
        let mut recognized = Vec::new();
        for (after, step) in steps {
            now += Duration::from_millis(*after);
            let input = match step {
                Held(modifiers) => Input::Modifiers(*modifiers, Capslock { on: false }),
                CapsLock(modifiers, on) => Input::Modifiers(*modifiers, Capslock { on: *on }),
                Other => Input::Other,
            };
            recognized.extend(recognizer.feed(input, now));
        }
        recognized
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

    #[test]
    fn nav_6_the_keys_of_a_keymap_file_name_the_double_tap() {
        assert_eq!(gpui_keys("shift shift"), "doubleshift");
        assert_eq!(gpui_keys("ctrl ctrl"), "doublectrl");
        assert_eq!(gpui_keys("cmd-shift-a"), "cmd-shift-a");
    }
}

/// UI-4: Find Action shows the keystrokes of a binding one after another, as the keymap file has them.
#[cfg(target_os = "macos")]
#[test]
fn nav_6_the_component_that_shows_keys_knows_modifiers_by_their_names_in_a_keymap_file() {
    for (name, shown) in [("shift", "⇧"), ("ctrl", "⌃"), ("alt", "⌥"), ("cmd", "⌘")] {
        let keystroke = Keystroke {
            key: name.to_owned(),
            ..Keystroke::default()
        };
        assert_eq!(Kbd::format(&keystroke), shown);
    }
}

actions!(probe, [Everywhere, InEditor, InTree, Native, PassedOn]);

/// What ran, and the keys the elements heard of.
#[derive(Default)]
struct Log(Vec<String>);

impl Global for Log {}

fn log(entry: &str, cx: &mut App) {
    cx.global_mut::<Log>().0.push(entry.to_owned());
}

/// An editor of code and a list, as in the product.
#[derive(Clone)]
struct Sample {
    editor: Entity<EditorState>,
    tree: FocusHandle,
    palette: Entity<InputState>,
}

impl Sample {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| EditorState::new(window, cx).default_value("one two three"));
        Self {
            editor,
            tree: cx.focus_handle(),
            palette: cx.new(|cx| InputState::new(window, cx)),
        }
    }
}

impl Render for Sample {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .id("tree")
                    .key_context("tree")
                    .track_focus(&self.tree)
                    .on_key_down(|event: &KeyDownEvent, _, cx| {
                        log(&format!("key down {}", event.keystroke.key), cx);
                    })
                    .size(px(200.)),
            )
            .child(
                div()
                    .key_context("editor")
                    .size_full()
                    .child(Editor::new(&self.editor).size_full()),
            )
    }
}

struct Probe<'a> {
    window: AnyWindowHandle,
    sample: Entity<Sample>,
    cx: &'a mut TestAppContext,
}

/// A window of the sample, with nothing bound.
fn probe(cx: &mut TestAppContext) -> Probe<'_> {
    let (window, sample) = cx.update(|cx| {
        gpui_kit::init(cx);
        init(INTERVAL, cx);
        cx.set_global(Log::default());
        cx.on_action(|_: &Everywhere, cx| log("everywhere", cx));
        cx.on_action(|_: &InEditor, cx| log("in editor", cx));
        cx.on_action(|_: &InTree, cx| log("in tree", cx));
        cx.on_action(|_: &Native, cx| log("native", cx));
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Sample::new(window, cx))
        })
        .unwrap()
    });
    Probe { window, sample, cx }
}

impl Probe<'_> {
    fn update<R>(&mut self, f: impl FnOnce(&Sample, &mut Window, &mut App) -> R) -> R {
        let sample = self.sample.clone();
        let result = self.cx.update_window(self.window, |_, window, cx| {
            let sample = sample.read(cx).clone();
            f(&sample, window, cx)
        });
        self.cx.run_until_parked();
        result.unwrap()
    }

    fn bind(&mut self, keys: &str, action: impl Action, context: Option<&str>) {
        self.cx.update(|cx| {
            let predicate =
                context.map(|context| KeyBindingContextPredicate::parse(context).unwrap().into());
            let binding =
                KeyBinding::load(keys, Box::new(action), predicate, false, None, cx).unwrap();
            cx.bind_keys([binding]);
        });
    }

    fn focus_editor(&mut self) {
        self.update(|sample, window, cx| {
            let focus = sample.editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
    }

    fn focus_tree(&mut self) {
        self.update(|sample, window, cx| window.focus(&sample.tree, cx));
    }

    fn open_palette(&mut self) {
        self.update(|sample, window, cx| {
            let palette = sample.palette.clone();
            let focus = palette.read(cx).focus_handle(cx);
            window.open_dialog(cx, move |dialog, _, _| {
                dialog.child(TextField::new(&palette))
            });
            window.focus(&focus, cx);
        });
        self.update(|_, window, cx| window.render_frame(cx));
    }

    fn modifiers(&mut self, modifiers: Modifiers) {
        self.update(|_, window, cx| window.change_modifiers(modifiers, cx));
    }

    fn wait(&mut self, milliseconds: u64) {
        let duration = Duration::from_millis(milliseconds);
        self.cx.executor().advance_clock(duration);
    }

    fn tap(&mut self) {
        self.modifiers(SHIFT);
        self.wait(50);
        self.modifiers(Modifiers::none());
        self.wait(50);
    }

    fn done(&mut self) -> Vec<String> {
        self.cx
            .update(|cx| std::mem::take(&mut cx.global_mut::<Log>().0))
    }
}

/// NAV-6: the gesture works wherever the focus is, and the contexts of bindings count.
#[gpui_kit::test]
fn nav_6_a_double_shift_runs_its_binding_in_the_editor_the_tree_and_the_palette(
    cx: &mut TestAppContext,
) {
    let mut probe = probe(cx);
    let keys = gpui_keys("shift shift");
    probe.bind(keys, Everywhere, None);

    probe.focus_editor();
    probe.tap();
    assert_eq!(probe.done(), [""; 0], "one tap");
    probe.wait(1000);
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), ["everywhere"], "in the editor");

    probe.focus_tree();
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), ["everywhere"], "in the tree");

    probe.open_palette();
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), ["everywhere"], "in the palette");
}

#[gpui_kit::test]
fn nav_6_the_bindings_of_a_double_shift_have_contexts_and_priorities(cx: &mut TestAppContext) {
    let mut probe = probe(cx);
    let keys = gpui_keys("shift shift");
    probe.bind(keys, Everywhere, None);
    // How the product writes a condition for GPUI, so that the order of the bindings decides
    // (docs/decisions/0009).
    probe.bind(keys, InEditor, Some("!(!editor)"));
    probe.bind(keys, InTree, Some("!(!tree)"));

    probe.focus_editor();
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), ["in editor"]);
    probe.focus_tree();
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), ["in tree"]);
}

/// The elements never hear of the key that does not exist.
#[gpui_kit::test]
fn nav_6_a_double_shift_without_a_binding_does_nothing(cx: &mut TestAppContext) {
    let mut probe = probe(cx);
    probe.focus_tree();
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), [""; 0]);
    probe.bind(gpui_keys("shift shift"), InEditor, Some("editor"));
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), [""; 0]);
}

#[gpui_kit::test]
fn nav_6_a_double_shift_types_nothing_when_its_action_is_passed_on(cx: &mut TestAppContext) {
    let mut probe = probe(cx);
    probe.cx.update(|cx| {
        cx.on_action(|_: &PassedOn, cx| {
            log("passed on", cx);
            cx.propagate();
        });
    });
    probe.bind(gpui_keys("shift shift"), PassedOn, None);
    probe.focus_editor();
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), ["passed on"]);
    let text = probe.update(|sample, _, cx| sample.editor.read(cx).value());
    assert_eq!(text, "one two three");
}

/// Without focus GPUI tells no element about modifiers: the path to the focus is the root of the window.
/// The product always has something focused (`MainWindow`, `on_focus_lost`).
#[gpui_kit::test]
fn nav_6_gap_a_window_without_focus_has_no_double_shift(cx: &mut TestAppContext) {
    let mut probe = probe(cx);
    probe.bind(gpui_keys("shift shift"), Everywhere, None);
    probe.update(|_, window, cx| window.blur(cx));
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), [""; 0]);
}

/// What happens to Shift while another window is in front is not known here.
#[gpui_kit::test]
fn nav_6_the_taps_have_to_be_in_one_window(cx: &mut TestAppContext) {
    let mut probe = probe(cx);
    probe.bind(gpui_keys("shift shift"), Everywhere, None);
    probe.update(|_, window, _| window.activate_window());
    probe.focus_editor();
    probe.tap();
    probe.tap();
    assert_eq!(probe.done(), ["everywhere"]);

    probe.tap();
    let other = probe.cx.update(|cx| {
        let options = WindowOptions::default();
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Sample::new(window, cx))
        });
        opened.unwrap().0
    });
    let activate = |window: AnyWindowHandle, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
    };
    activate(other, probe.cx);
    activate(probe.window, probe.cx);
    probe.tap();
    assert_eq!(probe.done(), [""; 0]);
}

type Gesture = fn(&mut Probe);

/// What a user does with Shift that is not a double tap. All of them take less than the interval.
const OTHER_GESTURES: [(&str, Gesture); 11] = [
    ("typing of capital letters", |probe| {
        for key in ["a", "b"] {
            probe.modifiers(SHIFT);
            probe.update(|_, window, cx| window.key_down(key, false, cx));
            probe.update(|_, window, cx| window.key_up(key, cx));
            probe.modifiers(Modifiers::none());
        }
    }),
    ("Shift with arrows", |probe| {
        for _ in 0..2 {
            probe.modifiers(SHIFT);
            probe.update(|_, window, cx| window.key_down("right", false, cx));
            probe.modifiers(Modifiers::none());
        }
    }),
    ("a letter between the taps", |probe| {
        probe.tap();
        probe.update(|_, window, cx| window.key_down("a", false, cx));
        probe.tap();
    }),
    ("clicks with Shift", |probe| {
        for _ in 0..2 {
            probe.modifiers(SHIFT);
            let position = point(px(400.), px(20.));
            probe.update(|_, window, cx| window.pointer_down(position, MouseButton::Left, cx));
            probe.update(|_, window, cx| window.pointer_up(position, MouseButton::Left, cx));
            probe.modifiers(Modifiers::none());
        }
    }),
    ("a button pressed between the taps", |probe| {
        probe.tap();
        let position = point(px(400.), px(20.));
        probe.update(|_, window, cx| window.pointer_down(position, MouseButton::Left, cx));
        probe.tap();
        probe.update(|_, window, cx| window.pointer_up(position, MouseButton::Left, cx));
    }),
    ("a button released between the taps", |probe| {
        let position = point(px(400.), px(20.));
        probe.update(|_, window, cx| window.pointer_down(position, MouseButton::Left, cx));
        probe.tap();
        probe.update(|_, window, cx| window.pointer_up(position, MouseButton::Left, cx));
        probe.tap();
    }),
    ("the wheel with Shift", |probe| {
        for _ in 0..2 {
            probe.modifiers(SHIFT);
            probe.update(|_, window, cx| {
                let event = ScrollEvent {
                    position: point(px(400.), px(20.)),
                    delta: ScrollDelta::Pixels(point(px(0.), px(10.))),
                    modifiers: SHIFT,
                    ..ScrollEvent::default()
                };
                window.dispatch_event(event.to_platform_input(), cx);
            });
            probe.modifiers(Modifiers::none());
        }
    }),
    ("capital letters through an input method", |probe| {
        // The method takes the key down, GPUI hears of the key up only.
        for key in ["a", "b"] {
            probe.modifiers(SHIFT);
            probe.update(|_, window, cx| window.key_up(key, cx));
            probe.modifiers(Modifiers::none());
        }
    }),
    ("Caps Lock between the taps", |probe| {
        probe.tap();
        for on in [true, false] {
            probe.update(|_, window, cx| {
                let event = ModifiersChangedEvent {
                    modifiers: Modifiers::none(),
                    capslock: Capslock { on },
                };
                window.dispatch_event(event.to_platform_input(), cx);
            });
        }
        probe.tap();
    }),
    ("Shift held for long, then a tap", |probe| {
        probe.modifiers(SHIFT);
        probe.wait(3000);
        probe.modifiers(Modifiers::none());
        probe.tap();
    }),
    ("two slow taps", |probe| {
        probe.tap();
        probe.wait(600);
        probe.tap();
    }),
];

#[gpui_kit::test]
fn nav_6_other_uses_of_shift_are_not_a_double_tap(cx: &mut TestAppContext) {
    let mut probe = probe(cx);
    probe.bind(gpui_keys("shift shift"), Everywhere, None);
    for (name, gesture) in OTHER_GESTURES {
        probe.focus_editor();
        gesture(&mut probe);
        assert_eq!(probe.done(), [""; 0], "{name}");
        probe.wait(5000);
    }
}

/// GPUI can bind the chord `shift shift` itself. These are the reasons not to.
mod native {
    use super::*;

    #[gpui_kit::test]
    fn nav_6_gap_the_chord_of_gpui_takes_clicks_the_wheel_and_held_keys_for_taps(
        cx: &mut TestAppContext,
    ) {
        let mut probe = probe(cx);
        probe.bind("shift shift", Native, None);
        probe.focus_editor();
        probe.tap();
        probe.tap();
        assert_eq!(probe.done(), ["native"], "it works");

        let mut mistaken = Vec::new();
        for (name, gesture) in OTHER_GESTURES {
            probe.wait(5000);
            probe.focus_editor();
            gesture(&mut probe);
            if !probe.done().is_empty() {
                mistaken.push(name);
            }
        }
        assert_eq!(
            mistaken,
            [
                "clicks with Shift",
                "a button pressed between the taps",
                "a button released between the taps",
                "the wheel with Shift",
                "capital letters through an input method",
                "Caps Lock between the taps",
                "Shift held for long, then a tap",
                "two slow taps",
            ]
        );
    }

    /// A tap that is not the start of anything comes back as a key, and it holds back for a second
    /// what is bound to the tap alone.
    #[gpui_kit::test]
    fn nav_6_gap_the_chord_of_gpui_replays_a_lone_tap_as_a_key(cx: &mut TestAppContext) {
        let mut probe = probe(cx);
        probe.bind("shift shift", Native, None);
        probe.focus_tree();
        probe.tap();
        assert_eq!(probe.done(), [""; 0]);
        probe.wait(1000);
        assert_eq!(probe.done(), ["key down shift"]);
    }
}
