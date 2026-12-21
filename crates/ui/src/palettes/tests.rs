//! The tests of the keys and the palettes (RU-6, docs/decisions/0159): on `rune::Runtime` without a window, with the
//! core on a temporary project (`crate::testing`). The names keep the requirement of the test of `main` they carry over
//! (`crates/app/tests/commands`, `crates/app/tests/application/{find_action,double_tap,keyboard,navigation}.rs`,
//! `crates/ui/src/double_tap/tests.rs`) after `ru6_`.

use std::sync::{Arc, Mutex};

use rune::{Key, KeyContext, KeyEvent, Mods, Runtime, Tx};
use webcyclone_core::{
    ContextKeys, Keys, TrustLevel,
    api::{
        Plugin,
        commands::{Command, Parameter},
        errors::ApiError,
        keymap::KeyBinding,
        manifest::{Contribution, Manifest, StringResource},
        values::ValueKind,
    },
    testing::handlers,
};

use super::{Kind, Tab, Target, keys, labels};
use crate::{
    plugin::{FIND_ACTION, MORE_TOOL_WINDOWS, SEARCH_EVERYWHERE},
    testing::{TestProject, click, headless, settle, wait_until},
    window::State,
};

/// What the commands of the test plugin were called with, in order: `run test.one`.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

/// A window with its project open.
fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    wait_until(&mut rt, "the keymap of the person is read", |s| {
        let project = s.project.as_ref().unwrap();
        project.configuration_read.is_closed()
    });
    settle(&mut rt, 2);
    rt
}

/// The title of a command of the test plugin: `Test.one` for `test.one`.
fn title(id: &str) -> String {
    let mut title = id.to_owned();
    title[..1].make_ascii_uppercase();
    title
}

/// A command of the test plugin, available where `condition` holds.
fn command(id: &str, condition: Option<&str>) -> Contribution {
    Command {
        id: id.into(),
        title_key: id.replace('.', "_"),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    }
    .into()
}

/// A binding of the test plugin, on every platform.
fn binding(keys: &str, command: &str, context: Option<&str>) -> Contribution {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: Vec::new(),
        context: context.map(str::to_owned),
    }
    .into()
}

/// Registers the plugin `id` with `contributions` in the project of the window; its commands write into `log`.
fn register_as(rt: &mut Runtime<State>, id: &str, contributions: Vec<Contribution>, log: &Log) {
    let strings: String = contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::Command(command) => Some(format!(
                "{} = \"{}\"\n",
                command.title_key,
                title(&command.id)
            )),
            _ => None,
        })
        .collect();
    let log = log.clone();
    let plugin = Plugin {
        manifest: Manifest {
            id: id.into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: format!("name = \"Test\"\n{strings}"),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: handlers(move |call| {
            log.0.lock().unwrap().push(call);
            async { Ok::<(), ApiError>(()) }
        }),
    };
    let bound: Vec<String> = plugin
        .manifest
        .contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::KeyBinding(binding) => Some(binding.command.clone()),
            _ => None,
        })
        .collect();
    let project = rt.state.project.as_ref().unwrap();
    project
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .expect("the test plugin is registered");
    wait_until(rt, "the window has the keys of the plugin", move |s| {
        let keymap = s.palettes.bindings().unwrap().keymap();
        let has = |command: &String| {
            keymap
                .bindings()
                .iter()
                .any(|binding| binding.command == *command)
        };
        bound.iter().all(has)
    });
}

fn register(rt: &mut Runtime<State>, contributions: Vec<Contribution>, log: &Log) {
    register_as(rt, "test", contributions, log);
}

/// Waits until the log has `calls`, and takes them.
fn ran(rt: &mut Runtime<State>, log: &Log, calls: &[&str]) {
    let wanted: Vec<String> = calls.iter().map(|call| (*call).to_owned()).collect();
    let seen = log.clone();
    let expected = wanted.clone();
    wait_until(rt, &format!("the calls {wanted:?}"), move |_| {
        seen.0.lock().unwrap().len() >= expected.len()
    });
    assert_eq!(log.take(), wanted);
}

/// Lets the core run what it was given, then checks that nothing ran.
fn ran_nothing(rt: &mut Runtime<State>, log: &Log) {
    for _ in 0..10 {
        rt.frame(1. / 60.);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(log.take(), Vec::<String>::new());
}

/// The key event Rune gives for a keystroke as a keymap of the core writes it, on macOS.
fn event(keystroke: &webcyclone_core::Keystroke) -> KeyEvent {
    let modifiers = keystroke.modifiers;
    // A character that Shift types on a US layout comes with Shift held: `cmd-}` is Cmd+Shift+] on the keyboard.
    let shifted =
        keystroke.key.len() == 1 && "~!@#$%^&*()_+{}|:\"<>?".contains(keystroke.key.as_str());
    let mods = Mods {
        shift: modifiers.shift || shifted,
        cmd: modifiers.cmd,
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        logo: modifiers.cmd,
    };
    let key = match keystroke.key.as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "backspace" => Key::Backspace,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "space" => Key::Text(" ".into()),
        name if name.len() > 1 && name.starts_with('f') => {
            Key::Function(name[1..].parse().expect("a function key"))
        }
        character if modifiers.cmd => Key::Command(character.chars().next().unwrap()),
        character if modifiers.shift => Key::Text(character.to_uppercase()),
        character => Key::Text(character.into()),
    };
    KeyEvent { key, mods }
}

/// Presses keys as a keymap writes them, `ctrl-k ctrl-s`, a frame after each.
fn press(rt: &mut Runtime<State>, keys: &str) {
    let keys = Keys::parse(keys).expect("keys");
    for keystroke in keys.keystrokes() {
        rt.key(event(keystroke));
        rt.frame(1. / 60.);
    }
}

/// Types text into what has the focus, a frame after each character.
fn type_text(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(character.to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1. / 60.);
    }
}

/// Shift pressed and released alone, `held` seconds down and `after` seconds up.
fn tap_shift(rt: &mut Runtime<State>, held: f64, after: f64) {
    let modifier = |pressed: bool| KeyEvent {
        key: Key::Modifier {
            modifier: rune::Modifier::ShiftLeft,
            pressed,
        },
        mods: if pressed { Mods::SHIFT } else { Mods::NONE },
    };
    // A key is handled at the next frame, at its clock: a frame of no time handles it now.
    rt.key(modifier(true));
    rt.frame(0.);
    rt.frame(held);
    rt.key(modifier(false));
    rt.frame(0.);
    rt.frame(after);
}

/// Runs a key through the keymap of the window where the focus is `context`, as `on_key` does after Rune resolved
/// the key contexts of the elements around the focus.
fn press_in(rt: &mut Runtime<State>, keys: &str, context: &[&str]) {
    let mut keys_of_place = ContextKeys::new();
    keys_of_place.add(crate::key_contexts::MAIN_WINDOW);
    for key in context {
        match key.split_once('=') {
            Some((key, value)) => keys_of_place.set(key, value),
            None => keys_of_place.add(*key),
        }
    }
    let keys = Keys::parse(keys).expect("keys");
    for keystroke in keys.keystrokes() {
        let event = event(keystroke);
        let context = keys_of_place.clone();
        rt.update(move |s, tx| {
            super::keymap_key(s, &event, &context, tx);
        });
        rt.frame(1. / 60.);
    }
}

/// The key of the element with the focus.
fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
    let into = seen.clone();
    rt.update(move |_, tx| *into.borrow_mut() = tx.focused().map(str::to_owned));
    seen.take()
}

fn open_kind(rt: &Runtime<State>) -> Option<Kind> {
    rt.state.palettes.open.as_ref().map(|palette| palette.kind)
}

// --- Keys ------------------------------------------------------------------------------------------------------------

/// UI-1 (`main`: `ui1_keys_run_the_command_of_a_plugin`, `ui1_keys_run_a_command_without_focus`): the keys of a
/// binding of a plugin run its command; other keys run nothing.
#[test]
fn ru6_ui1_keys_run_the_command_of_a_plugin() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.one", None),
            binding("cmd-9", "test.one", None),
        ],
        &log,
    );
    press(&mut rt, "cmd-9");
    ran(&mut rt, &log, &["run test.one"]);
    press(&mut rt, "cmd-8");
    press(&mut rt, "9");
    ran_nothing(&mut rt, &log);
}

/// UI-1 (`main`: `ui1_a_command_that_is_not_available_is_not_called`,
/// `ui1_keys_go_to_the_next_binding_when_the_first_does_not_work`): a binding whose command is not available where
/// the focus is leaves its keys to the next binding, and nothing is refused.
#[test]
fn ru6_ui1_keys_go_to_the_next_binding_when_the_first_does_not_work() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.any", None),
            command("test.in-tree", Some("tool-window")),
            command("test.in-editor", Some("editor && mode == full")),
            binding("f2", "test.any", None),
            binding("f2", "test.in-tree", None),
            binding("f1", "test.in-editor", None),
        ],
        &log,
    );
    press_in(&mut rt, "f2", &["tool-window=project-tree.project"]);
    ran(&mut rt, &log, &["run test.in-tree"]);
    press_in(&mut rt, "f2", &["editor"]);
    ran(&mut rt, &log, &["run test.any"]);
    press_in(&mut rt, "f1", &["editor", "mode=full"]);
    ran(&mut rt, &log, &["run test.in-editor"]);
    press_in(&mut rt, "f1", &["editor"]);
    ran_nothing(&mut rt, &log);
    assert!(
        rt.state.shell.messages.is_empty(),
        "a key whose command is not available here is no refusal"
    );
}

/// UI-1 (`main`: `ui1_a_chord_runs_after_its_last_keystroke`): a chord runs after its last keystroke; a keystroke that
/// does not go on runs nothing; a shorter binding of the start that comes later does not wait for the chord.
#[test]
fn ru6_ui1_a_chord_runs_after_its_last_keystroke() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.chord", None),
            command("test.other", None),
            binding("ctrl-k ctrl-s", "test.chord", Some("tool-window")),
            binding("ctrl-k c", "test.other", None),
            binding("ctrl-k", "test.other", Some("editor")),
        ],
        &log,
    );
    let tree = ["tool-window=project-tree.project"];
    press_in(&mut rt, "ctrl-k", &tree);
    assert!(rt.state.palettes.bindings().unwrap().is_waiting());
    ran_nothing(&mut rt, &log);
    press_in(&mut rt, "ctrl-s", &tree);
    ran(&mut rt, &log, &["run test.chord"]);
    press_in(&mut rt, "ctrl-k c", &tree);
    ran(&mut rt, &log, &["run test.other"]);
    press_in(&mut rt, "ctrl-s", &tree);
    press_in(&mut rt, "ctrl-k x", &tree);
    ran_nothing(&mut rt, &log);
    // The start of the chord is bound later: it does not wait for the rest.
    press_in(&mut rt, "ctrl-k", &["editor"]);
    ran(&mut rt, &log, &["run test.other"]);
    assert!(!rt.state.palettes.bindings().unwrap().is_waiting());
}

/// UI-1 (`main`: `ui1_a_chord_of_another_context_is_not_waited_for`): a chord that does not work where the focus is
/// does not hold its first keystroke back; where it works, the shorter binding runs when the chord waited long enough.
#[test]
fn ru6_ui1_a_chord_of_another_context_is_not_waited_for() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.chord", Some("tool-window")),
            command("test.one", None),
            binding("ctrl-k", "test.one", None),
            binding("ctrl-k s", "test.chord", None),
        ],
        &log,
    );
    press_in(&mut rt, "ctrl-k", &["editor"]);
    ran(&mut rt, &log, &["run test.one"]);
    let tree = ["tool-window=project-tree.project"];
    press_in(&mut rt, "ctrl-k", &tree);
    ran_nothing(&mut rt, &log);
    press_in(&mut rt, "s", &tree);
    ran(&mut rt, &log, &["run test.chord"]);
    // The chord waits a second for its next keystroke, then the start runs.
    press_in(&mut rt, "ctrl-k", &tree);
    rt.frame(keys::CHORD_WAITS / 2.);
    ran_nothing(&mut rt, &log);
    rt.frame(keys::CHORD_WAITS);
    rt.frame(1. / 60.);
    ran(&mut rt, &log, &["run test.one"]);
}

/// UI-1 (`main`: `ui1_after_a_change_of_the_file_old_keys_stop_and_new_ones_work`): the keymap file of the person
/// takes keys away and gives new ones; a broken file keeps the keys that worked (REL-1).
#[test]
fn ru6_ui1_after_a_change_of_the_file_old_keys_stop_and_new_ones_work() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.one", None),
            binding("cmd-9", "test.one", None),
        ],
        &log,
    );
    let use_file = |rt: &mut Runtime<State>, text: &str, bound: &'static str| {
        std::fs::write(project.paths().keymap(), text).unwrap();
        let reload = rt.state.project.as_ref().unwrap().keymap.reload();
        reload.detach();
        wait_until(rt, "the window has the keys of the file", move |s| {
            let keymap = s.palettes.bindings().unwrap().keymap();
            keymap
                .shortcuts("test.one")
                .iter()
                .any(|keys| keys.to_string() == bound)
        });
    };
    use_file(
        &mut rt,
        "[[unbind]]\nkeys = \"cmd-9\"\ncommand = \"test.one\"\n\n[[bindings]]\nkeys = \"cmd-7\"\ncommand = \"test.one\"\n",
        "cmd-7",
    );
    press(&mut rt, "cmd-9");
    ran_nothing(&mut rt, &log);
    press(&mut rt, "cmd-7");
    ran(&mut rt, &log, &["run test.one"]);
    use_file(
        &mut rt,
        "[[bindings]]\nkeys = \"f7\"\ncommand = \"test.one\"\n",
        "f7",
    );
    press(&mut rt, "cmd-7");
    ran_nothing(&mut rt, &log);
    press(&mut rt, "f7");
    ran(&mut rt, &log, &["run test.one"]);
    std::fs::write(project.paths().keymap(), "[[bindings").unwrap();
    let reload = rt.state.project.as_ref().unwrap().keymap.reload();
    reload.detach();
    settle(&mut rt, 10);
    press(&mut rt, "f7");
    ran(&mut rt, &log, &["run test.one"]);
}

/// UI-1 (`main`: `ui1_keys_follow_the_registry`): the keys of a plugin go with it.
#[test]
fn ru6_ui1_keys_follow_the_registry() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![command("test.one", None), binding("f5", "test.one", None)],
        &log,
    );
    press(&mut rt, "f5");
    ran(&mut rt, &log, &["run test.one"]);
    rt.state
        .project
        .as_ref()
        .unwrap()
        .registry
        .unregister("test")
        .expect("unregistered");
    wait_until(&mut rt, "the keys of the plugin are gone", |s| {
        let keymap = s.palettes.bindings().unwrap().keymap();
        keymap.shortcuts("test.one").is_empty()
    });
    press(&mut rt, "f5");
    ran_nothing(&mut rt, &log);
}

/// UI-1: the key contexts that the elements around the focus set with Rune (`El::key_context`, `El::key_context_kv`)
/// are the keys of the place, with the main window; the selected element of a tool window is the element of the
/// context.
#[test]
fn ru6_ui1_the_context_is_what_rune_resolves_around_the_focus() {
    let context = KeyContext::resolve([
        &KeyContext::new().with_tag("editor").with_kv("mode", "full"),
        &KeyContext::new()
            .with_kv(crate::key_contexts::TOOL_WINDOW, "git.log")
            .with_kv(keys::ELEMENT, "commit-1"),
    ]);
    let keys = keys::of_context(&context);
    assert!(keys.contains(crate::key_contexts::MAIN_WINDOW));
    assert!(keys.contains("editor"));
    assert!(keys.has_value("mode", "full"));
    assert!(keys.has_value(crate::key_contexts::TOOL_WINDOW, "git.log"));
    assert_eq!(keys.element(), Some("commit-1"));
    assert!(!keys.contains(keys::ELEMENT));
}

/// UI-1: in a window of Rune, the key handler sees the contexts of the focused element and of the elements around it.
#[test]
fn ru6_ui1_rune_gives_the_key_handler_the_contexts_of_the_focus() {
    #[derive(Default)]
    struct Probe {
        seen: Option<ContextKeys>,
    }
    fn view(_: &Probe, _: &mut rune::Cx<Probe>) -> rune::El {
        rune::col().key("root").key_context("main").child(
            rune::el()
                .key("tree")
                .key_context_kv(crate::key_contexts::TOOL_WINDOW, "project-tree.project")
                .child(rune::el().key("row").focusable(true).w(20.).h(20.)),
        )
    }
    let mut rt = Runtime::new(
        Probe::default(),
        view,
        (200., 200.),
        rune::Env::new(false, 2.),
    );
    rt.on_key = Some(|s: &mut Probe, _: &KeyEvent, tx: &mut Tx| {
        s.seen = Some(keys::context_keys(tx));
        true
    });
    rt.frame(0.);
    let (x, y) = rt.find("row").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
    rt.key(KeyEvent {
        key: Key::Function(5),
        mods: Mods::NONE,
    });
    rt.frame(1. / 60.);
    let seen = rt.state.seen.clone().expect("the key reached the handler");
    assert!(seen.has_value(crate::key_contexts::TOOL_WINDOW, "project-tree.project"));
    assert!(seen.contains("main"));
}

/// UI-1: every binding of the default keymap of macOS is a chord Rune matches, or a double tap; a keystroke of the core
/// and its chord name the same keys.
#[test]
fn ru6_ui1_rune_reads_the_keys_of_the_default_keymap() {
    let project = TestProject::new();
    let rt = window(&project);
    let keymap = rt.state.palettes.bindings().unwrap().keymap().clone();
    let mut checked = 0;
    for binding in keymap.bindings() {
        if super::double_tap::Modifier::of(&binding.keys).is_some() {
            continue;
        }
        for keystroke in binding.keys.keystrokes() {
            let chord = keys::chord(keystroke)
                .unwrap_or_else(|| panic!("Rune reads {} of {}", binding.keys, binding.command));
            assert!(
                chord.matches(&event(keystroke)),
                "{} matches its own key event",
                binding.keys
            );
            checked += 1;
        }
    }
    // The bindings of the commands of the core: the ones of absent plugins wait for them.
    assert!(checked > 20, "{checked}");
    let find_action = keymap.shortcuts(FIND_ACTION).first().cloned().unwrap();
    assert_eq!(keys::label(&find_action), "⇧⌘A");
    let search = keymap
        .shortcuts(SEARCH_EVERYWHERE)
        .first()
        .cloned()
        .unwrap();
    assert_eq!(keys::label(&search), "⇧ ⇧");
}

// --- Double tap ------------------------------------------------------------------------------------------------------

/// NAV-6 (`main`: `nav_6_a_double_shift_runs_its_command_wherever_the_focus_is`, `nav6_a_double_shift_opens_search_everywhere`):
/// one tap does nothing; two taps within the interval open Search Everywhere; a second double tap keeps it.
#[test]
fn ru6_nav_6_a_double_shift_opens_search_everywhere() {
    let project = TestProject::new();
    let mut rt = window(&project);
    tap_shift(&mut rt, 0.05, 0.05);
    assert_eq!(open_kind(&rt), None, "one tap");
    rt.frame(1.);
    tap_shift(&mut rt, 0.05, 0.05);
    tap_shift(&mut rt, 0.05, 0.05);
    assert_eq!(open_kind(&rt), Some(Kind::Everywhere(Tab::All)));
    // In the field of the palette, a double tap is a double tap too.
    rt.frame(1.);
    press(&mut rt, "tab");
    assert_eq!(open_kind(&rt), Some(Kind::Everywhere(Tab::Files)));
    tap_shift(&mut rt, 0.05, 0.05);
    tap_shift(&mut rt, 0.05, 0.05);
    assert_eq!(
        open_kind(&rt),
        Some(Kind::Everywhere(Tab::All)),
        "back to the tab of everything"
    );
}

/// NAV-6 (`main`: `nav_6_other_uses_of_shift_are_not_a_double_tap`): a capital letter between the taps, Shift held too
/// long, two slow taps are no double tap.
#[test]
fn ru6_nav_6_other_uses_of_shift_are_not_a_double_tap() {
    let project = TestProject::new();
    let mut rt = window(&project);
    // A key between the taps.
    tap_shift(&mut rt, 0.05, 0.05);
    press(&mut rt, "shift-a");
    tap_shift(&mut rt, 0.05, 0.05);
    assert_eq!(open_kind(&rt), None, "a letter between");
    rt.frame(5.);
    // Held for long.
    tap_shift(&mut rt, 0.05, 0.05);
    tap_shift(&mut rt, 3., 0.05);
    assert_eq!(open_kind(&rt), None, "held for long");
    rt.frame(5.);
    // Slow.
    tap_shift(&mut rt, 0.05, 0.6);
    tap_shift(&mut rt, 0.05, 0.05);
    assert_eq!(open_kind(&rt), None, "two slow taps");
}

/// NAV-6 (`main`: `nav_6_the_interval_is_a_setting`): the interval is the setting `ui.double-tap-interval`, within
/// its range.
#[test]
fn ru6_nav_6_the_interval_is_a_setting() {
    let slow = |rt: &mut Runtime<State>| {
        tap_shift(rt, 0.3, 0.3);
        tap_shift(rt, 0.1, 0.05);
    };
    let project = TestProject::new().settings("[ui]\ndouble-tap-interval = 800\n");
    let mut rt = window(&project);
    slow(&mut rt);
    assert_eq!(open_kind(&rt), Some(Kind::Everywhere(Tab::All)), "at 800");

    let project = TestProject::new().settings("[ui]\ndouble-tap-interval = 600\n");
    let mut rt = window(&project);
    slow(&mut rt);
    assert_eq!(open_kind(&rt), None, "at 600");
}

/// NAV-6 (`main`: `nav_6_a_double_shift_runs_the_binding_of_the_place`): a double tap runs the binding of the place;
/// the field of a palette has no key of a place.
#[test]
fn ru6_nav_6_a_double_shift_runs_the_binding_of_the_place() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.one", None),
            command("test.two", None),
            binding("shift shift", "test.one", Some("editor")),
            binding("shift shift", "test.two", Some("tool-window")),
        ],
        &log,
    );
    let tap_in = |rt: &mut Runtime<State>, context: &'static [&'static str]| {
        for pressed in [true, false, true, false] {
            let event = KeyEvent {
                key: Key::Modifier {
                    modifier: rune::Modifier::ShiftLeft,
                    pressed,
                },
                mods: if pressed { Mods::SHIFT } else { Mods::NONE },
            };
            let mut keys_of_place = ContextKeys::new();
            for key in context {
                keys_of_place.add(*key);
            }
            rt.update(move |s, tx| {
                super::keymap_key(s, &event, &keys_of_place, tx);
            });
            rt.frame(0.05);
        }
    };
    tap_in(&mut rt, &["main-window", "editor"]);
    ran(&mut rt, &log, &["run test.one"]);
    tap_in(&mut rt, &["main-window", "tool-window"]);
    ran(&mut rt, &log, &["run test.two"]);
    tap_in(&mut rt, &[]);
    ran_nothing(&mut rt, &log);
}

// --- Find Action -----------------------------------------------------------------------------------------------------

/// UI-4 (`main`: `ui1_the_default_keys_open_the_palette`, `ui4_the_query_finds_the_best_match_and_enter_runs_it`):
/// Cmd+Shift+A opens Find Action; typing finds the best match first; Enter runs it and closes the palette; a query
/// that matches nothing leaves the palette open and says so.
#[test]
fn ru6_ui4_the_query_finds_the_best_match_and_enter_runs_it() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.other", None),
            command("test.tree", None),
            command("test.one", None),
        ],
        &log,
    );
    press(&mut rt, "cmd-shift-a");
    assert_eq!(open_kind(&rt), Some(Kind::FindAction));
    settle(&mut rt, 2);
    assert!(rt.find(super::FIND_ACTION_ID).is_some());
    let context = &rt.state.palettes.open.as_ref().unwrap().context;
    assert!(context.contains("main-window"), "the context of the window");
    type_text(&mut rt, "test oth");
    assert_eq!(labels(&rt.state), ["Test.other"]);
    press(&mut rt, "enter");
    ran(&mut rt, &log, &["run test.other"]);
    assert_eq!(open_kind(&rt), None);

    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    type_text(&mut rt, "nothing like that");
    assert!(labels(&rt.state).is_empty());
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().note.as_deref(),
        Some("There is no such action")
    );
    press(&mut rt, "enter");
    assert_eq!(open_kind(&rt), Some(Kind::FindAction), "Enter on nothing");
    ran_nothing(&mut rt, &log);
}

/// UI-4 (`main`: `ui4_the_arrows_and_the_mouse_choose_another_action`): the arrows move the highlight, Enter runs the
/// highlighted action; a click on a row runs it.
#[test]
fn ru6_ui4_the_arrows_and_the_mouse_choose_another_action() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![command("test.one", None), command("test.two", None)],
        &log,
    );
    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    type_text(&mut rt, "test.");
    assert_eq!(labels(&rt.state), ["Test.one", "Test.two"]);
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().selected, Some(0));
    press(&mut rt, "down");
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().selected, Some(1));
    press(&mut rt, "enter");
    ran(&mut rt, &log, &["run test.two"]);

    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    type_text(&mut rt, "test.");
    press(&mut rt, "up");
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().selected,
        Some(1),
        "up from the first goes around"
    );
    settle(&mut rt, 30);
    click(&mut rt, &super::view::row_key(0));
    ran(&mut rt, &log, &["run test.one"]);
    assert_eq!(open_kind(&rt), None);
}

/// UI-4 (`main`: `ui4_the_strongest_shortcut_is_shown`): the row of an action shows its strongest shortcut, the
/// person's over the plugin's, a whole chord; an action without keys shows none.
#[test]
fn ru6_ui4_the_strongest_shortcut_is_shown() {
    let project = TestProject::new();
    std::fs::write(
        project.paths().keymap(),
        "[[bindings]]\nkeys = \"f9\"\ncommand = \"test.one\"\n\n[[bindings]]\nkeys = \"ctrl-k ctrl-t\"\ncommand = \"test.two\"\n",
    )
    .unwrap();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.one", None),
            command("test.two", None),
            command("test.three", None),
            binding("f7", "test.one", None),
        ],
        &log,
    );
    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    type_text(&mut rt, "test.");
    let palette = rt.state.palettes.open.as_ref().unwrap();
    let keys: Vec<_> = palette.rows.iter().map(|row| row.keys.clone()).collect();
    assert_eq!(
        keys,
        [Some("F9".to_owned()), None, Some("⌃K ⌃T".to_owned())],
        "{:?}",
        labels(&rt.state)
    );
    settle(&mut rt, 2);
    assert!(rt.find("palette-row-0-keys").is_some());
    assert!(rt.find("palette-row-1-keys").is_none());
}

/// UI-4 (`main`: `ui4_escape_closes_the_palette_and_the_focus_is_where_it_was`, `ui4_a_click_outside_closes_the_palette`):
/// Escape closes the palette, and so does a press outside it; nothing runs.
#[test]
fn ru6_ui4_escape_and_a_click_outside_close_the_palette() {
    let project = TestProject::new();
    let mut rt = window(&project);
    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 30);
    type_text(&mut rt, "tree");
    press(&mut rt, "escape");
    assert_eq!(open_kind(&rt), None, "Escape");
    settle(&mut rt, 30);
    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 30);
    let (x, y) = (700., 800.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
    assert_eq!(open_kind(&rt), None, "a click outside");
}

/// UI-4: the palette is modal frosted glass that springs in and out: it fades and grows in, the field has the focus,
/// and after it closes it stays on the screen until its exit has played.
#[test]
fn ru6_ui4_the_palette_springs_in_and_out_with_the_focus_in_its_field() {
    let project = TestProject::new();
    let mut rt = window(&project);
    press(&mut rt, "cmd-shift-a");
    let early = rt.presented(super::FIND_ACTION_ID).expect("mounted").1;
    settle(&mut rt, 40);
    let late = rt.presented(super::FIND_ACTION_ID).expect("still there").1;
    assert!(early < late, "it fades in: {early} → {late}");
    assert_eq!(
        focused(&mut rt).as_deref(),
        Some(super::QUERY_ID),
        "the field has the focus"
    );
    press(&mut rt, "escape");
    assert!(
        rt.presented(super::FIND_ACTION_ID).is_some(),
        "it is still leaving"
    );
    settle(&mut rt, 60);
    assert!(rt.presented(super::FIND_ACTION_ID).is_none(), "it left");
    assert!(!rt.animating(), "and the window is at rest");
}

/// UI-4 (`main`: `ui4_the_palette_opens_with_an_empty_query_and_only_once`): the keys of the open palette keep it as it
/// is; opened again, the query is empty.
#[test]
fn ru6_ui4_the_palette_opens_with_an_empty_query_and_only_once() {
    let project = TestProject::new();
    let mut rt = window(&project);
    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    type_text(&mut rt, "find");
    press(&mut rt, "cmd-shift-a");
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(palette.query.text, "find");
    assert_eq!(
        labels(&rt.state).first().map(String::as_str),
        Some("Find Action")
    );
    press(&mut rt, "escape");
    press(&mut rt, "cmd-shift-a");
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().query.text, "");
}

/// UI-4 (`main`: `ui4_an_action_is_available_where_the_focus_was`): an action that is not available where the focus
/// was is listed but not highlighted, and Enter and a click do nothing with it.
#[test]
fn ru6_ui4_an_action_is_available_where_the_focus_was() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    register(
        &mut rt,
        vec![
            command("test.in-editor", Some("editor")),
            command("test.tree", None),
        ],
        &log,
    );
    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    type_text(&mut rt, "test.in-editor");
    assert_eq!(labels(&rt.state), ["Test.in-editor"]);
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(palette.selected, None);
    assert!(!palette.rows[0].available);
    press(&mut rt, "enter");
    settle(&mut rt, 30);
    click(&mut rt, &super::view::row_key(0));
    ran_nothing(&mut rt, &log);
    assert_eq!(open_kind(&rt), Some(Kind::FindAction));
}

/// UI-4 (`main`: `ui4_the_list_follows_the_plugins`, `ui4_the_list_follows_the_keymap`): the list follows the
/// actions of the registry while the palette is open, and the highlight stays on its action; the query stays.
#[test]
fn ru6_ui4_the_list_follows_the_plugins() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    press(&mut rt, "cmd-shift-a");
    settle(&mut rt, 2);
    type_text(&mut rt, "test.");
    assert!(labels(&rt.state).is_empty());
    register(&mut rt, vec![command("test.two", None)], &log);
    wait_until(&mut rt, "the action comes", |s| labels(s) == ["Test.two"]);
    register_as(&mut rt, "test2", vec![command("test2.later", None)], &log);
    wait_until(&mut rt, "the other action comes", |s| labels(s).len() == 2);
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(
        palette.rows[palette.selected.unwrap()].label,
        "Test.two",
        "the highlight stays"
    );
    assert_eq!(palette.query.text, "test.");
}

/// UI-4 (`main`: `ui4_other_threads_ask_the_window_to_do_a_command_of_the_core`): a plugin runs Find Action on another
/// thread; the window opens it on its main thread and the plugin hears that it did.
#[test]
fn ru6_ui4_other_threads_ask_the_window_to_open_find_action() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let calls = rt.state.project.as_ref().unwrap().calls.clone();
    let (answer, answered) = async_channel::bounded(1);
    let call = calls
        .run_command(FIND_ACTION, Vec::new())
        .expect("the call starts");
    let runtime = rt.state.project.as_ref().unwrap().runtime.clone();
    runtime.spawn(Box::pin(async move {
        let _ = answer.send(call.await).await;
    }));
    let answered = Arc::new(answered);
    let waiting = answered.clone();
    wait_until(&mut rt, "the window answers", move |_| !waiting.is_empty());
    answered.try_recv().unwrap().expect("the window did it");
    assert_eq!(open_kind(&rt), Some(Kind::FindAction));
    settle(&mut rt, 2);
    assert!(rt.find(super::FIND_ACTION_ID).is_some());
}

/// UI-4: the actions of Search Everywhere are the ones of Find Action, on its tab of actions; the tab of symbols keeps
/// the query (`main`: `nav6_the_actions_are_the_ones_of_find_action`, `nav6_the_tabs_are_switched_with_the_keyboard`).
#[test]
fn ru6_nav6_the_actions_are_the_ones_of_find_action_and_the_tabs_go_round() {
    let project = TestProject::new();
    let mut rt = window(&project);
    for query in ["", "find", "go", "theme"] {
        press(&mut rt, "cmd-shift-a");
        settle(&mut rt, 2);
        type_text(&mut rt, query);
        let actions = labels(&rt.state);
        press(&mut rt, "escape");
        rt.update(|s, tx| super::open_palette(s, Kind::Everywhere(Tab::Actions), tx));
        settle(&mut rt, 2);
        type_text(&mut rt, query);
        assert_eq!(labels(&rt.state), actions, "{query:?}");
        press(&mut rt, "escape");
    }
    rt.update(|s, tx| super::open_palette(s, Kind::Everywhere(Tab::All), tx));
    settle(&mut rt, 2);
    let mut seen = Vec::new();
    for _ in 0..6 {
        seen.push(open_kind(&rt).unwrap());
        press(&mut rt, "tab");
    }
    let tabs: Vec<_> = [
        Tab::All,
        Tab::Files,
        Tab::Symbols,
        Tab::Actions,
        Tab::Text,
        Tab::All,
    ]
    .into_iter()
    .map(Kind::Everywhere)
    .collect();
    assert_eq!(seen, tabs);
    assert_eq!(open_kind(&rt), Some(Kind::Everywhere(Tab::Files)));
    press(&mut rt, "shift-tab");
    press(&mut rt, "shift-tab");
    assert_eq!(open_kind(&rt), Some(Kind::Everywhere(Tab::Text)));
    type_text(&mut rt, "quit");
    rt.update(|s, tx| {
        let ran = super::run(s, crate::plugin::GO_TO_SYMBOL, Vec::new(), tx);
        assert!(matches!(ran, crate::window::Done::Did(Ok(()))));
    });
    assert_eq!(open_kind(&rt), Some(Kind::Everywhere(Tab::Symbols)));
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().query.text, "quit");
    settle(&mut rt, 2);
    let symbols = rt.find(Tab::Symbols.id());
    assert!(symbols.is_some(), "the tabs are drawn");
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().note.as_deref(),
        Some("Symbols come from a language server, and none is running for this project")
    );
}

// --- More Tool Windows, Recent Files -------------------------------------------------------------------------------

/// UI-19 (`main`: More Tool Windows): every tool window in the order of the columns; typing filters them; the chosen
/// one is shown.
#[test]
fn ru6_ui19_more_tool_windows_lists_every_window_and_shows_the_chosen_one() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let log = Log::default();
    let window_of = |id: &str, title_key: &str, location| {
        webcyclone_core::api::tool_windows::ToolWindow {
            id: id.into(),
            title_key: title_key.into(),
            location,
            icon: None,
            toggle_command: format!("{id}-toggle"),
            content: webcyclone_core::api::tool_windows::ContentKind::Tree,
            open_at_start: false,
            actions: Vec::new(),
        }
        .into()
    };
    use webcyclone_core::api::tool_windows::Dock;
    register(
        &mut rt,
        vec![
            command("test.right-toggle", None),
            command("test.left-toggle", None),
            command("test.bottom-toggle", None),
            window_of("test.right", "test_right-toggle", Dock::Right),
            window_of("test.left", "test_left-toggle", Dock::Left),
            window_of("test.bottom", "test_bottom-toggle", Dock::Bottom),
            binding("cmd-8", "test.bottom-toggle", None),
        ],
        &log,
    );
    rt.update(|s, tx| super::open_palette(s, Kind::ToolWindows, tx));
    assert_eq!(
        labels(&rt.state),
        [
            "Test.left-toggle",
            "Test.bottom-toggle",
            "Test.right-toggle"
        ]
    );
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().rows[1]
            .keys
            .as_deref(),
        Some("⌘8")
    );
    settle(&mut rt, 2);
    type_text(&mut rt, "bott");
    assert_eq!(labels(&rt.state), ["Test.bottom-toggle"]);
    press(&mut rt, "enter");
    assert_eq!(open_kind(&rt), None);
    wait_until(&mut rt, "the window is shown", |s| {
        s.shell.shown.iter().any(|id| id == "test.bottom")
    });
    // The command of the plugin `ui` opens it too.
    rt.update(|s, tx| {
        crate::window::run_command(s, MORE_TOOL_WINDOWS, Vec::new(), tx).unwrap();
    });
    assert_eq!(open_kind(&rt), Some(Kind::ToolWindows));
}

/// A command `editor.open-file` of a test plugin, as the station R3 will give it: its calls say the arguments.
fn open_file_command(rt: &mut Runtime<State>) -> Arc<Mutex<Vec<String>>> {
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = calls.clone();
    struct Open(Arc<Mutex<Vec<String>>>);
    impl webcyclone_core::api::command_handler::CommandHandler for Open {
        fn run(
            &self,
            _command: String,
            args: Vec<webcyclone_core::api::commands::Argument>,
        ) -> webcyclone_core::api::BoxFuture<'_, Result<(), ApiError>> {
            let args: Vec<String> = args
                .into_iter()
                .map(|arg| format!("{}={:?}", arg.name, arg.value))
                .collect();
            self.0.lock().unwrap().push(args.join(" "));
            Box::pin(async { Ok(()) })
        }
    }
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let mut plugin = webcyclone_core::testing::plugin(
        "editor",
        vec![
            Command {
                id: super::open::OPEN_FILE.into(),
                title_key: "title".into(),
                condition: None,
                parameters: vec![
                    parameter("path", ValueKind::Text, true),
                    parameter("line", ValueKind::Integer, false),
                    parameter("character", ValueKind::Integer, false),
                ],
            }
            .into(),
        ],
    );
    plugin.handlers.command_handler = Some(Arc::new(Open(seen)));
    let project = rt.state.project.as_ref().unwrap();
    project
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .expect("the editor of the test");
    calls
}

/// NAV-7 (`main`: `nav7_recent_files_start_with_the_file_before_the_current_one_and_enter_goes_back`,
/// `nav7_typing_filters_recent_files_in_their_order`): Recent Files lists the files the person was in, the one before
/// the current one first and highlighted, the current one last; typing filters and keeps the order; Enter opens the
/// file where its caret was, through the command of the editor.
#[test]
fn ru6_nav7_recent_files_start_with_the_file_before_the_current_one() {
    use webcyclone_core::api::text::Position;
    let project = TestProject::new();
    let mut rt = window(&project);
    let opened = open_file_command(&mut rt);
    rt.update(|s, tx| super::open_palette(s, Kind::RecentFiles, tx));
    assert!(labels(&rt.state).is_empty());
    assert_eq!(
        rt.state.palettes.open.as_ref().unwrap().note.as_deref(),
        Some("No file was open yet")
    );
    press(&mut rt, "escape");
    let place = Position {
        line: 4,
        character: 2,
    };
    rt.update(move |s, _| {
        s.palettes.recent.visit("src/third.ts", Some(place));
        s.palettes.recent.visit("src/main.ts", None);
    });
    // `navigation.recent-files`, as its keys run it.
    press(&mut rt, "cmd-e");
    assert_eq!(open_kind(&rt), Some(Kind::RecentFiles));
    assert_eq!(labels(&rt.state), ["main.ts", "third.ts"]);
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().selected, Some(0));
    settle(&mut rt, 2);
    type_text(&mut rt, "ird");
    assert_eq!(labels(&rt.state), ["third.ts"]);
    press(&mut rt, "enter");
    let calls = opened.clone();
    wait_until(&mut rt, "the editor opens the file", move |_| {
        !calls.lock().unwrap().is_empty()
    });
    assert_eq!(
        opened.lock().unwrap().as_slice(),
        ["path=Text(\"src/third.ts\") line=Integer(4) character=Integer(2)"]
    );
    assert_eq!(open_kind(&rt), None);
    // The palette says why a file cannot be opened, and stays.
    rt.state
        .project
        .as_ref()
        .unwrap()
        .registry
        .unregister("editor")
        .unwrap();
    press(&mut rt, "cmd-e");
    settle(&mut rt, 2);
    press(&mut rt, "enter");
    let note = rt
        .state
        .palettes
        .open
        .as_ref()
        .unwrap()
        .note
        .clone()
        .unwrap();
    assert!(note.starts_with("Cannot open it: "), "{note}");
    assert!(matches!(
        rt.state.palettes.open.as_ref().unwrap().rows[0].target,
        Target::Recent(_)
    ));
}

/// The highlight of the characters of a row that match the query, as the words of `fuzzy_score` find them.
#[test]
fn ru6_ui4_the_characters_that_match_stand_out() {
    let parts = |query: &str, text: &str| -> Vec<String> {
        super::matched(query, text)
            .into_iter()
            .map(|range| text[range].to_owned())
            .collect()
    };
    assert_eq!(parts("tpt", "Toggle Project Tree"), ["T", "P", "T"]);
    assert_eq!(parts("find act", "Find Action"), ["Find", "Act"]);
    assert_eq!(parts("меню", "Открыть Меню"), ["Меню"]);
    assert!(parts("", "Find Action").is_empty());
}
