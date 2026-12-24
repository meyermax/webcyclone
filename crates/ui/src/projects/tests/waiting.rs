//! The projects that wait beside the ones that are put together (UI-8, REL-3, docs/decisions/0044), and where the windows
//! of a project are.

use rune::QuitReason;

use super::*;
use crate::projects::session::file::{Rect, WindowPlace};

/// The set of A and B with B in front: A waits.
fn a_waits(person: &Person, roots: &[PathBuf]) -> Desk {
    person.write_set(&[&roots[0], &roots[1]], &roots[1]);
    let desk = Desk::start(person, None);
    assert_eq!(desk.built(), [false, true]);
    desk
}

/// UI-8, UI-9, REL-3: the list has the project that waits among the open ones, in their order, and Enter goes to it: its
/// window comes to the front and is put together, nothing opens twice. Its button has its name meanwhile.
#[test]
fn rs3_ui8_rel3_the_list_of_projects_brings_a_project_that_waits_to_the_front() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    let mut desk = a_waits(&person, &roots);
    let waits = desk.key_of(&roots[0]);
    let button = element_text(&desk.window(&waits).rt, crate::switcher::BUTTON_ID);
    assert!(button.unwrap().contains('a'));
    desk.run(RECENT_PROJECTS);
    let rows = desk.front().rt.state.switcher.labels();
    assert_eq!(rows[..2], ["Open…", "# Open Projects"], "{rows:?}");
    assert!(rows[2].starts_with("a ") && !rows[2].contains("(this window)"));
    assert!(rows[3].starts_with("b ") && rows[3].contains("(this window)"));
    crate::testing::press_keys(&mut desk.front().rt, "enter");
    desk.wait("the project is put together", |desk| {
        desk.built() == [true, true]
    });
    assert_eq!(desk.front_title(), "a");
    assert_eq!(desk.windows.len(), 2, "nothing twice");
}

/// UI-8, REL-3: the directory of a project that waits, opened again any way — Open Project…, by the system, by a symbolic
/// link —, brings its window to the front, put together; no second one.
#[cfg(unix)]
#[test]
fn rs3_ui8_rel3_the_directory_of_a_project_that_waits_brings_its_window_to_the_front() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1], &roots[2]], &roots[1]);
    let mut desk = Desk::start(&person, None);
    desk.open(&roots[0]);
    assert_eq!(desk.front_title(), "a");
    assert_eq!(desk.built(), [true, true, false]);
    let sent = [roots[2].clone()];
    desk.front()
        .rt
        .update(move |s, _| opened_by_the_system(s, &sent));
    desk.wait("the third project", |desk| {
        desk.built() == [true, true, true]
    });
    assert_eq!(desk.front_title(), "c");
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("b-link");
    std::os::unix::fs::symlink(&roots[1], &link).unwrap();
    desk.open(&link);
    assert_eq!(desk.front_title(), "b");
    assert_eq!(desk.windows.len(), 3, "no second one");
    assert_eq!(desk.roots(), roots);
}

/// UI-8, REL-3: the titles tell namesakes apart, the projects that wait among them.
#[test]
fn rs3_ui8_rel3_namesakes_are_told_apart_also_while_they_wait() {
    let person = Person::new();
    let place = Directory::new("place")
        .file("x/app/f.ts", "\n")
        .file("y/app/f.ts", "\n")
        .file("lib/f.ts", "\n");
    let roots = ["x/app", "y/app", "lib"].map(|path| place.root().join(path));
    person.write_set(&[&roots[0], &roots[1], &roots[2]], &roots[2]);
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.built(), [false, false, true]);
    assert_eq!(desk.titles(), ["app — x", "app — y", "lib"]);
    let second = desk.key_of(&roots[1]);
    assert_eq!(desk.window(&second).title, "app — y");
    assert!(desk.press_close(&second));
    assert_eq!(desk.titles(), ["app", "lib"], "no namesake now");
}

/// UI-8, ED-5, REL-3: quitting asks about the documents of the projects that are put together; one that waits has none
/// and is not put together for it, and the set keeps both.
#[test]
fn rs3_ui8_rel3_quitting_asks_about_the_projects_that_are_put_together() {
    let person = Person::new().settings("[editor]\nautosave = false\n");
    let projects = three();
    let roots = roots(&projects);
    let mut desk = a_waits(&person, &roots);
    desk.wait("the tab", |desk| tabs(&desk.front().rt).0.len() == 1);
    crate::testing::type_text(&mut desk.front().rt, "x");
    assert!(!desk.ask_to_quit(QuitReason::User), "it asks");
    desk.settle(3);
    assert!(desk.project(&roots[1]).rt.find("editor-discard").is_some());
    let waits = desk.project(&roots[0]);
    assert!(waits.rt.find("editor-discard").is_none());
    assert_eq!(desk.built(), [false, true], "it waits on");
    click(&mut desk.project(&roots[1]).rt, "editor-discard");
    desk.goes_on_quitting();
    desk.ends();
    assert_eq!(Desk::start(&person, None).titles(), ["a", "b"]);
}

/// UI-8: the directory of an open project was renamed, and the person opens it by its new name: the project comes to the
/// front and says that it works with the old name.
#[test]
fn rs3_ui8_a_directory_renamed_while_its_project_is_open_is_said() {
    let person = Person::new();
    let projects = three();
    let mut desk = Desk::start(&person, Some(projects[0].root()));
    desk.open(projects[1].root());
    let renamed = projects[0].root().with_extension("renamed");
    std::fs::rename(projects[0].root(), &renamed).unwrap();
    desk.program.open_directory(renamed.clone());
    desk.wait("it is said", |desk| {
        messages(&desk.front().rt)
            .join("")
            .contains("renamed or moved")
    });
    assert_eq!(desk.front_title(), "a", "the open project");
    assert_eq!(desk.windows.len(), 2);
    std::fs::rename(&renamed, projects[0].root()).unwrap();
}

/// UI-8: a project that waits whose directory is open already by another name — one the start could not look at in time —
/// is not put together a second time: its window goes, and its tabs open in the other one.
#[cfg(unix)]
#[test]
fn rs3_ui8_a_project_that_waits_is_not_put_together_beside_its_directory_open() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    let mut desk = a_waits(&person, &roots);
    let waits = desk.key_of(&roots[0]);
    // As when the start could not look at it in time, by the name of a link: the same one opens beside it.
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("a-link");
    std::os::unix::fs::symlink(&roots[0], &link).unwrap();
    {
        let mut set = desk.program.0.set.borrow_mut();
        let open = set.get_mut(&waits).unwrap();
        open.directory = directory::Directory::unseen(&link);
        open.root = link;
        // How it was left is known by the name of the link only.
        set.closed.clear();
    }
    desk.open(&roots[0]);
    assert_eq!(desk.windows.len(), 3);
    desk.program.go_to(&waits);
    desk.wait("one of them is left", |desk| desk.windows.len() == 2);
    assert_eq!(desk.roots(), [&*roots[1], &*roots[0]]);
    assert_eq!(desk.front_title(), "a");
    desk.wait("the tabs of the one that waited", |desk| {
        tabs(&desk.front().rt).0 == [("f.ts".into(), Position::new(0, 0))]
    });
}

/// REL-3: a window opens where it was, also the one of a project that waits, that was closed and opened again.
#[test]
fn rs3_rel3_ui8_a_window_opens_where_it_was() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    let place = |x: f32| WindowPlace {
        bounds: Rect::new(x, 40., 900., 640.),
        display: Some("A display".into()),
    };
    let mut desk = Desk::start(&person, Some(&roots[0]));
    desk.open(&roots[1]);
    desk.open(&roots[2]);
    for (x, root) in [100., 200., 300.].into_iter().zip(&roots) {
        let key = desk.key_of(root);
        desk.place_for_the_next_run(&key, place(x));
    }
    desk.run(CLOSE_PROJECT);
    assert_eq!(desk.titles(), ["a", "b"]);
    desk.quit();
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.project(&roots[0]).place, Some(place(100.)));
    assert_eq!(desk.project(&roots[1]).place, Some(place(200.)));
    desk.open(&roots[2]);
    assert_eq!(desk.project(&roots[2]).place, Some(place(300.)));
}

/// REL-3: a window the system closes once the program quits stays in the set.
#[test]
fn rs3_rel3_what_closes_after_quitting_stays_in_the_set() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    assert!(desk.ask_to_quit(QuitReason::User));
    for root in [a.root(), b.root()] {
        let key = desk.key_of(root);
        desk.closed(&key);
    }
    assert_eq!(desk.roots(), [a.root(), b.root()]);
}
