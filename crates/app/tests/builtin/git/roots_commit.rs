//! Commit and Push of several repositories of one project at once (G51, GT-179, docs/decisions/0199), with the `git` of the
//! test.

use std::path::Path;

use webcyclone_builtin_git::{commit::Said, failure::Reason, push};
use webcyclone_core::testing::{eventually, wait};

use super::{
    commit::{changes_become, commit, refused, start_on},
    network::{clone, reference, server},
    support::{Fixture, Running, write},
};

fn head(fixture: &Fixture, repository: &Path) -> String {
    fixture.git(repository, &["rev-parse", "HEAD"])
}

/// The subject of the last commit and the files of it.
fn last(fixture: &Fixture, repository: &Path) -> (String, Vec<String>) {
    let subject = fixture.git(repository, &["log", "-1", "--format=%s"]);
    let files = fixture.git(repository, &["show", "--name-only", "--format=", "HEAD"]);
    (subject, files.lines().map(str::to_owned).collect())
}

/// The other repositories in the window: the places and the changes of each.
fn elsewhere(running: &Running) -> Vec<(String, Vec<String>)> {
    let state = running.git.commit().lock();
    let others = state.elsewhere().iter().map(|other| {
        let changes = other.changes.iter();
        let changes = changes.map(|change| change.in_project.clone());
        (other.place.clone(), changes.collect())
    });
    others.collect()
}

fn elsewhere_becomes(running: &Running, expected: &[(&str, &[&str])]) {
    let expected: Vec<(String, Vec<String>)> = expected
        .iter()
        .map(|(place, changes)| {
            let changes = changes.iter().map(|path| (*path).to_owned());
            ((*place).to_owned(), changes.collect())
        })
        .collect();
    eventually(|| elsewhere(running) == expected);
}

/// GT-179: the changes of another repository are not in the commit until they are chosen; then each repository gets a
/// commit with the same message and its own files, and the person is told of both.
#[test]
fn g51_gt179_a_commit_in_each_repository() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    write(&root.join("a.txt"), "changed\n");
    write(&library.join("a.txt"), "changed\n");
    write(&library.join("new.txt"), "new\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    elsewhere_becomes(&running, &[("ui", &["ui/a.txt", "ui/new.txt"])]);
    let before = head(&fixture, &library);
    let said = commit(&running, "Only here", "git.commit");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(last(&fixture, &root).0, "Only here");
    assert_eq!(head(&fixture, &library), before, "nobody chose it");
    running.told();

    write(&root.join("a.txt"), "again\n");
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().toggle("section:in:ui");
    commit(&running, "In both\n\nWhy", "git.commit");
    let (own, there) = (last(&fixture, &root), last(&fixture, &library));
    assert_eq!(own, ("In both".to_owned(), vec!["a.txt".to_owned()]));
    let files = ["a.txt", "new.txt"].map(str::to_owned).to_vec();
    assert_eq!(there, ("In both".to_owned(), files));
    let short = |root: &Path| fixture.git(root, &["rev-parse", "--short", "HEAD"]);
    let told = format!(
        "git.committed-in-each: Committed in ui {}, shop {}: In both",
        short(&library),
        short(&root)
    );
    assert_eq!(running.the_told(), told, "the one inside is the first");
    assert_eq!(running.git.commit().lock().message, "");
    changes_become(&running, &[]);
    elsewhere_becomes(&running, &[]);
    let status = fixture.git(&library, &["status", "--porcelain"]);
    assert_eq!(status, "", "its index has what was committed");

    // Only there: the repository of the window has nothing to commit.
    write(&library.join("a.txt"), "once more\n");
    elsewhere_becomes(&running, &[("ui", &["ui/a.txt"])]);
    let before = head(&fixture, &root);
    running.git.commit().toggle("file:ui/a.txt");
    commit(&running, "Only there", "git.commit");
    assert_eq!(last(&fixture, &library).0, "Only there");
    assert_eq!(head(&fixture, &root), before);
}

/// GT-179: a repository that refuses ends the commit. What was made before it stays and is told about, the message stays
/// in the field, and the next commit is of the rest.
#[test]
fn g51_gt179_the_first_refusal_ends_it() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    write(&root.join("a.txt"), "changed\n");
    write(&library.join("a.txt"), "changed\n");
    fixture.hook(&root, "pre-commit", "echo 'not today'; exit 1");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    elsewhere_becomes(&running, &[("ui", &["ui/a.txt"])]);
    running.git.commit().toggle("file:ui/a.txt");
    let before = head(&fixture, &root);
    let failure = refused(commit(&running, "Both", "git.commit"));
    assert_eq!(failure.reason, Reason::HookRejected);
    assert!(failure.text.contains("not today"), "{failure:?}");
    assert_eq!(head(&fixture, &root), before);
    let there = head(&fixture, &library);
    assert_eq!(last(&fixture, &library).0, "Both");
    let told = running.the_told();
    let begins = "git.committed-in-part: Committed in ui ";
    assert!(
        told.starts_with(begins) && told.contains("and not in shop"),
        "{told}"
    );
    assert_eq!(running.git.commit().lock().message, "Both");
    elsewhere_becomes(&running, &[]);

    std::fs::remove_file(root.join(".git/hooks/pre-commit")).unwrap();
    running.command("git.commit", Vec::new()).unwrap();
    assert_eq!(last(&fixture, &root).0, "Both");
    assert_eq!(head(&fixture, &library), there, "not twice");
}

/// GT-179: a merge that waits in another repository is not committed from here.
#[test]
fn g51_gt179_a_merge_elsewhere_is_not_committed() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    let git = |arguments: &[&str]| fixture.git(&library, arguments);
    git(&["switch", "-q", "-c", "topic"]);
    fixture.commit(&library, "topic.txt", "topic\n", "topic");
    git(&["switch", "-q", "main"]);
    fixture.commit(&library, "main.txt", "main\n", "main");
    git(&["merge", "-q", "--no-commit", "--no-ff", "topic"]);
    write(&root.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    elsewhere_becomes(&running, &[("ui", &[])]);
    assert!(running.git.commit().lock().elsewhere()[0].waits);
    let before = head(&fixture, &library);
    running
        .command("git.include-all-in-commit", Vec::new())
        .unwrap();
    commit(&running, "Here", "git.commit");
    assert_eq!(last(&fixture, &root).0, "Here");
    assert_eq!(head(&fixture, &library), before);
}

/// GT-179: conflicts without a merge, as after a stash that did not fit, are of the repository they are in too.
#[test]
fn g51_gt179_conflicts_elsewhere_are_not_committed() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    write(&library.join("a.txt"), "stashed\n");
    fixture.git(&library, &["stash", "-q"]);
    fixture.commit(&library, "a.txt", "another\n", "another");
    let popped = fixture.git_output(&library, &["stash", "pop", "-q"]);
    assert!(!popped.status.success(), "it does not fit");
    write(&root.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    elsewhere_becomes(&running, &[("ui", &[])]);
    assert!(running.git.commit().lock().elsewhere()[0].waits);
}

/// GT-179, G40: what is known before git is asked is said of every repository, and nothing is committed: here the one
/// around is on no branch, and the one inside, which is the first, has no commit either.
#[test]
fn g51_gt179_the_checks_are_said_before_the_first_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    let library = fixture.repository("shop/ui");
    fixture.git(&root, &["switch", "-q", "--detach"]);
    write(&root.join("a.txt"), "changed\n");
    write(&library.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    elsewhere_becomes(&running, &[("ui", &["ui/a.txt"])]);
    running.git.commit().toggle("file:ui/a.txt");
    let before = [head(&fixture, &root), head(&fixture, &library)];
    let failure = refused(commit(&running, "Both", "git.commit"));
    assert!(
        matches!(failure.reason, Reason::Checks { .. }),
        "{failure:?}"
    );
    assert_eq!([head(&fixture, &root), head(&fixture, &library)], before);
    running.command("git.commit-anyway", Vec::new()).unwrap();
    let subjects = [&root, &library].map(|root| last(&fixture, root).0);
    assert_eq!(subjects, ["Both", "Both"]);
}

/// GT-179: Commit and Push sends the new commit of each repository, the ones inside of another first; one that has
/// nowhere to push is named. The window Push Commits reads the commits of the others and their files.
#[test]
fn g51_gt179_commit_and_push_of_several() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let second = fixture.path("library.git");
    let bare = ["init", "-q", "--bare", "-b", "main"];
    fixture.git(
        &fixture.top,
        &[&bare[..], &[second.to_str().unwrap()]].concat(),
    );
    let library = clone(&fixture, &second, "work/library");
    fixture.git(&library, &["switch", "-q", "-C", "main"]);
    fixture.commit(&library, "b.txt", "one\n", "first");
    fixture.git(&library, &["push", "-q", "-u", "origin", "main"]);
    let local = fixture.repository("work/local");
    let running = start_on(&fixture, &work);
    running.settled();
    let source = push::source(&running.git);
    assert_eq!(wait(source.beside()), [], "nothing to push anywhere");

    fixture.commit(&library, "b.txt", "two\n", "second");
    let plans = wait(source.beside());
    let subjects: Vec<&str> = plans[0]
        .commits
        .iter()
        .map(|it| it.subject.as_str())
        .collect();
    assert_eq!((plans.len(), subjects), (1, vec!["second"]));
    assert_eq!(
        (plans[0].name(), &*plans[0].branch),
        ("library".into(), "main")
    );
    let range = push::Range {
        oldest: plans[0].oldest.unwrap(),
        newest: plans[0].tip,
    };
    let files = wait(source.files(range)).unwrap();
    assert_eq!(files[0].path, "b.txt", "of the repository of the commit");

    for root in [&work, &local] {
        write(&root.join("a.txt"), "changed\n");
    }
    write(&library.join("b.txt"), "changed\n");
    changes_become(&running, &["a.txt Modified"]);
    elsewhere_becomes(
        &running,
        &[("library", &["library/b.txt"]), ("local", &["local/a.txt"])],
    );
    running.told();
    running
        .command("git.include-all-in-commit", Vec::new())
        .unwrap();
    commit(&running, "Everywhere", "git.commit-and-push");
    running.operated();
    let there = |origin: &Path| reference(&fixture, origin, "refs/heads/main");
    assert_eq!(there(&origin), Some(head(&fixture, &work)));
    assert_eq!(there(&second), Some(head(&fixture, &library)));
    assert_eq!(last(&fixture, &local).0, "Everywhere");
    let told = running.told();
    let has = |begins: &str| told.iter().any(|told| told.starts_with(begins));
    assert!(
        has("git.pushed-others: Pushed: library (main → origin/main)"),
        "{told:?}"
    );
    assert!(has("git.pushed: "), "{told:?}");
    assert!(has("git.nowhere-to-push: Not pushed: local."), "{told:?}");
}

/// GT-179: Push of several repositories goes on after one that the server refuses, and says which and why.
#[test]
fn g51_gt179_a_push_that_is_refused_is_named() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let library = clone(&fixture, &origin, "work/library");
    fixture.commit(&work, "one.txt", "1\n", "one");
    fixture.commit(&library, "two.txt", "2\n", "two");
    let theirs = clone(&fixture, &origin, "theirs");
    fixture.commit(&theirs, "three.txt", "3\n", "three");
    fixture.git(&theirs, &["push", "-q", "origin", "HEAD:refs/heads/other"]);
    fixture.git(&library, &["branch", "-q", "-m", "other"]);
    let running = start_on(&fixture, &work);
    running.settled();
    let source = push::source(&running.git);
    let order = |plan: push::Plan| push::Order {
        repository: plan.repository,
        branch: plan.branch,
        target: plan.goes.unwrap().target,
        up_to: None,
    };
    let own = order(wait(source.plan("", None)).unwrap());
    let mut there = order(wait(source.beside()).remove(0));
    there.target.branch = "refs/heads/other".into();
    there.target.as_configured = false;
    source.push_each(vec![own, there]);
    running.operated();
    let main = reference(&fixture, &origin, "refs/heads/main");
    assert_eq!(main, Some(head(&fixture, &work)));
    let other = reference(&fixture, &origin, "refs/heads/other");
    assert_eq!(other, Some(head(&fixture, &theirs)), "nothing is replaced");
    let told = running.told();
    let refused = told
        .iter()
        .find(|told| told.starts_with("git.others-not-pushed: Not pushed: library. Git says: "));
    assert!(refused.is_some(), "{told:?}");
    assert!(
        told.iter().any(|told| told.starts_with("git.pushed: ")),
        "{told:?}"
    );
}
