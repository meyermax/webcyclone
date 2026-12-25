//! N9: the code beside a list of places, without the list: a place, another one in the file, another file.

use webcyclone_core::api::{
    languages::Location,
    text::{Position, Range},
};

use super::Preview;
use crate::{
    testing::{TestProject, headless, until_open, wait_until},
    window::State,
};

fn at(path: &str, line: u32, start: u32, end: u32) -> Location {
    Location {
        path: path.into(),
        range: Range::new(Position::new(line, start), Position::new(line, end)),
    }
}

/// The preview of Find in Files stands for any: it shows a place without the window around it.
fn show(s: &mut State, place: Option<&Location>) {
    let project = s.project.as_ref().expect("a project");
    s.find_in_files.preview.show(place, project, &s.bell);
    while s.find_in_files.preview.poll() {}
}

fn preview(s: &State) -> &Preview {
    s.find_in_files.preview()
}

/// N9: the file of the place is read, its line and what was found are marked; another place in the same file is there at
/// once; a file that cannot be read says why; without a place nothing is shown.
#[test]
fn n9_the_preview_shows_the_place_that_was_chosen() {
    let project = TestProject::new()
        .file("a.ts", "one\nconst 😀 = needle;\nneedle\n")
        .file("b.ts", "other\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    let until = |rt: &mut rune::Runtime<State>, path: &str| {
        let deadline = std::time::Instant::now() + crate::testing::WAIT;
        while preview(&rt.state).place().map(|(shown, _)| shown) != Some(path) {
            assert!(std::time::Instant::now() < deadline, "no {path}");
            rt.update(|s, _| {
                s.find_in_files.preview.poll();
            });
            rt.frame(1. / 60.);
        }
    };

    // In UTF-16 units: the emoji is two of them.
    rt.update(|s, _| show(s, Some(&at("a.ts", 1, 11, 17))));
    until(&mut rt, "a.ts");
    assert_eq!(preview(&rt.state).place(), Some(("a.ts", 1)));
    assert_eq!(preview(&rt.state).marked(), ["needle"]);

    rt.update(|s, _| show(s, Some(&at("a.ts", 2, 0, 6))));
    assert_eq!(preview(&rt.state).place(), Some(("a.ts", 2)), "at once");

    // Looked at before the frame, which may have the other file already.
    rt.update(|s, _| {
        show(s, Some(&at("b.ts", 0, 0, 5)));
        assert_eq!(
            preview(s).place(),
            Some(("a.ts", 2)),
            "the file that is shown stays until the other one is read"
        );
    });
    until(&mut rt, "b.ts");
    assert_eq!(preview(&rt.state).text(), Some("other\n"));

    rt.update(|s, _| show(s, Some(&at("gone.ts", 0, 0, 1))));
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    while !matches!(preview(&rt.state).shown, super::Shown::Failed(_)) {
        assert!(std::time::Instant::now() < deadline, "no refusal");
        rt.update(|s, _| {
            s.find_in_files.preview.poll();
        });
        rt.frame(1. / 60.);
    }
    rt.update(|s, _| show(s, None));
    assert!(matches!(preview(&rt.state).shown, super::Shown::Nothing));
}

/// N9: an open file is shown with what is not saved.
#[test]
fn n9_the_preview_of_an_open_file_has_what_is_not_saved() {
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("a.ts", "one\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    crate::testing::open_file(&mut rt, "a.ts");
    crate::testing::type_text(&mut rt, "typed ");
    wait_until(&mut rt, "the core has the text", |s| {
        s.editor.front().is_some_and(|tab| tab.is_modified())
    });
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    while preview(&rt.state).text() != Some("typed one\n") {
        assert!(std::time::Instant::now() < deadline);
        rt.update(|s, _| show(s, None));
        rt.update(|s, _| show(s, Some(&at("a.ts", 0, 0, 5))));
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            rt.update(|s, _| {
                s.find_in_files.preview.poll();
            });
        }
    }
}
