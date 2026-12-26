//! Apply Patch in the window Commit (G42, GT-66, GT-67, docs/decisions/0196).

use std::collections::HashSet;

use super::*;
use crate::patch::{APPLY_CHOSEN, CANCEL, COPY, CREATE, PREVIEW, applying::Applying, parse::parse};

const PATCH: &str = "\
--- a/lib/src/a.ts
+++ b/lib/src/a.ts
@@ -1 +1 @@
-a
+b
--- /dev/null
+++ b/lib/src/new.ts
@@ -0,0 +1 @@
+new
--- a/lib/gone.ts
+++ /dev/null
@@ -1 +0,0 @@
-gone
";

fn applying() -> (Arc<Commit>, Opened) {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    focus(&mut window.rt, CHANGES);
    let known = ["src/a.ts", "README.md"].map(str::to_owned);
    commit.set_patch(Some(Applying::of(parse(PATCH), HashSet::from(known))));
    window.settle();
    (commit, window)
}

fn chosen(commit: &Commit) -> Vec<String> {
    let state = commit.lock();
    let applying = state.patch.as_ref().expect("the files are chosen");
    let strip = applying.strip();
    let chosen = applying.chosen();
    chosen
        .map(|file| file.path(strip, false).to_owned())
        .collect()
}

/// GT-67: the files of the patch stand in the place of the changes with the focus and their flags; a file that is not where
/// the patch wants it says so. Apply is off with none, Enter shows the file, Escape is Cancel.
#[test]
fn g42_gt67_the_files_of_a_patch() {
    let (commit, mut window) = applying();
    assert!(element(&window.rt, PATCH_LIST).focused);
    assert!(found(&window.rt, CHANGES).is_none() && found(&window.rt, MESSAGE).is_none());
    let rows = window.drawn(PATCH_LIST);
    assert_eq!(rows.len(), 3);
    assert!(rows[0].contains("a.ts") && !rows[0].contains("no such file"));
    assert!(rows[1].contains("new.ts") && !rows[1].contains("there is"));
    assert!(rows[2].contains("gone.ts") && rows[2].contains("no such file"));
    let all = ["src/a.ts", "src/new.ts", "gone.ts"];
    assert_eq!(
        chosen(&commit),
        all,
        "the first two directories are not ours"
    );
    window.press(Key::Down);
    window.press(Key::Text(" ".into()));
    assert_eq!(chosen(&commit), [all[0], all[2]]);
    assert_eq!(is_checked(&window.rt, PATCH_ALL).as_deref(), Some("mixed"));
    click(&mut window.rt, &patch_check_key(1));
    assert_eq!(chosen(&commit), all);
    window.press(Key::Enter);
    click(&mut window.rt, APPLY_CHOSEN);
    // The button took the focus.
    focus(&mut window.rt, PATCH_LIST);
    window.press(Key::Escape);
    click(&mut window.rt, CANCEL);
    assert_eq!(
        window.host.take_ran(),
        [PREVIEW, APPLY_CHOSEN, CANCEL, CANCEL]
    );
    click(&mut window.rt, PATCH_ALL);
    assert!(chosen(&commit).is_empty());
    assert!(is_off(&window.rt, APPLY_CHOSEN));
    focus(&mut window.rt, PATCH_LIST);
    commit.set_patch(None);
    window.settle();
    assert!(element(&window.rt, CHANGES).focused);
    assert!(found(&window.rt, PATCH_LIST).is_none());
}

/// GT-67: the person says another number of directories, never so many that a file has no name; a reversed patch deletes what
/// it added.
#[test]
fn g42_gt67_the_directories_and_the_reverse() {
    let (commit, mut window) = applying();
    let said = |window: &Opened| element(&window.rt, STRIP).text.unwrap_or_default();
    let applying = |commit: &Commit| commit.lock().patch.clone().unwrap();
    assert_eq!(said(&window), "Leading directories left out: 2");
    assert!(applying(&commit).fits(0));
    click(&mut window.rt, STRIP_LESS);
    assert_eq!(said(&window), "Leading directories left out: 1");
    assert_eq!(chosen(&commit)[0], "lib/src/a.ts");
    assert!(!applying(&commit).fits(0));
    for _ in 0..3 {
        click(&mut window.rt, STRIP_MORE);
    }
    assert_eq!(applying(&commit).strip(), 2, "`a/lib/gone.ts` has no more");
    click(&mut window.rt, REVERSED);
    assert_eq!(is_checked(&window.rt, REVERSED).as_deref(), Some("checked"));
    let kinds = [0, 1, 2].map(|index| applying(&commit).kind(index));
    use crate::patch::parse::PatchKind::{Added, Deleted, Modified};
    assert_eq!(kinds, [Modified, Deleted, Added]);
    let fits = [0, 1, 2].map(|index| applying(&commit).fits(index));
    assert_eq!(fits, [true, false, true]);
    // The file that the patch adds is there already.
    let known = ["src/a.ts", "src/new.ts"].map(str::to_owned);
    let applying = Applying::of(parse(PATCH), HashSet::from(known));
    let fits = [0, 1, 2].map(|index| applying.fits(index));
    assert_eq!(fits, [true, false, false]);
}

/// G42: files are chosen for one thing at a time.
#[test]
fn g42_a_rollback_and_a_patch_are_not_chosen_at_once() {
    use crate::commit::choosing::Choosing;
    let (commit, mut window) = applying();
    let change = change("README.md", Kind::Added);
    commit.choose_for_rollback(Some(Choosing::of(vec![change.clone()])));
    window.settle();
    assert!(commit.lock().patch.is_none());
    assert!(element(&window.rt, ROLLBACK_LIST).focused);
    commit.set_patch(Some(Applying::of(parse(PATCH), HashSet::new())));
    window.settle();
    assert!(commit.lock().rollback.is_none());
    assert!(element(&window.rt, PATCH_LIST).focused);
}

/// GT-66: the menu of the changes has the two items, gray for a row without changes.
#[test]
fn g42_gt66_a_patch_in_the_menu_of_the_changes() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    right_click(&mut window.rt, &change_key("file:src/core/b.ts"));
    let menu = window.host.take_menu().into_iter();
    let mut own = menu.filter(|(command, _)| [CREATE, COPY].contains(&command.as_str()));
    assert_eq!(own.next(), Some((CREATE.to_owned(), true)));
    assert_eq!(own.next(), Some((COPY.to_owned(), true)));
}
