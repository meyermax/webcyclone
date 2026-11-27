//! Saving by itself (ED-5): when the window loses the focus, when a tab is left or closed; not when the
//! focus goes to a panel of the window. Closing without it asks, and so does closing or quitting with a
//! document it does not write: the file changed on the disk, the file cannot be written.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{Focusable as _, TestAppContext, VisualTestContext, test::TestWindowExt as _};
use webcyclone_core::api::documents::DocumentEvent;
use webcyclone_editor::{
    CLOSE_QUESTION_ID, CLOSE_REASON_ID, CLOSE_TAB, DISCARD_CHANGES_ID, KEEP_OPEN_ID,
    QUIT_QUESTION_ID, QUIT_WITHOUT_SAVING_ID, Quit, SAVE_AND_QUIT_ID, SAVE_CHANGES_ID,
};

use crate::desk::{self, Desk};

const A: &[u8] = b"let a;\n";
const B: &[u8] = b"let b;\n";

fn with_changes(cx: &mut TestAppContext) -> Desk {
    let desk = desk::open(&[("a.ts", A), ("b.ts", B)], cx);
    desk.open_file("b.ts", cx);
    desk.type_after("a.ts", "let a", "1", cx);
    desk
}

fn tabs(desk: &Desk, cx: &TestAppContext) -> usize {
    cx.read(|cx| desk.main_window.read(cx).tab_count(cx))
}

#[gpui_kit::test]
fn ed5_a_document_is_saved_when_the_window_loses_the_focus(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    assert!(desk.is_modified("a.ts", cx));
    let mut window = VisualTestContext::from_window(desk.window, cx);
    window.deactivate_window();
    desk.settle(cx);
    assert_eq!(desk.disk_text("a.ts"), "let a1;\n");
    assert!(!desk.is_modified("a.ts", cx));
    let saved = desk.take_documents();
    assert!(
        saved.iter().any(
            |event| matches!(event, DocumentEvent::Saved(document) if document.path == "a.ts")
        ),
        "{saved:?}"
    );
}

#[gpui_kit::test]
fn ed5_a_document_is_saved_when_its_tab_is_left(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    desk.open_file("b.ts", cx);
    assert_eq!(desk.disk_text("a.ts"), "let a1;\n");
    assert_eq!(desk.disk("b.ts"), B, "nothing to save");
}

#[gpui_kit::test]
fn ed5_a_document_is_saved_when_its_tab_is_closed(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    desk.command(CLOSE_TAB, cx);
    assert_eq!(desk.disk_text("a.ts"), "let a1;\n");
    assert_eq!(tabs(&desk, cx), 1);
    assert!(!desk.has_element(KEEP_OPEN_ID, cx), "nothing is asked");
    let heard = desk.take_documents();
    let saved = heard
        .iter()
        .position(|event| matches!(event, DocumentEvent::Saved(_)));
    let closed = heard
        .iter()
        .position(|event| matches!(event, DocumentEvent::Closed(_)));
    assert!(saved < closed, "saved, then closed: {heard:?}");
}

#[gpui_kit::test]
fn ed5_a_document_is_not_saved_when_the_focus_goes_to_a_panel_of_the_window(
    cx: &mut TestAppContext,
) {
    let desk = with_changes(cx);
    // The palette is a panel of the window that takes the focus, as the search panel of the editor does.
    desk.command(webcyclone_ui::FIND_ACTION, cx);
    assert!(desk.has_element(webcyclone_ui::FIND_ACTION_ID, cx));
    let editor = desk.editor("a.ts", cx);
    let focused = desk.update(cx, |window, cx| {
        editor.read(cx).focus_handle(cx).is_focused(window)
    });
    assert!(!focused);
    assert_eq!(desk.disk("a.ts"), A);
    assert!(desk.is_modified("a.ts", cx));
}

#[gpui_kit::test]
fn ed5_without_autosave_nothing_is_saved_by_itself_and_closing_asks(cx: &mut TestAppContext) {
    let desk = desk::open(&[("a.ts", A), ("b.ts", B)], cx);
    desk.set_autosave(false, cx);
    desk.open_file("b.ts", cx);
    desk.type_after("a.ts", "let a", "1", cx);
    desk.open_file("b.ts", cx);
    let mut window = VisualTestContext::from_window(desk.window, cx);
    window.deactivate_window();
    desk.settle(cx);
    assert_eq!(desk.disk("a.ts"), A);

    desk.open_file("a.ts", cx);
    desk.command(CLOSE_TAB, cx);
    assert!(desk.has_element(KEEP_OPEN_ID, cx), "the question");
    desk.click(KEEP_OPEN_ID, cx);
    assert!(!desk.has_element(KEEP_OPEN_ID, cx));
    assert_eq!(tabs(&desk, cx), 2);

    desk.command(CLOSE_TAB, cx);
    desk.click(SAVE_CHANGES_ID, cx);
    assert_eq!(desk.disk_text("a.ts"), "let a1;\n");
    assert_eq!(tabs(&desk, cx), 1);

    desk.type_after("b.ts", "let b", "2", cx);
    desk.command(CLOSE_TAB, cx);
    desk.click(DISCARD_CHANGES_ID, cx);
    assert_eq!(desk.disk("b.ts"), B);
    assert_eq!(tabs(&desk, cx), 0);
    assert!(desk.documents_are_closed());
}

impl Desk {
    fn documents_are_closed(&self) -> bool {
        use webcyclone_core::api::documents::Documents as _;
        self.documents.open_documents().is_empty()
    }
}

// What the autosave does not write by itself (ED-5, decision 0024): a document whose file changed on the
// disk, and a file that cannot be written.

const OTHER: &str = "let other;\n";

/// Quits the window as `app.quit` does; the count goes up when the documents let it quit.
fn quit(desk: &Desk, cx: &mut TestAppContext) -> Rc<Cell<usize>> {
    let quits = Rc::new(Cell::new(0));
    let counted = quits.clone();
    let tabs = desk.tabs.clone();
    desk.update(cx, |window, cx| {
        let quit: Quit = Rc::new(move |_| counted.set(counted.get() + 1));
        tabs.update(cx, |tabs, cx| tabs.quit(quit, window, cx));
    });
    desk.settle(cx);
    quits
}

#[gpui_kit::test]
fn ed5_the_autosave_never_writes_a_document_whose_file_changed_on_the_disk(
    cx: &mut TestAppContext,
) {
    let desk = with_changes(cx);
    desk.write("a.ts", OTHER.as_bytes(), cx);
    let document = desk.document("a.ts", cx);
    assert!(cx.read(|cx| document.read(cx).has_conflict()));

    desk.open_file("b.ts", cx);
    assert_eq!(desk.disk_text("a.ts"), OTHER, "leaving its tab");
    let mut window = VisualTestContext::from_window(desk.window, cx);
    window.deactivate_window();
    desk.settle(cx);
    assert_eq!(desk.disk_text("a.ts"), OTHER, "the window lost the focus");
    desk.update(cx, |window, _| window.activate_window());
    desk.settle(cx);

    desk.open_file("a.ts", cx);
    desk.command(CLOSE_TAB, cx);
    assert!(desk.has_element(CLOSE_QUESTION_ID, cx), "closing asks");
    let reason = desk.label(CLOSE_REASON_ID, cx);
    assert_eq!(
        reason.as_deref(),
        Some("The file changed on the disk. Saving writes the text of the editor over it.")
    );
    assert_eq!(desk.disk_text("a.ts"), OTHER, "closing its tab");
    desk.click(KEEP_OPEN_ID, cx);
    assert_eq!(tabs(&desk, cx), 2);

    let quits = quit(&desk, cx);
    assert_eq!(
        desk.label(QUIT_QUESTION_ID, cx).as_deref(),
        Some("a.ts (the file changed on the disk)"),
        "quitting asks"
    );
    assert_eq!(quits.get(), 0);
    assert_eq!(desk.disk_text("a.ts"), OTHER, "quitting");
    desk.click(QUIT_WITHOUT_SAVING_ID, cx);
    assert_eq!(quits.get(), 1);
    assert_eq!(desk.disk_text("a.ts"), OTHER, "Do Not Save");
    assert_eq!(desk.disk_text("b.ts"), "let b;\n");
}

/// "Save" in the question writes the text over what the disk has: the user said so.
#[gpui_kit::test]
fn ed5_save_in_the_question_writes_over_a_file_changed_on_the_disk(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    desk.write("a.ts", OTHER.as_bytes(), cx);
    desk.command(CLOSE_TAB, cx);
    desk.click(SAVE_CHANGES_ID, cx);
    assert_eq!(desk.disk_text("a.ts"), "let a1;\n");
    assert_eq!(tabs(&desk, cx), 1);
    assert!(!desk.has_element(CLOSE_QUESTION_ID, cx));
}

/// Gives a directory back its permissions when the test ends, also when it fails: else the temporary
/// directory cannot be removed.
struct ReadOnly(std::path::PathBuf);

impl ReadOnly {
    fn new(directory: std::path::PathBuf) -> Self {
        set_mode(&directory, 0o555);
        Self(directory)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        set_mode(&self.0, 0o755);
    }
}

fn set_mode(directory: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    let permissions = std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(directory, permissions).unwrap();
}

/// `ro/a.ts` has a change and is in a directory that cannot be written; `b.ts` is open too.
fn unwritable(cx: &mut TestAppContext) -> (Desk, ReadOnly) {
    let desk = desk::open(&[("ro/a.ts", A), ("b.ts", B)], cx);
    desk.open_file("b.ts", cx);
    desk.type_after("ro/a.ts", "let a", "1", cx);
    let read_only = ReadOnly::new(desk.path("ro"));
    (desk, read_only)
}

#[gpui_kit::test]
fn ed5_closing_a_document_that_cannot_be_written_asks_as_without_autosave(cx: &mut TestAppContext) {
    let (desk, read_only) = unwritable(cx);
    desk.command(CLOSE_TAB, cx);
    assert!(
        desk.has_element(CLOSE_QUESTION_ID, cx),
        "the write failed: the question"
    );
    let reason = desk.label(CLOSE_REASON_ID, cx).expect("why");
    assert!(
        reason.starts_with("They are not saved: the file cannot be written: "),
        "{reason}"
    );
    assert_eq!(tabs(&desk, cx), 2);
    // Save again: it fails again, and the question is there again.
    desk.click(SAVE_CHANGES_ID, cx);
    assert!(desk.has_element(CLOSE_QUESTION_ID, cx));
    assert_eq!(tabs(&desk, cx), 2);
    let questions = desk.update(cx, |window, _| window.find_all(CLOSE_QUESTION_ID).len());
    assert_eq!(questions, 1, "one question at a time");
    desk.click(KEEP_OPEN_ID, cx);
    assert!(!desk.has_element(CLOSE_QUESTION_ID, cx));
    assert_eq!(tabs(&desk, cx), 2);
    assert!(desk.is_modified("ro/a.ts", cx), "nothing is lost");
    // Do Not Save closes the tab; the file stays as it was.
    desk.command(CLOSE_TAB, cx);
    desk.click(DISCARD_CHANGES_ID, cx);
    assert_eq!(tabs(&desk, cx), 1);
    drop(read_only);
    assert_eq!(
        desk.disk_text("ro/a.ts"),
        "let a;\n",
        "the file stays as it was"
    );
}

#[gpui_kit::test]
fn ed5_quitting_with_a_document_that_cannot_be_written_asks_as_without_autosave(
    cx: &mut TestAppContext,
) {
    let (desk, read_only) = unwritable(cx);
    let quits = quit(&desk, cx);
    let listed = desk
        .label(QUIT_QUESTION_ID, cx)
        .expect("the write failed: the question");
    assert!(
        listed.starts_with("ro/a.ts (the file cannot be written: "),
        "{listed}"
    );
    assert_eq!(quits.get(), 0);
    // Save All: it fails again, and the question is there again.
    desk.click(SAVE_AND_QUIT_ID, cx);
    assert!(desk.has_element(QUIT_QUESTION_ID, cx));
    assert_eq!(quits.get(), 0);
    // Quitting again while it is open opens no other one.
    quit(&desk, cx);
    let questions = desk.update(cx, |window, _| window.find_all(QUIT_QUESTION_ID).len());
    assert_eq!(questions, 1);
    // Do Not Save quits; the file stays as it was.
    desk.click(QUIT_WITHOUT_SAVING_ID, cx);
    assert_eq!(quits.get(), 1);
    drop(read_only);
    assert_eq!(
        desk.disk_text("ro/a.ts"),
        "let a;\n",
        "the file stays as it was"
    );
}
