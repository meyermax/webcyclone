//! The part in the window of a project: its commands by their keys, its settings, what a step of undo is.

use rune::Runtime;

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
