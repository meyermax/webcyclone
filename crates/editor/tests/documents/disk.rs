//! What other programs do to the files of open documents (ED-5, PL-6).

use gpui_kit::{TestAppContext, component::input::Undo};
use webcyclone_core::api::{
    documents::{DocumentEvent, Documents as _},
    project::{ChangeKind, FileChange, ProjectEvent},
};
use webcyclone_editor::{
    CONFLICT_BAR_ID, DELETED_BAR_ID, KEEP_CHANGES, KEEP_CHANGES_ID, RELOAD_FROM_DISK,
    RELOAD_FROM_DISK_ID, SAVE,
};

use crate::desk::{self, Heard};

const TEXT: &str = "// первая\nlet a = 1;\nlet b = 2;\nlet c = 3;\n";

fn undo(desk: &desk::Desk, name: &str, cx: &mut TestAppContext) {
    desk.open_file(name, cx);
    desk.update(cx, |window, cx| {
        window.dispatch_action(Box::new(Undo), cx);
    });
    desk.settle(cx);
}

#[gpui_kit::test]
fn ed5_a_file_changed_on_the_disk_is_read_again_with_the_caret_and_undo(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let caret = desk.offset_after("main.ts", "let c", cx);
    desk.edit(
        "main.ts",
        |editor, _, cx| editor.set_selected_range(caret..caret, cx),
        cx,
    );
    let version = desk.documents.open_documents()[0].version;
    desk.take();

    let changed = "// first\nlet a = 1;\nlet b = 2;\nlet c = 3;\n";
    desk.write("main.ts", changed.as_bytes(), cx);
    assert_eq!(desk.text("main.ts", cx), changed);
    assert_eq!(desk.snapshot("main.ts"), changed);
    assert!(!desk.is_modified("main.ts", cx));
    let editor = desk.editor("main.ts", cx);
    let selected = cx.read(|cx| editor.read(cx).selected_range());
    let at = changed.find("let c").unwrap() + "let c".len();
    assert_eq!(selected, at..at, "the caret stays on its text");
    let heard = desk.take_documents();
    let [DocumentEvent::Changed(change)] = heard.as_slice() else {
        panic!("{heard:?}");
    };
    assert_eq!(change.previous_version, version);
    let edits = change.edits.as_ref().unwrap();
    assert_eq!(edits.len(), 1, "only the line that changed: {edits:?}");
    assert_eq!(edits[0].new_text, "// first\n");

    undo(&desk, "main.ts", cx);
    assert_eq!(
        desk.text("main.ts", cx),
        TEXT,
        "undo takes back the text of the disk"
    );
    assert!(desk.is_modified("main.ts", cx));
}

#[gpui_kit::test]
fn ed5_a_change_on_the_disk_while_the_text_has_changes_is_a_question_in_the_tab(
    cx: &mut TestAppContext,
) {
    let desk = desk::open(&[("a.ts", TEXT.as_bytes()), ("b.ts", TEXT.as_bytes())], cx);
    // Else leaving a tab saves it.
    desk.set_autosave(false, cx);
    for name in ["a.ts", "b.ts"] {
        desk.type_after(name, "let a", "_mine", cx);
    }
    assert!(!desk.has_element(CONFLICT_BAR_ID, cx));
    desk.write("a.ts", b"from the disk\n", cx);
    desk.write("b.ts", b"from the disk\n", cx);
    desk.open_file("a.ts", cx);
    assert!(
        desk.has_element(CONFLICT_BAR_ID, cx),
        "the bar is in the tab"
    );
    let mine = TEXT.replace("let a", "let a_mine");
    assert_eq!(desk.text("a.ts", cx), mine, "nothing is lost");

    // Keep mine: the bar goes, the text stays, saving writes it over the disk.
    desk.click(KEEP_CHANGES_ID, cx);
    assert!(!desk.has_element(CONFLICT_BAR_ID, cx));
    assert!(desk.is_modified("a.ts", cx));
    assert_eq!(desk.disk("a.ts"), b"from the disk\n");
    desk.command(SAVE, cx);
    assert_eq!(desk.disk("a.ts"), mine.as_bytes());

    // Take from the disk: one step of undo brings mine back.
    desk.open_file("b.ts", cx);
    assert!(desk.has_element(CONFLICT_BAR_ID, cx));
    desk.click(RELOAD_FROM_DISK_ID, cx);
    assert!(!desk.has_element(CONFLICT_BAR_ID, cx));
    assert_eq!(desk.text("b.ts", cx), "from the disk\n");
    assert!(!desk.is_modified("b.ts", cx));
    undo(&desk, "b.ts", cx);
    assert_eq!(desk.text("b.ts", cx), mine);

    // The commands do the same as the buttons; without a conflict keeping changes nothing.
    desk.write("b.ts", b"again\n", cx);
    desk.command(KEEP_CHANGES, cx);
    assert_eq!(desk.text("b.ts", cx), mine);
    desk.command(RELOAD_FROM_DISK, cx);
    assert_eq!(desk.text("b.ts", cx), "again\n");
    desk.command(KEEP_CHANGES, cx);
    assert_eq!(desk.text("b.ts", cx), "again\n");
}

#[gpui_kit::test]
fn ed5_what_the_application_writes_itself_is_not_a_change_from_outside(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes())], cx);
    desk.set_autosave(false, cx);
    desk.type_after("main.ts", "первая", "!", cx);
    desk.command(SAVE, cx);
    // The user types on before the watcher tells about the write.
    desk.type_after("main.ts", "!", "?", cx);
    desk.take();
    desk.saw(&[("main.ts", false), ("main.ts", true)], cx);
    assert!(
        !desk.has_element(CONFLICT_BAR_ID, cx),
        "no question about our own write"
    );
    assert_eq!(desk.text("main.ts", cx), TEXT.replace("первая", "первая!?"));
    assert_eq!(desk.take_documents(), [], "no reload either");
    // Another program writes the same bytes again: another file with the same content.
    let saved = desk.disk("main.ts");
    desk.write("main.ts", &saved, cx);
    assert!(
        !desk.has_element(CONFLICT_BAR_ID, cx),
        "the content is the same"
    );
    assert_eq!(desk.take_documents(), []);
    desk.command(SAVE, cx);
    desk.saw(&[("main.ts", false)], cx);
    assert!(!desk.is_modified("main.ts", cx));
    assert_eq!(
        desk.disk("main.ts"),
        TEXT.replace("первая", "первая!?").as_bytes()
    );
}

/// A file renamed by another program is closed and opened with the new name; plugins hear it.
#[gpui_kit::test]
fn pl6_a_renamed_file_is_closed_and_opened_with_its_new_name(cx: &mut TestAppContext) {
    let desk = desk::open(&[("src/old.ts", TEXT.as_bytes())], cx);
    desk.open_file("src/old.ts", cx);
    desk.type_after("src/old.ts", "первая", " правка", cx);
    let before = desk.documents.open_documents()[0].clone();
    desk.take();
    std::fs::rename(desk.path("src/old.ts"), desk.path("src/new.js")).unwrap();
    desk.saw(&[("src/old.ts", false), ("src/new.js", true)], cx);

    let heard = desk.take_documents();
    let [DocumentEvent::Closed(closed), DocumentEvent::Opened(opened)] = heard.as_slice() else {
        panic!("{heard:?}");
    };
    assert_eq!(closed, "src/old.ts");
    assert_eq!(opened.path, "src/new.js");
    assert_eq!(opened.language, "javascript");
    assert!(
        opened.version > before.version,
        "a version the path never had"
    );
    assert!(desk.tab("src/old.ts", cx).is_none());
    assert!(desk.tab("src/new.js", cx).is_some());
    // The editor highlights the language of the new name (ED-1).
    let editor = desk.editor("src/new.js", cx);
    let grammar = cx.read(|cx| editor.read(cx).language_name());
    assert_eq!(grammar, "javascript");
    assert!(desk.is_modified("src/new.js", cx), "the changes stay");
    assert_eq!(desk.documents.text("src/old.ts".into()), None);
    assert_eq!(
        desk.snapshot("src/new.js"),
        TEXT.replace("первая", "первая правка")
    );
    desk.command(SAVE, cx);
    assert!(!desk.path("src/old.ts").exists());
    assert_eq!(
        desk.disk("src/new.js"),
        TEXT.replace("первая", "первая правка").as_bytes()
    );
}

/// A rename that the watcher tells in two parts — the old name is gone in one go, the new one is there in
/// the next — is a rename all the same (ED-5, PL-6). The watcher tells what the system said in goes of 50 ms
/// after the first change, and a rename may fall on the edge of one (docs/plans/stage-2a/report-step-4-flaky-2.md):
/// the document must not stay deleted beside its file under the new name. With changes and without them.
#[gpui_kit::test]
fn ed5_pl6_a_rename_told_in_two_parts_is_a_rename(cx: &mut TestAppContext) {
    let desk = desk::open(
        &[
            ("src/old.ts", TEXT.as_bytes()),
            ("src/same.ts", TEXT.as_bytes()),
        ],
        cx,
    );
    desk.open_file("src/same.ts", cx);
    desk.open_file("src/old.ts", cx);
    desk.type_after("src/old.ts", "первая", " правка", cx);
    desk.take();
    std::fs::rename(desk.path("src/old.ts"), desk.path("src/new.js")).unwrap();
    std::fs::rename(desk.path("src/same.ts"), desk.path("src/moved.ts")).unwrap();
    desk.saw(&[("src/old.ts", false), ("src/same.ts", false)], cx);
    assert!(
        desk.has_element(DELETED_BAR_ID, cx),
        "for now the file is gone"
    );
    desk.take_documents();

    desk.saw(&[("src/new.js", true), ("src/moved.ts", true)], cx);
    let heard = desk.take_documents();
    // The two documents in no particular order, each closed before it opens.
    let mut names: Vec<String> = heard
        .iter()
        .map(|event| match event {
            DocumentEvent::Closed(name) => format!("closed {name}"),
            DocumentEvent::Opened(record) => format!("opened {}", record.path),
            other => format!("{other:?}"),
        })
        .collect();
    let at = |name: &str| names.iter().position(|seen| seen == name).unwrap();
    assert!(
        at("closed src/old.ts") < at("opened src/new.js"),
        "{names:?}"
    );
    assert!(
        at("closed src/same.ts") < at("opened src/moved.ts"),
        "{names:?}"
    );
    names.sort();
    assert_eq!(
        names,
        [
            "closed src/old.ts",
            "closed src/same.ts",
            "opened src/moved.ts",
            "opened src/new.js"
        ]
    );
    assert!(desk.tab("src/old.ts", cx).is_none());
    assert!(desk.tab("src/new.js", cx).is_some());
    assert!(!desk.has_element(DELETED_BAR_ID, cx), "the file is there");
    assert!(!desk.has_element(CONFLICT_BAR_ID, cx), "nothing to decide");
    assert!(desk.is_modified("src/new.js", cx), "the changes stay");
    assert!(
        !desk.is_modified("src/moved.ts", cx),
        "its text is the file"
    );
    assert_eq!(
        desk.snapshot("src/new.js"),
        TEXT.replace("первая", "первая правка")
    );
    desk.command(SAVE, cx);
    assert!(!desk.path("src/old.ts").exists());
    assert_eq!(
        desk.disk("src/new.js"),
        TEXT.replace("первая", "первая правка").as_bytes()
    );
}

/// The two goes of a rename the other way round: the new name first, then the old one gone (ED-5).
#[gpui_kit::test]
fn ed5_pl6_a_rename_told_new_name_first_is_a_rename(cx: &mut TestAppContext) {
    let desk = desk::open(&[("src/old.ts", TEXT.as_bytes())], cx);
    desk.open_file("src/old.ts", cx);
    desk.take();
    std::fs::rename(desk.path("src/old.ts"), desk.path("src/new.ts")).unwrap();
    desk.saw(&[("src/new.ts", true)], cx);
    assert!(desk.tab("src/old.ts", cx).is_some(), "nothing about it yet");
    desk.saw(&[("src/old.ts", false)], cx);
    assert!(desk.tab("src/old.ts", cx).is_none());
    assert!(desk.tab("src/new.ts", cx).is_some());
    assert!(!desk.has_element(DELETED_BAR_ID, cx));
    assert!(!desk.is_modified("src/new.ts", cx));
}

/// A deleted file leaves the document open, with changes that are not saved; saving writes it again.
#[gpui_kit::test]
fn pl6_a_deleted_file_leaves_the_document_with_unsaved_changes(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    desk.take();
    std::fs::remove_file(desk.path("main.ts")).unwrap();
    desk.saw(&[("main.ts", false)], cx);
    assert!(desk.has_element(DELETED_BAR_ID, cx));
    assert!(desk.is_modified("main.ts", cx));
    assert_eq!(desk.snapshot("main.ts"), TEXT);
    let heard = desk.take();
    assert_eq!(
        heard,
        [Heard::Project(ProjectEvent::FilesChanged(vec![
            FileChange {
                path: "main.ts".into(),
                kind: ChangeKind::Deleted
            }
        ]))],
        "the document stays open"
    );
    desk.command(SAVE, cx);
    assert_eq!(desk.disk("main.ts"), TEXT.as_bytes());
    assert!(!desk.has_element(DELETED_BAR_ID, cx));
    assert!(!desk.is_modified("main.ts", cx));
}

/// One file under two names is one document: a symbolic link, a hard link, another normalization.
#[cfg(unix)]
#[gpui_kit::test]
fn ed5_one_file_under_two_names_is_one_document(cx: &mut TestAppContext) {
    let desk = desk::open(&[("src/real.ts", TEXT.as_bytes())], cx);
    std::os::unix::fs::symlink(desk.path("src/real.ts"), desk.path("link.ts")).unwrap();
    std::fs::hard_link(desk.path("src/real.ts"), desk.path("hard.ts")).unwrap();
    std::fs::create_dir(desk.path("é")).unwrap();
    std::fs::write(desk.path("é/name.ts"), "nfc").unwrap();
    desk.open_file("src/real.ts", cx);
    for name in ["link.ts", "hard.ts"] {
        desk.open_file(name, cx);
        let open = desk.documents.open_documents();
        assert_eq!(open.len(), 1, "{name}: {open:?}");
        assert_eq!(open[0].path, "src/real.ts");
    }
    // NFC and NFD: one directory on a system that does not tell them apart.
    let nfd = "e\u{301}/name.ts";
    let nfc = "\u{e9}/name.ts";
    desk.open_file(nfc, cx);
    if std::fs::metadata(desk.path(nfd)).is_ok() {
        desk.open_file(nfd, cx);
    }
    assert_eq!(desk.documents.open_documents().len(), 2);
}

/// The edits of an answer of the disk are for the text the document had when it asked. When the text is
/// another one by the answer, though saved again (the user took the change back meanwhile), the disk is
/// asked again: the text becomes the one of the disk, not the old edits made to another text.
#[gpui_kit::test]
fn ed5_an_answer_of_the_disk_for_another_text_is_asked_again(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    use webcyclone_core::{ChangedFile, ProjectChanges};

    let desk = desk::open(&[("main.ts", b"a\nb\nc\n")], cx);
    desk.set_autosave(false, cx);
    desk.type_after("main.ts", "b", "X", cx);
    let at = desk.offset_after("main.ts", "bX", cx);
    // The other program writes; the documents ask, and the user takes the change back before the answer.
    let disk = "z\na\nbX\nc\n";
    std::fs::write(desk.path("main.ts"), disk).unwrap();
    let changes = ProjectChanges {
        files: vec![ChangedFile {
            path: "main.ts".into(),
            kind: ChangeKind::Changed,
            id: None,
        }],
        rescan: Vec::new(),
        everything: false,
    };
    let (tabs, editor) = (desk.tabs.clone(), desk.editor("main.ts", cx));
    desk.update(cx, |window, cx| {
        tabs.update(cx, |tabs, cx| tabs.disk_changed(&changes, window, cx));
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(at - 1..at, cx);
            editor.replace_text_in_range(None, "", window, cx);
        });
    });
    desk.settle(cx);
    assert_eq!(desk.text("main.ts", cx), disk);
    assert_eq!(desk.snapshot("main.ts"), disk);
    assert!(!desk.is_modified("main.ts", cx));
}
