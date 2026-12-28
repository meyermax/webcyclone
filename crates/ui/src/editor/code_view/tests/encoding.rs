//! The encoding of a file as the person changes it in the window (U57, docs/decisions/0192).

use std::fs;

use rune::Runtime;

use super::ran;
use crate::{
    editor::{
        self,
        code_view::encoding::{ADD_BOM, CHOOSE, REMOVE_BOM, run},
        kinds::protection::FILE_ID,
        menu::view::item_key,
        tests::{front_text, open, window},
    },
    shell::status_bar::ENCODING_KEY,
    testing::{TestProject, click, element, settle, type_text, wait_until, words_under_pointer},
    window::State,
};

const TEXT: &str = "one\r\nдва\r\n";
const LIBRARY: &str = "node_modules/lib/a.js";

/// The project with a file that is open and has [`TEXT`]; nothing is saved by itself.
fn started(name: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file(name, TEXT);
    let mut rt = window(&project);
    open(&mut rt, name);
    settle(&mut rt, 2);
    (project, rt)
}

/// The bytes of a text in UTF-16 with its mark, the low byte first.
fn utf16_le(text: &str) -> Vec<u8> {
    let units = std::iter::once(0xFEFF).chain(text.encode_utf16());
    units.flat_map(u16::to_le_bytes).collect()
}

fn on_disk(project: &TestProject, name: &str) -> Vec<u8> {
    fs::read(project.root().join(name)).unwrap()
}

/// Waits until the tab has nothing to write.
fn is_written(rt: &mut Runtime<State>) {
    wait_until(rt, "the file is written", |s| {
        s.editor
            .front()
            .is_some_and(|tab| !tab.saving && !tab.is_modified())
    });
    settle(rt, 2);
}

fn chooses(rt: &mut Runtime<State>, row: &str) {
    assert!(rt.state.editor.parts.menu.open.is_some(), "the list");
    click(rt, &item_key(row));
    settle(rt, 2);
    assert!(rt.state.editor.parts.menu.open.is_none(), "it closes");
}

fn said(rt: &Runtime<State>) -> String {
    element(rt, ENCODING_KEY).label.unwrap_or_default()
}

/// RS-12: the words about a button of the status bar are not over the list that the button opened, and come when there is
/// none.
#[test]
fn rs12_the_words_about_a_button_are_not_over_its_list() {
    let (_project, mut rt) = started("a.txt");
    // The pointer comes from elsewhere: after a press the words wait for that.
    let told = |rt: &mut Runtime<State>| {
        rt.pointer_move(400., 300.);
        settle(rt, 2);
        words_under_pointer(rt, ENCODING_KEY);
        rt.help_tooltip().map(|(words, _)| words.to_owned())
    };
    click(&mut rt, ENCODING_KEY);
    wait_until(&mut rt, "the list", |s| s.editor.parts.menu.open.is_some());
    assert_eq!(told(&mut rt), None);
    assert!(rt.state.editor.parts.menu.open.is_some(), "it is open yet");
    chooses(&mut rt, "encoding-utf-8");
    let words = "The encoding of the file: press to change it";
    assert_eq!(told(&mut rt).as_deref(), Some(words));
}

#[test]
fn u57_ed156_a_press_on_the_encoding_converts_the_file() {
    let (project, mut rt) = started("a.txt");
    assert_eq!(said(&rt), "UTF-8");
    click(&mut rt, ENCODING_KEY);
    wait_until(&mut rt, "the list", |s| s.editor.parts.menu.open.is_some());
    settle(&mut rt, 2);
    let row = |rt: &Runtime<State>, row: &str| element(rt, &item_key(row)).label.unwrap();
    assert!(row(&rt, "encoding-utf-8").starts_with("UTF-8"));
    let other = row(&rt, "encoding-utf-16-le");
    assert!(other.starts_with("Convert to UTF-16 LE"), "{other}");
    chooses(&mut rt, "encoding-utf-16-le");
    is_written(&mut rt);
    assert_eq!(on_disk(&project, "a.txt"), utf16_le(TEXT));
    assert_eq!(said(&rt), "UTF-16 LE");
    assert_eq!(front_text(&rt), "one\nдва\n", "the text stays");
    assert!(rt.state.editor.front().unwrap().conflict.is_none());
    // What was typed since the last save goes with it, from the command of the list.
    type_text(&mut rt, "x");
    ran(&mut rt, CHOOSE, Vec::new());
    chooses(&mut rt, "encoding-utf-8");
    is_written(&mut rt);
    let typed = format!("x{TEXT}");
    assert_eq!(on_disk(&project, "a.txt"), typed.as_bytes());
    // The row of the encoding the file has writes nothing.
    type_text(&mut rt, "y");
    ran(&mut rt, CHOOSE, Vec::new());
    chooses(&mut rt, "encoding-utf-8");
    settle(&mut rt, 10);
    assert_eq!(on_disk(&project, "a.txt"), typed.as_bytes());
    assert!(rt.state.editor.front().unwrap().is_modified());
}

#[test]
fn u57_ed156_the_mark_is_added_and_removed() {
    let (project, mut rt) = started("a.txt");
    let marked = [&[0xEF, 0xBB, 0xBF], TEXT.as_bytes()].concat();
    for _ in 0..2 {
        ran(&mut rt, ADD_BOM, Vec::new());
        is_written(&mut rt);
        assert_eq!(on_disk(&project, "a.txt"), marked);
        assert_eq!(said(&rt), "UTF-8 with BOM");
    }
    for _ in 0..2 {
        ran(&mut rt, REMOVE_BOM, Vec::new());
        is_written(&mut rt);
        assert_eq!(on_disk(&project, "a.txt"), TEXT.as_bytes());
        assert_eq!(said(&rt), "UTF-8");
    }
    // Without its mark UTF-16 could not be read again.
    ran(&mut rt, CHOOSE, Vec::new());
    chooses(&mut rt, "encoding-utf-16-le");
    is_written(&mut rt);
    for command in [ADD_BOM, REMOVE_BOM] {
        ran(&mut rt, command, Vec::new());
        assert_eq!(said(&rt), "UTF-16 LE", "{command}");
    }
}

/// The write that runs has the bytes of the encoding before: the file is written once more.
#[test]
fn u57_ed156_an_encoding_chosen_while_the_file_is_written_is_not_lost() {
    let (project, mut rt) = started("a.txt");
    type_text(&mut rt, "x");
    let id = rt.state.editor.front().unwrap().id;
    editor::save(&mut rt.state.editor, id, None);
    assert!(rt.state.editor.front().unwrap().saving);
    assert_eq!(run(&mut rt.state, ADD_BOM), Some(true));
    wait_until(&mut rt, "both writes", |s| {
        s.editor.front().is_some_and(|tab| !tab.saving)
    });
    is_written(&mut rt);
    let expected = [&[0xEF, 0xBB, 0xBF], "x".as_bytes(), TEXT.as_bytes()].concat();
    assert_eq!(on_disk(&project, "a.txt"), expected);
}

#[test]
fn u57_ed156_a_file_of_a_library_is_asked_about_first() {
    let (project, mut rt) = started(LIBRARY);
    ran(&mut rt, ADD_BOM, Vec::new());
    assert!(rt.state.editor.parts.kinds.asking.is_some());
    assert_eq!(on_disk(&project, LIBRARY), TEXT.as_bytes());
    assert_eq!(said(&rt), "UTF-8");
    settle(&mut rt, 30);
    click(&mut rt, FILE_ID);
    settle(&mut rt, 3);
    is_written(&mut rt);
    let marked = [&[0xEF, 0xBB, 0xBF], TEXT.as_bytes()].concat();
    assert_eq!(on_disk(&project, LIBRARY), marked, "after the answer");
}
