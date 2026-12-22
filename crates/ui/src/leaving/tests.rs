//! The window never loses a document without a word (ED-5, stage R, docs/decisions/0161). `main` tests it in
//! `crates/app/tests/application/leaving.rs` and `documents.rs`.

use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use rune::{
    CloseResponse, Key, KeyEvent, Mods, QuitCleanupStatus, QuitReason, QuitResponse, Runtime,
};

use super::*;
use crate::testing::{TestProject, click, headless, open_file, settle, wait_until};

/// A window with `a.txt` changed and not saved.
fn changed(settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .file("a.txt", "old\n")
        .file("b.txt", "b\n")
        .settings(settings);
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    typed(&mut rt, "new ");
    (project, rt)
}

fn opened(project: &TestProject) -> Runtime<State> {
    fn opening(path: PathBuf) -> crate::Startup {
        crate::testing::startup_without_person(path)
    }
    let mut rt = headless(State::opening(project.startup(), Some(opening)), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    // A bell of its own: a window opened before in the same test does not ring this one.
    let rung = Arc::new(AtomicBool::new(false));
    RUNG.with(|current| current.replace(rung.clone()));
    let ring: rune::Waker = Arc::new(move || rung.store(true, Ordering::SeqCst));
    rt.update(move |s, _| s.bell.connect(ring));
    settle(&mut rt, 2);
    rt
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(character.into()),
            mods: Mods::NONE,
        });
    }
}

fn on_disk(project: &TestProject, name: &str) -> String {
    std::fs::read_to_string(project.root().join(name)).unwrap()
}

thread_local! {
    /// The core rang the window of the test since its last frame.
    static RUNG: RefCell<Arc<AtomicBool>> = RefCell::default();
}

/// Frames until `condition` holds, as a window on the screen gets them: only when the core rang or the window asked for
/// one now. What waits for a frame that nobody asked for waits here for ever, as it does on the screen (the first
/// version of [`poll`] did, and `settle` did not see it).
fn wait(
    rt: &mut Runtime<State>,
    what: &str,
    mut condition: impl FnMut(&mut Runtime<State>) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition(rt) {
        assert!(Instant::now() < deadline, "in vain: {what}");
        let now = rt.next_wake().is_some_and(|wake| wake < FRAME);
        if RUNG.with(|rung| rung.borrow().swap(false, Ordering::SeqCst)) || now {
            rt.frame(FRAME.as_secs_f64());
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

const FRAME: Duration = Duration::from_millis(17);

/// The window went: a runtime without a screen has no loop that ends for it; that the program does is seen in
/// `crates/app/tests/startup`.
fn quits(rt: &mut Runtime<State>) -> bool {
    rt.state.leaving.is_none()
}

const ASKS: &str = "[editor]\nautosave = false\n";

/// ED-5: quitting writes what was typed a moment ago, waits for the disk and quits by itself; the button of the window
/// does the same. Without changes nothing waits.
#[test]
fn ru5_ed5_quitting_and_closing_write_the_documents_first() {
    let (project, mut rt) = changed("");
    // No frame came between the last key and the request.
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    assert!(!rt.quitted(), "the disk comes first");
    settle(&mut rt, 1);
    wait(&mut rt, "the program quits", quits);
    assert_eq!(on_disk(&project, "a.txt"), "new old\n");

    let (project, mut rt) = changed("");
    rt.frame(0.);
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 1);
    wait(&mut rt, "the window closes", quits);
    assert_eq!(on_disk(&project, "a.txt"), "new old\n");

    // It waits as long as the disk writes.
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    rt.update(|s, _| s.editor.tabs[0].saving = true);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 10);
    assert!(rt.state.leaving.is_some(), "the disk writes");
    rt.update(|s, _| s.editor.tabs[0].saving = false);
    settle(&mut rt, 2);
    assert!(quits(&mut rt), "the disk is done");

    // The key of the last frame counts at the end of the session too.
    let (_project, mut rt) = changed("");
    rt.frame(0.);
    let answer = rt.request_quit(QuitReason::SessionEnd);
    assert_eq!(answer, QuitResponse::Defer);

    // Without changes nothing waits but the keys of the last frame; without the focus or a document not even they do,
    // and the end of the session, which an answer "later" calls off, waits for changes only.
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    assert_eq!(rt.request_quit(QuitReason::SessionEnd), QuitResponse::Quit);
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 1);
    assert!(rt.state.leaving.is_some());
    // The window asks for the frame it waits for: a ring of the core that comes by chance would hide that it does not.
    let next = rt.next_wake();
    assert!(next.is_some_and(|wake| wake < FRAME), "{next:?}");
    wait(&mut rt, "a frame later", quits);
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    rt.window_focus(false);
    settle(&mut rt, 1);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
    let mut rt = opened(&project);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
}

/// ED-5: without `editor.autosave` the tab asks: Cancel keeps the window and the text, Save writes and quits, Do Not
/// Save quits and leaves the file as it was. Each document is asked about.
#[test]
fn ru5_ed5_without_autosave_quitting_asks_about_each_document() {
    let (project, mut rt) = changed(ASKS);
    open_file(&mut rt, "b.txt");
    typed(&mut rt, "2");
    settle(&mut rt, 2);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 2);
    let asked = |rt: &Runtime<State>| {
        let front = rt.state.editor.front().map(|tab| tab.name.clone());
        front.filter(|_| rt.find("editor-discard").is_some())
    };
    assert_eq!(asked(&rt).as_deref(), Some("a.txt"));
    click(&mut rt, "editor-keep-open");
    settle(&mut rt, 5);
    assert_eq!(asked(&rt), None);
    assert!(!rt.quitted(), "the person keeps working");
    assert_eq!(rt.state.leaving, None);
    assert_eq!(rt.state.editor.tabs.len(), 2);

    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 2);
    click(&mut rt, "editor-save-and-close");
    wait(&mut rt, "the next question", |rt| {
        asked(rt).as_deref() == Some("b.txt")
    });
    assert_eq!(on_disk(&project, "a.txt"), "new old\n");
    assert!(!rt.quitted());
    click(&mut rt, "editor-discard");
    wait(&mut rt, "the program quits", quits);
    assert_eq!(on_disk(&project, "b.txt"), "b\n");
}

/// ED-5, REL-1: a document the disk refuses is asked about; Save that fails again keeps the window.
#[cfg(unix)]
#[test]
fn ru5_ed5_a_document_that_cannot_be_written_keeps_the_window() {
    let (project, mut rt) = changed("");
    settle(&mut rt, 2);
    let permit = |mode: u32| {
        use std::os::unix::fs::PermissionsExt as _;
        let permissions = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(project.root(), permissions).unwrap();
    };
    permit(0o555);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 1);
    wait(&mut rt, "the question", |rt| {
        rt.find("editor-discard").is_some()
    });
    click(&mut rt, "editor-save-and-close");
    wait(&mut rt, "the window stays", |rt| rt.state.leaving.is_none());
    settle(&mut rt, 5);
    assert!(!rt.quitted());
    assert_eq!(rt.state.editor.tabs.len(), 1, "the text is there");
    assert_eq!(on_disk(&project, "a.txt"), "old\n");
    // The directory is let write again: Save works, and does not close the tab the person kept.
    permit(0o755);
    rt.update(|s, _| {
        let front = s.editor.front().unwrap().id;
        crate::editor::save(&mut s.editor, front, None);
    });
    wait(&mut rt, "the document is saved", |_| {
        on_disk(&project, "a.txt") == "new old\n"
    });
    settle(&mut rt, 5);
    assert_eq!(rt.state.editor.tabs.len(), 1);
}

/// RU-2, ED-5: another directory — the system opens it with the program, or the person chooses it — takes the place of
/// the project once its documents are saved; the directory of the project that is open changes nothing; a file is no
/// project.
#[test]
fn ru2_ed5_another_project_opens_when_the_documents_are_saved() {
    let (project, mut rt) = changed("");
    let other = TestProject::new();
    let root = project.root().to_owned();
    let system_opens = |rt: &mut Runtime<State>, path: &std::path::Path| {
        let paths = [path.to_owned()];
        rt.update(move |s, _| opened_by_the_system(s, &paths));
        settle(rt, 1);
    };
    system_opens(&mut rt, &root);
    system_opens(&mut rt, &root.join("b.txt"));
    assert_eq!(rt.state.leaving, None);
    assert_eq!(rt.state.editor.tabs.len(), 1);
    typed(&mut rt, "er");
    system_opens(&mut rt, other.root());
    wait(&mut rt, "the other project", |rt| {
        rt.state.project.as_ref().unwrap().root == other.root()
    });
    assert_eq!(on_disk(&project, "a.txt"), "new erold\n");
    assert!(rt.state.editor.tabs.is_empty());
}

/// ED-5: leaving the window saves the documents when the person wants them saved by themselves, and only then.
#[test]
fn ru5_ed5_the_window_saves_the_documents_when_it_loses_the_focus() {
    let (project, mut rt) = changed("");
    rt.window_focus(true);
    settle(&mut rt, 2);
    let tab = rt.state.editor.front().unwrap();
    assert!(tab.is_modified() && !tab.saving, "the window has the focus");
    rt.window_focus(false);
    wait(&mut rt, "the document is saved", |rt| {
        !rt.state.editor.front().unwrap().is_modified()
    });
    assert_eq!(on_disk(&project, "a.txt"), "new old\n");

    let (project, mut rt) = changed(ASKS);
    rt.window_focus(true);
    settle(&mut rt, 2);
    rt.window_focus(false);
    settle(&mut rt, 10);
    let tab = rt.state.editor.front().unwrap();
    assert!(tab.is_modified() && !tab.saving);
    assert_eq!(on_disk(&project, "a.txt"), "old\n");
}

/// UI-1: Cmd+W without a tab to close is taken: the system would close the window, and the program with it.
#[cfg(target_os = "macos")]
#[test]
fn ru6_ui1_the_key_of_close_tab_never_closes_the_window() {
    let project = TestProject::new();
    let rt = opened(&project);
    let event = KeyEvent {
        key: Key::Command('w'),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::NONE
        },
    };
    let mut rt = rt;
    let taken = std::rc::Rc::new(std::cell::Cell::new(false));
    let told = taken.clone();
    rt.update(move |s, tx| told.set(crate::window::on_key(s, &event, tx)));
    assert!(taken.get());
}

/// REL-1, PL-13: the process lives until the end of the project is over — its programs, the data of its plugins —, and
/// not longer than [`END`]. Without a project nothing waits.
#[test]
fn ru7_rel1_the_program_waits_for_the_end_of_its_project() {
    let quit = |ending: Option<webcyclone_core::api::BoxFuture<'static, ()>>| {
        let mut rt = headless(State::without_project(None), false);
        rt.update(move |s, _| s.ending = ending);
        assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
        rt
    };
    let (over, ended) = async_channel::bounded::<()>(1);
    let mut rt = quit(Some(Box::pin(async move {
        let _ = ended.recv().await;
    })));
    // Half a second: the end of a shell deaf to signals took more than 200 ms on a busy Mac.
    settle(&mut rt, 30);
    assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::Waiting);
    drop(over);
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.quit_cleanup_status() == QuitCleanupStatus::Waiting {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
        rt.frame(0.);
    }
    assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::Completed);
    let mut rt = quit(Some(Box::pin(std::future::pending())));
    let whole = (END.as_secs_f64() * 60.) as usize;
    settle(&mut rt, whole - 2);
    assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::Waiting);
    settle(&mut rt, 4);
    assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::TimedOut);

    let mut rt = quit(None);
    settle(&mut rt, 1);
    assert_eq!(rt.quit_cleanup_status(), QuitCleanupStatus::Completed);
}
