//! The disk refuses to write a document (ED-5, REL-1, docs/decisions/0047): the tab says so until it is
//! written, the documents that save themselves try again after a pause that grows, the user is told once
//! for each reason, and nothing closes or quits with the text without naming the loss.
//!
//! The refusal is the one of `webcyclone_core::writes::refuse`: making and renaming files in the directory of
//! the project fails with the error of the system, as a program that protects the machine fails them for
//! one process, while the permissions of the disk let the user write.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{TestAppContext, VisualTestContext, component::input::Undo};
use webcyclone_core::{
    api::{
        documents::{DocumentEdits, Documents as _},
        text::{Position, Range, TextEdit},
    },
    writes::{self, Failure, Refusal},
};
use webcyclone_editor::{
    BAR_TEXT_ID, CLOSE_ADVICE_ID, CLOSE_QUESTION_ID, CLOSE_REASON_ID, CLOSE_TAB, CONFLICT_BAR_ID,
    COPY_TEXT_ID, DISCARD_CHANGES_ID, KEEP_OPEN_ID, KEEP_WORKING_ID, QUIT_ADVICE_ID,
    QUIT_QUESTION_ID, QUIT_QUESTION_TITLE_ID, QUIT_WITHOUT_SAVING_ID, Quit, RETRY_FIRST,
    RETRY_LONGEST, SAVE, SAVE_ALL, SAVE_AND_QUIT_ID, SAVE_CHANGES_ID, TRY_AGAIN_ID,
    UNWRITTEN_BAR_ID,
};
use webcyclone_editor::{KEEP_CHANGES_ID, RELOAD_FROM_DISK_ID};

use crate::desk::{self, Desk, result};

const A: &[u8] = b"let a;\n";
const B: &[u8] = b"let b;\n";
const C: &[u8] = b"let user;\n";
/// "Operation not permitted", what the owner's process got (docs/decisions/0046).
const EPERM: i32 = 1;
/// "No space left on device".
const ENOSPC: i32 = 28;
const REFUSED: &str = "the file cannot be written: Operation not permitted (os error 1)";

/// `a.ts` has a change, `b.ts` is open too; from now on the system refuses the process in the project.
fn refused(code: i32, cx: &mut TestAppContext) -> (Desk, Refusal) {
    let desk = desk::open(&[("a.ts", A), ("b.ts", B), ("c.ts", C)], cx);
    desk.open_file("b.ts", cx);
    desk.type_after("a.ts", "let a", "1", cx);
    let refusal = writes::refuse(&desk.root, code);
    (desk, refusal)
}

/// How many files the application tried to make or rename onto in the project.
fn tries(desk: &Desk) -> usize {
    let calls = Refusal::calls();
    calls
        .iter()
        .filter(|call| call.starts_with(&desk.root))
        .count()
}

fn tabs(desk: &Desk, cx: &TestAppContext) -> usize {
    cx.read(|cx| desk.main_window.read(cx).tab_count(cx))
}

fn wait(desk: &Desk, time: Duration, cx: &mut TestAppContext) {
    cx.executor().advance_clock(time);
    desk.settle(cx);
}

/// Until the tries of the writes the system refused end (docs/decisions/0114), the clock second by second: each pause
/// starts when the one before ended, as with the real clock.
fn past_the_tries(desk: &Desk, cx: &mut TestAppContext) {
    for _ in 0..writes::LIMIT.as_secs() {
        if writes::waiting().is_empty() {
            break;
        }
        wait(desk, Duration::from_secs(1), cx);
    }
    assert_eq!(writes::waiting(), [], "the tries end within the limit");
}

fn unwritten(desk: &Desk, name: &str, cx: &TestAppContext) -> Option<Failure> {
    let document = desk.document(name, cx);
    cx.read(|cx| {
        document
            .read(cx)
            .unwritten()
            .map(|unwritten| unwritten.failure)
    })
}

fn lose_the_focus(desk: &Desk, cx: &mut TestAppContext) {
    let mut window = VisualTestContext::from_window(desk.window, cx);
    window.deactivate_window();
    desk.settle(cx);
}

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

/// ED-5, REL-1: the autosave that the system refuses is tried again by the core first (docs/decisions/0114); when its
/// tries end, a bar in the tab of the document shows what the system said, the text stays, and the document tries
/// again after 10 s, 20 s, 40 s, then every minute; when the system lets it write again, the next try writes it and
/// the bar goes.
#[gpui_kit::test]
fn ed5_rel1_a_refused_autosave_is_shown_in_its_tab_and_tried_again_until_it_is_written(
    cx: &mut TestAppContext,
) {
    let (desk, refusal) = refused(EPERM, cx);
    lose_the_focus(&desk, cx);
    assert!(!desk.has_element(UNWRITTEN_BAR_ID, cx), "tried again first");
    past_the_tries(&desk, cx);
    desk.open_file("a.ts", cx);
    let bar = desk
        .label(UNWRITTEN_BAR_ID, cx)
        .expect("the bar of the tab");
    assert_eq!(
        bar,
        format!(
            "Not saved: {REFUSED}. The changes are only in this window; Copy Text puts the whole text \
             on the clipboard."
        )
    );
    assert_eq!(
        unwritten(&desk, "a.ts", cx),
        Some(Failure::RefusedToProcess)
    );
    assert!(writes::is_refused(), "the process is refused");
    assert_eq!(desk.text("a.ts", cx), "let a1;\n", "the text stays");
    assert_eq!(desk.disk_text("a.ts"), "let a;\n");
    let first = tries(&desk);
    assert_eq!(first, writes::MOST_TRIES as usize, "the tries of the core");

    // Not at once: after the first pause, then after pauses twice as long, up to a minute.
    wait(&desk, RETRY_FIRST - Duration::from_secs(3), cx);
    assert_eq!(tries(&desk), first, "not before the pause");
    wait(&desk, Duration::from_secs(3), cx);
    assert_eq!(tries(&desk), first + 1, "after the first pause");
    let mut tried = 2;
    for pause in [20, 40, 60, 60] {
        let before = tries(&desk);
        wait(&desk, Duration::from_secs(pause), cx);
        assert_eq!(tries(&desk), before + 1, "one more try after {pause} s");
        tried += 1;
    }
    assert_eq!(RETRY_LONGEST, Duration::from_secs(60));
    assert_eq!(tried, 6);
    assert!(desk.has_element(UNWRITTEN_BAR_ID, cx));

    drop(refusal);
    wait(&desk, RETRY_LONGEST, cx);
    assert_eq!(
        desk.disk_text("a.ts"),
        "let a1;\n",
        "written when it can be"
    );
    assert!(!desk.has_element(UNWRITTEN_BAR_ID, cx), "the bar goes");
    assert!(!desk.is_modified("a.ts", cx));
    assert!(!writes::is_refused(), "the process writes again");
    let before = tries(&desk);
    wait(&desk, RETRY_LONGEST * 3, cx);
    assert_eq!(tries(&desk), before, "nothing more to try");
}

/// ED-5, REL-1: one card for each reason, not for each try or each document: two documents that a full disk
/// refuses make one card, the tries after it make none; the bars stay.
#[gpui_kit::test]
fn ed5_rel1_a_failure_is_told_once_for_each_reason_not_for_each_try(cx: &mut TestAppContext) {
    let (desk, _refusal) = refused(ENOSPC, cx);
    desk.type_after("b.ts", "let b", "2", cx);
    lose_the_focus(&desk, cx);
    let messages = desk.messages(cx);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("To fix it: make room on the disk, then save again."),
        "{messages:?}"
    );
    assert_eq!(unwritten(&desk, "a.ts", cx), Some(Failure::NoRoom));
    assert_eq!(unwritten(&desk, "b.ts", cx), Some(Failure::NoRoom));
    assert!(
        !writes::is_refused(),
        "a full disk is no refusal of the process"
    );
    // The card goes by itself; the tries after it bring no other one.
    wait(&desk, Duration::from_secs(9), cx);
    assert_eq!(desk.messages(cx), [""; 0], "the card went");
    let before = tries(&desk);
    for _ in 0..4 {
        wait(&desk, RETRY_LONGEST, cx);
    }
    assert!(tries(&desk) >= before + 8, "both tried again");
    assert_eq!(desk.messages(cx), [""; 0], "said once");
    assert!(desk.has_element(UNWRITTEN_BAR_ID, cx), "the bar stays");
}

/// ED-5: a reason is told again when no document of the window has it any more: the one that had it was
/// taken back to the text of the disk, and another one fails for the same reason.
#[gpui_kit::test]
fn ed5_a_reason_is_told_again_once_no_document_has_it(cx: &mut TestAppContext) {
    let (desk, _refusal) = refused(ENOSPC, cx);
    desk.open_file("a.ts", cx);
    desk.command(SAVE, cx);
    assert_eq!(desk.messages(cx).len(), 1);
    wait(&desk, Duration::from_secs(9), cx);
    assert_eq!(desk.messages(cx), [""; 0], "the card went");
    desk.update(cx, |window, cx| window.dispatch_action(Box::new(Undo), cx));
    desk.settle(cx);
    assert_eq!(unwritten(&desk, "a.ts", cx), None);
    desk.type_after("b.ts", "let b", "2", cx);
    desk.command(SAVE, cx);
    let messages = desk.messages(cx);
    assert_eq!(messages.len(), 1, "told again: {messages:?}");
    assert!(messages[0].starts_with("document b.ts"), "{messages:?}");
}

/// ED-5: Cmd+S and Save All that the system refuses show the bar too; Try Again in it writes when the system
/// lets it, and the bar goes.
#[gpui_kit::test]
fn ed5_save_and_save_all_that_are_refused_show_the_bar_and_try_again_writes(
    cx: &mut TestAppContext,
) {
    for command in [SAVE, SAVE_ALL] {
        let (desk, refusal) = refused(EPERM, cx);
        desk.open_file("a.ts", cx);
        desk.command(command, cx);
        past_the_tries(&desk, cx);
        let bar = desk.label(UNWRITTEN_BAR_ID, cx);
        assert!(bar.is_some_and(|bar| bar.contains(REFUSED)), "{command}");
        desk.click(TRY_AGAIN_ID, cx);
        assert!(
            desk.has_element(UNWRITTEN_BAR_ID, cx),
            "{command}: refused again"
        );
        assert_eq!(desk.disk_text("a.ts"), "let a;\n");
        drop(refusal);
        desk.click(TRY_AGAIN_ID, cx);
        assert_eq!(desk.disk_text("a.ts"), "let a1;\n", "{command}");
        assert!(!desk.has_element(UNWRITTEN_BAR_ID, cx), "{command}");
    }
}

/// ED-5: Copy Text puts the whole text of the document on the clipboard, which is not a file; the button
/// says it did, until the text changes.
#[gpui_kit::test]
fn ed5_copy_text_puts_the_whole_text_on_the_clipboard(cx: &mut TestAppContext) {
    let (desk, _refusal) = refused(EPERM, cx);
    desk.open_file("a.ts", cx);
    desk.command(SAVE, cx);
    past_the_tries(&desk, cx);
    assert_eq!(desk.label(COPY_TEXT_ID, cx).as_deref(), Some("Copy Text"));
    let before = tries(&desk);
    desk.click(COPY_TEXT_ID, cx);
    let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(clipboard.as_deref(), Some("let a1;\n"));
    assert_eq!(tries(&desk), before, "no file is written");
    assert_eq!(desk.label(COPY_TEXT_ID, cx).as_deref(), Some("Text Copied"));
    desk.type_after("a.ts", "let a1", "2", cx);
    assert_eq!(desk.label(COPY_TEXT_ID, cx).as_deref(), Some("Copy Text"));
}

/// ED-5: the bar goes when there is nothing left to write: undo makes the text the one on the disk.
#[gpui_kit::test]
fn ed5_the_bar_goes_when_the_text_is_the_one_on_the_disk_again(cx: &mut TestAppContext) {
    let (desk, _refusal) = refused(EPERM, cx);
    desk.open_file("a.ts", cx);
    desk.command(SAVE, cx);
    past_the_tries(&desk, cx);
    assert!(desk.has_element(UNWRITTEN_BAR_ID, cx));
    desk.update(cx, |window, cx| window.dispatch_action(Box::new(Undo), cx));
    desk.settle(cx);
    assert!(!desk.is_modified("a.ts", cx));
    assert!(!desk.has_element(UNWRITTEN_BAR_ID, cx));
    let before = tries(&desk);
    wait(&desk, RETRY_LONGEST * 2, cx);
    assert_eq!(tries(&desk), before, "nothing to try again");
}

/// ED-5, REL-1: neither the autosave when the window loses the focus nor the one when the tab is left
/// closes a tab whose text was not written; closing it asks, names the loss and offers to go back.
#[gpui_kit::test]
fn ed5_rel1_a_tab_whose_text_is_not_written_is_never_closed_without_naming_the_loss(
    cx: &mut TestAppContext,
) {
    let (desk, _refusal) = refused(EPERM, cx);
    lose_the_focus(&desk, cx);
    desk.open_file("b.ts", cx);
    assert_eq!(tabs(&desk, cx), 2, "a.ts, b.ts: nothing closed");
    desk.open_file("a.ts", cx);
    desk.command(CLOSE_TAB, cx);
    assert_eq!(
        desk.label(CLOSE_QUESTION_ID, cx).as_deref(),
        Some("The changes of a.ts cannot be written")
    );
    assert_eq!(
        desk.label(CLOSE_REASON_ID, cx),
        Some(format!("They are not saved: {REFUSED}."))
    );
    assert_eq!(
        desk.label(CLOSE_ADVICE_ID, cx).as_deref(),
        Some(
            "They are only in this window. To keep them, go back and copy the text to another place: \
             Copy Text in the bar of the document puts it on the clipboard. Closing the tab now loses \
             them."
        )
    );
    let labels: Vec<_> = [KEEP_OPEN_ID, DISCARD_CHANGES_ID, SAVE_CHANGES_ID]
        .into_iter()
        .map(|id| desk.label(id, cx).unwrap_or_default())
        .collect();
    assert_eq!(
        labels,
        ["Go Back", "Close and Lose the Changes", "Try Again"]
    );
    desk.click(SAVE_CHANGES_ID, cx);
    assert!(desk.has_element(CLOSE_QUESTION_ID, cx), "refused again");
    desk.click(KEEP_OPEN_ID, cx);
    assert_eq!(tabs(&desk, cx), 2);
    assert!(desk.is_modified("a.ts", cx), "nothing is lost");
    desk.command(CLOSE_TAB, cx);
    desk.click(DISCARD_CHANGES_ID, cx);
    assert_eq!(tabs(&desk, cx), 1, "lost, as the button said");
    assert_eq!(desk.disk_text("a.ts"), "let a;\n");
}

/// ED-5, REL-1: quitting with a document that cannot be written asks which and why, offers to go back to
/// copy the text, to try again, or to quit and lose the changes — said as it is. Try Again quits nothing
/// while the system refuses.
#[gpui_kit::test]
fn ed5_rel1_quitting_with_a_document_that_cannot_be_written_names_the_loss(
    cx: &mut TestAppContext,
) {
    let (desk, _refusal) = refused(EPERM, cx);
    let quits = quit(&desk, cx);
    assert_eq!(
        desk.label(QUIT_QUESTION_TITLE_ID, cx).as_deref(),
        Some("Some changes cannot be written")
    );
    assert_eq!(
        desk.label(QUIT_QUESTION_ID, cx),
        Some(format!("a.ts ({REFUSED})"))
    );
    assert_eq!(
        desk.label(QUIT_ADVICE_ID, cx).as_deref(),
        Some(
            "To keep the changes, go back and copy the text of each document to another place: Copy \
             Text in its bar puts it on the clipboard. Quitting now loses them."
        )
    );
    let labels: Vec<_> = [KEEP_WORKING_ID, QUIT_WITHOUT_SAVING_ID, SAVE_AND_QUIT_ID]
        .into_iter()
        .map(|id| desk.label(id, cx).unwrap_or_default())
        .collect();
    assert_eq!(
        labels,
        ["Go Back", "Quit and Lose the Changes", "Try Again"]
    );
    desk.click(SAVE_AND_QUIT_ID, cx);
    assert!(desk.has_element(QUIT_QUESTION_ID, cx), "refused again");
    assert_eq!(quits.get(), 0);
    desk.click(KEEP_WORKING_ID, cx);
    assert_eq!(quits.get(), 0);
    assert!(desk.tab("a.ts", cx).is_some(), "the document stays");
    assert!(desk.is_modified("a.ts", cx));
    let quits = quit(&desk, cx);
    desk.click(QUIT_WITHOUT_SAVING_ID, cx);
    assert_eq!(
        quits.get(),
        1,
        "quits when the user says to lose the changes"
    );
    assert_eq!(desk.disk_text("a.ts"), "let a;\n");
}

/// PL-7, REL-1: an edit of several files by a server — a rename — whose file that is not open cannot be
/// written changes nothing, and its error says what to do by why.
#[gpui_kit::test]
fn pl7_rel1_a_rename_that_cannot_be_written_changes_nothing(cx: &mut TestAppContext) {
    let (desk, _refusal) = refused(EPERM, cx);
    let version = desk.documents.text("b.ts".into()).unwrap().version;
    let rename = |line_start: u32| Range::new(Position::new(0, 4), Position::new(0, line_start));
    let edits = vec![
        DocumentEdits {
            path: "b.ts".into(),
            version: Some(version),
            edits: vec![TextEdit::new(rename(5), "client")],
        },
        DocumentEdits {
            path: "c.ts".into(),
            version: None,
            edits: vec![TextEdit::new(rename(8), "client")],
        },
    ];
    let documents = desk.documents.clone();
    let applied = result(async move { documents.apply(edits).await }, cx);
    desk.settle(cx);
    let error = applied.unwrap_err();
    assert_eq!(error.code, "documents.unwritable");
    assert_eq!(error.message, REFUSED);
    assert!(
        error
            .fix
            .contains("did not answer in time or refused this running WebCyclone")
            && !error.fix.contains("room"),
        "{}",
        error.fix
    );
    assert_eq!(desk.disk_text("c.ts"), "let user;\n");
    assert_eq!(desk.text("b.ts", cx), "let b;\n", "all or nothing");
}

/// The bounds of an element of the window.
fn bounds(
    desk: &Desk,
    id: &'static str,
    cx: &mut TestAppContext,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    use gpui_kit::test::TestWindowExt as _;
    desk.update(cx, |window, _| window.find(id).bounds())
}

/// UI-5, REL-1: while a card is open, the text and the buttons of a bar of a document stay left of the cards —
/// the bar of a document that is not written, and the bar of a conflict with the disk of step 3 of stage 2;
/// when the card goes, the text takes the width again. The window is not active, so nothing else draws the
/// tab again (its view is cached by the dock, and the caret does not blink): a card that comes or goes
/// does, with a card that has nothing to do with the document.
#[gpui_kit::test]
fn ui5_rel1_the_bars_of_a_document_keep_their_text_out_of_the_cards(cx: &mut TestAppContext) {
    let (desk, _refused) = refused(EPERM, cx);
    desk.type_after("b.ts", "let b", "2", cx);
    desk.write("b.ts", b"let theirs;\n", cx);
    desk.open_file("a.ts", cx);
    desk.command(SAVE, cx);
    past_the_tries(&desk, cx);
    assert!(desk.has_element(UNWRITTEN_BAR_ID, cx));
    assert_eq!(desk.messages(cx), [""; 0], "no card yet");
    let alone = bounds(&desk, BAR_TEXT_ID, cx);
    lose_the_focus(&desk, cx);

    let card = |desk: &Desk, cx: &mut TestAppContext| {
        let error = webcyclone_core::ErrorCode::CommandsUnknown.error("a test", "a card", "", "");
        desk.cards.command_failed(error);
        desk.settle(cx);
        assert_eq!(desk.messages(cx).len(), 1, "a card");
        bounds(desk, webcyclone_ui::MESSAGE_ID, cx)
    };
    let shown = card(&desk, cx);
    assert!(
        alone.right() > shown.left(),
        "the bar went under where the card is"
    );
    for id in [BAR_TEXT_ID, TRY_AGAIN_ID, COPY_TEXT_ID] {
        let element = bounds(&desk, id, cx);
        assert!(
            element.right() <= shown.left(),
            "{id}: {element:?} under the card {shown:?}"
        );
    }
    // The card goes by itself; nothing else happens, and the bar takes the whole width.
    wait(&desk, Duration::from_secs(9), cx);
    assert_eq!(desk.messages(cx), [""; 0], "the card went");
    assert_eq!(
        bounds(&desk, BAR_TEXT_ID, cx),
        alone,
        "the whole width again"
    );

    desk.open_file("b.ts", cx);
    assert!(desk.has_element(CONFLICT_BAR_ID, cx));
    let shown = card(&desk, cx);
    for id in [BAR_TEXT_ID, KEEP_CHANGES_ID, RELOAD_FROM_DISK_ID] {
        let element = bounds(&desk, id, cx);
        assert!(
            element.right() <= shown.left(),
            "{id}: {element:?} under the card {shown:?}"
        );
    }
}

/// ED-5, REL-2 (docs/decisions/0114): a file another program changed while a refused save waited for its next try is
/// a conflict, as with a save at once — the watcher has not told it yet, the next try looks at the disk before the
/// rename and does not write over it; the text of the person stays and is marked changed.
#[gpui_kit::test]
fn ed5_rel2_a_file_changed_while_a_refused_save_waits_is_not_written_over(cx: &mut TestAppContext) {
    let desk = desk::open(&[("a.ts", A), ("b.ts", B)], cx);
    desk.open_file("b.ts", cx);
    desk.type_after("a.ts", "let a", "1", cx);
    desk.open_file("a.ts", cx);
    // The rename onto the file, once.
    let _refusal = writes::refuse_times(&desk.path("a.ts"), EPERM, 1);
    desk.command(SAVE, cx);
    assert_eq!(writes::waiting().len(), 1, "waits for its next try");
    std::fs::write(desk.path("a.ts"), "let theirs;\n").unwrap();
    for _ in 0..writes::FIRST_PAUSE.as_secs() {
        wait(&desk, Duration::from_secs(1), cx);
    }
    assert_eq!(writes::waiting(), [], "tried");
    assert_eq!(desk.disk_text("a.ts"), "let theirs;\n", "not written over");
    let document = desk.document("a.ts", cx);
    assert!(cx.read(|cx| document.read(cx).has_conflict()), "a conflict");
    assert_eq!(
        desk.text("a.ts", cx),
        "let a1;\n",
        "the text of the person stays"
    );
    assert!(desk.is_modified("a.ts", cx));
    assert!(!writes::is_refused());
}
