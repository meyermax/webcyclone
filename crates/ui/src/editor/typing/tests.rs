//! The part in the window of a project: its commands by their keys, its settings, what a step of undo is.

use rune::{Ime, Runtime};

use super::change::marked;
use crate::{
    editor::tests::{front_text, open, window},
    testing::{TestProject, press_keys, settle},
    window::State,
};

/// A window with the file, whose text has the marks of the carets ([`marked`]).
fn with(name: &str, marked: &str, settings: &str) -> (TestProject, Runtime<State>) {
    let (text, carets) = marked::read(marked);
    let project = TestProject::new().file(name, &text).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, name);
    rt.update(move |s, _| {
        let tab = s.editor.front_mut().unwrap();
        tab.edit.set_carets(carets[0], carets[1..].iter().copied());
        s.editor.touched();
    });
    settle(&mut rt, 2);
    (project, rt)
}

/// The text in front with the marks of its carets. The document of the plugins has the same text.
fn shown(rt: &Runtime<State>) -> String {
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(*tab.snapshot, *tab.edit.text, "the version of the document");
    marked::show(&tab.edit.text, &tab.edit.carets())
}

/// Presses keys in a TypeScript file: the text after them.
fn pressed(marked: &str, keys: &str) -> String {
    let (_project, mut rt) = with("a.ts", marked, "");
    press_keys(&mut rt, keys);
    settle(&mut rt, 2);
    shown(&rt)
}

/// E4: ⌘/ comments the line and goes to the next one, or stays with the setting; the same key and undo take it back.
#[test]
fn e4_cmd_slash_comments_the_line() {
    let (_project, mut rt) = with("a.ts", "one‸\ntwo\n", "");
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "// one\ntwo‸\n");
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "// one\n// two\n‸");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// one\ntwo\n", "one step of undo");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "one‸\ntwo\n");

    let off = "[editor]\ncomment-moves-caret = false\n";
    let (_project, mut rt) = with("a.ts", "one‸\ntwo\n", off);
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "// one‸\ntwo\n");
}

/// E4: ⌥⌘/ and ⌃⇧/ put the selection into a block comment and take it out.
#[test]
fn e4_the_keys_of_the_block_comment() {
    assert_eq!(pressed("f(«a», 1)", "alt-cmd-/"), "f(«/*a*/», 1)");
    assert_eq!(pressed("f(«/*a*/», 1)", "ctrl-?"), "f(«a», 1)");
}

/// E4: every caret has its comment, and a text without comments stays as it is.
#[test]
fn e4_every_caret_gets_its_comment() {
    assert_eq!(pressed("a‸\nb\nc‸", "cmd-/"), "// a‸\nb\n// c‸");
    let (_project, mut rt) = with("a.txt", "a‸\nb", "");
    press_keys(&mut rt, "cmd-/");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "a‸\nb");
}

/// E5: ⌘D copies the line or the selection, ⌘⌫ deletes the whole line, ⌥⇧↑ and ⌥⇧↓ move it, ⌃⇧J joins it with the next one.
#[test]
fn e5_the_keys_of_the_lines() {
    assert_eq!(pressed("a‸b\nc", "cmd-d"), "ab\na‸b\nc");
    assert_eq!(pressed("«a»b", "cmd-d"), "a«a»b");
    assert_eq!(pressed("ab\nc‸d\nef", "cmd-backspace"), "ab\ne‸f");
    assert_eq!(pressed("a\nb‸\nc", "alt-shift-up"), "b‸\na\nc");
    assert_eq!(pressed("a\nb‸\nc", "alt-shift-down"), "a\nc\nb‸");
    assert_eq!(pressed("a = 'b‸' +\n  'c';", "ctrl-shift-j"), "a = 'b‸c';");
}

/// E5: undo takes back a move with the carets, however many lines it moved; at the edge there is nothing to take back.
#[test]
fn e5_a_move_is_one_step_of_undo() {
    let (_project, mut rt) = with("a.ts", "a\n«b\nc»\nd", "");
    press_keys(&mut rt, "alt-shift-up");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "«b\nc»\na\nd");
    press_keys(&mut rt, "alt-shift-up");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "«b\nc»\na\nd");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), "a\n«b\nc»\nd");
}

/// ED-7, 0178: what an input method composes is left alone: no command changes the text around it.
#[test]
fn e5_a_composition_is_left_alone() {
    let (_project, mut rt) = with("a.ts", "a‸\nb", "");
    rt.ime(Ime::Preedit("に".into(), Some((3, 3)), Vec::new()));
    settle(&mut rt, 2);
    let before = rt.state.editor.front().unwrap().edit.text.clone();
    press_keys(&mut rt, "cmd-d");
    let after = rt.state.editor.front().unwrap().edit.text.clone();
    assert_eq!(after, before);
}
