//! Select In and Last Edit Location through the real program (N27, NV-08, NV-11, docs/decisions/0185).

use super::{
    recent_places::{change, go_to, places},
    *,
};
use webcyclone_ui::{
    shell::Focus,
    testing::{press_keys, type_text},
};

/// The rows of Select In with their numbers, and whether each can be chosen.
fn list(rt: &Runtime<State>) -> Vec<(String, String, bool)> {
    let rows = rt.state.palettes.open.iter().flat_map(|it| &it.rows);
    let rows = rows.map(|row| {
        let number = row.keys.clone().unwrap_or_default();
        (number, row.label.clone(), row.available)
    });
    rows.collect()
}

fn open(rt: &mut Runtime<State>) {
    press_keys(rt, "alt-f1");
    settle(rt, 2);
    assert!(palettes::is_open(&rt.state, Kind::SelectIn));
}

/// NV-08: the list has the windows of the program, the file manager and, for a page, the browser; a number or a part of
/// a name leaves one row; Enter shows the file there.
#[test]
fn n27_nv08_the_file_in_front_is_shown_where_the_person_chooses() {
    let project = places().file("site/index.html", "<p>one</p>\n");
    let mut rt = window(&project);
    go_to(&mut rt, "src/one.ts", 0);
    open(&mut rt);
    let row = |number: &str, label: &str| (number.to_owned(), label.to_owned(), true);
    let all = [
        row("1", "Project"),
        row("2", "Structure"),
        row("3", "Commit"),
        row("4", "Finder"),
    ];
    assert_eq!(list(&rt), all);
    type_text(&mut rt, "1");
    assert_eq!(list(&rt), all[..1]);
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the file is selected in the tree", |s| {
        let selected = s.tool_windows.selected_element("project-tree.project");
        s.palettes.open.is_none() && selected.as_deref() == Some("src/one.ts")
    });

    rt.update(webcyclone_ui::shell::focus_editors);
    settle(&mut rt, 2);
    open(&mut rt);
    type_text(&mut rt, "find");
    assert_eq!(list(&rt), all[3..]);
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the file manager", |_| {
        !project.revealed().is_empty()
    });
    let revealed = project.revealed();
    assert_eq!(revealed.len(), 1);
    assert!(revealed[0].ends_with("src/one.ts"), "{revealed:?}");

    go_to(&mut rt, "site/index.html", 0);
    open(&mut rt);
    assert_eq!(list(&rt)[4], row("5", "Browser"));
    type_text(&mut rt, "5");
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the browser", |_| {
        !project.opened_outside().is_empty()
    });
    assert!(project.opened_outside()[0].ends_with("site/index.html"));
    assert!(rt.state.palettes.open.is_none());
}

/// NV-08: Structure and Commit open with the focus in them.
#[test]
fn n27_nv08_the_windows_open() {
    let project = places();
    let mut rt = window(&project);
    go_to(&mut rt, "src/one.ts", 0);
    for (name, id) in [
        ("structure", "navigation.structure"),
        ("commit", "git.commit-window"),
    ] {
        rt.update(webcyclone_ui::shell::focus_editors);
        settle(&mut rt, 2);
        open(&mut rt);
        type_text(&mut rt, name);
        assert_eq!(list(&rt).len(), 1, "{name}");
        press(&mut rt, Key::Enter);
        wait_until(&mut rt, "the window is shown", |s| {
            s.palettes.open.is_none() && *s.shell.places.focus() == Focus::ToolWindow(id.into())
        });
    }
}

/// NV-11: the keys go to the last change, again to the one before it in another file, which opens when it was closed;
/// Next Edit Location goes back; Back returns to where the person was.
#[test]
fn n27_nv11_the_caret_goes_to_the_last_changes() {
    let project = places();
    let mut rt = window(&project);
    go_to(&mut rt, "src/one.ts", 30);
    change(&mut rt, "a");
    go_to(&mut rt, "src/two.ts", 5);
    change(&mut rt, "b");
    go_to(&mut rt, "src/two.ts", 45);
    change(&mut rt, "c");
    go_to(&mut rt, "src/three.ts", 3);
    let goes = |rt: &mut Runtime<State>, path: &str, line: usize| {
        wait_until(rt, "the place", |s| {
            super::place(s) == Some((path.into(), line))
        });
    };
    let next = |rt: &mut Runtime<State>| {
        rt.update(|s, tx| {
            let command = webcyclone_ui::navigation::NEXT_EDIT_LOCATION;
            let did = webcyclone_ui::navigation::run(s, command, Vec::new(), tx);
            assert!(matches!(did, webcyclone_ui::window::Done::Did(Ok(()))));
        });
    };
    rt.update(webcyclone_ui::shell::focus_editors);
    settle(&mut rt, 2);
    let keys = "cmd-shift-backspace";
    press_keys(&mut rt, keys);
    goes(&mut rt, "src/two.ts", 45);
    press_keys(&mut rt, keys);
    goes(&mut rt, "src/two.ts", 5);
    press_keys(&mut rt, keys);
    goes(&mut rt, "src/one.ts", 30);
    press_keys(&mut rt, keys);
    settle(&mut rt, 3);
    goes(&mut rt, "src/one.ts", 30);
    next(&mut rt);
    goes(&mut rt, "src/two.ts", 5);
    next(&mut rt);
    goes(&mut rt, "src/two.ts", 45);
    press_keys(&mut rt, "cmd-[");
    goes(&mut rt, "src/two.ts", 5);
}
