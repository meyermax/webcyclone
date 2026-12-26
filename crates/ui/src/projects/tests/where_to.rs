//! Where a project opens that is chosen in the window of another one (U53, UI-06, docs/decisions/0191).

use webcyclone_core::api::{commands::Argument, values::Value};

use super::*;
use crate::projects::where_to::{CANCEL_ID, NEW_WINDOW_ID, QUESTION_ID, THIS_WINDOW_ID};

fn started(how: &str) -> (Person, [Directory; 3], Desk) {
    let settings = format!("[app]\nopen-projects-in = {how:?}\n");
    let person = Person::new().settings(&settings);
    let projects = three();
    let desk = Desk::start(&person, Some(projects[0].root()));
    (person, projects, desk)
}

/// The project is chosen in the window in front, as a line of the list of the recent ones does it.
fn choose(desk: &mut Desk, project: &Directory) {
    let path = Value::Text(project.root().display().to_string());
    desk.run_with(OPEN_DIRECTORY, vec![Argument::new("path", path)]);
}

/// UI-06: in this window the project of the window goes once the other one is there; one that is open already only comes to the
/// front.
#[test]
fn u53_ui06_in_place_of_the_project_of_the_window() {
    let (_person, [a, b, _], mut desk) = started("this-window");
    choose(&mut desk, &b);
    desk.wait("b alone", |desk| desk.titles() == ["b"]);
    assert!(!desk.has_welcome());
    desk.open(a.root());
    assert_eq!(
        desk.titles(),
        ["b", "a"],
        "from outside it is a window more"
    );
    choose(&mut desk, &b);
    desk.wait("b in front", |desk| desk.front_title() == "b");
    desk.settle(20);
    assert_eq!(desk.titles(), ["b", "a"]);
}

/// UI-06: a project with changes asks first, and stays when the person does not let them go.
#[test]
fn u53_ui06_the_changes_are_asked_about_first() {
    let settings = "[app]\nopen-projects-in = \"this-window\"\n[editor]\nautosave = false\n";
    let person = Person::new().settings(settings);
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("f.ts");
    crate::testing::type_text(&mut desk.front().rt, "a1 ");
    choose(&mut desk, &b);
    desk.wait("the question of a", |desk| {
        desk.project(a.root()).rt.find("editor-discard").is_some()
    });
    assert_eq!(desk.titles(), ["a", "b"]);
}

/// UI-06: the question has both places and Cancel; without a project in the window nothing is asked.
#[test]
fn u53_ui06_the_person_is_asked_each_time() {
    let (_person, [a, b, c], mut desk) = started("ask");
    let asks = |desk: &mut Desk| desk.front().rt.find(QUESTION_ID).is_some();
    let press = |desk: &mut Desk, key: &str| {
        click(&mut desk.front().rt, key);
        desk.settle(3);
    };
    choose(&mut desk, &b);
    desk.settle(3);
    assert!(asks(&mut desk));
    press(&mut desk, CANCEL_ID);
    desk.settle(20);
    assert_eq!(desk.titles(), ["a"]);
    choose(&mut desk, &b);
    desk.settle(3);
    press(&mut desk, NEW_WINDOW_ID);
    desk.wait("both", |desk| desk.titles() == ["a", "b"]);
    desk.wait("b in front", |desk| desk.front_title() == "b");
    choose(&mut desk, &c);
    desk.settle(3);
    press(&mut desk, THIS_WINDOW_ID);
    desk.wait("c for b", |desk| desk.titles() == ["a", "c"]);
    let key = desk.key_of(a.root());
    desk.focus(&key);
    choose(&mut desk, &c);
    desk.settle(3);
    assert!(!asks(&mut desk), "it is open");
}
