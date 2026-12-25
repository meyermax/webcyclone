//! A commit of some lines of a group (G5, GT-26, docs/decisions/0196) on real repositories.

use std::path::Path;

use webcyclone_builtin_git::{
    commit::{COMMIT, Check, Resolved, Said, group_keys},
    diff::{self, DiffKey, Difference, Lines},
    failure::Reason,
};
use webcyclone_core::testing::wait;

use super::{
    commit::{changes_become, commit, refused, start_on, status},
    support::{Fixture, Running, write},
};

fn difference(running: &Running, path: &str) -> Difference {
    let sides = wait(diff::source(&running.git).read(&DiffKey::for_commit(path))).unwrap();
    Difference::new(sides.old, sides.new)
}

/// Leaves out lines of the first group of a file, by their places in it.
fn leave_out(running: &Running, path: &str, old: &[usize], new: &[usize]) {
    let difference = difference(running, path);
    let keys = group_keys(&difference);
    let lines = Lines {
        old: old.iter().copied().collect(),
        new: new.iter().copied().collect(),
    };
    let of = (keys[0], &difference.groups()[0]);
    let commit = running.git.commit();
    commit.set_lines(path, &keys, of, &lines, false);
}

fn check(running: &Running, path: &str) -> Check {
    let state = running.git.commit().lock();
    let tree = state.tree.clone().unwrap_or_default();
    state.choice.check(tree.change(path).unwrap(), false)
}

fn in_head(fixture: &Fixture, root: &Path, path: &str) -> String {
    let output = fixture.git_output(root, &["show", &format!("HEAD:{path}")]);
    String::from_utf8(output.stdout).unwrap()
}

/// G5, GT-26: the commit has the chosen lines of a changed group in their places and the other group whole; what was left
/// out stays on the disk and out of the next commit until the person chooses it. What the person put into the index of
/// another file stays there.
#[test]
fn g5_gt26_the_chosen_lines_are_committed() {
    let fixture = Fixture::new();
    let root = fixture.repository("lines");
    fixture.commit(&root, "b.txt", "a\nb\nc\nd\ne\nf\n", "b");
    write(&root.join("b.txt"), "A\nB\nC\nd\ne\nF\n");
    write(&root.join("a.txt"), "staged\n");
    fixture.git(&root, &["add", "a.txt"]);
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "b.txt Modified"]);
    let window = running.git.commit();
    let a = window.lock().tree.clone().unwrap();
    window.lock().choice.set(a.change("a.txt").unwrap(), false);

    leave_out(&running, "b.txt", &[1], &[1]);
    assert_eq!(check(&running, "b.txt"), Check::Partial);
    let said = commit(&running, "Two lines of three", COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(in_head(&fixture, &root, "b.txt"), "A\nb\nC\nd\ne\nF\n");
    assert_eq!(in_head(&fixture, &root, "a.txt"), "one\ntwo\nthree\n");
    assert_eq!(status(&fixture, &root), ["M  a.txt", " M b.txt"]);

    running.settled();
    let left = difference(&running, "b.txt");
    window.seen_groups("b.txt", &group_keys(&left));
    assert_eq!(left.groups().len(), 1);
    assert_eq!(check(&running, "b.txt"), Check::Unchecked, "still out");
    window.set_group("b.txt", &group_keys(&left), group_keys(&left)[0], true);
    let said = commit(&running, "The rest", COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(in_head(&fixture, &root, "b.txt"), "A\nB\nC\nd\ne\nF\n");
}

/// G5: the lines go in the form of git: with the line breaks of the file, and a last line without one.
#[test]
fn g5_gt26_lines_of_crlf_and_without_the_last_line_break() {
    let fixture = Fixture::new();
    let root = fixture.repository("breaks");
    fixture.git(&root, &["config", "core.autocrlf", "false"]);
    fixture.commit(&root, "w.txt", "a\r\nb\r\n", "w");
    fixture.commit(&root, "n.txt", "a\nlast", "n");
    write(&root.join("w.txt"), "a\r\none\r\ntwo\r\nb\r\n");
    write(&root.join("n.txt"), "a\nlast\nmore\nend");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["n.txt Modified", "w.txt Modified"]);
    leave_out(&running, "w.txt", &[], &[1]);
    leave_out(&running, "n.txt", &[], &[1]);
    let said = commit(&running, "Lines", COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(in_head(&fixture, &root, "w.txt"), "a\r\none\r\nb\r\n");
    assert_eq!(in_head(&fixture, &root, "n.txt"), "a\nlast\nend");
}

/// G5: a group that was edited after its lines were chosen is not committed by a guess: the person chooses it again.
#[test]
fn g5_gt26_an_edited_group_waits_for_the_person() {
    let fixture = Fixture::new();
    let root = fixture.repository("edited");
    write(&root.join("a.txt"), "ONE\nTWO\nthree\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    leave_out(&running, "a.txt", &[0], &[0]);
    write(&root.join("a.txt"), "ONE!\nTWO\nthree\n");
    let failure = refused(commit(&running, "A guess", COMMIT));
    let files = vec!["a.txt".to_owned()];
    assert_eq!(failure.reason, Reason::GroupsChanged { files });
    assert_eq!(in_head(&fixture, &root, "a.txt"), "one\ntwo\nthree\n");

    let now = difference(&running, "a.txt");
    let keys = group_keys(&now);
    let window = running.git.commit();
    window.seen_groups("a.txt", &keys);
    assert_eq!(window.group("a.txt", keys[0]), Some(Resolved::Undecided));
}
