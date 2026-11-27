//! Saving never writes over what the document has not seen (ED-5): a change of another program that the
//! watcher has not told yet, a file outside of the project, which nobody watches, a change made while the
//! document is saved, a file that is not a text any more. The document gets the question about the disk
//! instead, as when the watcher tells; the choice of the user — Keep Mine — writes over the disk.

use gpui_kit::TestAppContext;
use webcyclone_core::api::commands::Argument;
use webcyclone_editor::{
    CONFLICT_BAR_ID, DELETED_BAR_ID, KEEP_CHANGES_ID, OPEN_FILE, RELOAD_FROM_DISK, SAVE, SAVE_ALL,
};

use crate::desk::{self, Desk};

const A: &str = "let a;\n";
const B: &str = "let b;\n";
const OTHER: &str = "let other;\n";
const MINE: &str = "let a1;\n";
/// `let café = 1;` in Latin-1: not a text for the documents.
const LATIN_1: &[u8] = b"let caf\xe9 = 1;\n";

fn has_conflict(desk: &Desk, name: &str, cx: &TestAppContext) -> bool {
    let document = desk.document(name, cx);
    cx.read(|cx| document.read(cx).has_conflict())
}

/// `a.ts` has a change of the user, `b.ts` is open too; `a.ts` is in front.
fn with_changes(cx: &mut TestAppContext) -> Desk {
    let desk = desk::open(&[("a.ts", A.as_bytes()), ("b.ts", B.as_bytes())], cx);
    desk.open_file("b.ts", cx);
    desk.type_after("a.ts", "let a", "1", cx);
    desk
}

/// Another program writes the file, and the document is left before the watcher says so.
#[gpui_kit::test]
fn ed5_leaving_a_tab_does_not_write_over_a_change_the_watcher_has_not_told(
    cx: &mut TestAppContext,
) {
    let desk = with_changes(cx);
    std::fs::write(desk.path("a.ts"), OTHER).unwrap();
    desk.open_file("b.ts", cx);
    assert_eq!(
        desk.disk_text("a.ts"),
        OTHER,
        "the change of the other program stays"
    );
    assert!(has_conflict(&desk, "a.ts", cx), "the document knows of it");
    assert_eq!(desk.text("a.ts", cx), MINE, "the text of the user stays");
    assert!(desk.is_modified("a.ts", cx));

    // The watcher tells it later: the same question, nothing else happens.
    desk.saw(&[("a.ts", false)], cx);
    desk.open_file("a.ts", cx);
    assert!(desk.has_element(CONFLICT_BAR_ID, cx));
    assert_eq!(desk.text("a.ts", cx).as_str(), MINE);

    // Keep Mine: the next save writes over the disk.
    desk.click(KEEP_CHANGES_ID, cx);
    desk.open_file("b.ts", cx);
    assert_eq!(desk.disk_text("a.ts"), MINE);
    assert!(!desk.is_modified("a.ts", cx));
}

/// Save and Save All (Cmd+S) look at the disk as the autosave does.
#[gpui_kit::test]
fn ed5_save_and_save_all_do_not_write_over_a_change_the_watcher_has_not_told(
    cx: &mut TestAppContext,
) {
    for command in [SAVE, SAVE_ALL] {
        let desk = with_changes(cx);
        std::fs::write(desk.path("a.ts"), OTHER).unwrap();
        desk.command(command, cx);
        assert_eq!(desk.disk_text("a.ts"), OTHER, "{command}");
        assert!(has_conflict(&desk, "a.ts", cx), "{command}");
        assert!(desk.has_element(CONFLICT_BAR_ID, cx), "{command}");
        assert_eq!(
            desk.disk_text("b.ts"),
            B,
            "{command}: nothing else is written"
        );
    }
}

/// A file outside of the project is not watched: only the look before the write knows of the change.
#[gpui_kit::test]
fn ed5_a_file_outside_of_the_project_is_not_written_over(cx: &mut TestAppContext) {
    let desk = desk::open(&[("b.ts", B.as_bytes())], cx);
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().canonicalize().unwrap().join("outside.ts");
    std::fs::write(&file, A).unwrap();
    let name = file.to_string_lossy().into_owned();
    desk.open_file("b.ts", cx);
    let args = vec![Argument::new("path", name.as_str())];
    desk.run(OPEN_FILE, args, cx).unwrap();
    desk.type_after(&name, "let a", "1", cx);
    std::fs::write(&file, OTHER).unwrap();
    desk.settle(cx);
    desk.open_file("b.ts", cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), OTHER);
    assert!(has_conflict(&desk, &name, cx));
    assert_eq!(desk.text(&name, cx).as_str(), MINE);
}

/// The other program writes after the save began and before it reached the disk; the watcher tells it while
/// the document is saved.
#[gpui_kit::test]
fn ed5_a_change_made_while_the_document_is_saved_is_not_written_over(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    let tabs = desk.tabs.clone();
    desk.update(cx, |window, cx| {
        tabs.update(cx, |tabs, cx| tabs.save_all(window, cx));
    });
    std::fs::write(desk.path("a.ts"), OTHER).unwrap();
    desk.saw(&[("a.ts", false)], cx);
    assert_eq!(desk.disk_text("a.ts"), OTHER);
    assert!(has_conflict(&desk, "a.ts", cx));
    assert_eq!(desk.text("a.ts", cx).as_str(), MINE);
}

/// A file that cannot be read as a text any more is said in the tab, and saving does not write over it.
#[gpui_kit::test]
fn ed5_a_file_that_is_not_a_text_any_more_is_told_and_not_written_over(cx: &mut TestAppContext) {
    // The watcher tells it while the document has no changes.
    let desk = desk::open(&[("a.ts", A.as_bytes()), ("b.ts", B.as_bytes())], cx);
    desk.open_file("b.ts", cx);
    desk.open_file("a.ts", cx);
    desk.write("a.ts", LATIN_1, cx);
    let bar = desk.label(CONFLICT_BAR_ID, cx).expect("the tab says so");
    assert!(bar.contains("cannot be read as a text any more"), "{bar}");
    assert!(
        bar.contains("neither in UTF-8 nor in UTF-16"),
        "and why: {bar}"
    );
    assert!(has_conflict(&desk, "a.ts", cx));
    assert_eq!(desk.text("a.ts", cx), A, "the text stays");
    desk.type_after("a.ts", "let a", "1", cx);
    // Take from the Disk cannot read it: the user is told, and the question stays.
    desk.command(RELOAD_FROM_DISK, cx);
    assert!(has_conflict(&desk, "a.ts", cx), "still a question");
    let messages = desk.messages(cx);
    assert!(
        messages.iter().any(|message| message.contains("a.ts")),
        "{messages:?}"
    );
    desk.open_file("b.ts", cx);
    assert_eq!(
        desk.disk("a.ts"),
        LATIN_1,
        "not written over: {}",
        desk.disk_text("a.ts")
    );
    // The old bytes again: there is nothing to decide about.
    desk.write("a.ts", A.as_bytes(), cx);
    assert!(!has_conflict(&desk, "a.ts", cx));
    desk.open_file("a.ts", cx);
    desk.open_file("b.ts", cx);
    assert_eq!(desk.disk_text("a.ts"), MINE, "saved as any other");

    // Before the watcher tells it: the save finds it.
    let desk = with_changes(cx);
    std::fs::write(desk.path("a.ts"), LATIN_1).unwrap();
    desk.command(SAVE_ALL, cx);
    assert_eq!(desk.disk("a.ts"), LATIN_1, "{}", desk.disk_text("a.ts"));
    assert!(has_conflict(&desk, "a.ts", cx));

    // Keep Mine writes the text over it.
    desk.click(KEEP_CHANGES_ID, cx);
    desk.command(SAVE, cx);
    assert_eq!(desk.disk_text("a.ts"), MINE);
    assert!(!has_conflict(&desk, "a.ts", cx));
}

/// Another stamp with the same bytes is not a change: `touch`, or the same bytes written again.
#[gpui_kit::test]
fn ed5_a_file_written_again_with_the_same_bytes_is_saved_over(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    std::fs::write(desk.path("a.ts"), A).unwrap();
    desk.command(SAVE_ALL, cx);
    assert_eq!(desk.disk_text("a.ts"), MINE);
    assert!(!has_conflict(&desk, "a.ts", cx));
}

/// A file another program deleted is not written again by the autosave before the watcher tells it: the
/// document learns that the file is gone. Saving writes it, as for any deleted file.
#[gpui_kit::test]
fn ed5_a_file_deleted_before_the_watcher_tells_is_not_written_again_by_itself(
    cx: &mut TestAppContext,
) {
    let desk = with_changes(cx);
    std::fs::remove_file(desk.path("a.ts")).unwrap();
    desk.open_file("b.ts", cx);
    assert!(!desk.path("a.ts").exists(), "not written again");
    let document = desk.document("a.ts", cx);
    assert!(cx.read(|cx| document.read(cx).is_deleted()));
    desk.open_file("a.ts", cx);
    assert!(desk.has_element(DELETED_BAR_ID, cx));
    desk.command(SAVE, cx);
    assert_eq!(desk.disk_text("a.ts"), MINE);
}

/// With the bar of the disk in front, Save of that document is the answer: it writes over what the bar
/// names. Save All (Cmd+S) does not write a document with a conflict, and nothing writes over what came on
/// the disk after the bar.
#[gpui_kit::test]
fn ed5_save_writes_over_the_change_its_bar_names_and_save_all_does_not(cx: &mut TestAppContext) {
    let desk = with_changes(cx);
    desk.write("a.ts", OTHER.as_bytes(), cx);
    desk.command(SAVE_ALL, cx);
    assert_eq!(desk.disk_text("a.ts"), OTHER, "Save All");
    assert!(has_conflict(&desk, "a.ts", cx));
    // A third text comes before the save: that one is not written over either.
    std::fs::write(desk.path("a.ts"), "let third;\n").unwrap();
    desk.command(SAVE, cx);
    assert_eq!(
        desk.disk_text("a.ts"),
        "let third;\n",
        "not what the bar named"
    );
    assert!(has_conflict(&desk, "a.ts", cx));
    desk.command(SAVE, cx);
    assert_eq!(desk.disk_text("a.ts"), MINE, "the answer to the bar");
    assert!(!has_conflict(&desk, "a.ts", cx));
}
