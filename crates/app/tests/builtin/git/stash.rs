//! The stash and the state of a conflict (GIT-7, step 8 of stage 3, docs/decisions/0059) on real repositories:
//! stash with a message asked by the prompt, the list of the stashes and the actions of an entry, a drop asked
//! twice, a conflict of an apply with its files; Continue and Abort of a merge and of a rebase, a Continue
//! refused while a file has conflict markers; a project that is not trusted.

use webcyclone_builtin_git::{conflicts, stash};
use webcyclone_core::{
    api::{commands::Argument, texts::Label},
    testing::wait,
};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

impl Running {
    /// The items of a list of the plugin as the user reads them, with the command of each.
    pub fn list(&self, list: &str, context: Option<&str>) -> Vec<String> {
        let items = self
            .host
            .calls
            .pick_list_items(list, context.map(str::to_owned));
        let items = wait(items.unwrap()).unwrap();
        items
            .into_iter()
            .map(|item| {
                let label = match &item.label {
                    Label::Message(message) => self.host.registry.message("git", message, "en"),
                    Label::Data(data) => data.clone(),
                };
                let group = item.group_key.map_or(String::new(), |group| {
                    format!("[{}] ", self.host.registry.text("git", &group, "en"))
                });
                let pinned = if item.pinned { "!" } else { "" };
                format!("{pinned}{group}{label} -> {}", item.command.command)
            })
            .collect()
    }

    /// The argument of the command of the item at `index` of a list.
    fn argument_of(&self, list: &str, context: Option<&str>, index: usize, name: &str) -> String {
        let items = self
            .host
            .calls
            .pick_list_items(list, context.map(str::to_owned));
        let items = wait(items.unwrap()).unwrap();
        let argument = items[index]
            .command
            .arguments
            .iter()
            .find(|argument| argument.name == name)
            .expect("the argument");
        match &argument.value {
            webcyclone_core::api::values::Value::Text(text) => text.clone(),
            other => panic!("{other:?}"),
        }
    }
}

fn stash_argument(id: &str) -> Vec<Argument> {
    vec![Argument::new("stash", id)]
}

/// GIT-7: Stash Changes… asks for a message and puts the changes of the tracked files away, the untracked ones
/// stay; the list shows the stashes, the newest first; an entry is applied, applied and dropped, or dropped after
/// a second question; nothing to stash and no stashes are told so.
#[test]
fn git7_stash_apply_pop_and_drop() {
    let fixture = Fixture::new();
    let root = fixture.repository("stash");
    let running = start_in(&fixture, &root, Start::default());
    running.command(stash::STASH, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.stash-nothing: There are no changes of tracked files to stash"
    );
    running.command(stash::UNSTASH, Vec::new()).unwrap();
    assert_eq!(running.the_told(), "git.no-stashes: There are no stashes");

    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    write(&root.join("new.txt"), "untracked\n");
    running.settled();
    running.command(stash::STASH, Vec::new()).unwrap();
    assert_eq!(running.host.take_log(), ["ask-text git.stash-message \"\""]);
    let message = vec![Argument::new("text", "  Первая заначка  ")];
    running.command(stash::CREATE, message).unwrap();
    assert_eq!(
        running.the_told(),
        "git.stashed: Stashed the changes: stash@{0}: On main: Первая заначка. Unstash Changes… brings them back"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert!(root.join("new.txt").exists(), "untracked files stay");
    write(&root.join("a.txt"), "ONE\ntwo\nthree\n");
    running.settled();
    // Without a message: the one of git.
    running
        .command(stash::CREATE, vec![Argument::new("text", "")])
        .unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.stashed: Stashed the changes: stash@{0}: WIP on main:"),
        "{told}"
    );

    running.command(stash::UNSTASH, Vec::new()).unwrap();
    assert_eq!(running.host.take_log(), ["show-list git.stashes - center"]);
    let list = running.list(stash::STASHES, None);
    assert_eq!(list.len(), 2, "{list:?}");
    assert!(list[0].starts_with("stash@{0}: WIP on main:"), "{list:?}");
    assert_eq!(
        list[1],
        "stash@{1}: On main: Первая заначка -> git.stash-actions"
    );
    let older = running.argument_of(stash::STASHES, None, 1, "stash");
    let newer = running.argument_of(stash::STASHES, None, 0, "stash");
    assert_eq!(
        running.list(stash::STASHES, Some(&older)),
        [
            "Apply stash@{1}: On main: Первая заначка -> git.stash-apply",
            "Apply stash@{1}: On main: Первая заначка and Stage What Was Staged -> git.unshelve-with-index",
            "Apply and Drop stash@{1}: On main: Первая заначка -> git.stash-pop",
            "New Branch from stash@{1}: On main: Первая заначка… -> git.branch-from-shelved",
            "Drop stash@{1}: On main: Первая заначка… -> git.stash-drop",
        ]
    );

    // Apply keeps the entry; the files are as they were stashed.
    fixture.git(&root, &["checkout", "--", "a.txt"]);
    running.settled();
    running
        .command(stash::APPLY, stash_argument(&older))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.stash-applied: Applied stash@{1}: On main: Первая заначка; it stays in the stash"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\nTWO\nthree\n"
    );
    fixture.git(&root, &["checkout", "--", "a.txt"]);
    running.settled();

    // Drop is asked once more: a confirmation of the core names the entry, its button drops it by the id
    // (docs/decisions/0073).
    running
        .command(stash::DROP, stash_argument(&older))
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        [format!(
            "confirm git.stash-confirm-drop stash=stash@{{1}}: On main: Первая заначка -> git.stash-drop-confirmed stash={older}"
        )]
    );
    running
        .confirmed(stash::CONFIRM_DROP, stash_argument(&older))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.stash-dropped: Dropped stash@{1}: On main: Первая заначка"
    );
    assert_eq!(running.list(stash::STASHES, None).len(), 1);

    // Pop applies the newer one and drops it; the place of an entry is looked up when it runs.
    running.command(stash::POP, stash_argument(&newer)).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.stash-popped: Applied and dropped stash@{0}: WIP on main:"),
        "{told}"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "ONE\ntwo\nthree\n"
    );
    assert_eq!(fixture.git(&root, &["stash", "list"]), "");
    running
        .command(stash::APPLY, stash_argument(&newer))
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.stash-gone: The stash is not there any more: it was dropped or applied meanwhile"
    );
}

/// GIT-7: an apply that meets conflicts says which files, and the entry is kept; a pop too.
#[test]
fn git7_a_conflict_of_an_apply_is_told_with_its_files() {
    let fixture = Fixture::new();
    let root = fixture.repository("stash-conflict");
    write(&root.join("a.txt"), "one\nstashed\nthree\n");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(stash::CREATE, vec![Argument::new("text", "mine")])
        .unwrap();
    running.told();
    fixture.commit(&root, "a.txt", "one\ncommitted\nthree\n", "meanwhile");
    running.settled();
    let id = running.argument_of(stash::STASHES, None, 0, "stash");
    running.command(stash::POP, stash_argument(&id)).unwrap();
    assert_eq!(
        running.the_told(),
        "git.stash-conflict-kept: Applying stash@{0}: On main: mine met conflicts in a.txt, so it was not \
         dropped. The files have conflict markers to resolve"
    );
    assert!(
        std::fs::read_to_string(root.join("a.txt"))
            .unwrap()
            .contains("<<<<<<<")
    );
    assert_eq!(running.list(stash::STASHES, None).len(), 1, "kept");
    fixture.git(&root, &["reset", "-q", "--hard"]);
    running.settled();
    running.command(stash::APPLY, stash_argument(&id)).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with(
            "git.stash-conflict: Applying stash@{0}: On main: mine met conflicts in a.txt"
        ),
        "{told}"
    );
}

/// GIT-7: a merge that stopped with a conflict: the list of the branches has Continue, Abort and the file; Continue
/// is refused while the file has markers and finishes the merge once they are resolved; Abort of another merge
/// goes back.
#[test]
fn git7_continue_and_abort_a_merge() {
    let fixture = Fixture::new();
    let root = fixture.repository("merge-conflict");
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    fixture.commit(&root, "a.txt", "one\nside\nthree\n", "side");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "a.txt", "one\nmain\nthree\n", "main");
    let running = start_in(&fixture, &root, Start::default());
    running.command(conflicts::CONTINUE, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.nothing-to-continue: No merge, rebase, cherry-pick or revert waits to be continued"
    );
    running
        .command(
            "git.merge",
            vec![Argument::new("branch", "refs/heads/side")],
        )
        .unwrap();
    running.told();
    assert_eq!(
        running.picks(None)[..4],
        [
            "!Resolve the conflicts…",
            "!Continue: the conflicts are resolved",
            "!Abort and go back",
            "[Conflicts] a.txt",
        ]
    );
    assert_eq!(
        running.list("git.branches", None)[3],
        "[Conflicts] a.txt -> editor.open-file"
    );
    running.command(conflicts::CONTINUE, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.unresolved: These files still have conflict markers: a.txt. Resolve them and save, then continue"
    );
    // The markers gone from the open document only: still unresolved, the file has them.
    running
        .host
        .documents
        .add_file("a.txt", "one\nmain and side\nthree\n");
    running.host.documents.open("a.txt");
    running.command(conflicts::CONTINUE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.unresolved:"));
    write(&root.join("a.txt"), "one\nmain and side\nthree\n");
    running.settled();
    running.command(conflicts::CONTINUE, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.continued: Git finished the operation that waited for the conflicts"
    );
    assert_eq!(
        fixture
            .git(&root, &["rev-list", "--parents", "-n", "1", "HEAD"])
            .split(' ')
            .count(),
        3
    );
    assert_eq!(running.branch_item().as_deref(), Some("main"));
    assert!(!running.picks(None)[1].contains("Continue"));

    // Abort.
    fixture.git(&root, &["switch", "-q", "-c", "other", "HEAD~1"]);
    fixture.commit(&root, "a.txt", "one\nother\nthree\n", "other");
    fixture.git(&root, &["switch", "-q", "main"]);
    let before = fixture.git(&root, &["rev-parse", "HEAD"]);
    running.settled();
    running
        .command(
            "git.merge",
            vec![Argument::new("branch", "refs/heads/other")],
        )
        .unwrap();
    running.told();
    abort(&running, "merge");
    assert_eq!(
        running.the_told(),
        "git.aborted: Git aborted the operation that waited: the branch is as it was before it"
    );
    assert_eq!(fixture.git(&root, &["rev-parse", "HEAD"]), before);
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "");
    running.command(conflicts::ABORT, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.nothing-to-abort:"));
}

/// Abort of the operation that waits: the question (review A, finding 14), then its answer.
fn abort(running: &Running, operation: &str) {
    running.command(conflicts::ABORT, Vec::new()).unwrap();
    assert_eq!(
        running.host.take_log(),
        [format!(
            "confirm git.confirm-abort operation={operation} -> git.abort-confirmed operation={operation}"
        )],
        "Abort asks first"
    );
    running
        .confirmed(
            "git.confirm-abort",
            vec![Argument::new("operation", operation)],
        )
        .unwrap();
}

/// GIT-7: a rebase that stopped: Continue after the conflicts are resolved finishes it; Abort of another one
/// brings the branch back.
#[test]
fn git7_continue_and_abort_a_rebase() {
    let fixture = Fixture::new();
    let root = fixture.repository("rebase-conflict");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&root, "a.txt", "one\ntopic\nthree\n", "topic");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "a.txt", "one\nmain\nthree\n", "main");
    fixture.git(&root, &["switch", "-q", "topic"]);
    let topic = fixture.git(&root, &["rev-parse", "HEAD"]);
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(
            "git.rebase",
            vec![Argument::new("branch", "refs/heads/main")],
        )
        .unwrap();
    running.told();
    assert_eq!(running.branch_item().as_deref(), Some("Rebasing topic"));
    abort(&running, "rebase");
    assert!(running.the_told().starts_with("git.aborted:"));
    assert_eq!(fixture.git(&root, &["rev-parse", "HEAD"]), topic);
    assert_eq!(running.branch_item().as_deref(), Some("topic"));

    running
        .command(
            "git.rebase",
            vec![Argument::new("branch", "refs/heads/main")],
        )
        .unwrap();
    running.told();
    write(&root.join("a.txt"), "one\nmain, then topic\nthree\n");
    running.settled();
    running.command(conflicts::CONTINUE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.continued:"));
    assert_eq!(running.branch_item().as_deref(), Some("topic"));
    assert_eq!(
        fixture.git(&root, &["log", "--format=%s", "-3"]),
        "topic\nmain\nfirst"
    );
}

/// SEC-2, GIT-7: in a project that is not trusted Stash, Unstash, Continue and Abort are refused with the button
/// that trusts it, and the repository stays as it was; with nothing waiting, Continue says so.
#[test]
fn sec2_an_untrusted_project_does_not_stash_continue_or_abort() {
    let fixture = Fixture::new();
    let root = fixture.repository("untrusted-stash");
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    fixture.commit(&root, "a.txt", "side\n", "side");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "a.txt", "main\n", "main");
    let _ = fixture.git_output(&root, &["merge", "side"]);
    let running = start_in(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    let untrusted = "git.failed.untrusted: The project is not trusted, so git does not change it";
    for command in [
        stash::STASH,
        stash::UNSTASH,
        conflicts::CONTINUE,
        conflicts::ABORT,
    ] {
        running.command(command, Vec::new()).unwrap();
        let told = running.the_told();
        assert!(told.starts_with(untrusted), "{command}: {told}");
    }
    assert!(running.host.take_log().is_empty(), "nothing was asked");
    assert!(
        root.join(".git/MERGE_HEAD").exists(),
        "the merge still waits"
    );
}
