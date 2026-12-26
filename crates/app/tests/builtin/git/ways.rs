//! Merge…, Rebase… and Pull… with options, a checkout of a branch that went apart from the local one, and the reset to the
//! tracked branch (G33, docs/decisions/0195), on real repositories.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{branch_actions, history, ways};
use webcyclone_core::api::commands::Argument;

use super::{
    branching::start_in,
    network::server,
    support::{Fixture, Running, Start},
};

fn join(running: &Running, kind: &str, branch: &str, way: &str) -> String {
    let args = [("branch", branch), ("kind", kind), ("way", way)];
    let args = args.map(|(name, value)| Argument::new(name, value));
    running.command(ways::JOIN, args.into()).unwrap();
    running.the_told()
}

fn subjects(fixture: &Fixture, root: &Path, range: &str) -> String {
    let log = fixture.git(root, &["log", "--format=%s", range]);
    log.lines().collect::<Vec<_>>().join(", ")
}

/// `main`, and `side` one commit further.
fn ahead(fixture: &Fixture) -> PathBuf {
    let root = fixture.repository("ways");
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    fixture.commit(&root, "s.txt", "s\n", "of side");
    fixture.git(&root, &["switch", "-q", "main"]);
    root
}

/// G33, GT-161: Merge… asks for a branch, then for the way; each way does what its option says.
#[test]
fn g33_gt161_the_ways_of_a_merge() {
    let fixture = Fixture::new();
    let root = ahead(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let side = "refs/heads/side";
    running.command(ways::MERGE, Vec::new()).unwrap();
    let branch = vec![Argument::new("branch", side)];
    running.command(ways::MERGE, branch).unwrap();
    assert_eq!(
        running.host.take_log(),
        [
            "show-list git.branches-to-join merge center",
            "show-list git.ways-to-join merge refs/heads/side center",
        ]
    );
    assert_eq!(
        running.list(ways::BRANCHES, Some("merge")),
        ["[Local] side -> git.merge-with-options"]
    );
    let rows = running.list(ways::WAYS, Some("merge refs/heads/side"));
    assert_eq!(rows.len(), 5, "{rows:?}");
    assert_eq!(rows[0], "Merge -> git.join-branch");

    let back = || fixture.git(&root, &["reset", "-q", "--hard", "HEAD@{1}"]);
    assert_eq!(
        join(&running, "merge", side, "squash"),
        "git.squashed: The changes of side are in the working tree and in the index. Commit them: there is no merge \
         commit"
    );
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "A  s.txt");
    fixture.git(&root, &["reset", "-q", "--hard"]);

    let told = join(&running, "merge", side, "no-ff");
    assert_eq!(told, "git.merged: Merged side into main");
    let parents = fixture.git(&root, &["log", "-1", "--format=%P"]);
    assert_eq!(parents.split(' ').count(), 2, "a commit of its own");
    back();

    let told = join(&running, "merge", side, "no-commit");
    assert!(told.starts_with("git.merged-not-committed:"), "{told}");
    assert!(root.join(".git/MERGE_HEAD").exists());
    fixture.git(&root, &["merge", "--abort"]);

    fixture.commit(&root, "m.txt", "m\n", "of main");
    running.settled();
    assert_eq!(
        join(&running, "merge", side, "ff-only"),
        "git.not-fast-forward: main cannot just move forward to side: it has commits of its own"
    );
    assert_eq!(subjects(&fixture, &root, "side..main"), "of main");
}

/// G33, GT-162: Rebase… moves the branches that point at the rebased commits, folds the commits that repair others and
/// keeps the merges, each when that way is chosen.
#[test]
fn g33_gt162_a_rebase_with_an_option() {
    let fixture = Fixture::new();
    let root = ahead(&fixture);
    fixture.commit(&root, "m.txt", "m\n", "of main");
    fixture.git(&root, &["switch", "-q", "-c", "topic", "main~1"]);
    fixture.commit(&root, "t.txt", "1\n", "first");
    fixture.git(&root, &["branch", "half"]);
    fixture.commit(&root, "t.txt", "2\n", "second");
    let running = start_in(&fixture, &root, Start::default());
    let told = join(&running, "rebase", "refs/heads/main", "update-refs");
    assert_eq!(told, "git.rebased: Rebased topic onto main");
    assert_eq!(subjects(&fixture, &root, "main..half"), "first");
    assert_eq!(subjects(&fixture, &root, "main..topic"), "second, first");

    fixture.commit(&root, "t.txt", "3\n", "fixup! second");
    running.settled();
    let told = join(&running, "rebase", "refs/heads/main", "autosquash");
    assert_eq!(told, "git.rebased: Rebased topic onto main");
    assert_eq!(subjects(&fixture, &root, "main..topic"), "second, first");
    assert_eq!(fixture.git(&root, &["show", "topic:t.txt"]), "3");

    fixture.git(&root, &["switch", "-q", "-c", "part", "half"]);
    fixture.commit(&root, "p.txt", "p\n", "of part");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "n.txt", "n\n", "of main again");
    fixture.git(&root, &["switch", "-q", "topic"]);
    fixture.git(&root, &["merge", "-q", "--no-edit", "part"]);
    running.settled();
    let told = join(&running, "rebase", "refs/heads/main", "rebase-merges");
    assert_eq!(told, "git.rebased: Rebased topic onto main");
    let merges = ["log", "--merges", "--format=%s", "main..topic"];
    assert_eq!(
        fixture.git(&root, &merges),
        "Merge branch 'part' into topic"
    );
    let base = fixture.git(&root, &["merge-base", "main", "topic"]);
    assert_eq!(base, fixture.git(&root, &["rev-parse", "main"]));
}

/// A branch `topic` that has a commit here and another one on the server, while `main` is checked out.
fn went_apart(fixture: &Fixture) -> PathBuf {
    let (_, work) = server(fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&work, "t.txt", "t\n", "theirs");
    fixture.git(&work, &["push", "-q", "-u", "origin", "topic"]);
    fixture.git(&work, &["reset", "-q", "--hard", "main"]);
    fixture.commit(&work, "o.txt", "o\n", "ours");
    fixture.git(&work, &["switch", "-q", "main"]);
    work
}

/// G33, GT-08, GT-19: a checkout of a branch of the remote whose local branch went another way asks what is meant; the
/// local commits are dropped after a question that names them, and Undo brings them back.
#[test]
fn g33_gt08_a_branch_that_went_apart_is_asked_about() {
    let fixture = Fixture::new();
    let work = went_apart(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    let theirs = "refs/remotes/origin/topic";
    let checkout = vec![Argument::new("branch", theirs)];
    running.command("git.checkout", checkout).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["show-list git.checkout-of-existing refs/remotes/origin/topic center"]
    );
    assert_eq!(fixture.head(&work), "main", "nothing is done yet");
    assert_eq!(
        running.list(ways::EXISTING, Some(theirs)),
        [
            "Checkout topic as it is -> git.checkout",
            "Checkout topic and rebase it onto origin/topic -> git.checkout-rebased",
            "Checkout topic and drop its own commits… -> git.reset-to-remote-branch",
        ]
    );

    let args = vec![
        Argument::new("branch", "topic"),
        Argument::new("theirs", theirs),
    ];
    running.command(ways::TAKE_THEIRS, args).unwrap();
    let id = |name: &str| fixture.git(&work, &["rev-parse", name]);
    let (ours_at, theirs_at) = (id("topic"), id(theirs));
    assert_eq!(
        running.host.take_log(),
        [format!(
            "confirm git.confirm-reset-to-remote branch=topic theirs=origin/topic count=1 commits=ours -> \
             git.reset-to-remote-confirmed branch=topic theirs={theirs} ours-at={ours_at} theirs-at={theirs_at}"
        )]
    );
    assert_eq!(id("topic"), ours_at);
    let answer = [
        ("branch", "topic"),
        ("theirs", theirs),
        ("ours-at", &ours_at),
        ("theirs-at", &theirs_at),
    ];
    let answer = answer.map(|(name, value)| Argument::new(name, value));
    running.confirmed(ways::CONFIRM, answer.into()).unwrap();
    assert!(running.the_told().starts_with("git.reset-done:"));
    assert_eq!(
        (fixture.head(&work), id("topic")),
        ("topic".into(), theirs_at)
    );
    running.command(history::GO_BACK, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.went-back:"));
    assert_eq!(id("topic"), ours_at);

    // From the tree, of the branch that is checked out: the same question.
    let element = vec![Argument::new("element", "refs/heads/topic")];
    let command = branch_actions::RESET_TO_TRACKED;
    running.command(command, element).unwrap();
    let log = running.host.take_log();
    assert!(
        log[0].starts_with("confirm git.confirm-reset-to-remote"),
        "{log:?}"
    );

    let args = vec![
        Argument::new("branch", "refs/heads/topic"),
        Argument::new("theirs", "origin/topic"),
    ];
    running.command(ways::CHECKOUT_REBASED, args).unwrap();
    assert!(running.the_told().starts_with("git.rebased:"));
    assert_eq!(subjects(&fixture, &work, "main..topic"), "ours, theirs");
}

/// G33, GT-07, GT-160: a branch of the remote is fetched and comes into the current one, by a rebase and by a merge.
#[test]
fn g33_gt07_a_pull_of_another_branch() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    fixture.git(&work, &["push", "-q", "origin", "main:side"]);
    let other = fixture.path("other");
    let (from, to) = (origin.to_str().unwrap(), other.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", "-b", "side", from, to]);
    let send = |name: &str| {
        fixture.commit(&other, name, "1\n", name);
        fixture.git(&other, &["push", "-q", "origin", "side"]);
    };
    fixture.commit(&work, "own.txt", "own\n", "own");
    let running = start_in(&fixture, &work, Start::default());
    let side = "refs/remotes/origin/side";
    send("first");
    let element = || vec![Argument::new("element", side)];
    let pull = |command: &str| {
        running.command(command, element()).unwrap();
        running.the_told()
    };
    assert_eq!(
        pull(branch_actions::PULL_REBASE),
        "git.rebased: Rebased main onto origin/side"
    );
    let ours = "origin/main..main";
    assert_eq!(subjects(&fixture, &work, ours), "own, first");
    send("second");
    assert_eq!(
        pull(branch_actions::PULL_MERGE),
        "git.merged: Merged origin/side into main"
    );
    assert!(work.join("second").exists());
    // From the list of the ways it is fetched too.
    send("third");
    assert_eq!(
        join(&running, "pull", side, "merge"),
        "git.merged: Merged origin/side into main"
    );
    assert!(work.join("third").exists());
    assert_eq!(
        join(&running, "pull", side, "merge"),
        "git.merge-up-to-date: main has every commit of origin/side already"
    );
}
