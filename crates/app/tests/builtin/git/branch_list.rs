//! The list Branches (G1, docs/decisions/0195) on real repositories: the recent branches of the log of HEAD, the tags,
//! Checkout Tag or Revision….

use webcyclone_core::api::commands::Argument;

use super::{
    branching::start_in,
    support::{Fixture, Running, Start},
};

const NAMED: &str = "git.checkout-revision-named";

fn go_to(running: &Running, typed: &str) {
    let typed = vec![Argument::new("text", typed)];
    running.command(NAMED, typed).unwrap();
}

/// The rows of the group Recent.
fn recent(running: &Running) -> Vec<String> {
    let picks = running.picks(None).into_iter();
    let recent = picks.filter_map(|pick| Some(pick.strip_prefix("[Recent] ")?.to_owned()));
    recent.collect()
}

/// G1: the branches the person was on are in Recent, the last one first, without the current one, without the ones that
/// are gone and each of them once; no more than five.
#[test]
fn g1_the_recent_branches_are_the_ones_of_the_log_of_head() {
    let fixture = Fixture::new();
    let root = fixture.repository("recent");
    for name in ["a", "b", "gone", "c", "d", "e", "f", "never"] {
        fixture.git(&root, &["branch", name]);
    }
    for name in ["a", "b", "gone", "c", "d", "e", "f", "c", "main"] {
        fixture.git(&root, &["switch", "-q", name]);
    }
    fixture.git(&root, &["branch", "-q", "-D", "gone"]);
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(recent(&running), ["c", "f", "e", "d", "b"]);
    let checkout = vec![Argument::new("branch", "refs/heads/never")];
    running.command("git.checkout", checkout).unwrap();
    assert_eq!(recent(&running), ["main — ★", "c", "f", "e", "d"]);
}

/// G1: HEAD goes to another branch without a checkout too, as at the end of a rebase: the branch that the last checkout
/// came to is before the one it left.
#[test]
fn g1_a_branch_that_was_come_to_is_before_the_one_that_was_left() {
    let fixture = Fixture::new();
    let root = fixture.repository("moved");
    for name in ["a", "b", "c"] {
        fixture.git(&root, &["branch", name]);
    }
    for name in ["a", "b"] {
        fixture.git(&root, &["switch", "-q", name]);
    }
    fixture.git(&root, &["symbolic-ref", "HEAD", "refs/heads/c"]);
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(recent(&running), ["b", "a", "main — ★"]);
}

/// G1: a repository without a commit has a list too: its actions.
#[test]
fn g1_a_repository_without_commits_has_the_actions() {
    let fixture = Fixture::new();
    let root = fixture.path("empty");
    std::fs::create_dir_all(&root).unwrap();
    fixture.git(&root, &["init", "-q", "-b", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    let picks = running.picks(None);
    assert_eq!(picks.len(), 6, "{picks:?}");
    assert!(picks.iter().all(|pick| pick.starts_with('!')), "{picks:?}");
}

/// G1, GT-03: a tag and a commit are checked out without a branch, also by what git calls them; the name of a branch is
/// checked out as the branch; what is none of them is asked for again with the reason, and git does not run.
#[test]
fn g1_a_tag_a_branch_or_a_commit_is_checked_out_by_its_name() {
    let fixture = Fixture::new();
    let root = fixture.repository("revision");
    fixture.git(&root, &["tag", "-a", "v1", "-m", "the first"]);
    let first = fixture.git(&root, &["rev-parse", "HEAD"]);
    fixture.commit(&root, "b.txt", "b\n", "second");
    let second = fixture.git(&root, &["rev-parse", "HEAD"]);
    fixture.git(&root, &["branch", "side"]);
    let running = start_in(&fixture, &root, Start::default());
    let at = || fixture.git(&root, &["rev-parse", "HEAD"]);

    running
        .command("git.checkout-revision", Vec::new())
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        ["ask-text git.checkout-revision-name \"\""]
    );
    go_to(&running, " v1 ");
    assert_eq!((fixture.head(&root), at()), ("HEAD".into(), first.clone()));
    go_to(&running, "side");
    assert_eq!(fixture.head(&root), "side");
    go_to(&running, &first[..10]);
    assert_eq!((fixture.head(&root), at()), ("HEAD".into(), first.clone()));
    go_to(&running, "main");
    go_to(&running, "main~1");
    assert_eq!((fixture.head(&root), at()), ("HEAD".into(), first.clone()));
    go_to(&running, "main");
    assert_eq!((fixture.head(&root), at()), ("main".into(), second));
    assert!(running.host.take_log().is_empty());
    assert!(running.told().is_empty());

    go_to(&running, "v9");
    go_to(&running, "--force");
    // It is there, and is no commit.
    go_to(&running, "HEAD^{tree}");
    go_to(&running, " ");
    assert_eq!(
        running.host.take_log(),
        [
            "ask-text git.checkout-revision-name \"v9\" error branches.errors.no-revision",
            "ask-text git.checkout-revision-name \"--force\" error branches.errors.no-revision",
            "ask-text git.checkout-revision-name \"HEAD^{tree}\" error branches.errors.no-revision",
            "ask-text git.checkout-revision-name \" \" error branches.errors.no-revision-typed",
        ]
    );
    assert_eq!(fixture.head(&root), "main", "git did not run");

    // From the list: the actions of a tag.
    let picks = running.picks(None);
    assert_eq!(picks.last().map(String::as_str), Some("[Tags] v1"));
    assert_eq!(
        running.picks(Some("refs/tags/v1")),
        [
            "Checkout",
            "New Branch from v1…",
            "New Branch from v1 without Checkout…",
            "New Worktree…",
            "Merge v1 into main",
            "Rebase main onto v1",
            "Push to Server",
            "Delete",
            "Delete on Server…",
            "Mark as Favorite",
        ]
    );
    let tag = vec![Argument::new("branch", "refs/tags/v1")];
    running.command("git.checkout", tag).unwrap();
    assert_eq!((fixture.head(&root), at()), ("HEAD".into(), first));
}

/// G1: Commit… of the list shows the window Commit with the focus and commits nothing.
#[test]
fn g1_commit_of_the_list_shows_the_window() {
    let fixture = Fixture::new();
    let root = fixture.repository("commit");
    super::support::write(&root.join("new.txt"), "new\n");
    let running = start_in(&fixture, &root, Start::default());
    let before = fixture.git(&root, &["rev-parse", "HEAD"]);
    running
        .command("git.show-commit-window", Vec::new())
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        ["show git.commit-window with focus"]
    );
    assert_eq!(fixture.git(&root, &["rev-parse", "HEAD"]), before);
}
