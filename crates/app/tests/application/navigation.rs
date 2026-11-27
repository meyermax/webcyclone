//! NAV-7: Recent Files, Back and Forward in the application put together. The keys are the ones of the
//! default keymap, the files are on the disk.

use std::rc::Rc;

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use webcyclone_core::api::{
    documents::{DocumentEdits, Documents as _},
    positions,
    text::{Position, Range, TextEdit},
};
use webcyclone_editor::history::JUMP_LINES;
use webcyclone_ui::navigation::{
    BACK, FORWARD, RECENT_FILES, RECENT_FILES_ID, RECENT_FILES_NOTE_ID,
};

use crate::support::{FILE, OTHER_FILE, Profile, Running};

const THIRD: &str = "src/third.ts";

/// A project with three files of 60 lines; line `n` of each says `line n of <name>`.
fn project() -> Rc<Profile> {
    let profile = Profile::new();
    for path in [FILE, OTHER_FILE, THIRD] {
        let name = path.rsplit('/').next().unwrap();
        let lines: String = (0..60)
            .map(|line| format!("line {line} of {name}\n"))
            .collect();
        std::fs::write(profile.project().join(path), lines).unwrap();
    }
    profile
}

impl Running {
    /// The rows of a palette and the one that is highlighted.
    pub fn palette_of(&self, id: &'static str) -> Option<(Vec<String>, Option<String>)> {
        self.update(|window, _| {
            window.try_find(id)?;
            let mut rows = window.within(id).find_all_by_role(Role::ListBoxOption);
            rows.retain(|row| row.visible());
            let labels = rows.iter().map(|row| row.label().unwrap().to_owned());
            let highlighted = rows.iter().find(|row| row.selected() == Some(true));
            let highlighted = highlighted.map(|row| row.label().unwrap().to_owned());
            Some((labels.collect(), highlighted))
        })
    }

    pub fn note_of(&self, id: &'static str) -> Option<String> {
        self.update(|window, _| {
            let note = window.try_find(id)?;
            Some(note.label().unwrap().to_owned())
        })
    }

    /// The document where the user is and the position of the caret, in UTF-16 (`text.wit`).
    pub fn caret(&self) -> Option<(String, Position)> {
        let active = self.app.documents.active()?;
        Some((active.path, active.caret))
    }

    /// Puts the caret at a position of the document in front, as a click does.
    pub fn click_at(&self, line: u32, character: u32) {
        let (path, _) = self.caret().expect("a document is open");
        let tab = self.tab(&path).unwrap();
        self.update(|_, cx| {
            let editor = tab.read(cx).editor().clone();
            let text = editor.read(cx).text().to_string();
            let offset =
                webcyclone_core::api::positions::offset(&text, Position::new(line, character));
            editor.update(cx, |editor, cx| {
                editor.set_selected_range(offset..offset, cx)
            });
        });
        self.settle();
    }
}

fn at(path: &str, line: u32, character: u32) -> Option<(String, Position)> {
    Some((path.to_owned(), Position::new(line, character)))
}

#[gpui_kit::test]
fn nav7_recent_files_start_with_the_file_before_the_current_one_and_enter_goes_back(
    cx: &mut TestAppContext,
) {
    let running = project().start(cx);
    running.press_shortcut(RECENT_FILES);
    assert_eq!(
        running.note_of(RECENT_FILES_NOTE_ID).as_deref(),
        Some("No file was open yet")
    );
    running.press("escape");
    for path in [FILE, OTHER_FILE, THIRD, OTHER_FILE] {
        running.open_file(path);
    }
    running.press_shortcut(RECENT_FILES);
    let (rows, highlighted) = running
        .palette_of(RECENT_FILES_ID)
        .expect("the palette is open");
    assert_eq!(
        rows,
        [THIRD, FILE],
        "the current file is where the user is, not in the list"
    );
    assert_eq!(highlighted.as_deref(), Some(THIRD));
    running.press("enter");
    assert!(running.palette_of(RECENT_FILES_ID).is_none());
    assert_eq!(running.caret().unwrap().0, THIRD);
    assert!(
        running.context().contains("editor"),
        "the editor has the focus"
    );
    // Twice is back and forth between the two last ones.
    running.press_shortcut(RECENT_FILES);
    running.press("enter");
    assert_eq!(running.caret().unwrap().0, OTHER_FILE);
}

#[gpui_kit::test]
fn nav7_typing_filters_recent_files_in_their_order(cx: &mut TestAppContext) {
    let running = project().start(cx);
    for path in [THIRD, FILE, OTHER_FILE] {
        running.open_file(path);
    }
    running.press_shortcut(RECENT_FILES);
    running.type_text("i");
    let (rows, highlighted) = running.palette_of(RECENT_FILES_ID).unwrap();
    assert_eq!(rows, [FILE, THIRD], "both have an `i`, the last one first");
    assert_eq!(highlighted.as_deref(), Some(FILE));
    running.type_text("rd");
    let (rows, highlighted) = running.palette_of(RECENT_FILES_ID).unwrap();
    assert_eq!(rows, [THIRD]);
    assert_eq!(highlighted.as_deref(), Some(THIRD));
    running.type_text("zz");
    let (rows, _) = running.palette_of(RECENT_FILES_ID).unwrap();
    assert_eq!(rows, [""; 0]);
    assert_eq!(
        running.note_of(RECENT_FILES_NOTE_ID).as_deref(),
        Some("No recent file matches")
    );
    running.press("escape");
    assert!(running.palette_of(RECENT_FILES_ID).is_none());
}

#[gpui_kit::test]
fn nav7_a_closed_file_is_in_recent_files_and_opens_again_where_the_caret_was(
    cx: &mut TestAppContext,
) {
    let running = project().start(cx);
    running.open_file(OTHER_FILE);
    running.click_at(7, 3);
    running.open_file(FILE);
    running.update(|window, cx| {
        let tabs = running.app.tabs.clone();
        let document = tabs.read(cx).document(OTHER_FILE).unwrap().clone();
        tabs.update(cx, |tabs, cx| tabs.close(document, window, cx));
    });
    running.settle();
    assert!(running.tab(OTHER_FILE).is_none());
    running.press_shortcut(RECENT_FILES);
    let (rows, _) = running.palette_of(RECENT_FILES_ID).unwrap();
    assert_eq!(rows, [OTHER_FILE]);
    running.press("enter");
    assert!(running.tab(OTHER_FILE).is_some(), "it is open again");
    assert_eq!(running.caret(), at(OTHER_FILE, 7, 3));
    assert_eq!(running.messages(), [""; 0]);
}

/// The decision of step 9: a closed file that is gone from the disk leaves the list; an open document whose
/// file is gone stays, marked as its tab is, because its text is still there.
#[gpui_kit::test]
fn nav7_a_closed_file_gone_from_the_disk_leaves_recent_files(cx: &mut TestAppContext) {
    let running = project().start(cx);
    for path in [THIRD, OTHER_FILE, FILE] {
        running.open_file(path);
    }
    running.update(|window, cx| {
        let tabs = running.app.tabs.clone();
        let document = tabs.read(cx).document(OTHER_FILE).unwrap().clone();
        tabs.update(cx, |tabs, cx| tabs.close(document, window, cx));
    });
    running.settle();
    std::fs::remove_file(running_project(&running).join(OTHER_FILE)).unwrap();
    std::fs::remove_file(running_project(&running).join(THIRD)).unwrap();
    running
        .app
        .watcher
        .saw(&running_project(&running).join(THIRD), false);
    running.settle();
    running.press_shortcut(RECENT_FILES);
    let (rows, highlighted) = running.palette_of(RECENT_FILES_ID).unwrap();
    assert_eq!(rows, [THIRD], "the closed one is gone");
    assert_eq!(highlighted.as_deref(), Some(THIRD));
    running.press("escape");
    running.press_shortcut(RECENT_FILES);
    let (rows, _) = running.palette_of(RECENT_FILES_ID).unwrap();
    assert_eq!(rows, [THIRD], "and the list forgot it");
}

fn running_project(running: &Running) -> std::path::PathBuf {
    running
        .app
        .main_window
        .read_with(&*running.cx.borrow(), |main_window, _| {
            main_window.project().to_owned()
        })
}

/// A place opened by a search, by a result in a window, by File Structure: `editor.open-file` with a place.
#[gpui_kit::test]
fn nav7_a_place_opened_with_open_file_is_a_jump_however_short(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    running.click_at(2, 4);
    running.open_place(FILE, 5, 1);
    assert_eq!(running.caret(), at(FILE, 5, 1));
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 2, 4),
        "three lines away is a jump too"
    );
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret(), at(FILE, 5, 1));
    running.open_place(OTHER_FILE, 30, 0);
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(FILE, 5, 1));
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 5, 1),
        "2:4 is the place of 5:1, which came after it"
    );
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret(), at(OTHER_FILE, 30, 0));
    assert_eq!(running.messages(), [""; 0]);
}

/// Step 7 moves the caret to a declaration or a usage itself: `mark_jump` is its point of record.
#[gpui_kit::test]
fn nav7_what_marks_a_jump_is_one_however_short(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    running.click_at(3, 0);
    running.click_at(4, 0);
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 4, 0),
        "a click a line away is not a jump"
    );
    let tab = running.tab(FILE).unwrap();
    running.update(|_, cx| {
        let document = tab.read(cx).document().clone();
        // In the same update as the move, as code that goes to a declaration does.
        webcyclone_editor::mark_jump(&document, cx);
        let editor = tab.read(cx).editor().clone();
        let text = editor.read(cx).text().to_string();
        let offset = webcyclone_core::api::positions::offset(&text, Position::new(6, 2));
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(offset..offset, cx)
        });
    });
    running.settle();
    assert_eq!(running.caret(), at(FILE, 6, 2));
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(FILE, 4, 0));
}

#[gpui_kit::test]
fn nav7_another_tab_is_a_jump(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    running.click_at(9, 2);
    running.open_file(OTHER_FILE);
    running.click_at(1, 1);
    // The tab is chosen the way a click on it does: the dock brings it to the front.
    let tab = running.tab(FILE).unwrap();
    running.update(|window, cx| {
        let panel = tab.entity_id();
        running.app.main_window.update(cx, |main_window, cx| {
            main_window.select_tab(panel, window, cx);
        });
    });
    running.settle();
    assert_eq!(running.caret(), at(FILE, 9, 2));
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(OTHER_FILE, 1, 1));
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(FILE, 9, 2));
}

#[gpui_kit::test]
fn nav7_a_far_move_of_the_caret_is_a_jump_and_arrows_and_typing_are_not(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    for _ in 0..JUMP_LINES + 4 {
        running.press("down");
    }
    assert_eq!(
        running.caret(),
        at(FILE, JUMP_LINES + 4, 0),
        "one line at a time"
    );
    running.type_text(&"\n".repeat(JUMP_LINES as usize + 2));
    running.press("cmd-up");
    assert_eq!(running.caret(), at(FILE, 0, 0));
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 2 * JUMP_LINES + 6, 0),
        "back to where the caret jumped from: neither the arrows nor typing were jumps"
    );
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 2 * JUMP_LINES + 6, 0),
        "nothing before"
    );
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret(), at(FILE, 0, 0));
}

#[gpui_kit::test]
fn nav7_places_next_to_each_other_are_one_place(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(OTHER_FILE);
    running.open_place(FILE, 20, 0);
    running.open_place(FILE, 22, 0);
    running.open_place(FILE, 24, 0);
    running.open_place(THIRD, 0, 0);
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(FILE, 24, 0));
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(OTHER_FILE, 0, 0),
        "20 and 22 are the place of 24"
    );
}

#[gpui_kit::test]
fn nav7_a_jump_after_back_cuts_the_way_forward(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    running.open_file(OTHER_FILE);
    running.open_file(THIRD);
    running.press_shortcut(BACK);
    running.press_shortcut(BACK);
    assert_eq!(running.caret().unwrap().0, FILE);
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret().unwrap().0, OTHER_FILE);
    running.open_place(FILE, 40, 0);
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret(), at(FILE, 40, 0), "the way forward is gone");
    running.press_shortcut(BACK);
    assert_eq!(running.caret().unwrap().0, OTHER_FILE);
}

#[gpui_kit::test]
fn nav7_back_opens_a_closed_file_again(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(OTHER_FILE);
    running.click_at(12, 5);
    running.open_file(FILE);
    let document = running.update(|_, cx| running.app.tabs.read(cx).document(OTHER_FILE).cloned());
    running.update(|window, cx| {
        let tabs = running.app.tabs.clone();
        tabs.update(cx, |tabs, cx| tabs.close(document.unwrap(), window, cx));
    });
    running.settle();
    assert!(running.tab(OTHER_FILE).is_none());
    running.press_shortcut(BACK);
    assert!(running.tab(OTHER_FILE).is_some());
    assert_eq!(running.caret(), at(OTHER_FILE, 12, 5));
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret().unwrap().0, FILE);
    assert_eq!(running.messages(), [""; 0]);
}

/// The text above a place changes while the user is elsewhere: Back lands on the same text.
#[gpui_kit::test]
fn nav7_edits_above_a_place_move_it(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    running.click_at(30, 2);
    running.open_file(OTHER_FILE);
    // Three lines in, one out, above line 30 of the other document: as a plugin changes it.
    let inserted = TextEdit::new(Range::at(Position::new(1, 0)), "a\nb\nc\n");
    let deleted = TextEdit::new(Range::new(Position::new(10, 0), Position::new(11, 0)), "");
    let version = running.update(|_, cx| {
        let document = running.app.tabs.read(cx).document(FILE).unwrap().clone();
        document.read(cx).version()
    });
    let edits = DocumentEdits {
        path: FILE.into(),
        version: Some(version),
        edits: vec![inserted, deleted],
    };
    let documents = running.app.documents.clone();
    let (sent, applied) = async_channel::bounded(1);
    let applying = running.cx.borrow().executor().spawn(async move {
        let _ = sent.send(documents.apply(vec![edits]).await).await;
    });
    running.settle();
    drop(applying);
    applied.try_recv().expect("applied").unwrap();
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(FILE, 32, 2));
    let tab = running.tab(FILE).unwrap();
    let line = running.update(|_, cx| {
        let text = tab.read(cx).editor().read(cx).text().to_string();
        text.lines().nth(32).unwrap().to_owned()
    });
    assert_eq!(line, "line 30 of main.ts");
}

/// ED-7: a place after Cyrillic letters and emoji, and what is typed before it on its line: the editor
/// tells the edit in UTF-16, the place moves by as many units.
#[gpui_kit::test]
fn nav7_places_are_counted_in_utf16_with_cyrillic_and_emoji(cx: &mut TestAppContext) {
    let profile = project();
    let line = "const привет = \"👋 мир\"; // цель";
    let text: String = (0..40).map(|_| format!("{line}\n")).collect();
    std::fs::write(profile.project().join(FILE), text).unwrap();
    let running = profile.start(cx);
    running.open_file(FILE);
    // Before `цель`: the emoji is two units.
    let before = positions::utf16_len(&line[..line.find("цель").unwrap()]);
    assert_eq!(before, 28);
    running.click_at(1, before);
    running.press("cmd-down");
    running.click_at(1, 0);
    running.type_text("🎉ё");
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 40, 0),
        "where the caret jumped from to type"
    );
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 1, before + 3),
        "🎉 is two units, ё one"
    );
    let tab = running.tab(FILE).unwrap();
    let rest = running.update(|_, cx| {
        let editor = tab.read(cx).editor().read(cx);
        let text = editor.text().to_string();
        text[editor.cursor()..].lines().next().unwrap().to_owned()
    });
    assert_eq!(rest, "цель");
}

/// A place past the end of a file that got shorter is the end.
#[gpui_kit::test]
fn nav7_a_place_past_the_end_is_the_end(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(OTHER_FILE);
    running.click_at(50, 3);
    running.open_file(FILE);
    let document = running.update(|_, cx| running.app.tabs.read(cx).document(OTHER_FILE).cloned());
    running.update(|window, cx| {
        let tabs = running.app.tabs.clone();
        tabs.update(cx, |tabs, cx| tabs.close(document.unwrap(), window, cx));
    });
    running.settle();
    std::fs::write(running_project(&running).join(OTHER_FILE), "short\nfile").unwrap();
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(OTHER_FILE, 1, 4));
}

#[gpui_kit::test]
fn nav7_an_open_document_whose_file_is_gone_is_marked_in_recent_files(cx: &mut TestAppContext) {
    let running = project().start(cx);
    for path in [THIRD, OTHER_FILE, FILE] {
        running.open_file(path);
    }
    let file = running_project(&running).join(THIRD);
    std::fs::remove_file(&file).unwrap();
    running.app.watcher.saw(&file, false);
    running.settle();
    running.press_shortcut(RECENT_FILES);
    let rows = running.navigation_palette().unwrap().rows;
    let marks: Vec<_> = rows
        .iter()
        .map(|row| (row.label.as_str(), row.is_deleted))
        .collect();
    assert_eq!(
        marks,
        [(OTHER_FILE, false), (THIRD, true)],
        "it stays, marked as its tab is: the text is still there"
    );
}

/// What the user does while a closed file is read for Back is not a jump: the way forward stays.
#[gpui_kit::test]
fn nav7_typing_while_a_closed_file_opens_is_not_a_jump(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(OTHER_FILE);
    running.click_at(12, 5);
    running.open_file(FILE);
    let document = running.update(|_, cx| running.app.tabs.read(cx).document(OTHER_FILE).cloned());
    running.update(|window, cx| {
        let tabs = running.app.tabs.clone();
        tabs.update(cx, |tabs, cx| tabs.close(document.unwrap(), window, cx));
    });
    running.settle();
    let back = running.shortcut(BACK).to_string();
    running.update(|window, cx| {
        window.press(&back, cx);
        // Before the file is read: the editor in front is still the one of main.ts.
        window.input("x", cx);
    });
    running.settle();
    assert_eq!(running.caret(), at(OTHER_FILE, 12, 5));
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret().unwrap().0, FILE, "the way forward is there");
}

/// Back to a closed file that is not on the disk any more: the user is told, the history stays as it was
/// and forgets the file.
#[gpui_kit::test]
fn nav7_back_to_a_file_that_is_gone_forgets_it_and_says_so(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(THIRD);
    running.open_file(OTHER_FILE);
    running.open_file(FILE);
    let document = running.update(|_, cx| running.app.tabs.read(cx).document(OTHER_FILE).cloned());
    running.update(|window, cx| {
        let tabs = running.app.tabs.clone();
        tabs.update(cx, |tabs, cx| tabs.close(document.unwrap(), window, cx));
    });
    running.settle();
    std::fs::remove_file(running_project(&running).join(OTHER_FILE)).unwrap();
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret().unwrap().0,
        FILE,
        "the user stays where they were"
    );
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains(OTHER_FILE), "{messages:?}");
    running.press_shortcut(BACK);
    assert_eq!(running.caret().unwrap().0, THIRD, "the place before it");
    assert_eq!(
        running.messages().len(),
        1,
        "no second try of the gone file"
    );
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret().unwrap().0, FILE);
}

/// Undo takes the caret back to what it undoes, however far: an edit, not a jump.
#[gpui_kit::test]
fn nav7_undo_that_moves_the_caret_far_is_not_a_jump(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    running.click_at(2, 0);
    running.type_text("abc");
    running.press("cmd-down");
    running.click_at(40, 0);
    running.press("cmd-z");
    assert_eq!(
        running.caret().unwrap().1.line,
        2,
        "undo moved the caret far"
    );
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        at(FILE, 60, 0),
        "where the caret jumped from to line 40, not line 40 itself"
    );
}

/// The jumps of step 4: Go to Line is a place the user asked for, however close; a match of Find far away
/// is a jump by the distance.
#[gpui_kit::test]
fn nav7_go_to_line_is_a_jump_and_a_far_match_of_find_is_one(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    running.click_at(2, 0);
    running.press_shortcut(webcyclone_editor::GO_TO_LINE);
    running.press("backspace");
    running.type_text("5:3");
    running.press("enter");
    assert_eq!(running.caret(), at(FILE, 4, 2));
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(FILE, 2, 0), "three lines away");
    running.press_shortcut(FORWARD);
    assert_eq!(running.caret(), at(FILE, 4, 2));

    running.press_shortcut(webcyclone_editor::FIND);
    running.type_text("line 45 of");
    running.press("enter");
    running.press("escape");
    assert_eq!(running.caret().unwrap().1.line, 45, "the match");
    running.press_shortcut(BACK);
    assert_eq!(running.caret(), at(FILE, 4, 2));
}
