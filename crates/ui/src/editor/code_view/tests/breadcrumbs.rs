//! The breadcrumbs in the window (E38): what they show at the caret, the click, the places of the line and its menu.

use rune::Runtime;

use super::ran;
use crate::{
    editor::{
        code_view::{
            breadcrumbs::{BAR, BOTTOM, BREADCRUMBS, EXCEPT, HIDDEN, TOGGLE, TOP, crumb_key},
            menu::{MENU, item_key},
            settings::{choice, is_among},
        },
        tests::{open, window},
        view::scroll_key,
    },
    testing::{TestProject, click, rect, select, settle, type_text, wait_until},
    window::State,
};

const FILE: &str = "a.ts";
const TEXT: &str = "\
class Animal {
  speak(): void {
    each((one) => {
      call();
    });
  }
}
last();
";

fn started(settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .file(FILE, TEXT)
        .file("notes.txt", "Notes\n")
        .settings(settings);
    let mut rt = window(&project);
    open(&mut rt, FILE);
    settle(&mut rt, 3);
    (project, rt)
}

fn put_the_caret(rt: &mut Runtime<State>, before: &str) {
    let text = &rt.state.editor.front().unwrap().snapshot;
    let at = text.find(before).unwrap();
    select(rt, at..at);
    settle(rt, 2);
}

/// The crumbs that are drawn, from the left.
fn crumbs(rt: &Runtime<State>) -> Vec<String> {
    let places = (0..).map_while(|at| {
        let key = crumb_key(at);
        let elements = rt.elements().into_iter();
        let mut found = elements.filter(|element| element.key.as_ref() == Some(&key));
        found.next()?.label
    });
    places.collect()
}

fn until_set(rt: &mut Runtime<State>, place: &str) {
    wait_until(rt, place, |s| {
        choice(&s.editor.link.as_ref().unwrap().settings, BREADCRUMBS) == place
    });
    settle(rt, 3);
}

/// E38, ED-93: the line under the text has what the caret is in and follows it; a click leads to the beginning.
#[test]
fn e38_ed93_the_line_shows_what_the_caret_is_in() {
    let (_project, mut rt) = started("");
    put_the_caret(&mut rt, "call();");
    assert_eq!(crumbs(&rt), ["Animal", "speak()", "each() callback"]);
    let id = rt.state.editor.front().unwrap().id;
    let [_, top, _, height] = rect(&rt, &scroll_key(id));
    let line = rect(&rt, BAR)[1];
    assert!((line - top - height).abs() < 1., "right under the text");
    click(&mut rt, &crumb_key(1));
    settle(&mut rt, 2);
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.focus, TEXT.find("speak").unwrap());
    assert_eq!(crumbs(&rt), ["Animal"], "before the function begins");
    put_the_caret(&mut rt, "last");
    assert_eq!(crumbs(&rt), [""; 0]);
    assert!(
        rt.find(BAR).is_some(),
        "the line stays, so the text does not jump"
    );
}

/// E38: a name that is typed is in the line when the text was read again.
#[test]
fn e38_the_line_follows_the_text() {
    let (_project, mut rt) = started("");
    put_the_caret(&mut rt, " {\n  speak");
    type_text(&mut rt, "Farm");
    put_the_caret(&mut rt, "call();");
    wait_until(&mut rt, "the new name", |s| {
        let crumbs = &s.editor.front().unwrap().parts.code_view.crumbs;
        crumbs.titles().first() == Some(&"AnimalFarm")
    });
}

/// E38, UI-79: the menu of the right button puts the line over the text or takes it away, for all the languages or for
/// the one of the file; the command brings it back. A text without parts has no line.
#[test]
fn e38_ui79_the_places_of_the_line() {
    let (_project, mut rt) = started("");
    let choose = |rt: &mut Runtime<State>, item: usize| {
        let [x, y, width, height] = rect(rt, BAR);
        rt.secondary_down(x + width / 2., y + height / 2.);
        rt.secondary_up(x + width / 2., y + height / 2.);
        settle(rt, 2);
        assert!(rt.presented(MENU).is_some());
        click(rt, &item_key(item));
    };
    choose(&mut rt, 2);
    until_set(&mut rt, TOP);
    let id = rt.state.editor.front().unwrap().id;
    let text = rect(&rt, &scroll_key(id));
    let [_, y, _, height] = rect(&rt, BAR);
    assert!((y + height - text[1]).abs() < 1., "right over the text");
    choose(&mut rt, 3);
    until_set(&mut rt, HIDDEN);
    assert!(rt.find(BAR).is_none());
    ran(&mut rt, TOGGLE, Vec::new());
    until_set(&mut rt, BOTTOM);
    assert!(rt.find(BAR).is_some());
    choose(&mut rt, 4);
    wait_until(&mut rt, "none for the language", |s| {
        let settings = &s.editor.link.as_ref().unwrap().settings;
        is_among(settings, EXCEPT, "typescript")
    });
    settle(&mut rt, 3);
    assert!(rt.find(BAR).is_none());

    let (_project, mut rt) = started("");
    open(&mut rt, "notes.txt");
    assert!(rt.find(BAR).is_none(), "plain text has no parts");
}
