//! The new and the ignored files in the window Commit (G6, GT-29, GT-31, docs/decisions/0196).

use super::*;
use crate::{
    commit::{Outside, SHOW_IGNORED},
    files::{ADD_SELECTED, EXCLUDE_SELECTED, IGNORE_SELECTED},
};

fn with_ignored() -> Arc<Commit> {
    let commit = Commit::new();
    commit.set_outside(Outside {
        ignored: vec!["dist/".into(), "src/run.log".into()],
        new_directories: Vec::new(),
    });
    commit.set_changes(changes());
    commit
}

/// GT-31: the ignored files are a section without flags, each with its directory beside it; the button is pressed while
/// they are shown. Without a change they are there too.
#[test]
fn g6_gt31_the_section_of_the_ignored_files() {
    let commit = with_ignored();
    let mut window = open(&commit, TestShelf::default());
    let changes = window.drawn(CHANGES);
    assert_eq!(changes.len(), 6);
    let pressed = |window: &Opened| is_checked(&window.rt, SHOW_IGNORED);
    assert_eq!(pressed(&window).as_deref(), Some("unchecked"));
    click(&mut window.rt, SHOW_IGNORED);
    assert_eq!(window.host.take_ran(), [SHOW_IGNORED]);
    commit.set_show_ignored(true);
    window.settle();
    assert_eq!(pressed(&window).as_deref(), Some("checked"));
    let ignored = ["Ignored Files · 2 files", "  dist/", "  run.log · src"];
    assert_eq!(window.drawn(CHANGES)[6..], ignored);
    let look = Look::standard(false);
    assert_eq!(
        text_color(&window.rt, "run.log"),
        look.color(ColorRole::VcsIgnored)
    );
    let spoken = window.rows(CHANGES).pop().unwrap().description;
    assert_eq!(spoken.as_deref(), Some("Ignored by git"));

    // Enter and Space do nothing there; Left goes to the section, which it collapses then.
    commit.set_cursor(Some("ignored:src/run.log".into()));
    window.settle();
    focus(&mut window.rt, CHANGES);
    window.press(Key::Enter);
    window.press(Key::Text(" ".into()));
    assert!(window.host.take_ran().is_empty());
    window.press(Key::Left);
    assert_eq!(window.cursor().as_deref(), Some("section:ignored"));
    window.press(Key::Left);
    assert_eq!(window.drawn(CHANGES)[6..], ignored[..1]);

    commit.set_changes(Vec::new());
    window.settle();
    assert_eq!(window.drawn(CHANGES), ignored[..1]);
    commit.set_show_ignored(false);
    window.settle();
    assert!(found(&window.rt, "commit-changes-empty").is_some());
}

/// GT-29, GT-31: the menu of a new file has what git does with it, the one of an ignored file only Add; a changed file
/// has none of them.
#[test]
fn g6_gt29_the_menu_of_a_new_file() {
    let commit = with_ignored();
    commit.set_show_ignored(true);
    let mut window = open(&commit, TestShelf::default());
    let new = [ADD_SELECTED, IGNORE_SELECTED, EXCLUDE_SELECTED];
    let mut of = |id: &str| {
        right_click(&mut window.rt, &change_key(id));
        let menu = window.host.take_menu().into_iter();
        let mut shown: Vec<String> = menu.map(|(command, _)| command).collect();
        assert!(shown.contains(&SHOW_IGNORED.to_owned()), "{id}");
        shown.retain(|command| new.contains(&command.as_str()));
        shown
    };
    assert_eq!(of("file:notes.txt"), new);
    assert_eq!(of("section:untracked"), new);
    assert_eq!(of("ignored:src/run.log"), new[..1]);
    assert_eq!(of("file:src/core/b.ts"), [""; 0]);
}
