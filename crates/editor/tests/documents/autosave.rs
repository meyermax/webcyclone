//! Saving by itself (ED-5): when the window loses the focus, when a tab is left or closed; not when the
//! focus goes to a panel of the window. Closing without it asks.

use gpui_kit::{Focusable as _, TestAppContext, VisualTestContext};
use webcyclone_core::api::documents::DocumentEvent;
use webcyclone_editor::{CLOSE_TAB, DISCARD_CHANGES_ID, KEEP_OPEN_ID, SAVE_CHANGES_ID};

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
    assert_eq!(desk.disk("a.ts"), b"let a1;\n");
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
    assert_eq!(desk.disk("a.ts"), b"let a1;\n");
    assert_eq!(desk.disk("b.ts"), B, "nothing to save");
}

#[gpui_kit::test]
fn ed5_a_document_is_saved_when_its_tab_is_closed(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    desk.command(CLOSE_TAB, cx);
    assert_eq!(desk.disk("a.ts"), b"let a1;\n");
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
    assert_eq!(desk.disk("a.ts"), b"let a1;\n");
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
