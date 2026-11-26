//! The layer of documents in the whole application (ED-5): quitting, the one watcher of the project.

use std::time::Duration;

use gpui_kit::TestAppContext;

use crate::support::{FILE, HAS_TREE, Profile, TREE};

#[gpui_kit::test]
fn ed5_save_writes_the_text_of_the_document(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_file(FILE);
    running.type_text("// mine\n");
    let documents = running.documents();
    assert!(documents[0].2, "{documents:?}");
    running.app.runner.run("editor.save", &running.context());
    running.settle();
    let on_disk = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(on_disk, "// mine\nlet a;\n");
}

/// Quitting does not lose what was typed when the documents save themselves.
#[gpui_kit::test]
fn ed5_quitting_saves_the_documents_first(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_file(FILE);
    running.type_text("// mine\n");
    let on_disk = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(on_disk, "let a;\n", "nothing saved it yet");
    running.app.runner.run("app.quit", &running.context());
    running.settle();
    assert_eq!(running.quits.get(), 1);
    let at_quit = running.file_at_quit.borrow().clone();
    assert_eq!(
        at_quit.as_deref(),
        Some("// mine\nlet a;\n"),
        "written before the application quits"
    );
}

/// The watcher of the application tells the tree and the documents what another program did.
#[gpui_kit::test]
fn ed5_the_one_watcher_tells_the_tree_and_the_documents(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_file(FILE);
    let new = profile.project().join("new.ts");
    std::fs::write(&new, "let n;\n").unwrap();
    running.app.watcher.saw(&new, true);
    running.write(FILE, "let changed;\n");
    let documents = running.documents();
    assert_eq!(
        documents[0].1, "let changed;\n",
        "read again: {documents:?}"
    );
    assert!(!documents[0].2);
    if HAS_TREE {
        let rows = running.rows(TREE).expect("the tree is shown");
        assert!(rows.iter().any(|row| row == "new.ts"), "{rows:?}");
    }
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(Duration::from_millis(100));
}
