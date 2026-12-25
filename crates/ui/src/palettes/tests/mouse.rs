//! U46, UI-132, docs/decisions/0191: the keymap says what the buttons at the side of the mouse and the clicks with
//! modifiers do.

use rune::{PhysicalInput, PointerButton};

use super::*;
use crate::{editor::view::text_key, plugin::OPEN_SETTINGS, testing::rect};

/// The keymap of the person with these bindings, and the window with it.
fn bind(project: &TestProject, rt: &mut Runtime<State>, bindings: &[(&str, &'static str)]) {
    let written: String = bindings
        .iter()
        .map(|(keys, command)| {
            format!("[[bindings]]\ncommand = \"{command}\"\nkeys = \"{keys}\"\n\n")
        })
        .collect();
    std::fs::write(project.paths().keymap(), written).unwrap();
    let reload = rt.state.project.as_ref().unwrap().keymap.reload();
    reload.detach();
    let &(last, command) = bindings.last().unwrap();
    let last = Keys::parse(last).unwrap();
    wait_until(rt, "the window has the keys of the file", move |s| {
        let keymap = s.palettes.bindings().unwrap().keymap();
        let mut bindings = keymap.bindings().iter();
        bindings.any(|binding| binding.keys == last && binding.command == command)
    });
}

fn side_button(rt: &mut Runtime<State>, button: PointerButton, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.button_down(400., 300., button);
    rt.button_up(400., 300., button);
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    rt.frame(1. / 60.);
}

/// UI-132: the side buttons are Back and Forward by default; the person gives them and their modifiers other commands.
#[test]
fn u46_ui132_the_side_buttons_run_what_the_keymap_says() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let bindings = rt.state.palettes.bindings().unwrap();
    let mut context = ContextKeys::new();
    context.add(crate::key_contexts::EDITOR);
    for (button, command) in [
        (PointerButton::Back, crate::navigation::BACK),
        (PointerButton::Forward, crate::navigation::FORWARD),
    ] {
        let did = keys::side_button(button, Mods::default()).unwrap();
        assert_eq!(bindings.of_the_mouse(&did, &context), Some(command));
    }
    let log = Log::default();
    let commands = ["test.one", "test.two"].map(|id| command(id, None));
    register(&mut rt, commands.into(), &log);
    let bound = [("button4", "test.one"), ("shift-button4", "test.two")];
    bind(&project, &mut rt, &bound);
    side_button(&mut rt, PointerButton::Back, Mods::default());
    ran(&mut rt, &log, &["run test.one"]);
    side_button(&mut rt, PointerButton::Back, Mods::SHIFT);
    ran(&mut rt, &log, &["run test.two"]);
    side_button(&mut rt, PointerButton::Other(9), Mods::default());
    ran_nothing(&mut rt, &log);
}

/// UI-132: a click with modifiers in the text runs its command with the caret under the pointer; the number of clicks
/// counts, and a click the keymap does not have is the one of the field.
#[test]
fn u46_ui132_a_click_with_modifiers_runs_what_the_keymap_says() {
    let project = TestProject::new();
    std::fs::write(project.root().join("a.txt"), "one two three\n").unwrap();
    let mut rt = window(&project);
    let log = Log::default();
    let commands = ["test.one", "test.two"].map(|id| command(id, Some("editor")));
    register(&mut rt, commands.into(), &log);
    let bound = [
        ("alt-shift-click", "test.one"),
        ("alt-shift-doubleclick", "test.two"),
    ];
    bind(&project, &mut rt, &bound);
    crate::testing::open_file(&mut rt, "a.txt");
    settle(&mut rt, 30);
    let id = rt.state.editor.front.unwrap();
    let field = rect(&rt, &text_key(id));
    let (x, y) = (field[0] + 60., field[1] + 15.);
    let click = |rt: &mut Runtime<State>, mods: Mods| {
        rt.pointer_move(x, y);
        rt.physical_input(PhysicalInput::Modifiers(mods));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
        rt.frame(1. / 60.);
    };
    let both = Mods {
        alt: true,
        ..Mods::SHIFT
    };
    click(&mut rt, both);
    click(&mut rt, both);
    ran(&mut rt, &log, &["run test.one", "run test.two"]);
    let edit = &rt.state.editor.front().unwrap().edit;
    assert!(edit.focus > 0, "the caret is under the pointer");
    assert!(!edit.has_extra_carets());
    settle(&mut rt, 60);
    click(&mut rt, Mods::SHIFT);
    ran_nothing(&mut rt, &log);
}

/// The menu and the lists show the keys of a command, not its click; without keys the click is shown.
#[test]
fn u46_ui132_the_keys_come_before_the_clicks() {
    let project = TestProject::new();
    let mut rt = window(&project);
    let bound = [("f6", OPEN_SETTINGS), ("cmd-alt-click", OPEN_SETTINGS)];
    bind(&project, &mut rt, &bound);
    let keymap = rt.state.palettes.bindings().unwrap().keymap().clone();
    let shown = keymap.shortcuts(OPEN_SETTINGS);
    assert_eq!(keys::label(&shown[0]), "F6");
    let last = shown.last().unwrap();
    assert!(last.is_of_the_mouse());
    if cfg!(target_os = "macos") {
        assert_eq!(keys::label(last), "⌥⌘Click");
        let side = Keys::parse("shift-button5").unwrap();
        assert_eq!(keys::label(&side), "⇧Mouse Button 5");
    }
}

/// UI-132: with Shift held the window counts the clicks in a row itself.
#[test]
fn u46_ui132_the_clicks_with_shift_are_counted() {
    let mut clicks = keys::Clicks::default();
    let mut click = |x: f32, mods: Mods, now: f64| clicks.count(1, (x, 10.), mods, now, 0.5);
    let both = Mods {
        alt: true,
        ..Mods::SHIFT
    };
    assert_eq!(click(10., Mods::SHIFT, 1.), 1);
    assert_eq!(click(12., Mods::SHIFT, 1.4), 2);
    assert_eq!(click(12., Mods::SHIFT, 1.8), 3);
    assert_eq!(click(12., Mods::SHIFT, 2.4), 1, "after a pause");
    assert_eq!(click(30., Mods::SHIFT, 2.5), 1, "somewhere else");
    assert_eq!(click(30., both, 2.6), 1, "with other keys held");
    assert_eq!(click(30., Mods::default(), 2.7), 1);
    assert_eq!(click(30., both, 2.8), 1, "after one without Shift");
}
