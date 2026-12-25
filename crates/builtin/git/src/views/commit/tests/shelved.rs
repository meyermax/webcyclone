//! What became of the entries, in the tab Shelf of the window Commit (G41, GT-59, GT-61, GT-62, GT-64, GT-65,
//! docs/decisions/0196).

use super::*;
use crate::shelf::commands::{BRANCH, COMPARE, RENAME, RESTORE, SAVE, SHOW_DELETED, WITH_INDEX};

/// Three entries: one that came back into the files, one that did not, and one that was dropped.
fn three() -> TestShelf {
    let entry = |id: &str, state| ShelvedEntry {
        state,
        ..shelved(id, id, "main", 1_766_150_000)
    };
    let file = ShelvedFile {
        path: "a.ts".into(),
        old_path: None,
        kind: ShelvedKind::Modified,
        commit: "aaaa".into(),
    };
    TestShelf {
        entries: Mutex::new(Some(vec![
            entry("aaaa", ShelvedState::Unshelved),
            entry("bbbb", ShelvedState::Shelved),
            entry("dddd", ShelvedState::Deleted),
        ])),
        files: BTreeMap::from([("aaaa".to_owned(), vec![file])]),
        ..TestShelf::default()
    }
}

fn names(window: &Opened) -> Vec<String> {
    let rows = window.drawn(SHELF).into_iter();
    let names = rows.map(|row| row.replace(" · 2025-12-19 13:13", ""));
    names.collect()
}

/// GT-62: an entry that came back says so; the dropped ones are shown after the others when the person wants them, can
/// only be looked at and restored, and one that is selected is no more when they are hidden.
#[test]
fn g41_gt62_the_states_of_the_entries() {
    let commit = Commit::new();
    commit.ask_to_show(WindowTab::Shelf);
    let mut window = open(&commit, three());
    let there = ["aaaa · already unshelved, on main", "bbbb · on main"];
    assert_eq!(names(&window), there);
    assert_eq!(
        is_checked(&window.rt, SHOW_DELETED).as_deref(),
        Some("unchecked")
    );
    click(&mut window.rt, SHOW_DELETED);
    assert_eq!(window.host.take_ran(), [SHOW_DELETED]);
    commit.lock().shows_deleted = true;
    commit.changed(commit.lock());
    window.settle();
    assert_eq!(
        is_checked(&window.rt, SHOW_DELETED).as_deref(),
        Some("checked")
    );
    assert_eq!(names(&window)[2], "dddd · deleted, on main");
    right_click(&mut window.rt, &shelf_key("dddd"));
    let menu = [
        (RESTORE, true),
        (SHOW_SHELVED_DIFF, false),
        (COMPARE, false),
        (SHOW_DELETED, true),
    ];
    let menu = menu.map(|(command, is_on)| (command.to_owned(), is_on));
    assert_eq!(window.host.take_menu(), menu);
    for command in [UNSHELVE, UNSHELVE_AND_DROP, DROP_SHELVED] {
        assert!(is_off(&window.rt, command), "{command}");
    }
    commit.lock().shows_deleted = false;
    commit.changed(commit.lock());
    window.settle();
    assert_eq!(names(&window), there);
    assert_eq!(window.selected(), None);
}

/// GT-59, GT-62, GT-64, GT-65: the menu of an entry has its name, its branch and what was staged; the one of a file has the
/// two differences, and none of what is about an entry.
#[test]
fn g41_the_menu_of_an_entry_and_of_a_file() {
    let commit = Commit::new();
    commit.ask_to_show(WindowTab::Shelf);
    let mut window = open(&commit, three());
    window.press(Key::Down);
    window.press(Key::Right);
    let core = window.core.clone();
    wait_until(&mut window.rt, "the files are read", |_| {
        core.shelf.borrow().rows.len() == 3
    });
    let menu = |of_a_file: bool| {
        let menu = [
            (UNSHELVE, true),
            (UNSHELVE_AND_DROP, true),
            (WITH_INDEX, !of_a_file),
            (BRANCH, !of_a_file),
            (SHOW_SHELVED_DIFF, of_a_file),
            (COMPARE, of_a_file),
            (RENAME, !of_a_file),
            (DROP_SHELVED, true),
            (SHOW_DELETED, true),
        ];
        menu.map(|(command, is_on)| (command.to_owned(), is_on))
    };
    right_click(&mut window.rt, &shelf_key("aaaa"));
    assert_eq!(window.host.take_menu(), menu(false));
    right_click(&mut window.rt, &shelf_key("aaaa:a.ts"));
    assert_eq!(window.host.take_menu(), menu(true));
}

/// GT-61: Save to Shelf is in the menu of the changes, gray while nothing is checked.
#[test]
fn g41_gt61_save_is_in_the_menu_of_the_changes() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    let save = |window: &mut Opened| {
        right_click(&mut window.rt, &change_key("file:README.md"));
        let menu = window.host.take_menu().into_iter();
        let mut save = menu.filter(|(command, _)| command == SAVE);
        save.next().expect("the item").1
    };
    assert!(save(&mut window));
    commit.set_all(false);
    window.settle();
    assert!(!save(&mut window));
}
