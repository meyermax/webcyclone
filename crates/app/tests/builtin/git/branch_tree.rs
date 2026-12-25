//! The actions of the tree of the branches of the window Git (UI-24, step 6b, docs/decisions/0149) on real
//! repositories: what the tree reads, the new operations — Checkout and Rebase onto the current branch, Checkout and
//! Update, Update and Push of a branch that is not the current one, Rename — with their refusals, Compare with Current
//! as the log of either, the files that differ from the working tree and their difference; an action without a branch.
//! The branch comes as the parameter `element`, as the tree, its menu and its keys give it.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{
    branch_actions as actions,
    branch_options::{TRACK, TRACKED_BRANCHES, UNTRACK_RENAMED},
    branch_tree::{Current, Listing},
    log::{self, Fed, Filter, TreeRequest},
    push,
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start},
};

fn element(name: &str) -> Vec<Argument> {
    vec![Argument::new("element", name)]
}

/// A bare repository `origin.git` with `main` of a seed, and a clone of it, `work`.
fn server(fixture: &Fixture) -> (PathBuf, PathBuf) {
    let seed = fixture.repository("seed");
    let origin = fixture.path("origin.git");
    let (seed, origin_text) = (
        seed.to_str().unwrap().to_owned(),
        origin.to_str().unwrap().to_owned(),
    );
    fixture.git(
        &fixture.top,
        &["clone", "-q", "--bare", &seed, &origin_text],
    );
    let work = clone(fixture, &origin, "work");
    (origin, work)
}

fn clone(fixture: &Fixture, origin: &Path, name: &str) -> PathBuf {
    let path = fixture.path(name);
    let (origin, to) = (origin.to_str().unwrap(), path.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", origin, to]);
    path
}

fn id(fixture: &Fixture, root: &Path, name: &str) -> String {
    fixture.git(root, &["rev-parse", name])
}

fn refs(running: &Running) -> Listing {
    let source = log::source(&running.git);
    wait(source.branches())
        .expect("a repository")
        .expect("read")
}

/// The ids of the commits of the log of a filter, as the window reads them.
fn log_of(running: &Running, filter: &Filter) -> Vec<String> {
    let source = log::source(&running.git);
    let reading = source.read(filter);
    let mut ids = Vec::new();
    while let Some(fed) = wait(reading.next()) {
        match fed {
            Fed::Part(part) => ids.extend(part.commits.iter().map(|commit| commit.id.to_string())),
            Fed::Failed(reason) => panic!("{reason}"),
            _ => {}
        }
    }
    ids
}

/// UI-24: what the tree reads: HEAD, the local branches with their upstreams and the commits behind and ahead, the
/// branches of the remotes, the remotes, the tags; HEAD on a commit is its short id.
#[test]
fn ui24_the_tree_reads_the_references() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    fixture.git(&work, &["tag", "v1.0"]);
    fixture.git(&work, &["branch", "feature/a"]);
    fixture.commit(&work, "b.txt", "b\n", "ahead");
    let running = start_in(&fixture, &work, Start::default());
    let refs = refs(&running);
    assert_eq!(refs.current, Current::Branch("main".into()));
    let local: Vec<_> = refs
        .local
        .iter()
        .map(|branch| {
            (
                branch.name.as_str(),
                branch.upstream.as_deref(),
                branch.ahead_behind,
            )
        })
        .collect();
    assert_eq!(
        local,
        [
            ("feature/a", None, None),
            ("main", Some("origin/main"), Some((1, 0)))
        ]
    );
    let remote: Vec<_> = refs
        .remote
        .iter()
        .map(|branch| branch.name.as_str())
        .collect();
    assert_eq!(remote, ["origin/main"]);
    assert_eq!(refs.remotes, ["origin"]);
    assert_eq!(refs.tags, ["v1.0"]);
    fixture.git(&work, &["switch", "-q", "--detach", "HEAD~1"]);
    running.settled();
    let short = id(&fixture, &work, "HEAD")[..8].to_owned();
    assert_eq!(self::refs(&running).current, Current::Detached(short));
}

/// UI-24: Checkout and Rebase onto the current branch: the branch is checked out and its commits are on top of the one
/// that was current; with conflicts the rebase stops as a rebase does; not on the current branch itself, not on a branch
/// of a remote.
#[test]
fn ui24_checkout_and_rebase_onto_the_current_branch() {
    let fixture = Fixture::new();
    let root = fixture.repository("rebase");
    fixture.git(&root, &["switch", "-q", "-c", "feature"]);
    fixture.commit(&root, "f.txt", "f\n", "feature");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "m.txt", "m\n", "main");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(actions::CHECKOUT_REBASE, element("refs/heads/main"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.same-as-current: It is the current branch: choose another one"
    );
    running
        .command(actions::CHECKOUT_REBASE, element("refs/heads/feature"))
        .unwrap();
    assert_eq!(running.the_told(), "git.rebased: Rebased feature onto main");
    assert_eq!(fixture.head(&root), "feature");
    assert_eq!(
        id(&fixture, &root, "feature~1"),
        id(&fixture, &root, "main")
    );

    // A conflict: the same file on both sides.
    fixture.git(&root, &["switch", "-q", "-c", "other", "main~1"]);
    fixture.commit(&root, "m.txt", "theirs\n", "other");
    fixture.git(&root, &["switch", "-q", "main"]);
    running.settled();
    running
        .command(actions::CHECKOUT_REBASE, element("refs/heads/other"))
        .unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.conflict-rebase: The rebase stopped with conflicts in m.txt"),
        "{told}"
    );
}

/// UI-24: Update of a branch that is not the current one moves it forward to its upstream and leaves HEAD where it is;
/// again it is up to date; a branch that went another way is refused and kept; one without an upstream says so; the
/// current one is updated as Update Project does.
#[test]
fn ui24_update_of_a_branch_that_is_not_the_current_one() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let other = clone(&fixture, &origin, "other");
    fixture.git(&other, &["switch", "-q", "-c", "feature"]);
    fixture.commit(&other, "f.txt", "f\n", "feature one");
    fixture.git(&other, &["push", "-q", "-u", "origin", "feature"]);
    fixture.git(&work, &["fetch", "-q"]);
    fixture.git(&work, &["branch", "feature", "--track", "origin/feature"]);
    fixture.commit(&other, "f.txt", "f2\n", "feature two");
    fixture.commit(&other, "f.txt", "f3\n", "feature three");
    fixture.git(&other, &["push", "-q", "origin", "feature"]);
    let running = start_in(&fixture, &work, Start::default());
    running
        .command(actions::UPDATE, element("refs/heads/feature"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.branch-updated: Updated feature from origin/feature. Commits: 2"
    );
    assert_eq!(fixture.head(&work), "main", "HEAD stays");
    assert_eq!(
        id(&fixture, &work, "refs/heads/feature"),
        id(&fixture, &other, "HEAD")
    );
    assert_eq!(
        id(&fixture, &work, "refs/remotes/origin/feature"),
        id(&fixture, &other, "HEAD"),
        "the branch of the remote is fetched too"
    );
    running
        .command(actions::UPDATE, element("refs/heads/feature"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.branch-up-to-date: feature is up to date with origin/feature"
    );

    // Both sides have commits of their own.
    fixture.git(&work, &["switch", "-q", "feature"]);
    fixture.commit(&work, "mine.txt", "m\n", "mine");
    fixture.git(&work, &["switch", "-q", "main"]);
    fixture.commit(&other, "f.txt", "f4\n", "theirs");
    fixture.git(&other, &["push", "-q", "origin", "feature"]);
    let mine = id(&fixture, &work, "refs/heads/feature");
    running.settled();
    running
        .command(actions::UPDATE, element("refs/heads/feature"))
        .unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with(
            "git.failed.update-diverged: feature and its upstream went different ways"
        ),
        "{told}"
    );
    assert_eq!(id(&fixture, &work, "refs/heads/feature"), mine, "kept");

    // Without an upstream.
    fixture.git(&work, &["branch", "lonely"]);
    running.settled();
    running
        .command(actions::UPDATE, element("refs/heads/lonely"))
        .unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.not-pushed-yet: The branch lonely is not on origin yet"),
        "{told}"
    );

    // The current one: Update Project.
    fixture.commit(&other, "o.txt", "o\n", "on main");
    fixture.git(&other, &["push", "-q", "origin", "HEAD:main"]);
    running
        .command(actions::UPDATE, element("refs/heads/main"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.pulled: The project is updated from origin/main. Commits: 5, files: 2"
    );
    // A branch of a remote is not updated by itself.
    running
        .command(actions::UPDATE, element("refs/remotes/origin/main"))
        .unwrap();
    assert!(running.the_told().starts_with("git.not-a-local-branch"));
}

/// UI-24: Checkout and Update: the branch is checked out and updated from its upstream as Update Project does.
#[test]
fn ui24_checkout_and_update() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let other = clone(&fixture, &origin, "other");
    fixture.git(&other, &["switch", "-q", "-c", "feature"]);
    fixture.commit(&other, "f.txt", "f\n", "feature one");
    fixture.git(&other, &["push", "-q", "-u", "origin", "feature"]);
    fixture.git(&work, &["fetch", "-q"]);
    fixture.git(&work, &["branch", "feature", "--track", "origin/feature"]);
    fixture.commit(&other, "f.txt", "f2\n", "feature two");
    fixture.git(&other, &["push", "-q", "origin", "feature"]);
    let running = start_in(&fixture, &work, Start::default());
    running
        .command(actions::CHECKOUT_UPDATE, element("refs/heads/feature"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.pulled: The project is updated from origin/feature. Commits: 1, files: 1"
    );
    assert_eq!(fixture.head(&work), "feature");
    assert_eq!(id(&fixture, &work, "HEAD"), id(&fixture, &other, "HEAD"));
    assert_eq!(running.branch_item().as_deref(), Some("feature"));
}

/// UI-24: Push of a branch that is not the current one: it goes where Push would push it, a new branch of the server
/// that becomes its upstream; HEAD stays.
#[test]
fn ui24_push_of_a_branch_that_is_not_the_current_one() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&work, "t.txt", "t\n", "topic");
    fixture.git(&work, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    // The window Push Commits shows it first (G24, docs/decisions/0199): this is its button Push.
    let source = push::source(&running.git);
    let plan = wait(source.plan("topic", None)).unwrap();
    source.push(push::Order {
        repository: plan.repository,
        branch: plan.branch,
        target: plan.goes.expect("a remote").target,
        up_to: None,
    });
    running.operated();
    assert_eq!(
        running.the_told(),
        "git.pushed-new: Pushed topic to the new branch origin/topic, which is its upstream from now on"
    );
    assert_eq!(fixture.head(&work), "main");
    assert_eq!(
        fixture.git(&origin, &["rev-parse", "refs/heads/topic"]),
        id(&fixture, &work, "topic")
    );
    assert_eq!(
        fixture.git(&work, &["config", "branch.topic.merge"]),
        "refs/heads/topic"
    );
}

/// UI-24: Rename asks the new name with the old one in the field; a name git does not take, an empty one and the name of
/// another branch are asked again with the reason; a good one renames the branch, also the current one, and the log
/// shown of it is shown of its new name.
#[test]
fn ui24_rename_asks_a_name_and_refuses_one_that_is_taken() {
    let fixture = Fixture::new();
    let root = fixture.repository("rename");
    fixture.git(&root, &["branch", "feature"]);
    fixture.git(&root, &["branch", "other"]);
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(actions::RENAME, element("refs/heads/feature"))
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        ["ask-text git.rename-branch-name \"feature\""]
    );
    let rename = |branch: &str, text: &str| {
        let args = vec![Argument::new("branch", branch), Argument::new("text", text)];
        running.command(actions::RENAME_TO, args).unwrap();
    };
    rename("feature", "a b");
    rename("feature", "");
    rename("feature", "other");
    assert_eq!(
        running.host.take_log(),
        [
            "ask-text git.rename-branch-name \"a-b\" error branches.errors.cleaned",
            "ask-text git.rename-branch-name \"\" error branches.errors.empty",
            "ask-text git.rename-branch-name \"other\" error branches.errors.taken",
        ]
    );
    running
        .git
        .log_state()
        .set_branch(Some("refs/heads/feature".into()));
    rename("feature", "feature/better");
    assert_eq!(
        running.the_told(),
        "git.renamed: Renamed the branch feature to feature/better"
    );
    assert!(
        fixture
            .git(&root, &["branch", "--list", "feature"])
            .is_empty()
    );
    assert!(
        !fixture
            .git(&root, &["branch", "--list", "feature/better"])
            .is_empty()
    );
    assert_eq!(
        running.git.log_state().filter().branch.as_deref(),
        Some("refs/heads/feature/better")
    );
    rename("main", "trunk");
    assert_eq!(
        running.the_told(),
        "git.renamed: Renamed the branch main to trunk"
    );
    assert_eq!(fixture.head(&root), "trunk");
    assert_eq!(running.branch_item().as_deref(), Some("trunk"));
    // A branch of a remote has no Rename.
    running
        .command(actions::RENAME, element("refs/remotes/origin/main"))
        .unwrap();
    assert!(running.the_told().starts_with("git.not-a-local-branch"));
}

/// G32, GT-04: a favorite branch has a star and is the first in the list Branches; the log may show the favorite ones only;
/// a renamed one stays favorite. `main` is one by itself.
#[test]
fn g32_gt04_the_favorite_branches() {
    let fixture = Fixture::new();
    let root = fixture.repository("favorites");
    for name in ["alpha", "beta", "zeta"] {
        fixture.git(&root, &["branch", name]);
    }
    let running = start_in(&fixture, &root, Start::default());
    let favorites = |running: &Running| -> Vec<String> {
        let favorites = refs(running).favorites.into_iter();
        let names = favorites.map(|full| full.trim_start_matches("refs/heads/").to_owned());
        names.collect()
    };
    let local = |running: &Running| -> Vec<String> {
        let picks = running.picks(None).into_iter();
        let local = picks.filter_map(|pick| Some(pick.strip_prefix("[Local] ")?.to_owned()));
        local.collect()
    };
    assert_eq!(favorites(&running), ["main"]);
    running
        .command(actions::FAVORITE, element("refs/heads/zeta"))
        .unwrap();
    assert_eq!(favorites(&running), ["main", "zeta"]);
    assert_eq!(
        local(&running),
        ["main (current) — ★", "zeta — ★", "alpha", "beta"]
    );
    let items = running.list(log::commands::LOG_BRANCHES, None);
    let favorite = "Favorites -> git.log-branch".to_owned();
    assert!(items.contains(&favorite), "{items:?}");

    let args = vec![
        Argument::new("branch", "zeta"),
        Argument::new("text", "eta"),
    ];
    running.command(actions::RENAME_TO, args).unwrap();
    running.told();
    assert_eq!(favorites(&running), ["eta", "main"]);
    for name in ["refs/heads/eta", "refs/heads/main"] {
        running.command(actions::FAVORITE, element(name)).unwrap();
    }
    assert!(favorites(&running).is_empty());
}

/// G32, GT-12, GT-13, GT-14: the name of a branch is copied; the branch tracks another one of the remote, or none; after a
/// rename the notification lets it leave the branch with the old name.
#[test]
fn g32_the_name_and_the_tracked_branch() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "feature/a"]);
    fixture.git(&work, &["push", "-q", "-u", "origin", "feature/a"]);
    fixture.git(&work, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    for (name, copied) in [
        ("refs/heads/feature/a", "feature/a"),
        ("refs/remotes/origin/feature/a", "origin/feature/a"),
    ] {
        running.command(actions::COPY_NAME, element(name)).unwrap();
        assert_eq!(running.copied.take().as_deref(), Some(copied));
    }

    let local = "refs/heads/feature/a";
    running.command(actions::TRACKED, element(local)).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["show-list git.tracked-branches feature/a center"]
    );
    assert_eq!(
        running.list(TRACKED_BRANCHES, Some("feature/a")),
        [
            "!Do Not Track origin/feature/a -> git.set-tracked-branch",
            "origin/feature/a -> git.set-tracked-branch",
            "origin/main -> git.set-tracked-branch",
        ]
    );
    let tracked = |name: &str| {
        let merge = format!("{name}@{{upstream}}");
        let output = fixture.git_output(&work, &["rev-parse", "--abbrev-ref", &merge]);
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    let track = |upstream: Option<&str>| {
        let upstream = upstream.map(|upstream| Argument::new("upstream", upstream));
        let branch = Argument::new("branch", "feature/a");
        let args = std::iter::once(branch).chain(upstream).collect();
        running.command(TRACK, args).unwrap();
        running.the_told()
    };
    assert_eq!(
        track(Some("origin/main")),
        "git.tracks: feature/a tracks origin/main now"
    );
    assert_eq!(tracked("feature/a"), "origin/main");
    assert_eq!(
        track(None),
        "git.tracks-nothing: feature/a tracks no branch now"
    );
    assert_eq!(tracked("feature/a"), "");
    track(Some("origin/feature/a"));

    let args = vec![
        Argument::new("branch", "feature/a"),
        Argument::new("text", "feature/b"),
    ];
    running.command(actions::RENAME_TO, args).unwrap();
    assert_eq!(
        running.the_told(),
        "git.renamed-tracking: Renamed the branch feature/a to feature/b. It still tracks origin/feature/a"
    );
    assert_eq!(tracked("feature/b"), "origin/feature/a");
    running.command(UNTRACK_RENAMED, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.tracks-nothing: feature/b tracks no branch now"
    );
    assert_eq!(tracked("feature/b"), "");
}

/// UI-24, decision 46: Compare with Current shows in the log the commits of either branch that the other does not have,
/// as `git log a...b`, and shows the window; not with the current branch itself.
#[test]
fn ui24_compare_with_current_is_the_log_of_either() {
    let fixture = Fixture::new();
    let root = fixture.repository("compare");
    fixture.git(&root, &["switch", "-q", "-c", "feature"]);
    fixture.commit(&root, "f.txt", "f\n", "feature one");
    fixture.commit(&root, "f.txt", "f2\n", "feature two");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "m.txt", "m\n", "main one");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(actions::COMPARE, element("refs/heads/feature"))
        .unwrap();
    let filter = running.git.log_state().filter();
    assert_eq!(
        filter.branch.as_deref(),
        Some("refs/heads/feature...refs/heads/main")
    );
    let expected = fixture.git(
        &root,
        &["log", "--topo-order", "--format=%H", "feature...main"],
    );
    let expected: Vec<String> = expected.lines().map(str::to_owned).collect();
    assert_eq!(expected.len(), 3);
    let mut shown = log_of(&running, &filter);
    let mut wanted = expected.clone();
    shown.sort();
    wanted.sort();
    assert_eq!(
        shown, wanted,
        "the commits of either, not the first one both have"
    );
    assert!(
        running
            .host
            .take_log()
            .iter()
            .any(|line| line.contains("git.log")),
        "the window Git is shown"
    );
    running
        .command(actions::COMPARE, element("refs/heads/main"))
        .unwrap();
    assert!(running.the_told().starts_with("git.same-as-current"));
}

/// UI-24, decision 46: Show Diff with Working Tree lists the files that differ between the branch and the working tree,
/// the uncommitted changes too, by their kind; a file opens the tab of their difference.
#[test]
fn ui24_show_diff_with_the_working_tree_lists_the_files() {
    let fixture = Fixture::new();
    let root = fixture.repository("diff");
    fixture.git(&root, &["switch", "-q", "-c", "feature"]);
    fixture.commit(&root, "f.txt", "f\n", "feature");
    fixture.git(&root, &["switch", "-q", "main"]);
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(actions::DIFF, element("refs/heads/feature"))
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        ["show-list git.branch-diff-files refs/heads/feature center"]
    );
    let items = running
        .host
        .calls
        .pick_list_items(actions::DIFF_FILES, Some("refs/heads/feature".into()))
        .unwrap();
    let items = wait(items).unwrap();
    let shown: Vec<String> = items
        .iter()
        .map(|item| {
            let label = match &item.label {
                webcyclone_core::api::texts::Label::Data(data) => data.clone(),
                other => format!("{other:?}"),
            };
            format!("{} {label}", item.group_key.as_deref().unwrap_or_default())
        })
        .collect();
    assert_eq!(
        shown,
        [
            "branches-panel.diff-modified a.txt",
            "branches-panel.diff-deleted f.txt",
        ]
    );
    let feature = id(&fixture, &root, "feature");
    running
        .command(actions::DIFF_FILE, items[0].command.arguments.clone())
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        [format!(
            "open-view git.diff {feature} WORKING a.txt with focus"
        )]
    );
}

/// UI-24: an action without a branch says that none is selected; the actions of the tree itself reach the tree.
#[test]
fn ui24_an_action_without_a_branch_and_the_actions_of_the_tree() {
    let fixture = Fixture::new();
    let root = fixture.repository("none");
    let running = start_in(&fixture, &root, Start::default());
    for command in actions::BRANCH_ACTIONS {
        running.command(command, Vec::new()).unwrap();
        assert_eq!(
            running.the_told(),
            "git.no-branch-selected: Select a branch in the tree of the branches of the window Git first",
            "{command}"
        );
    }
    let state = running.git.log_state().clone();
    for (command, request) in [
        (actions::EXPAND_ALL, TreeRequest::ExpandAll),
        (actions::COLLAPSE_ALL, TreeRequest::CollapseAll),
        (actions::TOGGLE, TreeRequest::Toggle),
    ] {
        let seen = state.seen();
        running.command(command, Vec::new()).unwrap();
        assert_eq!(state.news(seen).tree, Some(request), "{command}");
    }
    // Delete of the current branch: git refuses, the branch stays.
    running.command(actions::DELETE, element("HEAD")).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.failed"), "{told}");
    assert_eq!(fixture.head(&root), "main");
}
