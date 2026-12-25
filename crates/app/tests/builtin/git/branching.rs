//! The branches (GIT-4, UI-7, step 7 of stage 3, docs/decisions/0057) on real repositories: the status item of
//! the branch, the list, a new branch checked by name, checkout, delete, merge, rebase and their refusals, a
//! project that is not trusted, no `git` and an old one.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use webcyclone_core::{
    ShownStatusItem,
    api::{
        commands::Argument,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        status_bar::StatusLevel,
        texts::Label,
    },
    testing::wait,
};

use super::support::{Fixture, Running, Start, executable, start, write};

impl Running {
    /// Runs a command of the plugin as the user does, and waits for it; then for the operation it queued.
    pub fn command(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        let call = self.host.calls.run_command(command, args)?;
        let result = wait(call);
        self.operated();
        result
    }

    /// Answers a confirmation of the plugin as the button of its question does — the one way to run its answer
    /// (docs/decisions/0084) — and waits for it; then for the operation it queued.
    pub fn confirmed(&self, confirmation: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        let call = self.host.calls.run_confirmed(confirmation, args)?;
        let result = wait(call);
        self.operated();
        result
    }

    /// Waits until no operation runs or waits, and the plugin read the repository after it.
    pub fn operated(&self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.git.is_operating() {
            assert!(Instant::now() < deadline, "the operation did not end");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.settled();
    }

    /// The notifications as the user reads them, `id: text`, and forgets them.
    pub fn told(&self) -> Vec<String> {
        let shown = self.store.shown("en");
        for notification in &shown {
            let _ = webcyclone_core::api::notifications::Notifications::hide(
                &self.store,
                notification.id.clone(),
            );
        }
        let shown = shown.into_iter();
        shown
            .map(|shown| format!("{}: {}", shown.id, shown.text))
            .collect()
    }

    /// The one notification there is now.
    pub fn the_told(&self) -> String {
        let mut told = self.told();
        assert_eq!(told.len(), 1, "{told:?}");
        told.remove(0)
    }

    pub fn status_item(&self, id: &str) -> Option<ShownStatusItem> {
        let items = self.host.services.status_items.items("en");
        items.into_iter().find(|item| item.id == id)
    }

    /// The text of the status item of the branch.
    pub fn branch_item(&self) -> Option<String> {
        self.status_item("git.branch").map(|item| item.text)
    }

    /// The items of the list of branches as the user reads them: `label — detail`, pinned with `!`, the group
    /// in brackets.
    pub fn picks(&self, context: Option<&str>) -> Vec<String> {
        let items = self
            .host
            .calls
            .pick_list_items("git.branches", context.map(str::to_owned));
        let items = wait(items.unwrap()).unwrap();
        items
            .into_iter()
            .map(|item| {
                let label = match &item.label {
                    Label::Message(message) => self.host.registry.message("git", message, "en"),
                    Label::Data(data) => data.clone(),
                };
                let detail = item
                    .detail
                    .map_or(String::new(), |detail| format!(" — {detail}"));
                let group = item.group_key.map_or(String::new(), |group| {
                    format!("[{}] ", self.host.registry.text("git", &group, "en"))
                });
                let pinned = if item.pinned { "!" } else { "" };
                format!("{pinned}{group}{label}{detail}")
            })
            .collect()
    }
}

impl Fixture {
    /// The current branch of a working tree: `main`, or `HEAD` when it is on none.
    pub fn head(&self, root: &Path) -> String {
        self.git(root, &["rev-parse", "--abbrev-ref", "HEAD"])
    }

    /// A commit of `file` with `text` on the current branch.
    pub fn commit(&self, root: &Path, file: &str, text: &str, message: &str) {
        write(&root.join(file), text);
        self.git(root, &["add", file]);
        self.git(root, &["commit", "-q", "-m", message]);
    }
}

/// The plugin for the repository at `root`, with the configuration of `git` of the test for its runs.
pub fn start_in(fixture: &Fixture, root: &Path, how: Start) -> Running {
    let running = start(root, how);
    running.git.queue().set_environment(fixture.environment());
    running.settled();
    running
}

fn branch(name: &str) -> Vec<Argument> {
    vec![Argument::new("branch", name)]
}

/// UI-7, GIT-4: the status item has the icon and the branch, opens the list of branches, and follows the state of
/// the repository: another branch, HEAD on no branch with the short id of its commit; a project without a
/// repository has none.
#[test]
fn ui7_the_status_item_shows_the_branch_and_follows_it() {
    let fixture = Fixture::new();
    let root = fixture.repository("item");
    let running = start_in(&fixture, &root, Start::default());
    let item = running.status_item("git.branch").expect("shown");
    assert_eq!(item.text, "main");
    assert_eq!(item.icon, Some(Icon::Action(ActionIcon::Branch)));
    assert_eq!(item.command.as_deref(), Some("git.branches"));
    assert_eq!(item.level, StatusLevel::Normal);
    assert_eq!(
        item.tooltip.as_deref(),
        Some("Git branch main, without an upstream. Click to see the branches")
    );

    // Changed by git outside of the application: the watcher of the disk tells the plugin.
    fixture.git(&root, &["switch", "-q", "-c", "outside"]);
    let deadline = Instant::now() + Duration::from_secs(20);
    while running.branch_item().as_deref() != Some("outside") {
        assert!(Instant::now() < deadline, "{:?}", running.branch_item());
        std::thread::sleep(Duration::from_millis(10));
    }
    let commit = fixture.git(&root, &["rev-parse", "HEAD"]);
    fixture.git(&root, &["switch", "-q", "--detach"]);
    let short = &commit[..8];
    while running.branch_item().as_deref() != Some(short) {
        assert!(Instant::now() < deadline, "{:?}", running.branch_item());
        std::thread::sleep(Duration::from_millis(10));
    }

    let elsewhere = fixture.path("no-repository");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let without = start_in(&fixture, &elsewhere, Start::default());
    assert_eq!(without.status_item("git.branch"), None);
    without.command("git.branches", Vec::new()).unwrap();
    assert_eq!(
        without.the_told(),
        "git.no-repository-branches: There are no branches to show: the project is not in a Git repository"
    );
    assert!(without.host.take_log().is_empty(), "no list");
}

/// GIT-4: the list: the actions, the current branch first and marked, the local branches with their upstreams and
/// arrows, the branches of the remote; a branch leads to its actions, above the status item.
#[test]
fn git4_the_list_has_the_actions_and_the_branches_with_their_upstreams() {
    let fixture = Fixture::new();
    let root = fixture.repository("list");
    let origin = fixture.path("origin.git");
    fixture.git(
        &fixture.top,
        &["init", "-q", "--bare", origin.to_str().unwrap()],
    );
    fixture.git(
        &root,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    fixture.git(&root, &["push", "-q", "-u", "origin", "main"]);
    fixture.git(&root, &["branch", "zeta"]);
    fixture.git(&root, &["push", "-q", "origin", "zeta"]);
    fixture.git(&root, &["branch", "alpha"]);
    fixture.commit(&root, "b.txt", "b\n", "ahead");
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(running.branch_item().as_deref(), Some("main ↑1"));
    assert_eq!(
        running
            .status_item("git.branch")
            .unwrap()
            .tooltip
            .as_deref(),
        Some(
            "Git branch main, upstream origin/main: 1 commits to push, 0 to pull. Click to see the branches"
        )
    );
    assert_eq!(
        running.picks(None),
        [
            "!Update Project",
            "!Commit…",
            "!Push…",
            "!New Branch…",
            "!Checkout Tag or Revision…",
            "!Fetch",
            "[Local] main (current) — origin/main ↑1",
            "[Local] alpha",
            "[Local] zeta",
            "[Remote] origin/main",
            "[Remote] origin/zeta",
        ]
    );
    running.command("git.branches", Vec::new()).unwrap();
    let actions = branch("refs/remotes/origin/zeta");
    running.command("git.branch-actions", actions).unwrap();
    assert_eq!(
        running.host.take_log(),
        [
            "show-list git.branches - status-item git.branch",
            "show-list git.branches refs/remotes/origin/zeta status-item git.branch",
        ]
    );
    assert_eq!(
        running.picks(Some("refs/remotes/origin/zeta")),
        [
            "Checkout",
            "New Branch from origin/zeta…",
            "Merge origin/zeta into main",
            "Rebase main onto origin/zeta",
        ]
    );
    assert_eq!(
        running.picks(Some("refs/heads/alpha")),
        [
            "Checkout",
            "New Branch from alpha…",
            "Merge alpha into main",
            "Rebase main onto alpha",
            "Delete",
        ]
    );
    assert_eq!(
        running.picks(Some("refs/heads/main")),
        ["New Branch from main…"]
    );
}

/// GIT-4: New Branch…: the name is asked; one that git does not take, or of a branch that is there, is asked
/// again with what was typed and why, before git runs; a good one is created from HEAD or from another branch
/// and is the current one.
#[test]
fn git4_a_new_branch_is_checked_by_name_and_becomes_the_current_one() {
    let fixture = Fixture::new();
    let root = fixture.repository("new");
    fixture.git(&root, &["branch", "other"]);
    fixture.git(&root, &["switch", "-q", "other"]);
    fixture.commit(&root, "o.txt", "o\n", "on other");
    fixture.git(&root, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    running.command("git.new-branch", Vec::new()).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["ask-text git.new-branch-name \"\""]
    );

    let create = |text: &str, from: Option<&str>| {
        let mut args = vec![Argument::new("text", text)];
        args.extend(from.map(|from| Argument::new("from", from)));
        running.command("git.create-branch", args).unwrap();
    };
    create("a b", None);
    create("", None);
    create("other", None);
    assert_eq!(
        running.host.take_log(),
        [
            "ask-text git.new-branch-name \"a b\" error branches.errors.invalid",
            "ask-text git.new-branch-name \"\" error branches.errors.empty",
            "ask-text git.new-branch-name \"other\" error branches.errors.taken",
        ]
    );
    assert_eq!(fixture.head(&root), "main", "git did not run");
    create(" feature ", None);
    assert_eq!(fixture.head(&root), "feature");
    assert_eq!(running.branch_item().as_deref(), Some("feature"));
    assert!(running.told().is_empty(), "the status item says it");

    // From another branch: asked with it, created from it.
    running
        .command(
            "git.new-branch",
            vec![Argument::new("from", "refs/heads/other")],
        )
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        ["ask-text git.new-branch-name \"\""]
    );
    create("from-other", Some("refs/heads/other"));
    assert_eq!(fixture.head(&root), "from-other");
    assert!(root.join("o.txt").exists(), "the commit of other is there");
}

/// GIT-4: checkout of a local branch; of a branch of a remote: the local one of its name with it as the upstream;
/// the local changes that would be overwritten keep it from happening and are named.
#[test]
fn git4_checkout_of_a_local_and_a_remote_branch_and_what_keeps_it_from_happening() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    fixture.git(&seed, &["switch", "-q", "-c", "remote-only"]);
    fixture.commit(&seed, "a.txt", "remote\n", "remote-only");
    fixture.git(&seed, &["switch", "-q", "main"]);
    let origin = fixture.path("origin.git");
    let clone = |name: &str| {
        let path = fixture.path(name);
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
        fixture.git(
            &fixture.top,
            &[
                "clone",
                "-q",
                origin.to_str().unwrap(),
                path.to_str().unwrap(),
            ],
        );
        path
    };
    let root = clone("work");
    // A user who does not want upstreams set by themselves: the checkout of a remote branch sets it anyway.
    fixture.git(&root, &["config", "branch.autoSetupMerge", "false"]);
    let running = start_in(&fixture, &root, Start::default());
    running
        .command("git.checkout", branch("refs/remotes/origin/remote-only"))
        .unwrap();
    assert_eq!(fixture.head(&root), "remote-only");
    assert_eq!(
        fixture.git(
            &root,
            &["rev-parse", "--abbrev-ref", "remote-only@{upstream}"]
        ),
        "origin/remote-only"
    );
    assert_eq!(running.branch_item().as_deref(), Some("remote-only"));
    running
        .command("git.checkout", branch("refs/heads/main"))
        .unwrap();
    assert_eq!(fixture.head(&root), "main");
    // The local branch of that name is there now: it is the one checked out.
    running
        .command("git.checkout", branch("refs/remotes/origin/remote-only"))
        .unwrap();
    assert_eq!(fixture.head(&root), "remote-only");
    running
        .command("git.checkout", branch("refs/heads/main"))
        .unwrap();
    assert!(running.told().is_empty());

    write(&root.join("a.txt"), "mine\n");
    running
        .command("git.checkout", branch("refs/heads/remote-only"))
        .unwrap();
    assert_eq!(fixture.head(&root), "main", "not checked out");
    assert_eq!(
        running.the_told(),
        "git.failed.local-changes: Your local changes would be overwritten: a.txt. Commit or stash them first"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "mine\n"
    );
}

/// GIT-4: a branch that is not merged is not deleted, and the user is told why and what to do; a merged one is;
/// one that another working tree has is not checked out.
#[test]
fn git4_delete_and_the_branch_of_another_working_tree() {
    let fixture = Fixture::new();
    let root = fixture.repository("delete");
    fixture.git(&root, &["branch", "merged"]);
    fixture.git(&root, &["switch", "-q", "-c", "unmerged"]);
    fixture.commit(&root, "u.txt", "u\n", "unmerged");
    fixture.git(&root, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    running
        .command("git.delete-branch", branch("refs/heads/unmerged"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.not-fully-merged: The branch unmerged is not deleted: it is not fully merged, and its \
         commits would be lost. Merge it first, or delete it in a terminal with git branch -D unmerged"
    );
    assert!(
        fixture
            .git(&root, &["branch", "--list", "unmerged"])
            .contains("unmerged")
    );
    running
        .command("git.delete-branch", branch("refs/heads/merged"))
        .unwrap();
    assert_eq!(running.the_told(), "git.deleted: Deleted the branch merged");
    assert!(
        fixture
            .git(&root, &["branch", "--list", "merged"])
            .is_empty()
    );

    let other = fixture.path("other-tree");
    fixture.git(
        &root,
        &["worktree", "add", "-q", other.to_str().unwrap(), "unmerged"],
    );
    running
        .command("git.checkout", branch("refs/heads/unmerged"))
        .unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.failed.branch-in-worktree: The branch unmerged is checked out in")
            && told.ends_with("other-tree"),
        "{told}"
    );
    assert_eq!(fixture.head(&root), "main");
}

/// GIT-4, GIT-7: merge and rebase, and their conflicts: the files are named, the status item says what waits, and
/// the user is told how to go on in a terminal until the commands to continue and abort come (step 8).
#[test]
fn git4_git7_merge_and_rebase_and_their_conflicts() {
    let fixture = Fixture::new();
    let root = fixture.repository("merge");
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    fixture.commit(&root, "s.txt", "s\n", "side");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "m.txt", "m\n", "main");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command("git.merge", branch("refs/heads/side"))
        .unwrap();
    assert_eq!(running.the_told(), "git.merged: Merged side into main");
    assert!(root.join("s.txt").exists());
    running
        .command("git.merge", branch("refs/heads/side"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.merge-up-to-date: main has every commit of side already"
    );

    // A rebase of another branch onto main.
    fixture.git(&root, &["switch", "-q", "-c", "topic", "HEAD~2"]);
    fixture.commit(&root, "t.txt", "t\n", "topic");
    running.settled();
    running
        .command("git.rebase", branch("refs/heads/main"))
        .unwrap();
    assert_eq!(running.the_told(), "git.rebased: Rebased topic onto main");
    assert!(root.join("m.txt").exists() && root.join("t.txt").exists());

    // Conflicts.
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "a.txt", "main\n", "a on main");
    fixture.git(&root, &["switch", "-q", "topic"]);
    fixture.commit(&root, "a.txt", "topic\n", "a on topic");
    running.settled();
    running
        .command("git.merge", branch("refs/heads/main"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.conflict-merge: The merge stopped with conflicts in a.txt. Resolve them, then Continue Merge or \
         Rebase; Abort Merge or Rebase goes back"
    );
    let item = running.status_item("git.branch").unwrap();
    assert_eq!(item.text, "Merging topic");
    assert_eq!(item.level, StatusLevel::Warning);
    // The way on is the commands of step 8, not a terminal.
    assert!(item.tooltip.unwrap().contains("Abort Merge or Rebase"));
    fixture.git(&root, &["merge", "--abort"]);
    running.settled();
    running
        .command("git.rebase", branch("refs/heads/main"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.conflict-rebase: The rebase stopped with conflicts in a.txt. Resolve them, then Continue Merge \
         or Rebase; Abort Merge or Rebase goes back"
    );
    // HEAD is on no branch during a rebase: the branch it rebases is named.
    assert_eq!(running.branch_item().as_deref(), Some("Rebasing topic"));
    fixture.git(&root, &["rebase", "--abort"]);
    running.settled();
    assert_eq!(running.branch_item().as_deref(), Some("topic"));

    // A rebase needs the changes committed.
    write(&root.join("t.txt"), "changed\n");
    running
        .command("git.rebase", branch("refs/heads/main"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.unstaged-changes: There are uncommitted changes: a rebase needs them committed or stashed first"
    );
}

/// SEC-2: in a project that is not trusted the list of branches and the status item work, the writes and the
/// network are refused with a text and the button that trusts the project; the repository stays as it was.
#[test]
fn sec2_an_untrusted_project_lists_the_branches_and_writes_nothing() {
    let fixture = Fixture::new();
    let root = fixture.repository("untrusted");
    fixture.git(&root, &["branch", "other"]);
    // A hook that would run.
    fixture.hook(&root, "post-checkout", "touch \"$GIT_DIR/../hooked\"");
    let running = start_in(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    assert_eq!(running.branch_item().as_deref(), Some("main"));
    assert_eq!(running.picks(None).len(), 6, "{:?}", running.picks(None));
    for (command, args) in [
        ("git.checkout", branch("refs/heads/other")),
        ("git.fetch", Vec::new()),
        ("git.push-now", Vec::new()),
        ("git.create-branch", vec![Argument::new("text", "new")]),
    ] {
        running.command(command, args).unwrap();
        let told = running.store.shown("en");
        assert_eq!(told.len(), 1, "{command}: {told:?}");
        assert_eq!(told[0].id, "git.failed.untrusted", "{command}");
        assert_eq!(told[0].actions[0].command, "app.trust-project");
        running.told();
    }
    assert_eq!(fixture.head(&root), "main");
    assert!(!root.join("hooked").exists());
    assert!(fixture.git(&root, &["branch", "--list", "new"]).is_empty());
}

/// GIT-4, GIT-5: without `git`, or with one that is too old, a write says so; the list of branches still works.
#[test]
fn git4_no_git_or_an_old_one_says_so() {
    let fixture = Fixture::new();
    let root = fixture.repository("no-git");
    fixture.git(&root, &["branch", "other"]);
    let running = start_in(
        &fixture,
        &root,
        Start {
            git_path: Some(fixture.path("nowhere/git").to_str().unwrap().to_owned()),
            ..Start::default()
        },
    );
    assert_eq!(running.picks(None).len(), 6);
    running.told();
    running
        .command("git.checkout", branch("refs/heads/other"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.no-git: Git is not found. Install git, or set its path in the setting git.path"
    );
    let old = fixture.path("old/git");
    executable(
        &old,
        "#!/bin/sh\necho 'git version 2.39.5 (Apple Git-154)'\n",
    );
    running.host.settings.set("git.path", old.to_str().unwrap());
    running.settled();
    running.told();
    running
        .command("git.checkout", branch("refs/heads/other"))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.failed.too-old: Git 2.39.5 is too old: 2.41.0 or newer is needed. Install a newer git, or set its \
         path in the setting git.path"
    );
    assert_eq!(fixture.head(&root), "main");
}
