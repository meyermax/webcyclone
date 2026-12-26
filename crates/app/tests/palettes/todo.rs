//! The tool window TODO through the real program: the notes of the project as the sources of the search find them, the
//! tabs of its title, the filter and the scopes, what changes in a text and on the disk (N40, NV-98, NV-99,
//! docs/decisions/0185).

use std::fs;

use super::{
    bookmarks::{run, until_code},
    recent_places::{change, go_to},
    *,
};
use webcyclone_ui::{
    code_preview::beside,
    editor::todo::plugin::WINDOW,
    shell::Focus,
    testing::{click, element_text, press_keys, wait_until},
    tool_windows::{content_tab_key, minimize_key, options_key, row_key},
};

const FILES: [(&str, &str); 6] = [
    ("src/one.ts", "// TODO one\nconst a = \"TODO no\";\n"),
    (
        "src/deep/two.ts",
        "a(); // FIXME two\n// TODO three\n//  goes on\n",
    ),
    ("[id].ts", "const plain = 1;\n"),
    ("quiet.ts", "todo();\n"),
    (".gitignore", "build/\n"),
    ("build/out.ts", "// TODO built\n"),
];

fn project() -> TestProject {
    let project = support::project();
    let files = FILES.into_iter();
    files.fold(project, |project, (path, text)| project.file(path, text))
}

/// The rows of the window without the first one, which has how many notes there are.
fn tree(s: &State) -> Vec<String> {
    let rows = s.tool_windows.rows(WINDOW).into_iter().skip(1);
    rows.map(|row| row.trim().to_owned()).collect()
}

fn until_rows(rt: &mut Runtime<State>, expected: &[&str]) {
    until_rows_are(rt, tree, expected);
    settle(rt, 2);
}

/// The window with all the notes of the project.
fn shown(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    run(&mut rt, "todo.toggle-window");
    until_rows(&mut rt, &ALL);
    rt
}

const ALL: [&str; 5] = [
    "src/deep/two.ts",
    "FIXME two",
    "TODO three goes on",
    "src/one.ts",
    "TODO one",
];

/// Goes over the rows to the one with this text.
fn select(rt: &mut Runtime<State>, row: &str) {
    let rows = tree(&rt.state);
    let at = rows.iter().position(|it| it == row);
    let at = at.unwrap_or_else(|| panic!("{row}: {rows:?}")) + 1;
    press(rt, Key::Home);
    for _ in 0..at {
        press_keys(rt, "down");
    }
    settle(rt, 2);
}

/// Chooses a row of the list that is open.
fn choose(rt: &mut Runtime<State>, row: &str) {
    wait_until(rt, "the list", |s| {
        let open = s.palettes.open.as_ref();
        open.is_some_and(|open| open.kind == Kind::PickList && !open.rows.is_empty())
    });
    let at = rows(rt).iter().position(|it| it == row);
    for _ in 0..at.unwrap_or_else(|| panic!("{row}: {:?}", rows(rt))) {
        press_keys(rt, "down");
    }
    press_keys(rt, "enter");
    settle(rt, 3);
}

/// NV-98: the window has the notes in the comments of the project, not the ones git ignores nor the words of the code;
/// Enter goes to a note, the grouping by folders parts the files.
#[test]
fn n40_nv98_the_window_has_the_notes_of_the_project() {
    let project = project();
    let mut rt = shown(&project);
    let first = rt.state.tool_windows.rows(WINDOW)[0].clone();
    assert_eq!(first, "Found 3 TODO items in 2 files");
    assert_eq!(
        *rt.state.shell.places.focus(),
        Focus::ToolWindow(WINDOW.into())
    );
    select(&mut rt, "TODO three goes on");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the note", |s| {
        super::place(s) == Some(("src/deep/two.ts".into(), 1))
    });
    run(&mut rt, "todo.toggle-window");
    run(&mut rt, "todo.group-by-folder");
    until_rows(
        &mut rt,
        &[
            "src",
            "one.ts",
            "TODO one",
            "src/deep",
            "two.ts",
            "FIXME two",
            "TODO three goes on",
        ],
    );
}

/// NV-98: what is typed and not saved is in the window, so is a file that gets its first note, is written or goes away on
/// the disk; a file git ignores stays out.
#[test]
fn n40_nv98_the_window_follows_the_files() {
    let project = project();
    let mut rt = shown(&project);
    go_to(&mut rt, "[id].ts", 0);
    change(&mut rt, "/* TODO new */ ");
    let mut expected = vec!["[id].ts", "TODO new"];
    expected.extend(ALL);
    until_rows(&mut rt, &expected);
    go_to(&mut rt, "build/out.ts", 0);
    change(&mut rt, "/* FIXME out */ ");
    fs::write(
        project.root().join("src/one.ts"),
        "// TODO one\n// TODO 1\n",
    )
    .unwrap();
    expected.push("TODO 1");
    until_rows(&mut rt, &expected);
    fs::remove_file(project.root().join("src/deep/two.ts")).unwrap();
    let mut expected = vec!["[id].ts", "TODO new", "src/one.ts", "TODO one", "TODO 1"];
    until_rows(&mut rt, &expected);
    // A file and a directory that are new, beside ones of the same name that git ignores.
    fs::write(project.root().join("build/three.ts"), "// TODO built\n").unwrap();
    fs::write(project.root().join("src/three.ts"), "// TODO three\n").unwrap();
    expected.extend(["src/three.ts", "TODO three"]);
    until_rows(&mut rt, &expected);
    fs::create_dir_all(project.root().join("src/new/deep")).unwrap();
    fs::write(
        project.root().join("src/new/deep/four.ts"),
        "// TODO four\n",
    )
    .unwrap();
    expected.splice(2..2, ["src/new/deep/four.ts", "TODO four"]);
    until_rows(&mut rt, &expected);
}

/// NV-98: the tabs of the title: the file in front, even one that is ignored, and the files of a scope.
#[test]
fn n40_nv98_the_tabs_of_the_window() {
    let project = project();
    let mut rt = shown(&project);
    go_to(&mut rt, "build/out.ts", 0);
    click(&mut rt, &content_tab_key(WINDOW, "file"));
    until_rows(&mut rt, &["build/out.ts", "TODO built"]);
    go_to(&mut rt, "src/one.ts", 0);
    until_rows(&mut rt, &["src/one.ts", "TODO one"]);
    click(&mut rt, &content_tab_key(WINDOW, "scope"));
    until_rows(&mut rt, &["src/one.ts", "TODO one"]);
    go_to(&mut rt, "src/deep/two.ts", 0);
    until_rows(&mut rt, &ALL);
    run(&mut rt, "todo.toggle-window");
    run(&mut rt, "todo.choose-scope");
    choose(&mut rt, "Directory of Current File");
    until_rows(&mut rt, &ALL[..3]);
    click(&mut rt, &content_tab_key(WINDOW, "changes"));
    until_rows(&mut rt, &[]);
    click(&mut rt, &content_tab_key(WINDOW, "project"));
    until_rows(&mut rt, &ALL);
}

/// U50, NV-187: the list of the scopes has the ones of the project, and the window the notes of its files; a scope that is
/// written anew is followed.
#[test]
fn u50_nv187_the_notes_of_a_scope() {
    let scope = |files: &str| format!("[[scope]]\nname = \"Deep\"\nfiles = [\"{files}\"]\n");
    let project = project().file(".webcyclone/scopes.toml", &scope("src/deep/"));
    let mut rt = shown(&project);
    wait_until(&mut rt, "the scopes", |s| {
        s.editor.parts.scopes.all().len() == 1
    });
    run(&mut rt, "todo.choose-scope");
    choose(&mut rt, "Deep");
    until_rows(&mut rt, &ALL[..3]);
    let summary = rt.state.tool_windows.rows(WINDOW)[0].clone();
    let element = element_text(&rt, &row_key(WINDOW, "summary")).unwrap();
    assert!(element.contains("Deep"), "{summary}: {element}");
    let file = project.root().join(".webcyclone/scopes.toml");
    std::fs::write(file, scope("one.ts")).unwrap();
    until_rows(&mut rt, &ALL[3..]);
}

/// NV-98, NV-99: the filter of the person leaves the notes of its patterns, Show All brings the others back; the next run
/// has the filter and the tab.
#[test]
fn n40_nv99_the_filter_of_the_person() {
    let project = project().settings("[todo]\nfilters = [\"Urgent ;; fixme\"]\n");
    let mut rt = shown(&project);
    run(&mut rt, "todo.filter");
    choose(&mut rt, "Urgent");
    until_rows(&mut rt, &ALL[..2]);
    let store = webcyclone_core::api::storage::Store::Project;
    let data = &rt.state.project.as_ref().unwrap().todo.host.storage;
    let kept = data.get(store, "todo".into()).unwrap();
    assert!(kept.is_some_and(|text| text.contains("Urgent")));
    rt.update(|s, _| webcyclone_ui::testing::quit(s));
    drop(rt);

    let mut rt = window(&project);
    if !rt.state.shell.shown.iter().any(|id| id == WINDOW) {
        run(&mut rt, "todo.toggle-window");
    }
    until_rows(&mut rt, &ALL[..2]);
    run(&mut rt, "todo.filter");
    choose(&mut rt, "Show All");
    until_rows(&mut rt, &ALL);
    let data = &rt.state.project.as_ref().unwrap().todo.host.storage;
    let kept = data.get(store, "todo".into()).unwrap();
    assert!(kept.is_some_and(|text| !text.contains("filter")));

    // The patterns of the settings are heard of without an editor.
    assert!(rt.state.editor.tabs.is_empty());
    let settings = &rt.state.project.as_ref().unwrap().settings;
    let own = webcyclone_core::api::values::Value::Texts(vec!["plain|built|\\bone".into()]);
    let layer = webcyclone_core::SettingsLayer::User;
    settings.set(layer, "todo.patterns", own).unwrap().detach();
    until_rows(&mut rt, &["src/one.ts", "one"]);
}

/// NV-98: with Autoscroll to Source the editors show the note that is selected, and the focus stays in the tree. The files
/// the person went past leave no tabs behind.
#[test]
fn n40_nv98_the_editors_show_the_selected_note() {
    let project = project();
    let mut rt = shown(&project);
    run(&mut rt, "todo.autoscroll-to-source");
    select(&mut rt, "TODO one");
    wait_until(&mut rt, "the note", |s| {
        super::place(s) == Some(("src/one.ts".into(), 0))
    });
    assert_eq!(
        *rt.state.shell.places.focus(),
        Focus::ToolWindow(WINDOW.into())
    );
    assert_eq!(rt.state.editor.tabs.len(), 1);
    select(&mut rt, "TODO three goes on");
    wait_until(&mut rt, "the other note", |s| {
        super::place(s) == Some(("src/deep/two.ts".into(), 1))
    });
}

/// NV-98: the code of the selected note is beside the list, of a file its first one; the window has its own Autoscroll to
/// Source. Next and Previous Occurrence go through the notes from the editor.
#[test]
fn n40_nv98_the_code_is_beside_the_notes() {
    let project = project();
    let mut rt = shown(&project);
    select(&mut rt, "TODO one");
    run(&mut rt, beside::SHOW);
    until_code(&mut rt, WINDOW, "src/one.ts", 0);
    select(&mut rt, "TODO three goes on");
    until_code(&mut rt, WINDOW, "src/deep/two.ts", 1);
    select(&mut rt, "src/deep/two.ts");
    until_code(&mut rt, WINDOW, "src/deep/two.ts", 0);
    assert!(rt.state.editor.tabs.is_empty(), "no tab was opened");
    assert!(rt.find(&beside::button_key(WINDOW)).is_some());
    assert!(rt.find(&beside::autoscroll_key(WINDOW)).is_none());
    // The menu of the window is the last button before the one that minimizes it.
    let buttons = [
        beside::button_key(WINDOW),
        options_key(WINDOW),
        minimize_key(WINDOW),
    ];
    let places = buttons.map(|key| webcyclone_ui::testing::rect(&rt, &key)[0]);
    assert!(places.is_sorted(), "{places:?}");

    select(&mut rt, "FIXME two");
    press_keys(&mut rt, "enter");
    let until = |rt: &mut Runtime<State>, path: &str, line: usize| {
        wait_until(rt, path, |s| super::place(s) == Some((path.into(), line)));
    };
    until(&mut rt, "src/deep/two.ts", 0);
    press_keys(&mut rt, "alt-cmd-down");
    until(&mut rt, "src/deep/two.ts", 1);
    press_keys(&mut rt, "alt-cmd-down");
    until(&mut rt, "src/one.ts", 0);
    press_keys(&mut rt, "alt-cmd-up");
    until(&mut rt, "src/deep/two.ts", 1);
}
