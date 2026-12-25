//! The changelists in the window Commit (G37, GT-27, docs/decisions/0196).

use super::*;
use crate::commit::lists::{DELETE, EDIT, MOVE, NEW, SET_ACTIVE};

/// The rows without the files, the menu of the row at the cursor.
fn sections(window: &Opened) -> Vec<String> {
    let rows = window.drawn(CHANGES).into_iter();
    rows.filter(|row| !row.starts_with("  ")).collect()
}

fn menu(window: &mut Opened, id: &str) -> Vec<(String, bool)> {
    right_click(&mut window.rt, &change_key(id));
    let own = [SET_ACTIVE, EDIT, DELETE, MOVE, NEW];
    let menu = window.host.take_menu().into_iter();
    menu.filter(|(command, _)| own.contains(&command.as_str()))
        .collect()
}

fn lines(of: &[(&str, bool)]) -> Vec<(String, bool)> {
    let lines = of
        .iter()
        .map(|(command, is_on)| ((*command).to_owned(), *is_on));
    lines.collect()
}

/// GT-27: with one list the window is as it was; several have a section each under its name, also without a file, and the
/// active one says so. The flags of the others are off.
#[test]
fn g37_the_lists_are_sections() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    assert!(sections(&window)[0].starts_with("[x] Changes · 3 files"));
    let paths = ["README.md".to_owned()];
    commit.add_a_list("Fix the parser", &paths).unwrap();
    commit.add_a_list("Later", &[]).unwrap();
    window.settle();
    assert_eq!(
        sections(&window),
        [
            "[x] Changes · 2 files, active",
            "[ ] Fix the parser · 1 file",
            "[ ] Later · 0 files",
            "[ ] Unversioned Files · 1 file",
        ]
    );
    let at = |window: &Opened, id: &str| element(&window.rt, &change_key(id)).rect[1];
    let file = at(&window, "file:README.md");
    assert!(at(&window, "section:list:1") < file && file < at(&window, "section:list:2"));
    commit.set_active_list(1);
    window.settle();
    let now = sections(&window);
    assert_eq!(now[0], "[ ] Changes · 2 files");
    assert_eq!(now[1], "[x] Fix the parser · 1 file, active");
}

/// GT-27: the menu of a list has what is done with it, the one of a file where it may go.
#[test]
fn g37_the_menus_of_a_list_and_of_a_file() {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.add_a_list("Later", &[]).unwrap();
    let mut window = open(&commit, TestShelf::default());
    let first = lines(&[
        (SET_ACTIVE, false),
        (EDIT, true),
        (DELETE, false),
        (MOVE, true),
        (NEW, true),
    ]);
    assert_eq!(menu(&mut window, "section:changes"), first);
    let empty = lines(&[
        (SET_ACTIVE, true),
        (EDIT, true),
        (DELETE, true),
        (MOVE, false),
        (NEW, true),
    ]);
    assert_eq!(menu(&mut window, "section:list:1"), empty);
    let of_a_file = |can_move| lines(&[(MOVE, can_move), (NEW, true)]);
    assert_eq!(menu(&mut window, "file:README.md"), of_a_file(true));
    assert_eq!(menu(&mut window, "file:notes.txt"), of_a_file(false));
}
