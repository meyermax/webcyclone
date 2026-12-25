//! Recent Files, Back and Forward after a restart (NV-16, N3).

use super::*;
use crate::editor::{
    files::{MOVE_FILE, TO},
    history::{self, Direction},
    plugin::PATH,
};
use webcyclone_core::api::commands::Argument;

/// The files of Recent Files, each with the caret it opens with.
fn recent(desk: &mut Desk) -> Vec<(String, Option<Position>)> {
    let files = history::recent_files(&mut desk.front().rt.state.editor);
    files
        .into_iter()
        .map(|file| (file.path, file.place))
        .collect()
}

fn names(desk: &mut Desk) -> Vec<String> {
    recent(desk).into_iter().map(|(path, _)| path).collect()
}

/// Goes in the history and waits for the place.
fn go(desk: &mut Desk, direction: Direction, path: &str, line: u32, character: u32) {
    let what = format!("{direction:?} to {path}");
    let window = &mut desk.front().rt;
    window.update(move |s, _| history::go(&mut s.editor, direction).unwrap());
    desk.wait(&what, |desk| {
        let editor = &desk.front().rt.state.editor;
        editor.front().is_some_and(|tab| {
            let caret = editor::caret_of(tab);
            tab.name == path && caret == Position::new(line, character)
        })
    });
    crate::testing::settle(&mut desk.front().rt, 2);
}

fn close(desk: &mut Desk, path: &str) {
    let window = &mut desk.front().rt;
    window.update(|s, _| {
        let id = s.editor.named(path).expect("a tab").id;
        editor::ask_to_close(&mut s.editor, id);
    });
    crate::testing::settle(window, 2);
}

/// NV-16: after a restart Recent Files has the files of the run before in their order, a closed one with its caret, Back
/// and Forward go to the places of that run, and a file that is not one of the project is not written down.
#[test]
fn n3_nv16_the_history_goes_on_after_a_restart() {
    let person = Person::new();
    // No caret moves far inside of a file: that would be a place of its own.
    let text = "let line;\n".repeat(20);
    let outside = Directory::new("outside").file("secret.ts", "let secret;\n");
    let a = Directory::new("a")
        .file("one.ts", &text)
        .file("two.ts", &text)
        .file("three.ts", &text);
    let mut desk = Desk::start(&person, Some(a.root()));
    let secret = outside.root().join("secret.ts").display().to_string();
    for (path, line) in [("one.ts", 5), (&secret, 0), ("two.ts", 9), ("three.ts", 7)] {
        desk.open_file(path);
        put_caret(&mut desk.front().rt, line, 2);
        crate::testing::settle(&mut desk.front().rt, 2);
    }
    go(&mut desk, Direction::Back, "two.ts", 9, 2);
    close(&mut desk, "one.ts");
    assert_eq!(names(&mut desk), ["three.ts", secret.as_str(), "one.ts"]);
    desk.quit();
    let written = std::fs::read_to_string(person.set()).unwrap();
    assert!(!written.contains("secret"), "{written}");

    let mut desk = Desk::start(&person, None);
    desk.wait("the tab in front", |desk| {
        let front = desk.front().rt.state.editor.front();
        front.is_some_and(|tab| tab.name == "two.ts")
    });
    crate::testing::settle(&mut desk.front().rt, 2);
    let closed = Some(Position::new(5, 2));
    assert_eq!(
        recent(&mut desk),
        [("three.ts".into(), None), ("one.ts".into(), closed)]
    );
    go(&mut desk, Direction::Forward, "three.ts", 7, 2);
    go(&mut desk, Direction::Back, "two.ts", 9, 2);
    go(&mut desk, Direction::Back, "one.ts", 5, 2);
    assert_eq!(messages(&desk.front().rt), Vec::<String>::new());
}

/// NV-16: a file that got another name is known by it after the restart, and one that went from the disk between the runs
/// leaves the list.
#[test]
fn n3_nv16_the_files_that_moved_or_went_are_followed() {
    let person = Person::new();
    let a = Directory::new("a")
        .file("lib/one.ts", "let one;\nlet two;\n")
        .file("gone.ts", "let gone;\n")
        .file("three.ts", "let three;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    for path in ["lib/one.ts", "gone.ts", "three.ts"] {
        desk.open_file(path);
        crate::testing::settle(&mut desk.front().rt, 2);
    }
    close(&mut desk, "lib/one.ts");
    close(&mut desk, "gone.ts");
    let arguments = vec![Argument::new(PATH, "lib"), Argument::new(TO, "src")];
    let project = desk.front().rt.state.project.clone().expect("a project");
    let runner = &project.runner;
    runner
        .execute_by_person(MOVE_FILE.into(), arguments)
        .unwrap();
    desk.wait("the new name", |desk| {
        names(desk) == ["gone.ts", "src/one.ts"]
    });
    desk.quit();
    std::fs::remove_file(a.root().join("gone.ts")).unwrap();

    let mut desk = Desk::start(&person, None);
    desk.wait("the tab in front", |desk| {
        desk.front().rt.state.editor.front().is_some()
    });
    // Nobody asks for Recent Files, which looks on the disk itself: Back would stop at the file that is gone.
    desk.wait("the disk was looked at", |desk| {
        let history = &desk.front().rt.state.editor.history;
        let kept = history.borrow().kept(true).recent;
        !kept.iter().any(|file| file.path == "gone.ts")
    });
    assert_eq!(names(&mut desk), ["src/one.ts"]);
    go(&mut desk, Direction::Back, "src/one.ts", 0, 0);
}

/// NV-16: when every tab was closed, the first file the next run opens is a jump from where the person was.
#[test]
fn n3_nv16_a_run_that_ended_without_tabs_is_gone_back_to() {
    let person = Person::new();
    let a = Directory::new("a")
        .file("one.ts", "let one;\nlet two;\n")
        .file("two.ts", "let two;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("one.ts");
    put_caret(&mut desk.front().rt, 1, 3);
    crate::testing::settle(&mut desk.front().rt, 2);
    close(&mut desk, "one.ts");
    desk.quit();

    let mut desk = Desk::start(&person, None);
    desk.wait("the project", |desk| desk.built() == [true]);
    assert!(desk.front().rt.state.editor.front().is_none());
    desk.open_file("two.ts");
    crate::testing::settle(&mut desk.front().rt, 2);
    go(&mut desk, Direction::Back, "one.ts", 1, 3);
}
