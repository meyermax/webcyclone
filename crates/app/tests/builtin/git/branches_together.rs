//! Several branches at once, the branches of the person and the sides of a comparison (G32, G34, docs/decisions/0195) on
//! real repositories.

use webcyclone_builtin_git::{
    branch_actions as actions,
    branches_together::{CONFIRM, ELEMENTS, OTHER_SIDE, SHOW_MINE},
    delete::RESTORE,
    log,
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    network::{reference, server},
    support::{Fixture, Running, Start},
};

fn on(running: &Running, command: &str, names: &[&str]) {
    let names = names
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    let arguments = vec![
        Argument::new("element", names[0].as_str()),
        Argument::new(ELEMENTS, names),
    ];
    running.command(command, arguments).unwrap();
}

/// G32, GT-17: the merged ones go at once; one question is about the commits that nothing else has — also not another branch
/// that goes with it —, and one Restore brings them all back. An answer about commits of before asks again.
#[test]
fn g32_gt17_several_branches_are_deleted_and_come_back() {
    let fixture = Fixture::new();
    let root = fixture.repository("several");
    fixture.git(&root, &["branch", "old"]);
    fixture.git(&root, &["branch", "older"]);
    fixture.git(&root, &["tag", "v1"]);
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&root, "t.txt", "1\n", "of topic");
    fixture.git(&root, &["branch", "twin"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    let left = || fixture.git(&root, &["branch", "--format=%(refname:short)"]);
    let (old, older) = ("refs/heads/old", "refs/heads/older");
    on(&running, actions::DELETE, &[old, older, "refs/tags/v1"]);
    let mut told = running.told();
    told.sort();
    assert_eq!(told[0], "git.deleted-several: Deleted branches: 2");
    assert!(told[1].starts_with("git.tag-deleted:"), "{told:?}");
    assert_eq!(left(), "main\ntopic\ntwin");
    assert!(running.host.take_log().is_empty(), "nothing was lost");
    running.command(RESTORE, Vec::new()).unwrap();
    running.told();
    assert_eq!(left(), "main\nold\nolder\ntopic\ntwin");

    let (topic, twin) = ("refs/heads/topic", "refs/heads/twin");
    on(&running, actions::DELETE, &[topic, twin, old]);
    let asked = running.host.take_log().join("\n");
    assert!(
        asked.contains(CONFIRM)
            && asked.contains("count=3 branches=topic: of topic\ntwin: of topic"),
        "{asked}"
    );
    assert_eq!(
        left(),
        "main\nold\nolder\ntopic\ntwin",
        "not before the answer"
    );
    let answer = |tip: &str| {
        let main = reference(&fixture, &root, "HEAD").unwrap();
        let all = format!("{tip} {topic}\n{tip} {twin}\n{main} {old}");
        running
            .confirmed(CONFIRM, vec![Argument::new("branches", all)])
            .unwrap();
    };
    answer(&"1".repeat(40));
    assert!(running.host.take_log().join(" ").contains(CONFIRM), "again");
    answer(&reference(&fixture, &root, topic).unwrap());
    assert_eq!(
        running.the_told(),
        "git.deleted-several: Deleted branches: 3"
    );
    assert_eq!(left(), "main\nolder");
    running.command(RESTORE, Vec::new()).unwrap();
    assert_eq!(left(), "main\nold\nolder\ntopic\ntwin");
}

/// G32, GT-17, G34, GT-15: two are compared, and the button shows one side, then the other; the names are copied and the
/// branches marked together; a branch of a server is not among the ones that are deleted at once.
#[test]
fn g32_gt17_several_branches_are_compared_copied_and_marked() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    fixture.git(&work, &["branch", "topic"]);
    let running = start_in(&fixture, &work, Start::default());
    let (topic, main) = ("refs/heads/topic", "refs/remotes/origin/main");
    let filter = || running.git.log_state().filter().branch.unwrap_or_default();
    running.command(OTHER_SIDE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.nothing-compared:"));
    on(&running, actions::COMPARE, &[topic, main]);
    assert_eq!(filter(), format!("{topic}...{main}"));
    running.command(OTHER_SIDE, Vec::new()).unwrap();
    assert_eq!(filter(), format!("{main}..{topic}"));
    running.command(OTHER_SIDE, Vec::new()).unwrap();
    assert_eq!(filter(), format!("{topic}..{main}"));
    on(
        &running,
        actions::COMPARE,
        &[topic, main, "refs/heads/main"],
    );
    assert!(running.the_told().starts_with("git.not-two-branches:"));

    on(&running, actions::COPY_NAME, &[topic, main]);
    assert_eq!(running.copied.take().as_deref(), Some("topic\norigin/main"));
    let favorites = || {
        let source = log::source(&running.git);
        wait(source.branches()).unwrap().unwrap().favorites
    };
    let had = favorites();
    assert!(had.contains(main) && !had.contains(topic), "{had:?}");
    on(&running, actions::FAVORITE, &[topic, main]);
    assert!(favorites().contains(main) && favorites().contains(topic));
    on(&running, actions::FAVORITE, &[topic, main]);
    assert!(!favorites().contains(main) && !favorites().contains(topic));
    on(&running, actions::DELETE, &[topic, main]);
    assert!(running.the_told().starts_with("git.delete-one-by-one:"));
    assert!(reference(&fixture, &work, topic).is_some());
}

/// G32, GT-70: the tree has the branches whose last commit is of the person, until it has all of them again.
#[test]
fn g32_gt70_the_tree_has_the_branches_of_the_person() {
    let fixture = Fixture::new();
    let root = fixture.repository("mine");
    fixture.git(&root, &["switch", "-q", "-c", "theirs"]);
    std::fs::write(root.join("o.txt"), "o\n").unwrap();
    fixture.git(&root, &["add", "o.txt"]);
    let other = "--author=Other <other@example.org>";
    fixture.git(&root, &["commit", "-q", other, "-m", "of somebody else"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    let mine = || {
        let source = log::source(&running.git);
        wait(source.branches()).unwrap().unwrap().mine
    };
    assert_eq!(mine(), None);
    running.command(SHOW_MINE, Vec::new()).unwrap();
    let shown = mine().expect("only some");
    assert_eq!(shown.into_iter().collect::<Vec<_>>(), ["refs/heads/main"]);
    running.command(SHOW_MINE, Vec::new()).unwrap();
    assert_eq!(mine(), None);
}
