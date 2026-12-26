//! The changes of the other repositories in the window Commit (G51, GT-179, docs/decisions/0199).

use super::*;
use crate::commit::elsewhere::Elsewhere;

fn library() -> Elsewhere {
    let in_it = |path: &str, kind| Change {
        path: path.into(),
        ..change(&format!("ui/{path}"), kind)
    };
    Elsewhere {
        place: "ui".into(),
        name: "ui".into(),
        changes: vec![
            in_it("src/b.ts", Kind::Modified),
            in_it("new.ts", Kind::Untracked),
        ],
        waits: false,
    }
}

/// GT-179: another repository is a section with its name under the ones of the repository of the window, which are told
/// apart by its name then. Space chooses a file or all of them, Enter shows the difference of a file.
#[test]
fn g51_gt179_the_sections_of_the_repositories() {
    let commit = Commit::new();
    commit.set_changes(vec![change("a.ts", Kind::Modified)]);
    commit.set_elsewhere(Some("shop".into()), vec![library()]);
    let mut window = open(&commit, TestShelf::default());
    assert_eq!(
        window.drawn(CHANGES),
        [
            "[x] Changes · 1 file, shop",
            "  [x] a.ts",
            "[ ] ui · 2 files",
            "  [ ] b.ts · src",
            "  [ ] new.ts",
        ]
    );
    commit.set_cursor(Some("file:ui/src/b.ts".into()));
    window.settle();
    window.space();
    assert_eq!(window.describe(), "2 of 3 at \"file:ui/src/b.ts\"");
    assert_eq!(window.drawn(CHANGES)[2], "[-] ui · 2 files");
    window.press(Key::Enter);
    assert_eq!(window.host.take_ran(), [SHOW_COMMIT_DIFF]);
    window.press(Key::Left);
    assert_eq!(window.cursor().as_deref(), Some("section:in:ui"));
    window.space();
    assert_eq!(window.drawn(CHANGES)[2], "[x] ui · 2 files");
    window.press(Key::Left);
    assert_eq!(window.drawn(CHANGES).len(), 3, "collapsed");

    // Nothing is changed in the repository of the window: the others are there still.
    commit.set_changes(Vec::new());
    window.settle();
    assert_eq!(window.drawn(CHANGES), ["[x] ui · 2 files"]);
    commit.set_elsewhere(None, Vec::new());
    window.settle();
    assert!(window.drawn(CHANGES).is_empty(), "the words are there");
}

/// GT-179: a repository where a merge waits has no flag, and says what to do.
#[test]
fn g51_gt179_a_repository_that_waits_has_no_flag() {
    let commit = Commit::new();
    commit.set_changes(vec![change("a.ts", Kind::Modified)]);
    let waits = Elsewhere {
        changes: Vec::new(),
        waits: true,
        ..library()
    };
    commit.set_elsewhere(Some("shop".into()), vec![waits]);
    let window = open(&commit, TestShelf::default());
    assert_eq!(
        window.drawn(CHANGES)[2],
        "ui · Conflicts or an unfinished operation: choose this repository to end it"
    );
}
