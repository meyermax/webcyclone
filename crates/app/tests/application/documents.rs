//! The layer of documents in the whole application (ED-5): quitting, the one watcher of the project.

use gpui_kit::{TestAppContext, VisualTestContext, test::TestWindowExt as _};
use webcyclone_editor::{
    KEEP_WORKING_ID, QUIT_QUESTION_ID, QUIT_WITHOUT_SAVING_ID, SAVE_AND_QUIT_ID,
};

use crate::support::{FILE, HAS_TREE, OTHER_FILE, Profile, Running, TREE};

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
}

// Quitting with documents that the autosave does not write (decision 0031).

impl Running {
    fn quit(&self) {
        self.app.runner.run("app.quit", &self.context());
        self.settle();
    }

    fn click(&self, id: &'static str) {
        self.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn on_disk(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.project().join(path)).ok()
    }

    /// Whether the window is still there.
    fn has_window(&self) -> bool {
        let mut cx = self.cx.borrow_mut();
        gpui_kit::AppContext::update_window(&mut *cx, self.app.window, |_, _, _| ()).is_ok()
    }
}

/// Why a document is asked about: the documents save nothing themselves, the file changed on the disk
/// meanwhile, the file is gone.
#[derive(Clone, Copy, Debug)]
enum Reason {
    NoAutosave,
    Conflict,
    Deleted,
}

/// `src/main.ts` has a change the autosave does not write, `src/other.ts` one it writes when it is on.
fn with_changes(reason: Reason, cx: &TestAppContext) -> Running {
    let profile = Profile::new();
    if let Reason::NoAutosave = reason {
        std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    }
    let running = profile.start(cx);
    running.open_file(OTHER_FILE);
    running.type_text("// other\n");
    running.open_file(FILE);
    running.type_text("// mine\n");
    match reason {
        Reason::NoAutosave => {}
        Reason::Conflict => running.write(FILE, "let b;\n"),
        Reason::Deleted => {
            let file = running.project().join(FILE);
            std::fs::remove_file(&file).unwrap();
            running.app.watcher.saw(&file, false);
            running.settle();
        }
    }
    running
}

#[gpui_kit::test]
fn ed5_quitting_asks_about_the_documents_the_autosave_does_not_write(cx: &mut TestAppContext) {
    for (reason, listed) in [
        (Reason::NoAutosave, "src/main.ts\nsrc/other.ts"),
        (
            Reason::Conflict,
            "src/main.ts (the file changed on the disk)",
        ),
        (
            Reason::Deleted,
            "src/main.ts (the file is not on the disk any more)",
        ),
    ] {
        let running = with_changes(reason, cx);
        running.quit();
        assert_eq!(
            running.quit_question().as_deref(),
            Some(listed),
            "{reason:?}"
        );
        assert_eq!(
            running.quits.get(),
            0,
            "{reason:?}: it waits for the answer"
        );
        // A second quit while the question is open: the same question.
        running.quit();
        let questions = running.update(|window, _| window.find_all(QUIT_QUESTION_ID).len());
        assert_eq!(questions, 1, "{reason:?}");
    }
}

#[gpui_kit::test]
fn ed5_cancel_keeps_the_application_and_the_changes(cx: &mut TestAppContext) {
    for reason in [Reason::NoAutosave, Reason::Conflict, Reason::Deleted] {
        let running = with_changes(reason, cx);
        let before = running.documents();
        running.quit();
        running.click(KEEP_WORKING_ID);
        assert_eq!(running.quit_question(), None, "{reason:?}");
        assert_eq!(running.quits.get(), 0, "{reason:?}");
        assert!(running.has_window(), "{reason:?}");
        assert_eq!(
            running.documents(),
            before,
            "{reason:?}: nothing is written"
        );
        // Asked again, the question is there again.
        running.quit();
        assert!(running.quit_question().is_some(), "{reason:?}");
    }
}

/// "Do Not Save": what the documents save themselves is written, the rest is not, and the application
/// quits.
#[gpui_kit::test]
fn ed5_do_not_save_quits_without_the_documents_asked_about(cx: &mut TestAppContext) {
    for (reason, main_on_disk, other_on_disk) in [
        (Reason::NoAutosave, Some("let a;\n"), "let o;\n"),
        (Reason::Conflict, Some("let b;\n"), "// other\nlet o;\n"),
        (Reason::Deleted, None, "// other\nlet o;\n"),
    ] {
        let running = with_changes(reason, cx);
        running.quit();
        running.click(QUIT_WITHOUT_SAVING_ID);
        assert_eq!(running.quits.get(), 1, "{reason:?}");
        assert_eq!(running.on_disk(FILE).as_deref(), main_on_disk, "{reason:?}");
        assert_eq!(
            running.on_disk(OTHER_FILE).as_deref(),
            Some(other_on_disk),
            "{reason:?}"
        );
    }
}

/// "Save All": every document is written, over the disk and where the file was, before the application
/// quits.
#[gpui_kit::test]
fn ed5_save_all_writes_everything_and_quits(cx: &mut TestAppContext) {
    for reason in [Reason::NoAutosave, Reason::Conflict, Reason::Deleted] {
        let running = with_changes(reason, cx);
        let typed = match reason {
            Reason::Conflict => "// mine\nlet a;\n",
            Reason::NoAutosave | Reason::Deleted => "// mine\nlet a;\n",
        };
        running.quit();
        running.click(SAVE_AND_QUIT_ID);
        assert_eq!(running.quits.get(), 1, "{reason:?}");
        let at_quit = running.file_at_quit.borrow().clone();
        assert_eq!(
            at_quit.as_deref(),
            Some(typed),
            "{reason:?}: written before quitting"
        );
        assert_eq!(
            running.on_disk(OTHER_FILE).as_deref(),
            Some("// other\nlet o;\n")
        );
        assert!(
            running.documents().iter().all(|document| !document.2),
            "{reason:?}"
        );
    }
}

/// A write that fails keeps the application and asks, as without autosave, with why (ED-5): the user is told,
/// nothing is lost, "Save All" writes when the disk lets it.
#[gpui_kit::test]
fn ed5_quitting_stays_when_a_document_cannot_be_written(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    for answer in [None, Some(SAVE_AND_QUIT_ID)] {
        let running = match answer {
            // The autosave writes the document in front when the application quits, without a question.
            None => {
                let running = Profile::new().start(cx);
                running.open_file(FILE);
                running.type_text("// mine\n");
                running
            }
            Some(_) => with_changes(Reason::NoAutosave, cx),
        };
        let directory = running.project().join("src");
        let permissions = |mode| std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&directory, permissions(0o555)).unwrap();
        running.quit();
        if let Some(answer) = answer {
            running.click(answer);
        }
        let listed = running.quit_question();
        std::fs::set_permissions(&directory, permissions(0o755)).unwrap();
        let listed = listed.unwrap_or_else(|| panic!("{answer:?}: the question"));
        assert!(
            listed.starts_with("src/main.ts (the file cannot be written: "),
            "{answer:?}: {listed}"
        );
        assert_eq!(running.quits.get(), 0, "{answer:?}: the application stays");
        let messages = running.messages();
        assert!(
            messages.iter().any(|message| message.contains("src/")),
            "{answer:?}: {messages:?}"
        );
        assert!(running.has_window());
        assert!(
            running.documents().iter().any(|document| document.2),
            "nothing is lost"
        );
        // The disk lets it now.
        running.click(SAVE_AND_QUIT_ID);
        assert_eq!(running.quits.get(), 1, "{answer:?}");
        let at_quit = running.file_at_quit.borrow().clone();
        assert_eq!(at_quit.as_deref(), Some("// mine\nlet a;\n"), "{answer:?}");
    }
}

/// The close button of the window goes the way of the command Close Project (docs/decisions/0016, 0040):
/// the same question, and after the last project the window without a project stays (UI-8).
#[gpui_kit::test]
fn ed5_the_close_button_of_the_window_asks_the_same(cx: &mut TestAppContext) {
    let running = with_changes(Reason::NoAutosave, cx);
    let close = |running: &Running| {
        let cx = running.cx.borrow();
        let mut window = VisualTestContext::from_window(running.app.window, &cx);
        let closed = window.simulate_close();
        drop(window);
        cx.run_until_parked();
        closed
    };
    assert!(!close(&running), "the window waits for the answer");
    running.settle();
    assert_eq!(
        running.quit_question().as_deref(),
        Some("src/main.ts\nsrc/other.ts")
    );
    assert_eq!(
        running.quit_title().as_deref(),
        Some("Save the changes before closing the project?")
    );
    running.click(KEEP_WORKING_ID);
    assert!(running.has_window());
    assert_eq!(running.quits.get(), 0);
    assert!(!close(&running));
    running.settle();
    running.click(SAVE_AND_QUIT_ID);
    running.cx.borrow().run_until_parked();
    assert!(!running.has_window(), "the project is closed");
    assert!(
        running.welcome_is_open(),
        "the window without a project stays"
    );
    assert_eq!(running.quits.get(), 0);
    assert_eq!(running.on_disk(FILE).as_deref(), Some("// mine\nlet a;\n"));

    // Without changes the button closes the project at once, as the command does.
    let running = Profile::new().start(cx);
    assert!(!close(&running));
    running.cx.borrow().run_until_parked();
    assert!(!running.has_window());
    assert!(running.welcome_is_open());
    assert_eq!(running.quits.get(), 0);
}
