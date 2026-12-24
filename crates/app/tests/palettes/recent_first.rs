//! The recent files in Search Everywhere with the real sources of files (N8, NV-62, docs/decisions/0185).

use super::*;
use webcyclone_ui::{editor::history::File, testing::open_file};

const GUIDE: &str = "docs/guide.md";
const MENU: &str = "src/components/MainMenu.tsx";
const MAIN: &str = "src/main.ts";

/// A window whose person was in the guide, in the menu and is in `main.ts` now.
fn after_three_files(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    for path in [GUIDE, MENU, MAIN] {
        open_file(&mut rt, path);
    }
    rt
}

fn groups(rt: &Runtime<State>) -> Vec<Option<String>> {
    let palette = rt.state.palettes.open.as_ref().unwrap();
    palette.rows.iter().map(|row| row.group.clone()).collect()
}

/// NV-62: before anything is typed Search Everywhere and Go to File list the recent files, the one before the current
/// one first and highlighted, so that Enter goes back; the other tabs say what to do.
#[test]
fn n8_nv62_the_recent_files_are_there_before_anything_is_typed() {
    let project = project();
    let mut rt = after_three_files(&project);
    open(&mut rt, Kind::Everywhere(Tab::All));
    assert_eq!(rows(&rt), ["MainMenu.tsx", "guide.md"]);
    assert_eq!(groups(&rt), [Some("Recent Files".into()), None]);
    assert_eq!(note(&rt), None);
    open(&mut rt, Kind::Everywhere(Tab::Files));
    assert_eq!(rows(&rt), ["MainMenu.tsx", "guide.md"]);
    assert_eq!(groups(&rt), [None, None], "a tab of files alone");
    press(&mut rt, Key::Tab);
    settle(&mut rt, 2);
    assert_eq!(rows(&rt), [""; 0], "no files among the symbols");
    open(&mut rt, Kind::Everywhere(Tab::All));
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the file before", |s| {
        place(s) == Some((MENU.into(), 0))
    });
    assert!(rt.state.palettes.open.is_none());
}

/// NV-62: a recent file that fits the query stands above a better match, once; the setting puts it back in its place.
#[test]
fn n8_nv62_a_recent_file_stands_above_the_others() {
    let first_two = |settings: &str| {
        let project = project().settings(settings);
        let mut rt = after_three_files(&project);
        open(&mut rt, Kind::Everywhere(Tab::Files));
        type_at_once(&mut rt, "mai");
        wait_until(&mut rt, "both files", |s| palettes::labels(s).len() == 2);
        let recent = |row: &palettes::Row| matches!(row.target, Target::Recent(File { .. }));
        let palette = rt.state.palettes.open.as_ref().unwrap();
        assert_eq!(palette.selected, Some(0));
        (rows(&rt), palette.rows.iter().any(recent))
    };
    let names = |names: [&str; 2]| names.map(str::to_owned).to_vec();
    assert_eq!(first_two(""), (names(["MainMenu.tsx", "main.ts"]), true));
    let off = "[ui]\nrecent-files-first = false\n";
    assert_eq!(first_two(off), (names(["main.ts", "MainMenu.tsx"]), false));
}

/// NV-62: a recent file that went from the disk leaves the list.
#[test]
fn n8_nv62_a_file_that_is_gone_leaves_the_list() {
    let project = project();
    let mut rt = after_three_files(&project);
    rt.update(|s, _| {
        let id = s.editor.named(GUIDE).expect("a tab").id;
        webcyclone_ui::editor::ask_to_close(&mut s.editor, id);
    });
    settle(&mut rt, 2);
    std::fs::remove_file(project.root().join(GUIDE)).unwrap();
    open(&mut rt, Kind::Everywhere(Tab::All));
    wait_until(&mut rt, "the one that is there", |s| {
        palettes::labels(s) == ["MainMenu.tsx"]
    });
}
