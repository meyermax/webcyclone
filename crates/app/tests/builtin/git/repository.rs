//! Where the repository of a project is and its state in one snapshot (GIT-1, GIT-7): the root of a repository,
//! a directory in it, a `git worktree`, a submodule, an empty repository, a detached HEAD, a project without a
//! repository, and one that appears and disappears while the project is open.

use std::fs;

use webcyclone_builtin_git::repository::{Head, Kind, Operation, Upstream};

use super::support::{Fixture, Start, start, write};

fn commit_of(fixture: &Fixture, root: &std::path::Path, revision: &str) -> String {
    fixture.git(root, &["rev-parse", revision])
}

/// GIT-1: the root of the project is the root of the repository.
#[test]
fn git1_the_repository_of_the_root_is_found_with_its_state() {
    let fixture = Fixture::new();
    let root = fixture.repository("app");
    let running = start(&root, Start::default());
    running.settled();
    let location = running.git.location().expect("a repository");
    assert_eq!(location.workdir, root);
    assert_eq!(location.git_dir, root.join(".git"));
    assert_eq!(location.common_dir, root.join(".git"));
    assert_eq!(location.kind, Kind::Main);
    assert_eq!(location.prefix, "");
    let snapshot = running.git.snapshot().unwrap();
    assert_eq!(
        snapshot.head,
        Head::Branch {
            name: "main".into(),
            commit: commit_of(&fixture, &root, "HEAD"),
        }
    );
    assert_eq!((snapshot.upstream, snapshot.operation), (None, None));
    let watched = running.vcs.watched.lock().unwrap().clone();
    assert_eq!(
        watched.last().unwrap(),
        &[root.join(".git").to_str().unwrap()]
    );
}

/// GIT-1: the project is a directory of a repository: the repository is above it, and only the files of the
/// project have statuses, by their paths in the project.
#[test]
fn git1_a_repository_above_the_project_is_found() {
    let fixture = Fixture::new();
    let repository = fixture.repository("monorepo");
    write(&repository.join("packages/app/src/main.ts"), "let a;\n");
    fixture.git(&repository, &["add", "."]);
    fixture.git(&repository, &["commit", "-q", "-m", "app"]);
    let project = repository.join("packages/app");
    write(&project.join("src/main.ts"), "let a = 1;\n");
    write(
        &repository.join("a.txt"),
        "changed outside of the project\n",
    );
    let running = start(&project, Start::default());
    running.settled();
    let location = running.git.location().unwrap();
    assert_eq!(location.workdir, repository);
    assert_eq!(location.prefix, "packages/app");
    running.statuses_become(&["src/main.ts modified"]);
    assert_eq!(
        running.base("src/main.ts").unwrap().unwrap().content,
        b"let a;\n"
    );
}

/// GIT-1: a working tree of `git worktree add` is a repository of its own: its HEAD and index are in the
/// directory of the worktree, the references in the common one, outside of the project; both are watched.
#[test]
fn git1_a_linked_worktree_is_found_with_both_of_its_directories() {
    let fixture = Fixture::new();
    let main = fixture.repository("main");
    let tree = fixture.path("feature");
    fixture.git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            tree.to_str().unwrap(),
        ],
    );
    let running = start(&tree, Start::default());
    running.settled();
    let location = running.git.location().unwrap();
    assert_eq!(location.kind, Kind::LinkedWorktree);
    assert_eq!(location.workdir, tree);
    assert_eq!(location.git_dir, main.join(".git/worktrees/feature"));
    assert_eq!(location.common_dir, main.join(".git"));
    let watched = running.vcs.watched.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        watched,
        [
            main.join(".git/worktrees/feature").to_str().unwrap(),
            main.join(".git").to_str().unwrap()
        ]
    );
    let Head::Branch { name, .. } = running.git.snapshot().unwrap().head else {
        panic!("on a branch");
    };
    assert_eq!(name, "feature");

    // A commit in the worktree moves its HEAD: the plugin hears it through the directory of the worktree.
    let bases = running
        .vcs
        .bases_changed
        .load(std::sync::atomic::Ordering::SeqCst);
    write(&tree.join("b.txt"), "b\n");
    fixture.git(&tree, &["add", "b.txt"]);
    fixture.git(&tree, &["commit", "-q", "-m", "in the worktree"]);
    running.bases_changed_reach(bases + 1);
    running.settled();
    let commit = commit_of(&fixture, &tree, "HEAD");
    assert_eq!(
        running.git.snapshot().unwrap().head.commit(),
        Some(commit.as_str())
    );
}

/// GIT-1: a submodule opened as a project is a repository of its own, its HEAD detached as `git submodule`
/// leaves it.
#[test]
fn git1_a_submodule_is_a_repository_of_its_own() {
    let fixture = Fixture::new();
    let library = fixture.repository("library");
    let superproject = fixture.repository("super");
    fixture.git(
        &superproject,
        &["submodule", "add", "-q", library.to_str().unwrap(), "lib"],
    );
    fixture.git(&superproject, &["commit", "-q", "-m", "a submodule"]);
    let project = superproject.join("lib");
    let running = start(&project, Start::default());
    running.settled();
    let location = running.git.location().unwrap();
    assert_eq!(location.kind, Kind::Submodule);
    assert_eq!(location.workdir, project);
    assert_eq!(location.git_dir, superproject.join(".git/modules/lib"));
    let head = running.git.snapshot().unwrap().head;
    assert!(
        matches!(head, Head::Branch { .. } | Head::Detached { .. }),
        "{head:?}"
    );
    assert_eq!(
        head.commit(),
        Some(commit_of(&fixture, &library, "HEAD").as_str())
    );
}

/// GIT-1: `git init` without a commit: a branch without commits, every file untracked, a file in the index new.
#[test]
fn git1_an_empty_repository_has_a_branch_without_commits() {
    let fixture = Fixture::new();
    let root = fixture.path("empty");
    fs::create_dir_all(&root).unwrap();
    fixture.git(&root, &["init", "-q", "-b", "main"]);
    write(&root.join("a.txt"), "a\n");
    write(&root.join("b.txt"), "b\n");
    fixture.git(&root, &["add", "b.txt"]);
    let running = start(&root, Start::default());
    running.settled();
    assert_eq!(
        running.git.snapshot().unwrap().head,
        Head::Unborn {
            name: "main".into()
        }
    );
    running.statuses_become(&["a.txt untracked", "b.txt added"]);
    let base = running
        .base("b.txt")
        .unwrap()
        .expect("new: every line is added");
    assert_eq!(
        (base.content.as_slice(), base.revision.as_str()),
        (&b""[..], "")
    );
    assert_eq!(
        running.base("a.txt").unwrap(),
        None,
        "not in the repository"
    );
}

/// GIT-1, GIT-7: a detached HEAD, as during a rebase or after `git checkout <commit>`.
#[test]
fn git1_a_detached_head_is_told() {
    let fixture = Fixture::new();
    let root = fixture.repository("detached");
    let first = commit_of(&fixture, &root, "HEAD");
    fixture.git(&root, &["checkout", "-q", "--detach", &first]);
    let running = start(&root, Start::default());
    running.settled();
    assert_eq!(
        running.git.snapshot().unwrap().head,
        Head::Detached { commit: first }
    );
}

/// GIT-1, GIT-5: the upstream of the branch and how far it is ahead and behind it; an upstream that is not
/// fetched yet has no counts.
#[test]
fn git1_the_upstream_and_how_far_ahead_and_behind() {
    let fixture = Fixture::new();
    let origin = fixture.path("origin.git");
    let seed = fixture.repository("seed");
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            "--bare",
            seed.to_str().unwrap(),
            origin.to_str().unwrap(),
        ],
    );
    let clone = fixture.path("clone");
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    // One commit on the server that the clone does not have, two of the clone that the server does not.
    write(&seed.join("theirs.txt"), "theirs\n");
    fixture.git(&seed, &["add", "theirs.txt"]);
    fixture.git(&seed, &["commit", "-q", "-m", "theirs"]);
    fixture.git(&seed, &["push", "-q", origin.to_str().unwrap(), "main"]);
    for name in ["one", "two"] {
        write(&clone.join(format!("{name}.txt")), name);
        fixture.git(&clone, &["add", "."]);
        fixture.git(&clone, &["commit", "-q", "-m", name]);
    }
    fixture.git(&clone, &["fetch", "-q"]);
    let running = start(&clone, Start::default());
    running.settled();
    assert_eq!(
        running.git.snapshot().unwrap().upstream,
        Some(Upstream {
            name: "origin/main".into(),
            ahead_behind: Some((2, 1)),
        })
    );

    // A branch whose upstream was never fetched.
    fixture.git(&clone, &["switch", "-q", "-c", "local"]);
    fixture.git(&clone, &["config", "branch.local.remote", "origin"]);
    fixture.git(
        &clone,
        &["config", "branch.local.merge", "refs/heads/local"],
    );
    running.settled();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let upstream = running.git.snapshot().unwrap().upstream;
        let expected = Upstream {
            name: "origin/local".into(),
            ahead_behind: None,
        };
        if upstream.as_ref() == Some(&expected) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{upstream:?}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// GIT-7: what waits to be continued or aborted: a merge, a rebase, a cherry-pick, a revert with conflicts.
#[test]
fn git7_an_operation_in_progress_is_told() {
    let fixture = Fixture::new();
    let root = fixture.repository("operations");
    fixture.git(&root, &["switch", "-q", "-c", "other"]);
    write(&root.join("a.txt"), "theirs\n");
    fixture.git(&root, &["commit", "-q", "-am", "theirs"]);
    let theirs = commit_of(&fixture, &root, "HEAD");
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), "ours\n");
    fixture.git(&root, &["commit", "-q", "-am", "ours"]);
    let running = start(&root, Start::default());
    running.settled();
    assert_eq!(running.git.snapshot().unwrap().operation, None);
    let operation_becomes = |expected: Option<Operation>| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let operation = running.git.snapshot().unwrap().operation;
            if operation == expected {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{operation:?}, expected {expected:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    for (start_it, expected, abort) in [
        (
            vec!["merge", "--no-edit", "other"],
            Operation::Merge,
            vec!["merge", "--abort"],
        ),
        (
            vec!["rebase", "other"],
            Operation::Rebase,
            vec!["rebase", "--abort"],
        ),
        (
            vec!["cherry-pick", theirs.as_str()],
            Operation::CherryPick,
            vec!["cherry-pick", "--abort"],
        ),
        (
            vec!["revert", "--no-edit", "HEAD~1"],
            Operation::Revert,
            vec!["revert", "--abort"],
        ),
    ] {
        let output = fixture.git_output(&root, &start_it);
        assert!(
            !output.status.success(),
            "{start_it:?} stops with a conflict"
        );
        operation_becomes(Some(expected));
        if expected != Operation::Revert {
            running.statuses_become(&["a.txt conflicted"]);
        }
        fixture.git(&root, &abort);
        operation_becomes(None);
    }
}

/// GIT-1, AR-4: a project without a repository reads nothing and watches its `.git`; `git init` there makes it
/// one, and removing `.git` makes it none again: no statuses, every base changed.
#[test]
fn git1_a_repository_that_appears_and_disappears_is_followed() {
    let fixture = Fixture::new();
    let root = fixture.path("plain");
    write(&root.join("a.txt"), "a\n");
    let running = start(&root, Start::default());
    running.settled();
    assert_eq!(running.git.location(), None);
    assert_eq!(running.git.snapshot(), None);
    assert!(
        running.vcs.statuses.lock().unwrap().is_empty(),
        "nothing to say"
    );
    let watched = running.vcs.watched.lock().unwrap().clone();
    assert_eq!(watched, [[root.join(".git").to_str().unwrap()]]);
    assert_eq!(running.base("a.txt").unwrap(), None);

    fixture.git(&root, &["init", "-q", "-b", "main"]);
    running.statuses_become(&["a.txt untracked"]);
    fixture.git(&root, &["add", "a.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "first"]);
    running.statuses_become(&[]);
    assert_eq!(running.git.location().unwrap().workdir, root);
    let bases = running
        .vcs
        .bases_changed
        .load(std::sync::atomic::Ordering::SeqCst);

    fs::remove_dir_all(root.join(".git")).unwrap();
    running.bases_changed_reach(bases + 1);
    running.settled();
    assert_eq!(running.git.location(), None);
    assert_eq!(running.statuses(), Vec::<String>::new());
    assert_eq!(running.base("a.txt").unwrap(), None);
}
