//! The navigation bar (U38, docs/decisions/0191).

use rune::Runtime;

use super::{BAR, HIDDEN, HIDE, IN_STATUS_BAR, JUMP, LIST, ON_TOP, TOP, listed, row_key, shown};
use crate::{
    shell::status_widgets,
    testing::{
        TestProject, click, focused, headless, open_file, press_keys, rect, settle, type_text,
        until_open, wait_until,
    },
    window::{self, State},
};

const CODE: &str = "class Animal {\n  speak() {\n    return 1;\n  }\n}\n\nfunction last() {}\n";

fn project() -> TestProject {
    TestProject::new()
        .file("src/orders/list.ts", "let l;\n")
        .file("src/orders/one.ts", "let o;\n")
        .file("src/main.ts", CODE)
        .file("src/Alone.ts", "let a;\n")
        .file(".git/HEAD", "ref\n")
        .file("notes.txt", "n\n")
}

fn started(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    open_file(&mut rt, "src/main.ts");
    rt
}

fn does(rt: &mut Runtime<State>, command: &str) {
    rt.update(|s, tx| {
        let ran = window::run_command(s, command, Vec::new(), tx);
        assert_eq!(ran, Ok(()), "{command}");
    });
    settle(rt, 2);
}

/// The way without the project, whose directory has a name of its own in each run.
fn way(rt: &Runtime<State>) -> String {
    let shown = shown(&rt.state);
    match shown.split_once(" > ") {
        Some((_, rest)) => rest.to_owned(),
        None => shown,
    }
}

fn until_listed(rt: &mut Runtime<State>, rows: &[&str]) {
    wait_until(rt, &format!("the list {rows:?}"), |s| listed(s) == rows);
    settle(rt, 2);
}

/// U38: the way goes from the project to the file in front, and follows it.
#[test]
fn u38_the_bar_shows_the_way_to_the_file_in_front() {
    let project = project();
    let mut rt = started(&project);
    assert_eq!(way(&rt), "src > main.ts");
    let name = project.root().file_name().unwrap().to_string_lossy();
    assert_eq!(shown(&rt.state), format!("{name} > src > main.ts"));
    open_file(&mut rt, "src/orders/one.ts");
    assert_eq!(way(&rt), "src > orders > one.ts");
    // In the status bar, at its left end.
    let (bar, status) = (rect(&rt, BAR), rect(&rt, status_widgets::BAR));
    assert!(bar[1] >= status[1] && bar[1] + bar[3] <= status[1] + status[3]);
    assert!(bar[0] < 20., "{bar:?}");
}

/// U38, UI-78: the bar is in the status bar, under the title bar or nowhere; the command shows it also then.
#[test]
fn u38_the_bar_is_where_the_person_wants_it() {
    let project = project();
    let mut rt = started(&project);
    let islands = rect(&rt, "islands")[1];
    let until = |rt: &mut Runtime<State>, place: &str| {
        wait_until(rt, place, |s| {
            let project = s.project.as_ref().unwrap();
            super::settings::choice(&project.settings, super::SETTING) == place
        });
        settle(rt, 30);
    };
    does(&mut rt, ON_TOP);
    until(&mut rt, TOP);
    let bar = rect(&rt, BAR);
    assert!(bar[1] < 100. && bar[1] >= islands, "{bar:?}");
    assert_eq!(rect(&rt, "islands")[1], islands + bar[3]);

    does(&mut rt, HIDE);
    until(&mut rt, HIDDEN);
    assert_eq!(rt.find(BAR), None);
    assert_eq!(rect(&rt, "islands")[1], islands);
    let text = focused(&mut rt);
    does(&mut rt, JUMP);
    assert_eq!(way(&rt), "src > [main.ts]");
    assert_eq!(focused(&mut rt).as_deref(), Some(BAR));
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert_eq!(rt.find(BAR), None, "only for the walk");
    assert_eq!(focused(&mut rt), text);

    does(&mut rt, IN_STATUS_BAR);
    until(&mut rt, super::STATUS_BAR);
    assert!(rect(&rt, BAR)[1] > 400.);
}

/// U38, UI-78: a bar that is hidden comes into the status bar for the walk; the one under the title bar goes with the other
/// bars when only the text is wanted, and comes for the walk too.
#[test]
fn u38_the_bar_comes_for_the_walk() {
    let project = project();
    let mut rt = started(&project);
    let until = |rt: &mut Runtime<State>, place: &str| {
        wait_until(rt, place, |s| {
            let project = s.project.as_ref().unwrap();
            super::settings::choice(&project.settings, super::SETTING) == place
        });
        settle(rt, 30);
    };
    does(&mut rt, HIDE);
    until(&mut rt, HIDDEN);
    does(&mut rt, JUMP);
    let (bar, status) = (rect(&rt, BAR), rect(&rt, status_widgets::BAR));
    assert!(bar[1] >= status[1], "{bar:?} {status:?}");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);

    does(&mut rt, ON_TOP);
    until(&mut rt, TOP);
    does(&mut rt, crate::view_modes::DISTRACTION_FREE);
    settle(&mut rt, 30);
    assert_eq!(rt.find(BAR), None, "only the text");
    does(&mut rt, JUMP);
    assert!(rt.find(BAR).is_some());
}

/// U38: a file outside of the project has only its name, not the directories of the disk.
#[test]
fn u38_a_file_outside_of_the_project_has_its_name() {
    let project = project();
    let mut rt = started(&project);
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().canonicalize().unwrap().join("far.ts");
    std::fs::write(&file, "let f;\n").unwrap();
    open_file(&mut rt, file.to_str().unwrap());
    assert_eq!(shown(&rt.state), "far.ts");
}

/// U38: the rows of a directory the person has left already are not shown for the one that is read now.
#[test]
fn u38_a_late_answer_of_the_disk_is_not_shown() {
    let project = project();
    let mut rt = started(&project);
    does(&mut rt, JUMP);
    rt.update(|s, _| {
        let walk = s.navigation_bar.walk.as_mut().expect("the walk");
        walk.list = super::List::Reading {
            number: 99,
            is_open: false,
        };
        s.navigation_bar.came.0.try_send((98, Vec::new())).unwrap();
        s.bell.ring();
    });
    settle(&mut rt, 5);
    let walk = rt.state.navigation_bar.walk.as_ref().unwrap();
    let is_waiting = matches!(walk.list, super::List::Reading { number: 99, .. });
    assert!(is_waiting, "the answer of before");
}

/// U38: the arrows go along the way, Down opens what is in a step, Enter goes into a directory and opens a file.
#[test]
fn u38_the_keys_walk_over_the_directories_and_open_a_file() {
    let project = project();
    let mut rt = started(&project);
    does(&mut rt, JUMP);
    assert_eq!(way(&rt), "src > [main.ts]");
    press_keys(&mut rt, "left");
    assert_eq!(way(&rt), "[src] > main.ts");
    press_keys(&mut rt, "down");
    // The directories first; the step that comes next is highlighted.
    until_listed(&mut rt, &["orders", "Alone.ts", "* main.ts"]);
    assert_eq!(focused(&mut rt).as_deref(), Some(LIST));

    // The list goes along with the steps.
    press_keys(&mut rt, "left");
    until_listed(&mut rt, &["* src", "notes.txt"]);
    press_keys(&mut rt, "right");
    until_listed(&mut rt, &["orders", "Alone.ts", "* main.ts"]);

    // What is typed leaves the rows that match.
    type_text(&mut rt, "ord");
    assert_eq!(listed(&rt.state), ["* orders"]);
    press_keys(&mut rt, "enter");
    until_listed(&mut rt, &["* list.ts", "one.ts"]);
    assert_eq!(way(&rt), "src > [orders]");
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the file is in front", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.name == "src/orders/one.ts")
    });
    settle(&mut rt, 2);
    assert_eq!(way(&rt), "src > orders > one.ts", "nobody walks any more");
    type_text(&mut rt, "x");
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "xlet o;\n");
}

/// U38: a file has its classes and functions, one in another further to the right; the caret goes to the chosen one.
#[test]
fn u38_a_file_has_its_classes_and_functions() {
    let project = project();
    let mut rt = started(&project);
    does(&mut rt, JUMP);
    press_keys(&mut rt, "enter");
    until_listed(&mut rt, &["* Animal", "  speak()", "last()"]);
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    let caret = |rt: &Runtime<State>| rt.state.editor.front().unwrap().edit.focus;
    assert_eq!(caret(&rt), CODE.find("speak").unwrap());
    assert_eq!(way(&rt), "src > main.ts");
    type_text(&mut rt, "x");
    let text = &rt.state.editor.front().unwrap().edit.text;
    assert!(text.contains("  xspeak()"), "the text has the keys: {text}");
}

/// U38: a press on a step opens its list; Escape closes the list, then gives the focus back to the text; so does a
/// press elsewhere at once.
#[test]
fn u38_a_press_opens_the_list_and_escape_gives_the_focus_back() {
    let project = project();
    let mut rt = started(&project);
    let text = focused(&mut rt);
    click(&mut rt, &super::step_key(1));
    until_listed(&mut rt, &["orders", "Alone.ts", "* main.ts"]);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert_eq!(way(&rt), "[src] > main.ts");
    assert_eq!(focused(&mut rt).as_deref(), Some(BAR));
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert_eq!(way(&rt), "src > main.ts");
    assert_eq!(focused(&mut rt), text);

    click(&mut rt, &super::step_key(1));
    until_listed(&mut rt, &["orders", "Alone.ts", "* main.ts"]);
    // Two presses at one place within half a second are a double one.
    settle(&mut rt, 40);
    click(&mut rt, "islands");
    settle(&mut rt, 2);
    assert_eq!(way(&rt), "src > main.ts");
    assert_eq!(listed(&rt.state), [""; 0]);

    click(&mut rt, &super::step_key(1));
    until_listed(&mut rt, &["orders", "Alone.ts", "* main.ts"]);
    settle(&mut rt, 40);
    click(&mut rt, &row_key(1));
    wait_until(&mut rt, "the file is in front", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| tab.name == "src/Alone.ts")
    });
}

/// U38: a directory with nothing in it says so, and one that is gone too.
#[test]
fn u38_an_empty_directory_says_so() {
    let project = TestProject::new().file("src/main.ts", CODE);
    std::fs::create_dir(project.root().join("empty")).unwrap();
    let mut rt = started(&project);
    does(&mut rt, JUMP);
    for _ in 0..2 {
        press_keys(&mut rt, "left");
    }
    press_keys(&mut rt, "down");
    until_listed(&mut rt, &["empty", "* src"]);
    press_keys(&mut rt, "up");
    press_keys(&mut rt, "right");
    until_listed(&mut rt, &["* main.ts"]);
    press_keys(&mut rt, "left");
    until_listed(&mut rt, &["empty", "* src"]);
    press_keys(&mut rt, "up");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "nothing", |s| {
        let walk = s.navigation_bar.walk.as_ref();
        walk.is_some_and(|walk| matches!(walk.list, super::List::Empty))
    });
    settle(&mut rt, 2);
    let words = crate::testing::element_text(&rt, LIST).unwrap();
    assert!(words.contains("Nothing here"), "{words}");
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert_eq!(way(&rt), "[empty]");
}
