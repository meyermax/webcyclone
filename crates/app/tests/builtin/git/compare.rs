//! Compare Versions and Compare with Local of the log, and the difference of a file of several selected commits (G10,
//! docs/decisions/0197), on real repositories.

use webcyclone_builtin_git::{
    diff::{self, DiffKey},
    history::compare::{COMPARE_LOCAL, COMPARE_VERSIONS, COMPARED_FILES, VERSIONS_DIFF},
    log::{self, ObjectId, several::combined},
};
use webcyclone_core::{
    api::{commands::Argument, texts::Label},
    testing::wait,
};

use super::{
    branching::start_in,
    history::{asked, element, id, three},
    support::{Fixture, Running, Start, write},
};

/// The selected commits, as the core gives them: the newest first.
fn elements(ids: &[&str]) -> Vec<Argument> {
    let all: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    vec![
        Argument::new("element", ids[0]),
        Argument::new("elements", all),
    ]
}

/// The files that a difference goes through.
fn files_with(running: &Running, key: &DiffKey) -> Option<Vec<String>> {
    let files = wait(diff::source(&running.git).files(key))?;
    Some(files.iter().map(DiffKey::encode).collect())
}

/// G10, GT-100: two selected commits are compared: a list has the files that differ, by what became of them from the
/// older one to the newer; a file opens its difference, which goes on to the others.
#[test]
fn g10_gt100_two_commits_are_compared() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let old = id(&fixture, &root, "HEAD~1");
    fixture.git(&root, &["mv", "b.txt", "d.txt"]);
    fixture.commit(&root, "a.txt", "changed\n", "fourth");
    let new = id(&fixture, &root, "HEAD");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(COMPARE_VERSIONS, elements(&[&new, &old]))
        .unwrap();
    assert_eq!(
        asked(&running),
        [format!("show-list git.compared-files {old} {new} center")]
    );
    let items = running
        .host
        .calls
        .pick_list_items(COMPARED_FILES, Some(format!("{old} {new}")));
    let items = wait(items.unwrap()).unwrap();
    let shown = items.iter().map(|item| {
        let Label::Data(path) = &item.label else {
            panic!("not a path: {item:?}");
        };
        let kind = item.group_key.as_deref().unwrap_or_default();
        let kind = kind.trim_start_matches("branches-panel.diff-");
        format!("{kind} {path} {}", item.detail.as_deref().unwrap_or("-"))
    });
    let shown: Vec<String> = shown.collect();
    assert_eq!(
        shown,
        ["modified a.txt -", "added c.txt -", "renamed d.txt b.txt"]
    );
    let open = |item: usize| {
        let command = &items[item].command;
        assert_eq!(command.command, VERSIONS_DIFF);
        running
            .command(VERSIONS_DIFF, command.arguments.clone())
            .unwrap();
        asked(&running)
    };
    assert_eq!(
        open(0),
        [format!("open-view git.diff {old} {new} a.txt with focus")]
    );
    assert_eq!(
        open(2),
        [format!(
            "open-view git.diff {old} {new} d.txt b.txt with focus"
        )]
    );
    let key = DiffKey::of_versions(&old, &new, "c.txt", None);
    let expected = [
        format!("{old} {new} a.txt"),
        format!("{old} {new} c.txt"),
        format!("{old} {new} d.txt b.txt"),
    ];
    assert_eq!(files_with(&running, &key), Some(expected.to_vec()));
}

/// G10, GT-100: only two commits are compared, and not when their files are the same.
#[test]
fn g10_gt100_what_is_not_compared() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.git(&root, &["commit", "-q", "--allow-empty", "-m", "empty"]);
    let ids = ["HEAD", "HEAD~1", "HEAD~2"].map(|name| id(&fixture, &root, name));
    let running = start_in(&fixture, &root, Start::default());
    let told = |arguments: Vec<Argument>| {
        running.command(COMPARE_VERSIONS, arguments).unwrap();
        running.the_told()
    };
    let two = "git.compare-two: Select two commits to compare them";
    assert_eq!(told(element(&ids[0])), two);
    assert_eq!(told(elements(&[&ids[0], &ids[1], &ids[2]])), two);
    assert_eq!(
        told(elements(&[&ids[0], &ids[1]])),
        "git.versions-are-same: The files of the two commits are the same"
    );
    let nothing = told(elements(&[&ids[0], "nothing"]));
    assert!(nothing.starts_with("git.no-commit-selected: "), "{nothing}");
    assert!(asked(&running).is_empty());
}

/// G10, GT-100, GT-101: a commit is compared with the files as they are; nothing changes by it, so a project that is not
/// trusted compares too.
#[test]
fn g10_gt101_a_commit_is_compared_with_the_working_tree() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let (first, third) = (id(&fixture, &root, "HEAD~2"), id(&fixture, &root, "HEAD"));
    let running = start_in(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    running.command(COMPARE_LOCAL, element(&first)).unwrap();
    assert_eq!(
        asked(&running),
        [format!("show-list git.branch-diff-files {first} center")]
    );
    running
        .command(COMPARE_VERSIONS, elements(&[&third, &first]))
        .unwrap();
    assert_eq!(
        asked(&running),
        [format!(
            "show-list git.compared-files {first} {third} center"
        )]
    );
    running.command(COMPARE_LOCAL, element("nothing")).unwrap();
    assert!(running.the_told().starts_with("git.no-commit-selected: "));
}

/// G10, GT-73: the difference of a file of several selected commits is from before the first of them that changed it to
/// after the last one, and goes through the files of all of them; the one of a commit alone through its own again.
#[test]
fn g10_gt73_the_difference_of_a_file_of_several_commits() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.commit(&root, "b.txt", "b\nmore\n", "fourth");
    write(&root.join("a.txt"), "not committed\n");
    let ids = ["HEAD", "HEAD~1", "HEAD~2"].map(|name| id(&fixture, &root, name));
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let details = |id: &String| {
        let id = ObjectId::from_hex(id.as_bytes()).unwrap();
        wait(source.details(id)).unwrap()
    };
    let files = combined(&ids.iter().map(details).collect::<Vec<_>>());
    let [fourth, third, second] = &ids;
    source.open_diff(&files, 0);
    let of_both = format!("{second}^ {fourth} b.txt");
    assert_eq!(
        asked(&running),
        [format!("open-view git.diff {of_both} with focus")]
    );
    let list = Some(vec![of_both, format!("{third}^ {third} c.txt")]);
    let of_b = DiffKey::of_several(second, fourth, "b.txt", None);
    assert_eq!(files_with(&running, &of_b), list);
    let of_c = DiffKey::in_commit(third, "c.txt", None);
    assert_eq!(files_with(&running, &of_c), list, "one of the same list");

    source.open_diff(&combined(&[details(fourth)]), 0);
    let alone = format!("{fourth}^ {fourth} b.txt");
    assert_eq!(
        asked(&running),
        [format!("open-view git.diff {alone} with focus")]
    );
    let of_one = DiffKey::in_commit(fourth, "b.txt", None);
    assert_eq!(files_with(&running, &of_one), Some(vec![alone]));
    assert_eq!(files_with(&running, &of_b), None);
}
