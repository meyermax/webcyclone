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
        let lets_go = desk.windows[0].rt.state.projects.let_go;
        (lets_go && !desk.ask_to_quit(QuitReason::User)) || asks(desk, projects[1].root())
    });
    desk.settle(3);
    assert!(projects[0].read("f.ts").starts_with("a1 "));
    // Cancel: nobody quits, and the document that was saved is a document as any other.
    click(&mut desk.project(projects[1].root()).rt, "editor-keep-open");
    desk.settle(5);
    assert_eq!(desk.windows.len(), 2);
    for window in &desk.windows {
        assert_eq!(window.rt.state.leaving, None);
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
