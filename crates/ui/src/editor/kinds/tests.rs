//! The tests of the kinds of the files in the window (E22, docs/decisions/0177): on `rune::Runtime` without a screen.

use rune::{Key, Mods, Runtime};

use super::protection::{ANY_ID, DETAIL_ID, DIRECTORY_ID, FILE_ID, KEEP_ID};
use crate::{
    editor::{
        edits, plugin,
        tests::{done, front_text, open, press, until_text, window},
    },
    testing::{
        TestProject, click, element, element_text, press_keys, select, settle, type_text,
        wait_until,
    },
    window::State,
};

const LIBRARY: &str = "node_modules/lib/index.js";
const BESIDE: &str = "node_modules/lib/beside.js";
const OTHER: &str = "node_modules/other/index.js";

fn started(files: &[&str]) -> (TestProject, Runtime<State>) {
    let mut project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("own.js", "own\n");
    for file in [LIBRARY, BESIDE, OTHER] {
        project = project.file(file, "lib\n");
    }
    let mut rt = window(&project);
    for file in files {
        open(&mut rt, file);
    }
    (project, rt)
}

fn is_asked(rt: &Runtime<State>) -> bool {
    rt.state.editor.parts.kinds.asking.is_some()
}

fn answers(rt: &mut Runtime<State>, button: &str) {
    // The card springs in.
    settle(rt, 30);
    click(rt, button);
    settle(rt, 3);
}

#[test]
fn e22_the_first_letter_in_a_library_asks_and_goes_in_after_the_answer() {
    let (_project, mut rt) = started(&["own.js", LIBRARY]);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert!(is_asked(&rt));
    assert_eq!(front_text(&rt), "lib\n", "nothing changed yet");
    let detail = element_text(&rt, DETAIL_ID).unwrap();
    assert!(detail.contains(LIBRARY), "{detail}");
    answers(&mut rt, FILE_ID);
    assert!(!is_asked(&rt));
    assert_eq!(front_text(&rt), "xlib\n");
    // The text has the focus, and the answer holds for this file.
    type_text(&mut rt, "y");
    assert_eq!(front_text(&rt), "xylib\n");
    open(&mut rt, BESIDE);
    type_text(&mut rt, "z");
    settle(&mut rt, 2);
    assert!(is_asked(&rt), "the file beside is another one");
    assert_eq!(front_text(&rt), "lib\n");
}

/// UI-3 (the remark of the owner, 28.12): the name of a copy of a file of a server is long and has no place to break; it
/// stays in the card.
#[test]
fn s7_ui3_a_long_name_stays_in_the_question() {
    let directory = format!("node_modules/{}", "sample-host%2Fhome%2Fann%2F".repeat(5));
    // What stays of it has no place where a line of words may break.
    let file = format!(
        "{directory}/{}/index.js",
        "notes_of_a_long_project".repeat(6)
    );
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file(&file, "lib\n");
    let mut rt = window(&project);
    open(&mut rt, &file);
    type_text(&mut rt, "x");
    settle(&mut rt, 60);
    let (card, detail) = (element(&rt, "protection-dialog"), element(&rt, DETAIL_ID));
    let width = detail.text_size.expect("a text")[0];
    let ([left, _, across, _], [x, _, own, _]) = (card.rect, detail.rect);
    assert!(width <= own + 0.5, "{width} in {own}");
    assert!(left <= x && x + own <= left + across);
    // All of the name is there for who listens and under the pointer; the card has its beginning and its end.
    assert!(detail.label.unwrap().contains(&file));
    let shown = detail.text.unwrap();
    assert!(
        shown.contains("node_modules/") && shown.contains("project/index.js"),
        "{shown}"
    );
    assert!(shown.contains('…'), "{shown}");
}

#[test]
fn e22_the_file_of_the_person_is_not_asked_about() {
    let (_project, mut rt) = started(&["own.js"]);
    type_text(&mut rt, "x");
    assert!(!is_asked(&rt));
    assert_eq!(front_text(&rt), "xown\n");
}

#[test]
fn e22_an_answer_is_for_a_directory_or_for_all() {
    let (_project, mut rt) = started(&[OTHER, BESIDE, LIBRARY]);
    type_text(&mut rt, "x");
    answers(&mut rt, DIRECTORY_ID);
    open(&mut rt, BESIDE);
    type_text(&mut rt, "x");
    assert_eq!(front_text(&rt), "xlib\n");
    open(&mut rt, OTHER);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert!(is_asked(&rt), "of another directory");
    answers(&mut rt, ANY_ID);
    assert_eq!(front_text(&rt), "xlib\n");
}

/// Cancel, Escape and Return leave the text as it is, and the next key asks again.
#[test]
fn e22_without_an_answer_nothing_changes() {
    let (_project, mut rt) = started(&[LIBRARY]);
    for close in ["cancel", "escape", "enter"] {
        press(&mut rt, Key::Backspace, Mods::NONE);
        assert!(is_asked(&rt), "{close}");
        match close {
            "cancel" => answers(&mut rt, KEEP_ID),
            keys => {
                settle(&mut rt, 30);
                press_keys(&mut rt, keys);
                settle(&mut rt, 3);
            }
        }
        assert!(!is_asked(&rt), "{close}");
        assert_eq!(front_text(&rt), "lib\n");
    }
}

/// The keys that do not change the text do not ask: the caret moves, the text is copied.
#[test]
fn e22_reading_a_library_asks_nothing() {
    let (_project, mut rt) = started(&[LIBRARY]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, Key::Right, Mods::NONE);
    assert_eq!(rt.state.editor.front().unwrap().edit.focus, 1);
    press_keys(&mut rt, "cmd-a");
    press_keys(&mut rt, "cmd-c");
    wait_until(&mut rt, "the text is copied", |_| {
        clipboard
            .text()
            .is_some_and(|text| text.as_str() == "lib\n")
    });
    assert!(!is_asked(&rt));
}

/// Cut, Paste and the commands that change the text ask too, and do what was asked for after the answer.
#[test]
fn e22_the_commands_ask_and_are_done_after_the_answer() {
    let (_project, mut rt) = started(&[OTHER, BESIDE, LIBRARY]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    select(&mut rt, 0..3);
    done(&mut rt, plugin::CUT);
    assert!(is_asked(&rt));
    assert_eq!(front_text(&rt), "lib\n");
    answers(&mut rt, FILE_ID);
    until_text(&mut rt, "\n");

    open(&mut rt, BESIDE);
    press_keys(&mut rt, "cmd-v");
    wait_until(&mut rt, "the question", |s| {
        s.editor.parts.kinds.asking.is_some()
    });
    answers(&mut rt, FILE_ID);
    until_text(&mut rt, "liblib\n");

    open(&mut rt, OTHER);
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        let edits = [(0..3, "own".to_owned())];
        assert!(!edits::make(&mut s.editor, id, &edits, Some((0, 3))));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "lib\n");
    answers(&mut rt, FILE_ID);
    assert_eq!(front_text(&rt), "own\n");
    assert_eq!(rt.state.editor.front().unwrap().edit.selected(), "own");
}
