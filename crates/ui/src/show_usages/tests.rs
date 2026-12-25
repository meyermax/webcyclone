//! N5: Show Usages over a provider that the test holds: what the list has at its top and in its rows, what the letters and
//! the keys do in it, and the ways out of it.

use rune::Runtime;
use webcyclone_core::api::languages::Location;

use super::{LIST, OPENS_AFTER, SCOPE, SETTINGS, STATUS, TO_FIND_WINDOW, row_key, rows::Scope};
use crate::{
    editor::{find::history, language::windows::FIND_WINDOW},
    find_window::tests::{OTHER, USER, Window, place, window},
    testing::{click, element_text, press_keys, rect, select, settle, type_text, wait_until},
    window::State,
};

/// In a package: not a part of the project.
const PACKAGE: &str = "node_modules/x/index.d.ts";

fn usages() -> Vec<Location> {
    vec![
        place(PACKAGE, 4, 0, 4),
        place(OTHER, 0, 0, 4),
        place(USER, 2, 0, 4),
    ]
}

/// The rows of the list: the file, the number of the line, the code; the selected one after `> `.
fn rows(s: &State) -> Vec<String> {
    let Some(list) = s.find_window.show_usages.as_ref().filter(|it| it.is_open()) else {
        return Vec::new();
    };
    let selected = list.selected();
    let rows = list.shown().map(|row| {
        let mark = if Some(row) == selected { "> " } else { "" };
        format!("{mark}{}:{} {}", row.name(), row.line + 1, row.code)
    });
    rows.collect()
}

/// Show Usages of `user`, with the caret on its declaration.
fn open(window: &mut Window) {
    select(&mut window.rt, 5..5);
    press_keys(&mut window.rt, "alt-cmd-f7");
    wait_until(&mut window.rt, "the list", |s| {
        let list = s.find_window.show_usages.as_ref();
        list.is_some_and(|list| !list.is_asking()) && !rows(s).is_empty()
    });
    settle(&mut window.rt, 2);
}

/// Whether an element is read as `name`.
fn is_read(rt: &Runtime<State>, key: &str, name: &str) -> bool {
    let node = element_text(rt, key).unwrap_or_default();
    node.contains(&format!("\"{name}\""))
}

fn is_closed(window: &Window) -> bool {
    window.rt.state.find_window.show_usages.is_none() && window.rt.find(LIST).is_none()
}

/// N5: the list is at the name, with how many usages there are and where at its top; a row has the file, the number of
/// the line and the code, the file of the caret first. The keys of the command again show the packages too.
#[test]
fn n5_the_list_says_where_the_usages_are_and_its_keys_widen_the_scope() {
    let mut window = window();
    window.finds(usages());
    open(&mut window);
    assert_eq!(rows(&window.rt.state), ["> a.ts:3 user;", "b.ts:1 user;"]);
    assert!(is_read(&window.rt, STATUS, "2 usages"));
    assert!(is_read(&window.rt, SCOPE, "Project Files"));
    assert_eq!(window.asked().len(), 1);

    let [_, y, _, height] = rect(&window.rt, LIST);
    assert!(y > 0. && height > 0.);
    press_keys(&mut window.rt, "alt-cmd-f7");
    settle(&mut window.rt, 2);
    assert_eq!(rows(&window.rt.state).len(), 3);
    assert!(is_read(&window.rt, STATUS, "3 usages"));
    assert!(is_read(&window.rt, SCOPE, "Project and Libraries"));
    assert!(window.asked().is_empty(), "the answer has all of them");

    click(&mut window.rt, SCOPE);
    settle(&mut window.rt, 2);
    press_keys(&mut window.rt, "up up up enter");
    settle(&mut window.rt, 2);
    assert_eq!(rows(&window.rt.state), ["> a.ts:3 user;"]);
    click(&mut window.rt, SCOPE);
    settle(&mut window.rt, 2);
    click(&mut window.rt, &history::row_key(2));
    settle(&mut window.rt, 2);
    let list = window.rt.state.find_window.show_usages.as_ref().unwrap();
    assert_eq!(list.scope(), Scope::Project);
}

/// N5: another scope leaves the usage chosen that was.
#[test]
fn n5_the_chosen_usage_stays_in_another_scope() {
    let mut window = window();
    window.finds(usages());
    open(&mut window);
    press_keys(&mut window.rt, "down alt-cmd-f7");
    settle(&mut window.rt, 2);
    let shown = rows(&window.rt.state);
    assert_eq!(shown[..2], ["a.ts:3 user;", "> b.ts:1 user;"]);
    assert_eq!(shown.len(), 3);
}

/// N5: the letters leave the rows that have them, Backspace and Escape take them back; the arrows and Enter open a usage,
/// a press does too, Escape leaves the caret where it was.
#[test]
fn n5_the_letters_filter_and_enter_opens() {
    let mut window = window();
    window.finds(usages());
    open(&mut window);
    type_text(&mut window.rt, "b.t");
    assert_eq!(rows(&window.rt.state), ["> b.ts:1 user;"]);
    type_text(&mut window.rt, "zz");
    assert!(rows(&window.rt.state).is_empty());
    assert!(is_read(&window.rt, STATUS, "No usages"));
    press_keys(&mut window.rt, "backspace backspace");
    assert_eq!(rows(&window.rt.state).len(), 1);
    press_keys(&mut window.rt, "escape");
    assert_eq!(rows(&window.rt.state).len(), 2, "the letters go first");
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    assert!(is_closed(&window));
    let tab = window.rt.state.editor.front().unwrap();
    assert_eq!((tab.name.as_str(), tab.edit.focus), (USER, 5));
    type_text(&mut window.rt, "x");
    let tab = window.rt.state.editor.front().unwrap();
    assert!(
        tab.edit.text.starts_with("let uxser"),
        "the focus is in the text"
    );
    press_keys(&mut window.rt, "cmd-z");
    settle(&mut window.rt, 2);

    open(&mut window);
    press_keys(&mut window.rt, "down enter");
    let in_other = |s: &State| s.editor.front().is_some_and(|tab| tab.name == OTHER);
    wait_until(&mut window.rt, "the usage", in_other);
    assert!(is_closed(&window));

    crate::testing::open_file(&mut window.rt, USER);
    open(&mut window);
    click(&mut window.rt, &row_key(1));
    wait_until(&mut window.rt, "the usage under the pointer", in_other);
}

/// N5: Open in Find Tool Window hands all the usages over, by its button and by the keys of Find Usages.
#[test]
fn n5_the_usages_go_to_the_find_window() {
    for by_a_key in [false, true] {
        let mut window = window();
        window.finds(usages());
        open(&mut window);
        match by_a_key {
            true => press_keys(&mut window.rt, "alt-f7"),
            false => click(&mut window.rt, TO_FIND_WINDOW),
        }
        wait_until(&mut window.rt, "the tool window", |s| {
            let rows = s.tool_windows.rows(FIND_WINDOW);
            rows.first()
                .is_some_and(|row| row == "3 usages of user in 3 files")
        });
        assert!(is_closed(&window));
        assert_eq!(window.tabs(), ["Usages of user*"]);
        assert_eq!(window.asked().len(), 1, "not asked again");
    }
}

/// N5: one usage opens at once; without one the caret says so. A server that takes long has its list meanwhile, and
/// Escape drops the question.
#[test]
fn n5_one_usage_opens_and_a_slow_answer_has_its_list() {
    let mut window = window();
    window.finds(vec![place(OTHER, 0, 0, 4)]);
    select(&mut window.rt, 5..5);
    press_keys(&mut window.rt, "alt-cmd-f7");
    wait_until(&mut window.rt, "the usage", |s| {
        s.editor.front().is_some_and(|tab| tab.name == OTHER)
    });
    assert!(is_closed(&window));

    crate::testing::open_file(&mut window.rt, USER);
    window.finds(Vec::new());
    select(&mut window.rt, 5..5);
    press_keys(&mut window.rt, "alt-cmd-f7");
    wait_until(&mut window.rt, "what is said", |s| {
        s.editor.language.tools.note() == Some("No usages of user found")
    });
    assert!(is_closed(&window));

    window.asked();
    window.language.hold();
    press_keys(&mut window.rt, "alt-cmd-f7");
    settle(&mut window.rt, (OPENS_AFTER * 60.) as usize + 5);
    assert!(is_read(&window.rt, STATUS, "Searching…"));
    // A question that did not come to the server yet is not cancelled there.
    let mut said = Vec::new();
    for _ in 0..4000 {
        said.extend(window.asked());
        if !said.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!said.is_empty(), "the question");
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 2);
    assert!(is_closed(&window));
    for _ in 0..4000 {
        said.extend(window.asked());
        if said.iter().any(|asked| asked.starts_with("cancelled")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        said.iter().any(|asked| asked.starts_with("cancelled")),
        "{said:?}"
    );
}

/// N32: the gear opens Find Usages Settings for the name of the list, which goes; Escape gives the focus back to the text.
#[test]
fn n32_the_gear_opens_the_settings_of_find_usages() {
    use crate::find_window::dialog::DIALOG;
    for by_a_key in [false, true] {
        let mut window = window();
        window.finds(usages());
        open(&mut window);
        match by_a_key {
            true => press_keys(&mut window.rt, "alt-cmd-shift-f7"),
            false => click(&mut window.rt, SETTINGS),
        }
        settle(&mut window.rt, 2);
        assert!(is_closed(&window));
        let says = element_text(&window.rt, DIALOG).expect("the dialog");
        assert!(says.contains("Find Usages of user"), "{says}");
        press_keys(&mut window.rt, "escape");
        settle(&mut window.rt, 2);
        assert!(window.rt.find(DIALOG).is_none());
        type_text(&mut window.rt, "x");
        let tab = window.rt.state.editor.front().unwrap();
        assert!(tab.edit.text.starts_with("let uxser"), "typed there");
    }
}
