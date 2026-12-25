//! N7: the code of the selected row beside the list of the tool window Find, and what is typed in it goes into the file
//! without a tab.

use std::fs;

use webcyclone_ui::{
    code_preview::{
        Preview,
        beside::{self, button_key, line_key},
    },
    editor::language::windows::FIND_WINDOW,
    shell::cards,
    testing::{element_text, open_file, press_keys, settle, type_text, wait_until},
    tool_windows::rows_key,
};

use super::{Window, window};

const CODE: &str = "find-window-preview";
const TEXT: &str = "find-window-preview-text";
const TITLE: &str = "find-window-preview-title";
const GUIDE: &str = "docs/guide.md";
const MAIN: &str = "src/main.ts";

impl Window {
    /// Looks for `needle` and shows the code beside what was found, with the first place selected.
    fn with_code_beside(&mut self) {
        self.open();
        self.write("needle");
        self.press("cmd-enter");
        wait_until(&mut self.rt, "the lines", |s| {
            let rows = s.tool_windows.rows(FIND_WINDOW);
            rows.len() > 5 && !rows.iter().any(|row| row.trim() == "…")
        });
        self.execute(beside::SHOW, Vec::new());
        wait_until(&mut self.rt, "the code", |s| s.beside.is_on(FIND_WINDOW));
        self.until_code(GUIDE);
    }

    fn code(&mut self) -> &Preview {
        self.rt.state.beside.preview(FIND_WINDOW).expect("the code")
    }

    fn until_code(&mut self, path: &str) {
        for _ in 0..600 {
            settle(&mut self.rt, 1);
            if self.code().place().is_some_and(|(shown, _)| shown == path) {
                settle(&mut self.rt, 3);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no code of {path}: {:?}", self.code().place());
    }

    fn code_text(&mut self) -> String {
        self.code().text().expect("a file").to_owned()
    }

    fn file(&self, path: &str) -> String {
        fs::read_to_string(self.project.root().join(path)).unwrap()
    }

    fn until_file(&mut self, path: &str, text: &str) {
        let file = self.project.root().join(path);
        wait_until(&mut self.rt, "the file", |_| {
            fs::read_to_string(&file).unwrap() == text
        });
    }

    /// The next place of the list, until its file is shown.
    fn select_place_of(&mut self, path: &str) {
        self.click(&rows_key(FIND_WINDOW));
        for _ in 0..20 {
            press_keys(&mut self.rt, "down");
            settle(&mut self.rt, 2);
            let wanted = self.code().wanted().map(|place| place.path.clone());
            if wanted.as_deref() == Some(path) {
                return self.until_code(path);
            }
        }
        panic!("no place of {path}");
    }

    /// Types at the end of the line under the pointer in the code.
    fn type_in_the_code(&mut self, text: &str) {
        self.click(TEXT);
        type_text(&mut self.rt, text);
        settle(&mut self.rt, 1);
    }
}

/// N7: the code is at the right of the list, of the row that is selected; the button of the title hides it.
#[test]
fn n7_the_code_is_beside_the_list() {
    let mut window = window();
    window.with_code_beside();
    let (list, code) = (window.rect(&rows_key(FIND_WINDOW)), window.rect(CODE));
    assert!(list[0] + list[2] <= code[0], "{list:?} {code:?}");
    assert!((list[1] + list[3] - code[1] - code[3]).abs() < 2.);
    assert_eq!(window.says(TITLE).as_deref(), Some("guide.md docs"));
    assert_eq!(window.code().marked(), ["NEEDLE"]);
    window.select_place_of(MAIN);
    assert_eq!(window.says(TITLE).as_deref(), Some("main.ts src"));
    assert_eq!(window.code().place(), Some((MAIN, 1)));

    // The line between them is dragged.
    let line = window.rect(&line_key(FIND_WINDOW));
    let (x, y) = (line[0] + line[2] / 2., line[1] + line[3] / 2.);
    window.rt.pointer_down(x, y);
    window.rt.pointer_move(x - 100., y);
    window.rt.pointer_up(x - 100., y);
    settle(&mut window.rt, 30);
    let wider = window.rect(CODE);
    assert!((wider[2] - code[2] - 100.).abs() < 2., "{code:?} {wider:?}");

    window.click(&button_key(FIND_WINDOW));
    settle(&mut window.rt, 2);
    assert!(window.rt.find(CODE).is_none());
    window.click(&button_key(FIND_WINDOW));
    window.until_code(MAIN);
    assert!(
        (window.rect(CODE)[2] - wider[2]).abs() < 2.,
        "the same width"
    );
    assert!(window.rt.state.editor.tabs.is_empty(), "no tab was opened");
}

/// N7: what is typed in the code is in the file after a pause, and before another file is shown; no tab opens. A file
/// that something else changed meanwhile is not written over.
#[test]
fn n7_what_is_typed_in_the_code_goes_to_the_disk() {
    let mut window = window();
    window.with_code_beside();
    let guide = window.file(GUIDE);
    window.type_in_the_code("typed");
    assert_eq!(window.file(GUIDE), guide, "after the pause");
    let text = window.code_text();
    assert_eq!(text.replace("typed", ""), guide);
    window.until_file(GUIDE, &text);
    press_keys(&mut window.rt, "cmd-z");
    settle(&mut window.rt, 1);
    assert_eq!(window.code_text(), guide);
    window.until_file(GUIDE, &guide);

    // Another file at once: the last words are not lost.
    window.type_in_the_code("again");
    let text = window.code_text();
    window.select_place_of(MAIN);
    window.until_file(GUIDE, &text);

    window.type_in_the_code("lost");
    fs::write(window.project.root().join(MAIN), "needle of somebody\n").unwrap();
    wait_until(&mut window.rt, "what is said", |s| {
        cards::lines(&s.shell.messages).contains(MAIN)
    });
    window.until_code(MAIN);
    assert_eq!(window.code_text(), "needle of somebody\n");
    assert_eq!(window.file(MAIN), "needle of somebody\n");
    assert!(window.rt.state.editor.tabs.is_empty());
}

/// N7: a file that opens before what was typed beside the list went to the disk has it in its tab: nothing is lost.
#[test]
fn n7_what_was_just_typed_goes_with_the_file_into_its_tab() {
    let mut window = window();
    window.with_code_beside();
    let guide = window.file(GUIDE);
    window.type_in_the_code("typed");
    let text = window.code_text();
    assert_eq!(window.file(GUIDE), guide, "not on the disk yet");
    open_file(&mut window.rt, GUIDE);
    wait_until(&mut window.rt, "the text in the tab", |s| {
        s.editor.front().is_some_and(|tab| tab.edit.text == text)
    });
    settle(&mut window.rt, 2);
    assert_eq!(window.code_text(), text);
}

/// N7: an open file has it in its tab at once, with its Undo; what is typed in the tab is in the code beside the list.
#[test]
fn n7_an_open_file_is_edited_in_its_tab() {
    let mut window = window();
    open_file(&mut window.rt, GUIDE);
    let guide = window.file(GUIDE);
    window.with_code_beside();
    window.type_in_the_code("typed");
    let text = window.code_text();
    assert_ne!(text, guide);
    let of_tab = |window: &Window| window.rt.state.editor.front().unwrap().edit.text.clone();
    assert_eq!(of_tab(&window), text);
    press_keys(&mut window.rt, "cmd-z");
    settle(&mut window.rt, 2);
    assert_eq!(of_tab(&window), guide);

    // The person goes on in the tab.
    let tab = window.rt.state.editor.front().unwrap().id;
    window.click(&format!("editor-text-{tab}"));
    press_keys(&mut window.rt, "cmd-home");
    type_text(&mut window.rt, "in the tab ");
    settle(&mut window.rt, 2);
    assert_eq!(window.code_text(), of_tab(&window));
    assert!(window.code_text().starts_with("in the tab "));
}

/// N7: a file with the read-only attribute is only shown.
#[cfg(unix)]
#[test]
fn n7_a_read_only_file_is_only_shown() {
    let mut window = window();
    let file = window.project.root().join(GUIDE);
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();
    let guide = window.file(GUIDE);
    window.with_code_beside();
    window.type_in_the_code("typed");
    assert_eq!(window.code_text(), guide);
    let title = element_text(&window.rt, TITLE).unwrap();
    assert!(title.contains("read-only"), "{title}");
}
