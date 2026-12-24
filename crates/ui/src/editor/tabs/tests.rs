//! The tests of the tabs of the editors in the window (the station E1 of stage E, docs/decisions/0176), on `rune::Runtime`
//! without a window. Their names begin with the number of the task.

use rune::Runtime;

use crate::{
    editor::{
        tests::{id_of, open, window},
        view::{close_key, tab_icon_key, tab_key},
    },
    shell::title_bar::home_relative,
    testing::{TestProject, element, element_text, settle, words_under_pointer},
    window::State,
};

/// What the tab of a document shows: its name with the marks in front of it.
fn shown(rt: &Runtime<State>, name: &str) -> String {
    let tab = element(rt, &tab_key(id_of(rt, name)));
    let elements = rt.elements().into_iter();
    let mut texts = elements.filter(|it| it.path.starts_with(&tab.path));
    texts.find_map(|it| it.text).expect("the name").to_string()
}

/// ED-06: two files that are called the same have their folders beside the names, and only they; when one of them closes,
/// the other one is called as before.
#[test]
fn e3_the_tabs_of_files_with_one_name_show_their_folders() {
    let project = TestProject::new()
        .file("src/a/index.ts", "a\n")
        .file("src/b/index.ts", "b\n")
        .file("src/main.ts", "m\n");
    let mut rt = window(&project);
    open(&mut rt, "src/a/index.ts");
    open(&mut rt, "src/main.ts");
    assert_eq!(shown(&rt, "src/a/index.ts"), "index.ts");
    open(&mut rt, "src/b/index.ts");
    settle(&mut rt, 2);
    assert_eq!(shown(&rt, "src/a/index.ts"), "a/index.ts");
    assert_eq!(shown(&rt, "src/b/index.ts"), "b/index.ts");
    assert_eq!(shown(&rt, "src/main.ts"), "main.ts");
    // The button that closes it says which one it closes.
    let close = close_key(id_of(&rt, "src/a/index.ts"));
    let close = element_text(&rt, &close).expect("the button");
    assert!(close.contains("a/index.ts"), "{close}");

    let second = id_of(&rt, "src/b/index.ts");
    rt.update(|s, _| crate::editor::ask_to_close(&mut s.editor, second));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt, "src/a/index.ts"), "index.ts");
}

/// ED-06: a tab under the pointer says the whole path of its file; over its cross there is only what the cross does.
#[test]
fn e3_a_tab_under_the_pointer_shows_the_path_of_its_file() {
    let project = TestProject::new().file("src/a/index.ts", "a\n");
    let mut rt = window(&project);
    open(&mut rt, "src/a/index.ts");
    let tab = rt.state.editor.front().expect("a tab");
    let (id, path) = (tab.id, home_relative(&tab.file));
    assert!(path.ends_with("/src/a/index.ts"), "{path}");
    let words = words_under_pointer(&mut rt, &tab_icon_key(id));
    assert!(words.contains(&path), "{words:?}");
    let words = words_under_pointer(&mut rt, &close_key(id));
    assert!(words.contains(&"Close the tab".into()), "{words:?}");
    assert!(!words.contains(&path), "{words:?}");
}
