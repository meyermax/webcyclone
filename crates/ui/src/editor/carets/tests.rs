//! Several carets in the window of a project (E10, E11, E12, E32, E33, E42; docs/decisions/0179): the commands, the keys
//! and the text. Where the carets go is tested next to the functions that say it.

use rune::{Caret, Key, KeyEvent, Mods, Runtime};

use super::{CLONE_ABOVE, CLONE_BELOW, CLONES, COMMANDS};
use crate::{
    editor::{
        edits,
        tests::{front_text, id_of, open, press, run, window},
    },
    palettes::double_tap::Modifier,
    testing::{TestProject, press_keys, select, settle, type_text},
    window::State,
};

/// The anchor and the place of each caret of the tab in front, the main one first.
fn carets(rt: &Runtime<State>) -> Vec<(usize, usize)> {
    let tab = rt.state.editor.front().expect("a tab");
    let carets = tab.edit.carets().into_iter();
    carets.map(|caret| (caret.anchor, caret.focus)).collect()
}

/// E11, E42: the edits of a command leave as many carets as it says, or move the ones there are; what is typed then goes
/// to each of them, and the line of the window counts them.
#[test]
fn e11_the_edits_of_a_command_keep_every_caret() {
    let project = TestProject::new().file("a.ts", "one\ntwo\nsix\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let id = id_of(&rt, "a.ts");
    let count = |rt: &Runtime<State>| rt.state.editor.front().unwrap().status().carets;
    assert_eq!(count(&rt), 1);
    rt.update(move |s, _| {
        let edits = [(0..0, "- ".to_owned()), (4..4, "- ".to_owned())];
        let after = [Caret::caret(8), Caret::selection(2, 5)];
        assert!(edits::make_with_carets(&mut s.editor, id, &edits, &after));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "- one\n- two\nsix\n");
    assert_eq!(carets(&rt), [(8, 8), (2, 5)]);
    assert_eq!(count(&rt), 2);
    // Without a word about the carets each one stays with the text around it.
    rt.update(move |s, _| {
        let edits = [(6..8, String::new()), (0..0, "// ".to_owned())];
        assert!(edits::make(&mut s.editor, id, &edits, None));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// - one\ntwo\nsix\n");
    assert_eq!(carets(&rt), [(9, 9), (5, 8)]);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// - x\nxtwo\nsix\n");
}

/// A project with one file, open.
fn opened(text: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("a.ts", text);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    (project, rt)
}

/// E11, ED-60: Ctrl+G selects the word at the caret, then the next one like it, with a caret at each; Ctrl+Shift+G takes
/// the last one back; what is typed goes to every one.
#[test]
#[cfg(target_os = "macos")]
fn e11_ed60_ctrl_g_adds_the_next_occurrence() {
    let (_project, mut rt) = opened("id idea id; id\n");
    select(&mut rt, 1..1);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(0, 2)]);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(8, 10), (0, 2)], "a whole word, not `idea`");
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(12, 14), (0, 2), (8, 10)]);
    press_keys(&mut rt, "ctrl-shift-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(8, 10), (0, 2)]);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(12, 14), (0, 2), (8, 10)], "still words");
    type_text(&mut rt, "key");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "key idea key; key\n");
    // One undo gives all of them back.
    rt.update(|s, _| {
        s.editor.front_mut().unwrap().edit.undo();
        s.editor.touched();
    });
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "id idea id; id\n");
}

/// E11: a selection that the person made has its occurrences inside of words too; Ctrl+Cmd+G selects all of them at once.
#[test]
#[cfg(target_os = "macos")]
fn e11_the_occurrences_of_a_selection_are_anywhere() {
    let (_project, mut rt) = opened("id idea id\n");
    select(&mut rt, 0..2);
    press_keys(&mut rt, "ctrl-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(3, 5), (0, 2)]);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt).len(), 1, "Escape leaves the main one");
    select(&mut rt, 0..2);
    press_keys(&mut rt, "ctrl-cmd-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(0, 2), (3, 5), (8, 10)]);
    // From a caret only the whole words.
    select(&mut rt, 1..1);
    press_keys(&mut rt, "ctrl-cmd-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(0, 2), (8, 10)]);
}

/// E11: Copy with several carets takes the text of each, a line for each; Cut takes them out of the text.
#[test]
fn e11_copy_and_cut_take_every_selection() {
    let (_project, mut rt) = opened("one two three\n");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let copied = || clipboard.text().map(|text| text.to_string());
    let both = |s: &mut State| {
        let edit = &mut s.editor.front_mut().unwrap().edit;
        edit.set_carets(Caret::selection(8, 13), [Caret::selection(0, 3)]);
        s.editor.touched();
    };
    rt.update(move |s, _| both(s));
    settle(&mut rt, 1);
    press_keys(&mut rt, "cmd-c");
    settle(&mut rt, 2);
    assert_eq!(copied().as_deref(), Some("one\nthree"));
    assert_eq!(front_text(&rt), "one two three\n");
    clipboard.set_text("");
    press_keys(&mut rt, "cmd-x");
    settle(&mut rt, 2);
    assert_eq!(copied().as_deref(), Some("one\nthree"));
    assert_eq!(front_text(&rt), " two \n");
}

/// The modifier of the clones pressed and released, or pressed only.
fn modifier(rt: &mut Runtime<State>, pressed: bool) -> Mods {
    let (key, mods) = match CLONES {
        Modifier::Alt => (rune::Modifier::AltLeft, Mods::ALT),
        _ => (
            rune::Modifier::ControlLeft,
            Mods {
                ctrl: true,
                cmd: true,
                ..Mods::NONE
            },
        ),
    };
    let held = if pressed { mods } else { Mods::NONE };
    rt.key(KeyEvent {
        key: Key::Modifier {
            modifier: key,
            pressed,
        },
        mods: held,
    });
    rt.frame(0.02);
    held
}

/// E12, ED-61: Alt tapped, then held: Down clones the caret below, again and again over a short line; Up takes the last
/// one back. After the release the arrows move the carets as ever.
#[test]
fn e12_ed61_a_double_alt_and_an_arrow_clone_the_caret() {
    let (_project, mut rt) = opened("one\nt\nsix\nten\n");
    select(&mut rt, 2..2);
    let places = |rt: &Runtime<State>| {
        let mut places: Vec<_> = carets(rt).iter().map(|(_, focus)| *focus).collect();
        places.sort_unstable();
        places
    };
    modifier(&mut rt, true);
    modifier(&mut rt, false);
    let held = modifier(&mut rt, true);
    press(&mut rt, Key::Down, held);
    settle(&mut rt, 1);
    assert_eq!(places(&rt), [2, 5]);
    press(&mut rt, Key::Down, held);
    settle(&mut rt, 1);
    assert_eq!(
        places(&rt),
        [2, 5, 8],
        "the column is kept over the short line"
    );
    press(&mut rt, Key::Up, held);
    settle(&mut rt, 1);
    assert_eq!(places(&rt), [2, 5]);
    modifier(&mut rt, false);
    type_text(&mut rt, "-");
    settle(&mut rt, 1);
    assert_eq!(front_text(&rt), "on-e\nt-\nsix\nten\n");
    // Without the first tap the arrow with the modifier clones nothing.
    rt.frame(2.);
    let held = modifier(&mut rt, true);
    press(&mut rt, Key::Down, held);
    settle(&mut rt, 1);
    assert_eq!(carets(&rt).len(), 2);
}

/// E12, ED-61, ED-62: the commands do it without the gesture, and a caret goes to the end of each selected line.
#[test]
fn e12_ed62_the_commands_clone_and_go_to_the_ends_of_the_lines() {
    let (_project, mut rt) = opened("one\ntwo\nsix\n");
    select(&mut rt, 5..5);
    run(&rt, CLONE_ABOVE, Vec::new());
    settle(&mut rt, 3);
    assert_eq!(carets(&rt), [(1, 1), (5, 5)]);
    run(&rt, CLONE_BELOW, Vec::new());
    settle(&mut rt, 3);
    assert_eq!(carets(&rt), [(5, 5)], "back");
    select(&mut rt, 1..6);
    press_keys(&mut rt, "alt-shift-g");
    settle(&mut rt, 1);
    assert_eq!(carets(&rt), [(7, 7), (3, 3)]);
}

/// E11, E12, UI-1: each command has a title.
#[test]
fn e11_ui1_the_commands_have_titles() {
    let _window = opened("");
    for (command, key, _) in COMMANDS {
        let title = rust_i18n::t!(key);
        assert!(!title.is_empty() && title != key, "{command}: {title}");
    }
}
