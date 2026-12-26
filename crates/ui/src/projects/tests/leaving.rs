//! Quitting and closing with several projects: no document is lost without a word (ED-5, UI-8), and the set stays as the
//! person left it.

use rune::QuitReason;

use super::*;
use crate::testing::TestProject;

const ASKS: &str = "[editor]\nautosave = false\n";

fn typed(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(character.into()),
            mods: rune::Mods::NONE,
        });
    }
    rt.frame(1. / 60.);
}

/// Waits until the window of a project asks about its documents while the program quits: every window that lets the
/// program go has the others asked again.
pub(super) fn wait_for_a_question(desk: &mut Desk, root: &Path) {
    desk.wait("the window asks", |desk| {
        let quits = desk.quits_again();
        assert!(!quits, "the documents of {} would be lost", root.display());
        desk.project(root).rt.find("editor-discard").is_some()
    });
}

/// Two projects with a change in `f.ts` of each, B in front.
fn two_changed(settings: &str) -> (Person, [Directory; 3], Desk) {
    let person = Person::new().settings(settings);
    let projects = three();
    let mut desk = Desk::start(&person, Some(projects[0].root()));
    desk.open_file("f.ts");
    typed(&mut desk.front().rt, "a1 ");
    desk.open(projects[1].root());
    desk.open_file("f.ts");
    typed(&mut desk.front().rt, "b1 ");
    (person, projects, desk)
}

/// ED-5, UI-8: another project opens beside the one with changes that are not saved — the system sends its directory, as
/// from Finder —: nothing is asked and nothing is lost. With `editor.autosave` the document the person left is on the
/// disk, without it the change waits in its tab. (Before stage S one window had one project, and the other project took
/// its place.)
#[test]
fn sa_ed5_ui8_another_project_opens_beside_the_changes_of_the_first() {
    for (settings, autosaves) in [("", true), (ASKS, false)] {
        let person = Person::new().settings(settings);
        let [a, b, _] = three();
        let mut desk = Desk::start(&person, Some(a.root()));
        desk.open_file("f.ts");
        typed(&mut desk.front().rt, "a1 ");
        let sent = [b.root().to_owned()];
        let first = desk.front();
        first.rt.update(move |s, _| opened_by_the_system(s, &sent));
        desk.wait("the other project", |desk| desk.front_title() == "b");
        let changed = "a1 let a;\nlet b;\nlet c;\n";
        if autosaves {
            desk.wait("the document is saved", |_| a.read("f.ts") == changed);
        }
        desk.settle(60);
        let window = desk.project(a.root());
        let tab = window.rt.state.editor.named("f.ts").expect("the tab");
        assert_eq!(tab.edit.text, changed);
        assert_eq!(tab.is_modified(), !autosaves);
        assert!(
            window.rt.find("editor-discard").is_none(),
            "nothing is asked"
        );
        assert_eq!(a.read("f.ts") == changed, autosaves);
        assert_eq!(desk.windows.len(), 2);
    }
}

/// ED-5, UI-8, REL-3: quitting writes the documents of every project, also of the ones behind, and the next start opens
/// the projects again.
#[test]
fn rs3_ed5_ui8_quitting_saves_the_documents_of_every_project() {
    let (person, projects, desk) = two_changed("");
    desk.quit();
    assert_eq!(projects[0].read("f.ts"), "a1 let a;\nlet b;\nlet c;\n");
    assert_eq!(projects[1].read("f.ts"), "b1 let a;\nlet b;\nlet c;\n");
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.titles(), ["a", "b"]);
    assert_eq!(desk.front_title(), "b");
}

/// ED-5, UI-8: without `editor.autosave` each project asks in its window; Cancel in one keeps the program with every
/// project, and the next time all of them are asked again.
#[test]
fn rs3_ed5_ui8_quitting_asks_in_every_window_and_cancel_keeps_them_all() {
    let (_person, projects, mut desk) = two_changed(ASKS);
    let asks = |desk: &mut Desk, root: &Path| {
        let window = desk.project(root);
        window.rt.find("editor-discard").is_some()
    };
    assert!(!desk.ask_to_quit(QuitReason::User));
    desk.settle(3);
    assert!(asks(&mut desk, projects[0].root()), "the first one asks");
    assert!(!asks(&mut desk, projects[1].root()), "one at a time");
    click(
        &mut desk.project(projects[0].root()).rt,
        "editor-save-and-close",
    );
    desk.wait("the second one asks", |desk| {
        assert!(!desk.quits_again(), "the second one has a document");
        asks(desk, projects[1].root())
    });
    desk.settle(3);
    assert!(projects[0].read("f.ts").starts_with("a1 "));
    // Cancel: nobody quits, and the document that was saved is a document as any other.
    click(&mut desk.project(projects[1].root()).rt, "editor-keep-open");
    desk.settle(5);
    assert_eq!(desk.windows.len(), 2);
    for window in &desk.windows {
        assert!(window.rt.state.leaving.is_none());
        assert!(!window.rt.state.projects.let_go, "{}", window.title);
        assert_eq!(window.rt.state.editor.tabs.len(), 1);
    }
    let first = desk.key_of(projects[0].root());
    desk.focus(&first);
    typed(&mut desk.front().rt, "a2 ");
    assert!(!desk.ask_to_quit(QuitReason::User));
    desk.settle(3);
    assert!(asks(&mut desk, projects[0].root()), "asked again");
}

/// ED-5, UI-8: what is changed in another window while one asks before quitting is not lost: that window asks about it
/// before the program quits. The answer of the first window was about its own document only.
#[test]
fn rs3_ed5_ui8_a_change_of_another_window_while_one_asks_is_asked_about_too() {
    let person = Person::new().settings(ASKS);
    let projects = three();
    let [a, b] = [0, 1].map(|at| projects[at].root());
    let mut desk = Desk::start(&person, Some(b));
    desk.open_file("f.ts");
    desk.open(a);
    desk.open_file("f.ts");
    typed(&mut desk.front().rt, "a1 ");
    assert!(!desk.ask_to_quit(QuitReason::User));
    desk.settle(3);
    assert!(desk.project(a).rt.find("editor-discard").is_some());
    // Meanwhile, in the other window, which had nothing to ask about; the one that asks does not come to the front again.
    let key = desk.key_of(b);
    desk.focus(&key);
    typed(&mut desk.front().rt, "b1 ");
    desk.settle(5);
    assert_eq!(desk.front.as_ref(), Some(&key));
    click(&mut desk.project(a).rt, "editor-discard");
    wait_for_a_question(&mut desk, b);
    click(&mut desk.project(b).rt, "editor-save-and-close");
    desk.goes_on_quitting();
    desk.ends();
    assert!(projects[0].read("f.ts").starts_with("let a"), "discarded");
    assert!(projects[1].read("f.ts").starts_with("b1 let a"));
}

/// UI-8, ED-5: quitting while a window asks before its project closes is not dropped: the question stays with its window
/// and is the one of quitting now.
#[test]
fn rs3_ed5_ui8_quitting_while_a_window_asks_before_closing_asks_about_everything() {
    let (_person, projects, mut desk) = two_changed(ASKS);
    let [a, b] = [0, 1].map(|at| projects[at].root().to_owned());
    desk.run(CLOSE_PROJECT);
    assert!(desk.project(&b).rt.find("editor-discard").is_some());
    let key = desk.key_of(&a);
    desk.focus(&key);
    assert!(!desk.ask_to_quit(QuitReason::User));
    desk.settle(3);
    for root in [&a, &b] {
        wait_for_a_question(&mut desk, root);
        click(&mut desk.project(root).rt, "editor-save-and-close");
    }
    desk.goes_on_quitting();
    desk.ends();
    assert!(projects[0].read("f.ts").starts_with("a1 "));
    assert!(projects[1].read("f.ts").starts_with("b1 "));
}

/// ED-5: two quits in a row while a document is written write first; the second one is not a new question.
#[test]
fn rs3_ed5_two_quits_in_a_row_quit_after_the_writes() {
    let (_person, projects, mut desk) = two_changed("");
    let first = desk.ask_to_quit(QuitReason::User);
    let second = desk.ask_to_quit(QuitReason::User);
    assert!(!first && !second, "the documents are not written yet");
    desk.goes_on_quitting();
    let written = projects[..2].iter().map(|project| project.read("f.ts"));
    let written: Vec<_> = written.collect();
    assert!(written[0].starts_with("a1 ") && written[1].starts_with("b1 "));
    desk.ends();
}

/// ED-5, UI-8: Close Project saves or asks about the documents of its project only; Cancel keeps it.
#[test]
fn rs3_ed5_ui8_close_project_asks_about_its_documents() {
    let (_person, projects, mut desk) = two_changed(ASKS);
    desk.run(CLOSE_PROJECT);
    assert!(desk.front().rt.find("editor-discard").is_some());
    click(&mut desk.front().rt, "editor-keep-open");
    desk.settle(5);
    assert_eq!(desk.titles(), ["a", "b"]);
    desk.run(CLOSE_PROJECT);
    click(&mut desk.front().rt, "editor-discard");
    desk.wait("the project closes", |desk| desk.titles() == ["a"]);
    assert!(projects[1].read("f.ts").starts_with("let a"));
    let window = desk.front();
    let is_changed = window.rt.state.editor.front().unwrap().is_modified();
    assert!(is_changed, "the other project keeps its text");
    assert!(window.rt.find("editor-discard").is_none());
}

/// REL-3, UI-8: at the end of the session of the person nothing waits: the set and what the windows know is written at
/// once, without the thread that ends the program otherwise.
#[test]
fn rs3_rel3_the_end_of_the_session_writes_the_set_at_once() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.open_file("f.ts");
    put_caret(&mut desk.front().rt, 2, 3);
    assert!(desk.ask_to_quit(QuitReason::SessionEnd));
    let text = std::fs::read_to_string(person.set()).expect("the set is written");
    assert!(text.contains("line = 2"), "{text}");
    desk.crashes();
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.titles(), ["a", "b"]);
    desk.wait("the tab", |desk| !tabs(&desk.front().rt).0.is_empty());
    assert_eq!(
        tabs(&desk.front().rt).0,
        [("f.ts".into(), Position::new(2, 3))]
    );
}

/// PL-13, REL-1: a project that closes writes the data of its plugins and ends its programs while the program goes on
/// (`crate::project::Project::end`); one window outside of a program closes as it did.
#[test]
fn rs3_rel1_a_window_outside_of_a_program_closes_too() {
    let project = TestProject::new().file("a.txt", "a\n");
    let state = State::opening(project.startup(), None);
    let mut rt = crate::testing::headless(state, false);
    crate::testing::wait_until(&mut rt, "the project", |s| s.project.is_some());
    assert_eq!(rt.request_close(), rune::CloseResponse::Close);
    assert!(rt.state.project.is_none());
}

/// ED-5, UI-8 (docs/decisions/0073): what the plugins of each project would lose is asked about in its window, which
/// comes to the front; Cancel in one keeps the program with every project, and the next time all are asked again.
#[test]
fn rs3_ed5_ui8_quitting_asks_what_the_plugins_of_every_project_would_lose() {
    use crate::leaving::{
        questions,
        tests::{mark, with_a_writer},
    };
    let person = Person::new();
    let projects = three();
    let [a, b] = [0, 1].map(|at| projects[at].root());
    let making = desk::Making {
        plugins: with_a_writer,
        ..desk::Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(a), making);
    desk.open(b);
    for root in [a, b] {
        desk.project(root).rt.update(|s, _| mark(s, Some("vim")));
    }
    let wait_for = |desk: &mut Desk, root: &Path| {
        desk.wait("the window asks", |desk| {
            assert!(!desk.quits_again(), "{} asks nothing", root.display());
            desk.project(root).rt.find(questions::MARKS_ID).is_some()
        });
        let key = desk.key_of(root);
        desk.wait("it comes to the front", |desk| {
            desk.front.as_ref() == Some(&key)
        });
    };
    assert!(!desk.ask_to_quit(QuitReason::User));
    wait_for(&mut desk, a);
    click(&mut desk.project(a).rt, questions::LEAVE_ANYWAY_ID);
    wait_for(&mut desk, b);
    click(&mut desk.project(b).rt, questions::KEEP_WORKING_ID);
    desk.settle(5);
    assert_eq!(desk.windows.len(), 2);
    for window in &desk.windows {
        assert!(!window.rt.state.projects.let_go, "{}", window.title);
    }
    assert!(!desk.ask_to_quit(QuitReason::User));
    for root in [a, b] {
        wait_for(&mut desk, root);
        click(&mut desk.project(root).rt, questions::LEAVE_ANYWAY_ID);
    }
    desk.goes_on_quitting();
    desk.ends();
}

/// UI-128: with several projects the person is asked once, and again after Cancel.
#[test]
fn u59_ui128_the_question_comes_once() {
    let person = Person::new().settings("[app]\nconfirm-quit = true\n");
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    let asking = |desk: &mut Desk| {
        let windows = desk.windows.iter();
        windows
            .filter(|window| {
                window
                    .rt
                    .find(crate::leaving::questions::CONFIRM_ID)
                    .is_some()
            })
            .map(|window| window.key.clone())
            .collect::<Vec<_>>()
    };
    let answer = |desk: &mut Desk, key: &str| {
        let [asks] = &asking(desk)[..] else {
            panic!("{:?}", asking(desk));
        };
        let asks = asks.clone();
        click(&mut desk.window(&asks).rt, key);
    };
    assert!(!desk.ask_to_quit(QuitReason::User));
    desk.settle(5);
    answer(&mut desk, crate::leaving::questions::KEEP_WORKING_ID);
    desk.settle(5);
    assert!(asking(&mut desk).is_empty());
    assert!(!desk.ask_to_quit(QuitReason::User), "it is asked again");
    desk.settle(5);
    answer(&mut desk, crate::leaving::questions::QUIT_ID);
    desk.wait("the program quits", |desk| {
        let quits = desk.quits_again();
        assert!(asking(desk).is_empty(), "nobody asks again");
        quits
    });
}
