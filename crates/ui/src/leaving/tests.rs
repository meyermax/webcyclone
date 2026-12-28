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
use crate::testing::{TestProject, click, headless, open_file, settle, until_open};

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
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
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
}

// The parts of this rule are tests of their own: the windows of all of them did not fit the stack of one.

/// ED-5: the window waits as long as the disk writes.
#[test]
fn ru5_ed5_quitting_waits_as_long_as_the_disk_writes() {
    let project = unchanged();
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    rt.update(|s, _| s.editor.tabs[0].saving = true);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 10);
    assert!(rt.state.leaving.is_some(), "the disk writes");
    rt.update(|s, _| s.editor.tabs[0].saving = false);
    settle(&mut rt, 2);
    assert!(quits(&mut rt), "the disk is done");
}

/// ED-5: the key of the last frame counts at the end of the session too.
#[test]
fn ru5_ed5_the_end_of_the_session_waits_for_the_last_key() {
    let (_project, mut rt) = changed("");
    rt.frame(0.);
    let answer = rt.request_quit(QuitReason::SessionEnd);
    assert_eq!(answer, QuitResponse::Defer);
}

/// A project whose file nobody changed.
fn unchanged() -> TestProject {
    TestProject::new().file("a.txt", "old\n")
}

/// ED-5: without changes nothing waits but the keys of the last frame; the end of the session, which an answer "later"
/// calls off, waits for changes only.
#[test]
fn ru5_ed5_without_changes_only_the_last_frame_is_waited_for() {
    let project = unchanged();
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
}

/// ED-5: without the focus or a document there are no keys to wait for.
#[test]
fn ru5_ed5_without_the_focus_or_a_document_nothing_waits() {
    let project = unchanged();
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
    assert!(rt.state.leaving.is_none());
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

/// A plugin with something to lose, and one whose task changes the files until `over` is closed.
fn busy() -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .file("a.txt", "a\n")
        .with_plugins(with_a_writer, |_, _| Default::default());
    let rt = opened(&project);
    (project, rt)
}

pub(crate) fn with_a_writer(
    registry: &webcyclone_core::Registry,
    _host: &webcyclone_core::api::Host,
) -> Vec<webcyclone_core::api::errors::ApiError> {
    use webcyclone_core::{
        TrustLevel,
        api::manifest::StringResource,
        testing::{background_task, handlers, plugin, process},
    };
    let contributions = vec![
        background_task("writer.work", false).into(),
        process("writer.program").into(),
    ];
    let mut writer = plugin("writer", contributions);
    writer.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Writer\"\nwriting = \"Writing the files…\"\nrunning = \"%{program} runs\""
            .into(),
    }];
    writer.handlers = handlers(|_| std::future::pending());
    let failed = registry.register(writer, TrustLevel::BuiltIn).err();
    failed.into_iter().collect()
}

/// The plugin `writer` has something to lose, or nothing any more.
pub(crate) fn mark(s: &State, program: Option<&str>) {
    use webcyclone_core::api::{leaving::Leaving as _, texts::Message};
    let project = s.project.as_ref().expect("the project");
    let doing = program.map(|program| Message::new("running").with("program", program));
    project.own.leaving.of("writer").mark(doing).unwrap();
}

/// The task of `writer` runs and says that it changes the files, or that it does not any more.
fn writes(rt: &mut Runtime<State>, does: bool) {
    use webcyclone_core::api::{background::Background as _, texts::Message};
    rt.update(move |s, _| {
        let background = &s.project.as_ref().expect("the project").services.background;
        if does {
            background.start("writer.work".into()).unwrap();
        }
        let doing = does.then(|| Message::new("writing"));
        background
            .finish_before_leaving("writer.work".into(), doing)
            .unwrap();
    });
}

fn says(rt: &Runtime<State>, key: &str) -> String {
    crate::testing::element_text(rt, key).unwrap_or_default()
}

fn asks_about_marks(rt: &Runtime<State>) -> bool {
    rt.find(questions::MARKS_ID).is_some()
}

fn waits_for_the_files(rt: &Runtime<State>) -> bool {
    rt.find(questions::FINISHING_ID).is_some()
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    settle(rt, 2);
}

/// ED-5, UI-8 (docs/decisions/0073): what a plugin would lose is asked about before the window closes and before the
/// program quits. Return, Escape and the first button keep the window, also when the focus is on the other button; the
/// next request asks again. That button leaves.
#[test]
fn rs3_ed5_ui8_what_a_plugin_would_lose_is_asked_about() {
    let (_project, mut rt) = busy();
    rt.update(|s, _| mark(s, Some("vim")));
    type Stays<'a> = &'a dyn Fn(&mut Runtime<State>);
    let answers: [Stays; 4] = [
        &|rt| press(rt, Key::Enter),
        &|rt| press(rt, Key::Escape),
        &|rt| click(rt, questions::KEEP_WORKING_ID),
        &|rt| {
            press(rt, Key::Tab);
            press(rt, Key::Tab);
            press(rt, Key::Enter);
        },
    ];
    for (at, stay) in answers.iter().enumerate() {
        assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
        settle(&mut rt, 3);
        assert!(asks_about_marks(&rt), "answer {at}");
        let title = says(&rt, questions::MARKS_ID);
        assert!(
            title.contains("Quit while something is running?"),
            "{title}"
        );
        let list = says(&rt, questions::MARKS_LIST_ID);
        assert!(list.contains("Writer: vim runs"), "{list}");
        stay(&mut rt);
        settle(&mut rt, 3);
        assert!(!asks_about_marks(&rt), "answer {at}");
        assert!(rt.state.leaving.is_none() && !rt.state.projects.let_go);
    }

    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    let title = says(&rt, questions::MARKS_ID);
    assert!(title.contains("Close the project while"), "{title}");
    // The same request again changes nothing; quitting is another question.
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 1);
    assert!(asks_about_marks(&rt));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    let title = says(&rt, questions::MARKS_ID);
    assert!(title.contains("Quit while"), "{title}");
    click(&mut rt, questions::LEAVE_ANYWAY_ID);
    wait(&mut rt, "the program quits", quits);
    assert!(rt.state.projects.let_go);
}

/// UI-128: the person may be asked each time: Escape and Cancel keep the program, Quit ends it; a window that closes and the end
/// of the session ask nothing. What runs asks in its own words, and nothing when the person wants no question about it.
#[test]
fn u59_ui128_the_person_is_asked_before_the_program_quits() {
    let project = TestProject::new()
        .settings("[app]\nconfirm-quit = true\n")
        .with_plugins(with_a_writer, |_, _| Default::default());
    let mut rt = opened(&project);
    let asks = |rt: &Runtime<State>| rt.find(questions::CONFIRM_ID).is_some();
    for by_the_button in [false, true] {
        assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
        settle(&mut rt, 3);
        assert!(asks(&rt));
        match by_the_button {
            true => click(&mut rt, questions::KEEP_WORKING_ID),
            false => press(&mut rt, Key::Escape),
        }
        settle(&mut rt, 3);
        assert!(!asks(&rt) && !rt.state.projects.let_go);
    }
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    click(&mut rt, questions::QUIT_ID);
    wait(&mut rt, "the program quits", quits);
    assert!(rt.state.projects.let_go);
    let mut rt = opened(&project);
    let answer = rt.request_quit(QuitReason::SessionEnd);
    assert_eq!(answer, QuitResponse::Quit);

    let mut rt = opened(&project);
    rt.update(|s, _| mark(s, Some("vim")));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    assert!(asks_about_marks(&rt) && !asks(&rt));

    let project = TestProject::new()
        .settings("[app]\nstop-programs-at-close = true\n")
        .with_plugins(with_a_writer, |_, _| Default::default());
    let mut rt = opened(&project);
    rt.update(|s, _| mark(s, Some("vim")));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
}

/// UI-128: the question is about the end of the program: a window that closes asks nothing.
#[test]
fn u59_ui128_a_window_closes_without_the_question_about_the_program() {
    let project = TestProject::new().settings("[app]\nconfirm-quit = true\n");
    let mut rt = opened(&project);
    assert_eq!(rt.request_close(), CloseResponse::Close);
    assert!(rt.state.leaving.is_none());
}

/// UI-128: who wants no question about what runs gets none after the documents either.
#[test]
fn u59_ui128_what_runs_is_not_asked_about_after_the_documents() {
    let project = TestProject::new()
        .file("a.txt", "old\n")
        .settings("[app]\nstop-programs-at-close = true\n")
        .with_plugins(with_a_writer, |_, _| Default::default());
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    typed(&mut rt, "new ");
    rt.update(|s, _| mark(s, Some("vim")));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    wait(&mut rt, "the program quits", |rt| {
        assert!(!asks_about_marks(rt));
        quits(rt)
    });
    assert_eq!(on_disk(&project, "a.txt"), "new old\n");
}

/// ED-5: the documents come first, what the plugins would lose after them; nothing is asked about when the mark is
/// taken back, and the end of the session asks about nothing.
#[test]
fn rs3_ed5_the_plugins_are_asked_about_after_the_documents() {
    let project = TestProject::new()
        .file("a.txt", "old\n")
        .settings(ASKS)
        .with_plugins(with_a_writer, |_, _| Default::default());
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    typed(&mut rt, "new ");
    rt.update(|s, _| mark(s, Some("vim")));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    assert!(rt.find("editor-discard").is_some() && !asks_about_marks(&rt));
    click(&mut rt, "editor-save-and-close");
    wait(&mut rt, "the plugins", |rt| asks_about_marks(rt));
    assert_eq!(on_disk(&project, "a.txt"), "new old\n");
    click(&mut rt, questions::KEEP_WORKING_ID);
    settle(&mut rt, 3);
    assert_eq!(rt.state.editor.tabs.len(), 1);

    let answer = rt.request_quit(QuitReason::SessionEnd);
    assert_eq!(answer, QuitResponse::Quit, "nothing is unsaved");
    // The end of the session waits for the documents only, and asks nothing after them.
    let mut rt = opened(&project);
    open_file(&mut rt, "a.txt");
    typed(&mut rt, "more ");
    rt.update(|s, _| mark(s, Some("vim")));
    rt.frame(0.);
    let answer = rt.request_quit(QuitReason::SessionEnd);
    assert_eq!(answer, QuitResponse::Defer);
    settle(&mut rt, 3);
    click(&mut rt, "editor-save-and-close");
    wait(&mut rt, "the program quits", |rt| {
        assert!(!asks_about_marks(rt));
        quits(rt)
    });

    let (_project, mut rt) = busy();
    rt.update(|s, _| mark(s, Some("vim")));
    rt.update(|s, _| mark(s, None));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
}

/// REL-1, UI-8 (docs/decisions/0062, 0064): what changes the files of the project is waited for before the window closes
/// and the program quits, with the words of the plugin; then it closes by itself. Escape keeps the project, "Close Now"
/// does not wait, and neither does the window after [`questions::LIMIT`].
#[test]
fn rs3_rel1_ui8_what_changes_the_files_is_waited_for() {
    let (_project, mut rt) = busy();
    writes(&mut rt, true);
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    let title = says(&rt, questions::FINISHING_ID);
    assert!(title.contains("before the project closes"), "{title}");
    let list = says(&rt, questions::FINISHING_LIST_ID);
    assert!(list.contains("Writing the files…"), "{list}");
    assert!(list.contains("30 s at most"), "{list}");
    settle(&mut rt, 600);
    assert!(rt.state.leaving.is_some(), "ten seconds later it waits");
    // Return of somebody who typed on is no answer.
    press(&mut rt, Key::Enter);
    assert!(waits_for_the_files(&rt));
    press(&mut rt, Key::Escape);
    assert!(rt.state.leaving.is_none() && !waits_for_the_files(&rt));

    // It ends: the window goes without a frame that somebody asked for.
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    assert!(waits_for_the_files(&rt));
    writes(&mut rt, false);
    wait(&mut rt, "the window closes", quits);

    let (_project, mut rt) = busy();
    writes(&mut rt, true);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    let title = says(&rt, questions::FINISHING_ID);
    assert!(title.contains("before the application quits"), "{title}");
    click(&mut rt, questions::NOW_ID);
    settle(&mut rt, 1);
    assert!(quits(&mut rt) && rt.state.projects.let_go);

    let (_project, mut rt) = busy();
    writes(&mut rt, true);
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    let whole = (questions::LIMIT * 60.) as usize;
    settle(&mut rt, whole - 10);
    assert!(rt.state.leaving.is_some());
    let next = rt.next_wake().map(|wake| wake.as_secs_f64());
    assert!(next.is_some_and(|wake| wake < 0.3), "it wakes: {next:?}");
    settle(&mut rt, 20);
    assert!(quits(&mut rt), "no longer than the limit");

    // The end of the session waits for no plugin.
    let (_project, mut rt) = busy();
    writes(&mut rt, true);
    assert_eq!(rt.request_quit(QuitReason::SessionEnd), QuitResponse::Quit);
}

/// REL-1: a program that changes the files is waited for as a task is; the same words about both are there once.
#[cfg(unix)]
#[test]
fn rs3_rel1_a_program_that_changes_the_files_is_waited_for() {
    use webcyclone_core::api::{
        processes::{ProcessCommand, Processes as _},
        texts::Message,
    };
    let (_project, mut rt) = busy();
    let command = ProcessCommand {
        program: "/bin/sleep".into(),
        arguments: vec!["60".into()],
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    };
    let processes = rt.state.project.as_ref().unwrap().processes.clone();
    let starting = processes.start("writer.program".into(), command);
    let id = futures_lite::future::block_on(starting).unwrap();
    processes
        .finish_before_leaving(id, Message::new("writing"))
        .unwrap();
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    let list = says(&rt, questions::FINISHING_LIST_ID);
    assert_eq!(list.matches("Writing the files…").count(), 1, "{list}");
    press(&mut rt, Key::Escape);
    assert!(rt.state.leaving.is_none());

    writes(&mut rt, true);
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    let list = says(&rt, questions::FINISHING_LIST_ID);
    assert_eq!(list.matches("Writing the files…").count(), 1, "{list}");
    writes(&mut rt, false);
    settle(&mut rt, 10);
    assert!(waits_for_the_files(&rt), "the program runs on");
    processes.kill(id).unwrap();
    wait(&mut rt, "the window closes", quits);
}

/// ED-5, REL-1: something to lose and something that changes the files: the question first, then the wait.
#[test]
fn rs3_ed5_rel1_the_question_comes_before_the_wait() {
    let (_project, mut rt) = busy();
    rt.update(|s, _| mark(s, Some("vim")));
    writes(&mut rt, true);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    assert!(asks_about_marks(&rt) && !waits_for_the_files(&rt));
    click(&mut rt, questions::LEAVE_ANYWAY_ID);
    settle(&mut rt, 1);
    assert!(waits_for_the_files(&rt) && !asks_about_marks(&rt));
    writes(&mut rt, false);
    wait(&mut rt, "the program quits", quits);
}
