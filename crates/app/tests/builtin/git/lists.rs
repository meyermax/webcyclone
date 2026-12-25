//! The changelists (G37, GT-27, docs/decisions/0196) on a real repository: a commit and a rollback are about one list, and
//! the lists come back in the next run.

use webcyclone_builtin_git::commit::Said;
use webcyclone_core::api::commands::Argument;

use super::{
    commit::{changes_become, commit, start_on, status},
    support::{Fixture, Running, write},
};

/// The lists with their files, `*` for the active one.
fn lists(running: &Running) -> Vec<String> {
    let state = running.git.commit().lock();
    let tree = state.tree.clone().unwrap();
    let lists = state.lists.all().iter().map(|list| {
        let files = tree.changes_under(&list.row()).into_iter();
        let files: Vec<&str> = files.map(|change| change.in_project.as_str()).collect();
        let mark = if state.lists.is_active(list.id) {
            "*"
        } else {
            ""
        };
        format!("{mark}{}: {}", list.name, files.join(" "))
    });
    lists.collect()
}

fn run(running: &Running, command: &str, args: &[(&str, &str)]) {
    let args = args
        .iter()
        .map(|(name, value)| Argument::new(*name, *value));
    running.command(command, args.collect()).unwrap();
}

/// GT-27: a commit takes the active list and leaves the others as they are; a new change comes into the active list; Rollback
/// of a list is about its files.
#[test]
fn g37_a_commit_and_a_rollback_are_about_one_list() {
    let fixture = Fixture::new();
    let root = fixture.repository("lists");
    for name in ["b.txt", "c.txt"] {
        fixture.commit(&root, name, "text\n", name);
    }
    write(&root.join("a.txt"), "A\n");
    write(&root.join("b.txt"), "B\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "b.txt Modified"]);
    running.host.take_log();
    running.git.commit().set_cursor(Some("file:b.txt".into()));
    run(&running, "git.move-to-changelist", &[]);
    assert_eq!(
        running.host.take_log(),
        ["show-list git.changelists b.txt center"]
    );
    assert_eq!(
        running.list("git.changelists", Some("b.txt")),
        ["!New Changelist… -> git.new-changelist"],
        "there is no other list yet"
    );
    run(&running, "git.new-changelist", &[("paths", "b.txt")]);
    let asked = running.host.take_log();
    assert!(
        asked[0].starts_with("ask-text git.changelist-new-name"),
        "{asked:?}"
    );
    let named = [("text", " Fix "), ("paths", "b.txt")];
    run(&running, "git.create-changelist", &named);
    assert_eq!(lists(&running), ["*: a.txt", "Fix: b.txt"]);
    assert_eq!(
        running.list("git.changelists", Some("b.txt")),
        [
            "!New Changelist… -> git.new-changelist",
            "Changes -> git.move-files-to-changelist"
        ]
    );
    running.host.take_log();
    run(&running, "git.create-changelist", &[("text", "Fix")]);
    let asked = running.host.take_log();
    assert!(asked[0].ends_with("error commit.lists.taken"), "{asked:?}");

    running
        .git
        .commit()
        .set_cursor(Some("section:list:1".into()));
    run(&running, "git.set-active-changelist", &[]);
    write(&root.join("c.txt"), "C\n");
    running.settled();
    let all = ["a.txt Modified", "b.txt Modified", "c.txt Modified"];
    changes_become(&running, &all);
    assert_eq!(lists(&running), [": a.txt", "*Fix: b.txt c.txt"]);
    let said = commit(&running, "The fix", "git.commit");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let files = fixture.git(&root, &["show", "--format=", "--name-only", "HEAD"]);
    assert_eq!(files, "b.txt\nc.txt");
    assert_eq!(status(&fixture, &root), [" M a.txt"]);
    running.settled();
    assert_eq!(lists(&running), [": a.txt", "*Fix: "]);

    running
        .git
        .commit()
        .set_cursor(Some("section:changes".into()));
    running.host.take_log();
    run(&running, "git.rollback", &[]);
    let asked = running.host.take_log();
    assert!(asked[0].contains("files=a.txt"), "{asked:?}");
}

/// GT-27: the lists, their names and their files are there in the next run of the project.
#[test]
fn g37_the_lists_are_there_in_the_next_run() {
    let fixture = Fixture::new();
    let root = fixture.repository("kept-lists");
    fixture.commit(&root, "b.txt", "text\n", "b");
    write(&root.join("a.txt"), "A\n");
    write(&root.join("b.txt"), "B\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "b.txt Modified"]);
    let named = [("text", "Later"), ("paths", "a.txt")];
    run(&running, "git.create-changelist", &named);
    let named = [("text", "Now"), ("list", "0")];
    run(&running, "git.rename-changelist", &named);
    let expected = ["*Now: b.txt", "Later: a.txt"];
    assert_eq!(lists(&running), expected);
    running.git.commit().set_lists(Default::default());
    assert_eq!(lists(&running), ["*: a.txt b.txt"]);
    running.git.read_lists();
    assert_eq!(lists(&running), expected);
    let chosen = running.git.commit().lock().chosen_changes();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].in_project, "b.txt");

    // The last list but one goes, and the window is as it was.
    running
        .git
        .commit()
        .set_cursor(Some("section:list:1".into()));
    run(&running, "git.delete-changelist", &[]);
    assert_eq!(lists(&running), ["*Now: a.txt b.txt"]);
    run(&running, "git.delete-changelist", &[]);
    assert!(running.the_told().starts_with("git.no-changelist: "));
}
