//! Files dropped on the terminal (UI-152, U11, U33, docs/decisions/0189), in the whole window of the program: out of the
//! window Project, from the file manager and from the tabs of the editors. The shells are played.

use std::path::PathBuf;

use webcyclone_builtin_terminal::{
    SPLIT_RIGHT,
    views::{TABS, in_editor_tab, in_slot},
};
use webcyclone_ui::{
    State,
    editor::tabs::drag::SPLIT_KEY,
    testing::{open_file, rect, settle, tree_text},
    tool_windows::{dropped::TARGET_KEY, row_key},
};

use super::{
    editor_tab::{execute, has_the_keys, to_the_editors, until, window},
    *,
};

const TREE: &str = "project-tree.project";

fn files() -> TestProject {
    project()
        .file("my notes.txt", "n\n")
        .file("src/a.ts", "1;\n")
}

/// Without the link on the way to the directory of a test, which macOS has.
fn plain(text: &str) -> String {
    text.replace("/private/", "/")
}

fn path_of(project: &TestProject, path: &str) -> String {
    plain(project.root().join(path).to_str().unwrap())
}

fn until_typed(rt: &mut Runtime<State>, expected: &str) {
    until(rt, &format!("{expected} is typed"), |_| {
        plain(&played().typed()) == expected
    });
}

/// The pointer takes an element and goes to a point in steps, without letting it go.
fn take(rt: &mut Runtime<State>, key: &str, (to_x, to_y): (f32, f32)) {
    until(rt, key, |rt| rt.find(key).is_some());
    settle(rt, 2);
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    for step in 1..=4 {
        let part = step as f32 / 4.;
        rt.pointer_move(x + (to_x - x) * part, y + (to_y - y) * part);
        settle(rt, 1);
    }
}

fn is_in(rt: &Runtime<State>, inner: &str, outer: &str) -> bool {
    let ([x, y, _, _], [left, top, width, height]) = (rect(rt, inner), rect(rt, outer));
    (left - 1. ..left + width).contains(&x) && (top - 1. ..top + height).contains(&y)
}

/// UI-152: a row of the window Project, files of the file manager and a tab of the editors put their paths at the cursor,
/// each as one word, and run nothing; the terminal gets the keys. The place that takes them is marked until they are dropped.
/// A name with a sign that is a key is left out, and the terminal says so.
#[test]
fn u33_ui152_dropped_files_put_their_paths_at_the_cursor() {
    let project = files();
    let mut rt = window(&project);
    open_file(&mut rt, "src/a.ts");
    let (notes, code) = (
        path_of(&project, "my notes.txt"),
        path_of(&project, "src/a.ts"),
    );
    let at = rt.find(SCREEN).expect("the screen");

    take(&mut rt, &row_key(TREE, "my notes.txt"), at);
    assert!(is_in(&rt, TARGET_KEY, "terminal-place"));
    assert_eq!(played().typed(), "", "not dropped yet");
    rt.pointer_up(at.0, at.1);
    let mut typed = format!("'{notes}' ");
    until_typed(&mut rt, &typed);
    has_the_keys(&mut rt, SCREEN);
    assert!(rt.find(TARGET_KEY).is_none());

    let ours = ["src/a.ts", "my notes.txt"].map(|path| project.root().join(path));
    rt.drag_files(ours.to_vec(), Some(at));
    settle(&mut rt, 2);
    assert!(rt.find(TARGET_KEY).is_some());
    rt.drag_files_leave();
    settle(&mut rt, 2);
    assert!(rt.find(TARGET_KEY).is_none());
    rt.drop_files(ours.to_vec(), Some(at));
    typed += &format!("{code} '{notes}' ");
    until_typed(&mut rt, &typed);
    assert!(rt.find(TARGET_KEY).is_none());

    open_file(&mut rt, "my notes.txt");
    let tab = rt.state.editor.named("src/a.ts").expect("a tab").id;
    take(&mut rt, &format!("tab-{tab}"), at);
    rt.pointer_up(at.0, at.1);
    typed += &format!("{code} ");
    until_typed(&mut rt, &typed);
    assert!(rt.state.editor.named("src/a.ts").is_some(), "the tab stays");

    let odd = PathBuf::from("/a\nls\r");
    rt.drop_files(vec![odd, ours[0].clone()], Some(at));
    typed += &format!("{code} ");
    until_typed(&mut rt, &typed);
    until(&mut rt, "why one is left out", |rt| {
        tree_text(rt).contains("A file was not inserted")
    });
}

/// UI-152: of two terminals in a tab the one under the pointer takes the files, whichever has the keys, and has them then.
#[test]
fn u33_ui152_the_terminal_under_the_pointer_takes_the_files() {
    let project = files();
    let mut rt = window(&project);
    execute(&rt, SPLIT_RIGHT, Vec::new());
    has_the_keys(&mut rt, &in_slot(SCREEN, 1));
    let at = rt.find(SCREEN).expect("the first terminal");
    rt.drop_files(vec![project.root().join("src/a.ts")], Some(at));
    until(&mut rt, "the path in the first terminal", |rt| {
        screen_of(rt, SCREEN).contains("a.ts")
    });
    has_the_keys(&mut rt, SCREEN);
    assert_eq!(played().typed(), "", "nothing in the second one");
}

/// UI-152: on the bar of the tabs a new tab opens: in the directory that is dropped, or in the one the file is in.
#[test]
fn u33_ui152_a_tab_opens_where_the_dropped_file_is() {
    let project = files();
    let mut rt = window(&project);
    let directory = |number: usize| {
        let running = played().running();
        let shell = running.get(number)?;
        shell.0.directory.as_deref().map(plain)
    };
    let mut tabs = 1;
    for (row, expected) in [("src", "src"), ("my notes.txt", "")] {
        let [x, y, width, height] = rect(&rt, TABS);
        let at = (x + width - 20., y + height / 2.);
        take(&mut rt, &row_key(TREE, row), at);
        assert!(is_in(&rt, TARGET_KEY, TABS), "{row}");
        rt.pointer_up(at.0, at.1);
        until(&mut rt, "a new shell", |_| {
            played().running().len() == tabs + 1
        });
        let expected = path_of(&project, expected);
        let expected = expected.trim_end_matches('/');
        assert_eq!(directory(tabs).as_deref(), Some(expected), "{row}");
        assert_eq!(played().typed(), "", "{row}");
        has_the_keys(&mut rt, SCREEN);
        tabs += 1;
    }
}

/// UI-152, UI-148: a terminal in the editors takes the rows of the window Project; a tab goes into its split, as on a file.
#[test]
fn u33_ui152_a_tab_of_the_editors_goes_beside_the_terminal() {
    let project = files();
    let mut rt = window(&project);
    let there = in_editor_tab(SCREEN, &to_the_editors(&mut rt));
    open_file(&mut rt, "src/a.ts");
    execute(&rt, "ui.split-and-move-right", Vec::new());
    until(&mut rt, "two splits", |rt| {
        rt.state.editor.groups_shown().matches('[').count() == 2
    });
    settle(&mut rt, 30);

    let at = rt.find(&there).expect("the terminal");
    take(&mut rt, &row_key(TREE, "src/a.ts"), at);
    rt.pointer_up(at.0, at.1);
    let typed = format!("{} ", path_of(&project, "src/a.ts"));
    until_typed(&mut rt, &typed);
    has_the_keys(&mut rt, &there);

    let tab = rt.state.editor.named("src/a.ts").expect("a tab").id;
    take(&mut rt, &format!("tab-{tab}"), at);
    assert!(rt.find(TARGET_KEY).is_none() && rt.find(SPLIT_KEY).is_some());
    rt.pointer_up(at.0, at.1);
    until(&mut rt, "one split", |rt| {
        rt.state.editor.groups_shown().matches('[').count() == 1
    });
    settle(&mut rt, 20);
    assert_eq!(plain(&played().typed()), typed);
}
