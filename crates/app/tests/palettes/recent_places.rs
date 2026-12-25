//! Recent Files with the tool windows beside them, Show Edited Only and Recent Locations (N38, NV-88, NV-89, NV-90,
//! docs/decisions/0185).

use super::*;
use webcyclone_ui::{
    editor,
    palettes::side,
    testing::{click, focused, press_keys, type_text},
};

/// Opens a file and puts the caret at the start of a line, from 0.
pub(crate) fn go_to(rt: &mut Runtime<State>, path: &str, line: u32) {
    let project = rt.state.project.as_ref().unwrap();
    let place = webcyclone_core::api::text::Position::new(line, 0);
    palettes::open::open_file(&project.runner, path, Some(place)).unwrap();
    wait_until(rt, "the place", |s| {
        place_of(s) == Some((path.to_owned(), line as usize))
    });
    settle(rt, 3);
}

fn place_of(s: &State) -> Option<(String, usize)> {
    super::place(s)
}

/// Types into the editor in front.
pub(crate) fn change(rt: &mut Runtime<State>, text: &str) {
    rt.update(webcyclone_ui::shell::focus_editors);
    settle(rt, 3);
    type_text(rt, text);
    settle(rt, 2);
}

fn lines(count: usize) -> String {
    (1..=count)
        .map(|line| format!("const line{line} = {line};\n"))
        .collect()
}

/// The files one, two and three with fifty lines each.
pub(crate) fn places() -> TestProject {
    let project = support::project();
    ["src/one.ts", "src/two.ts", "src/three.ts"]
        .into_iter()
        .fold(project, |project, path| project.file(path, &lines(50)))
}

/// The windows of the column with the highlighted one.
fn windows(rt: &Runtime<State>) -> (Vec<String>, Option<usize>) {
    let side = &rt.state.palettes.open.as_ref().unwrap().side;
    (
        side.rows.iter().map(|row| row.label.clone()).collect(),
        side.selected,
    )
}

/// NV-88: the keys of Recent Files pressed again show only the files the person changed, and everything once more; so does
/// the checkbox; Recently Changed Files opens the list so. A change that was taken back is none.
#[test]
fn n38_nv88_recent_files_show_only_what_was_changed() {
    let project = places();
    let mut rt = window(&project);
    go_to(&mut rt, "src/one.ts", 0);
    change(&mut rt, "x");
    go_to(&mut rt, "src/two.ts", 0);
    go_to(&mut rt, "src/three.ts", 0);
    press_keys(&mut rt, "cmd-e");
    assert_eq!(rows(&rt), ["two.ts", "one.ts"]);
    press_keys(&mut rt, "cmd-e");
    assert_eq!(rows(&rt), ["one.ts"]);
    press_keys(&mut rt, "cmd-e");
    assert_eq!(rows(&rt), ["two.ts", "one.ts"]);
    click(&mut rt, palettes::EDITED_ONLY_ID);
    assert_eq!(rows(&rt), ["one.ts"]);
    assert_eq!(focused(&mut rt).as_deref(), Some(palettes::QUERY_ID));
    press(&mut rt, Key::Escape);
    let run = |rt: &mut Runtime<State>| {
        rt.update(|s, tx| {
            let command = webcyclone_ui::navigation::RECENTLY_CHANGED_FILES;
            let did = webcyclone_ui::navigation::run(s, command, Vec::new(), tx);
            assert!(matches!(did, webcyclone_ui::window::Done::Did(Ok(()))));
        });
        settle(rt, 2);
    };
    run(&mut rt);
    assert_eq!(rows(&rt), ["one.ts"]);
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the changed file", |s| {
        place_of(s).is_some_and(|(path, _)| path == "src/one.ts")
    });
    run(&mut rt);
    assert_eq!(rows(&rt), [""; 0], "the current file is not listed");
    assert_eq!(note(&rt).as_deref(), Some("No file was changed yet"));
}

/// NV-89: the tool windows stand beside the files with their keys; Left and Right go from one column to the other, the
/// query is for both, Enter shows the window with the focus in it.
#[test]
fn n38_nv89_the_tool_windows_are_beside_the_files() {
    let project = places();
    let mut rt = window(&project);
    for path in ["src/one.ts", "src/two.ts", "src/three.ts"] {
        go_to(&mut rt, path, 0);
    }
    press_keys(&mut rt, "cmd-e");
    settle(&mut rt, 2);
    let (names, selected) = windows(&rt);
    for name in ["Project", "Commit", "Terminal"] {
        assert!(names.iter().any(|it| it == name), "{name}: {names:?}");
    }
    assert_eq!(selected, None);
    let side = &rt.state.palettes.open.as_ref().unwrap().side;
    let of_the_tree = side.rows.iter().find(|row| row.label == "Project").unwrap();
    assert_eq!(of_the_tree.keys.as_deref(), Some("⌘1"));
    assert!(of_the_tree.decor.icon.is_some());
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Left);
    assert_eq!(windows(&rt).1, Some(1), "the row beside the file");
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_eq!(windows(&rt).1, Some(names.len() - 1), "around the end");
    press(&mut rt, Key::Right);
    assert_eq!(windows(&rt).1, None);
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().selected, Some(1));

    // No file has it: the highlight is at the window.
    type_text(&mut rt, "termin");
    assert_eq!(rows(&rt), [""; 0]);
    assert_eq!(windows(&rt), (vec!["Terminal".to_owned()], Some(0)));
    settle(&mut rt, 2);
    let [_, _, width, height] = webcyclone_ui::testing::rect(&rt, &side::row_key(0));
    assert!(
        width > 100. && height > 20.,
        "it is drawn: {width} {height}"
    );
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "project");
    assert_eq!(windows(&rt).0, ["Project"]);
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the window", |s| {
        s.palettes.open.is_none() && !s.tool_windows.rows("project-tree.project").is_empty()
    });
}

/// NV-89: Backspace without a query takes the highlighted file out of the list for good and leaves its tab; with a query
/// it takes a letter of the query.
#[test]
fn n38_nv89_backspace_takes_a_file_out_of_the_list() {
    let project = places().file("src/four.ts", "let four;\n");
    let mut rt = window(&project);
    for path in ["src/one.ts", "src/two.ts", "src/three.ts"] {
        go_to(&mut rt, path, 0);
    }
    press_keys(&mut rt, "cmd-e");
    settle(&mut rt, 2);
    type_text(&mut rt, "one");
    press(&mut rt, Key::Backspace);
    let query = |rt: &Runtime<State>| rt.state.palettes.open.as_ref().unwrap().query.text.clone();
    assert_eq!(query(&rt), "on");
    press(&mut rt, Key::Backspace);
    press(&mut rt, Key::Backspace);
    assert_eq!((query(&rt).as_str(), rows(&rt).len()), ("", 2));
    press(&mut rt, Key::Backspace);
    assert_eq!(rows(&rt), ["one.ts"]);
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().selected, Some(0));
    press(&mut rt, Key::Escape);
    press_keys(&mut rt, "cmd-e");
    assert_eq!(rows(&rt), ["one.ts"], "for good");
    assert_eq!(rt.state.editor.tabs.len(), 3, "the tabs stay");

    // The row that takes the place of the one that went is highlighted.
    press(&mut rt, Key::Escape);
    for path in ["src/two.ts", "src/four.ts", "src/three.ts"] {
        go_to(&mut rt, path, 0);
    }
    press_keys(&mut rt, "cmd-e");
    settle(&mut rt, 2);
    assert_eq!(rows(&rt), ["four.ts", "two.ts", "one.ts"]);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Backspace);
    assert_eq!(rows(&rt), ["four.ts", "one.ts"]);
    assert_eq!(rt.state.palettes.open.as_ref().unwrap().selected, Some(1));
}

/// The first line of the code of each place.
fn codes(s: &State) -> Vec<(String, String)> {
    let rows = s.palettes.open.iter().flat_map(|palette| &palette.rows);
    let code = |row: &palettes::Row| {
        let piece = row.decor.code.as_ref().expect("the code");
        let at = piece.place.position.line as usize - piece.first;
        (row.label.clone(), piece.lines[at].0.clone())
    };
    rows.map(code).collect()
}

/// NV-90: Recent Locations lists the places with their code, the last one first, also the ones of closed files and what is
/// not saved; the query looks in the code; only the changed ones on demand; Backspace takes one out; Enter goes there.
#[test]
fn n38_nv90_recent_locations_show_the_code_of_the_places() {
    let project = places();
    let mut rt = window(&project);
    go_to(&mut rt, "src/one.ts", 10);
    go_to(&mut rt, "src/one.ts", 40);
    go_to(&mut rt, "src/two.ts", 20);
    change(&mut rt, "let mine;");
    go_to(&mut rt, "src/three.ts", 5);
    rt.update(|s, _| {
        let id = s.editor.named("src/one.ts").unwrap().id;
        editor::ask_to_close(&mut s.editor, id);
    });
    settle(&mut rt, 3);
    let open = |rt: &mut Runtime<State>| {
        press_keys(rt, "cmd-shift-e");
        wait_until(rt, "the code", |s| {
            s.palettes
                .open
                .as_ref()
                .is_some_and(|it| !it.rows.is_empty())
        });
    };
    open(&mut rt);
    let place = |label: &str, code: &str| (label.to_owned(), code.to_owned());
    let all = [
        place("two.ts:21", "let mine;const line21 = 21;"),
        place("one.ts:41", "const line41 = 41;"),
        place("one.ts:11", "const line11 = 11;"),
    ];
    assert_eq!(codes(&rt.state), all);
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(palette.rows[0].decor.code.as_ref().unwrap().lines.len(), 5);
    settle(&mut rt, 2);
    let [_, _, _, height] = webcyclone_ui::testing::rect(&rt, palettes::ROWS_ID);
    assert!(height > 200., "the code is in the list: {height}");

    press_keys(&mut rt, "cmd-shift-e");
    assert_eq!(codes(&rt.state), all[..1], "only what was changed");
    press_keys(&mut rt, "cmd-shift-e");
    type_text(&mut rt, "LINE42");
    assert_eq!(
        codes(&rt.state),
        all[1..2],
        "the line after the place has it"
    );
    type_text(&mut rt, " nowhere");
    assert_eq!(note(&rt).as_deref(), Some("No recent place matches"));
    press_keys(&mut rt, "cmd-a");
    press(&mut rt, Key::Backspace);
    assert_eq!(codes(&rt.state), all);
    press(&mut rt, Key::Backspace);
    assert_eq!(codes(&rt.state), all[1..]);
    press(&mut rt, Key::Escape);
    open(&mut rt);
    assert_eq!(codes(&rt.state), all[1..], "for good");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the place", |s| {
        place_of(s) == Some(("src/one.ts".into(), 10))
    });
    assert!(rt.state.palettes.open.is_none());
}
