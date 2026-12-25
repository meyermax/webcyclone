//! The filters of the log with several values, and Go to Hash/Branch/Tag (G44, docs/decisions/0197), on real repositories:
//! what the fields take and what they refuse, and the commits against `git log`.

use std::sync::Arc;

use webcyclone_builtin_git::log::{
    self, Fed, Filter, LogSource,
    commands::{
        BRANCHES_PROMPT, FILTER_AUTHORS, FILTER_BRANCHES, FILTER_PATHS, GO_TO, GO_TO_REVISION,
        SELECT_BRANCHES, SELECT_PATHS, SELECT_USERS,
    },
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    history::{asked, id, three},
    support::{Fixture, Running, Start},
};

fn typed(text: &str) -> Vec<Argument> {
    vec![Argument::new("text", text)]
}

/// The ids of the commits of the filter the commands chose.
pub fn ids(source: &Arc<dyn LogSource>) -> Vec<String> {
    let reading = source.read(&source.state().filter());
    let mut ids = Vec::new();
    while let Some(fed) = wait(reading.next()) {
        match fed {
            Fed::Part(part) => ids.extend(part.commits.iter().map(|commit| commit.id.to_string())),
            Fed::Failed(error) => panic!("{error}"),
            _ => {}
        }
    }
    ids
}

/// `main` with "first", "second", "third" and "last"; `topic` from "second" with two commits of Анна; the tag `v1` at
/// "second". Each of the later ones is a minute after the one before: git orders the branches by the time, and what was
/// made in one second would be in an order of chance.
fn branches(fixture: &Fixture) -> std::path::PathBuf {
    let root = three(fixture);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let clock = std::cell::Cell::new(now.unwrap().as_secs());
    let commit = |arguments: &[&str]| {
        clock.set(clock.get() + 60);
        let date = format!("@{} +0000", clock.get());
        let output = std::process::Command::new("git")
            .args(["commit", "-q"])
            .args(arguments)
            .current_dir(&root)
            .envs(fixture.environment())
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .unwrap();
        assert!(output.status.success(), "{arguments:?}: {output:?}");
    };
    fixture.git(&root, &["tag", "v1", "HEAD~1"]);
    fixture.git(&root, &["switch", "-q", "-c", "topic", "HEAD~1"]);
    let anna = |file: &str, message: &str| {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "of Анна\n").unwrap();
        fixture.git(&root, &["add", file]);
        let author = "--author=Анна Петрова <anna@example.org>";
        commit(&[author, "-m", message]);
    };
    anna("docs/x.md", "of topic");
    anna("sub/y.txt", "of topic again");
    fixture.git(&root, &["switch", "-q", "main"]);
    // The directory went with the file of the other branch.
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/z.txt"), "z\n").unwrap();
    fixture.git(&root, &["add", "sub/z.txt"]);
    commit(&["-m", "last"]);
    root
}

/// G44, GT-75: the log of several branches, without the commits of one, of what one has after another, and of revisions that
/// are no branches, as `git log` has them; the filter keeps full names. The field comes back with what git does not know.
#[test]
fn g44_gt75_the_branches_that_were_typed() {
    let fixture = Fixture::new();
    let root = branches(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let of_git = |revisions: &[&str]| {
        let mut arguments = vec!["log", "--topo-order", "--format=%H"];
        arguments.extend(revisions);
        let ids = fixture.git(&root, &arguments);
        ids.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let third = id(&fixture, &root, "main~1");
    for (text, kept, revisions) in [
        (
            "main, topic",
            "refs/heads/main refs/heads/topic",
            &["main", "topic"][..],
        ),
        (
            "topic -main",
            "refs/heads/topic -refs/heads/main",
            &["topic", "^main"],
        ),
        (
            "-topic",
            "-refs/heads/topic",
            &["--branches", "--tags", "^topic"],
        ),
        ("v1..main", "refs/tags/v1..refs/heads/main", &["v1..main"]),
        ("topic..", "refs/heads/topic..HEAD", &["topic..HEAD"]),
        ("main~1", third.as_str(), &["main~1"]),
        (
            "main...topic",
            "refs/heads/main...refs/heads/topic",
            &["main...topic"],
        ),
    ] {
        running.command(FILTER_BRANCHES, typed(text)).unwrap();
        assert_eq!(
            source.state().filter().branch.as_deref(),
            Some(kept),
            "{text}"
        );
        assert_eq!(ids(&source), of_git(revisions), "{text}");
    }
    assert!(asked(&running).is_empty());
    running
        .command(FILTER_BRANCHES, typed("main, gone"))
        .unwrap();
    let refused = |prompt: &str, text: &str, error: &str| {
        vec![format!("ask-text {prompt} \"{text}\" error {error}")]
    };
    let expected = refused(BRANCHES_PROMPT, "main, gone", "log.filter.branch-unknown");
    assert_eq!(asked(&running), expected);
    let before = source.state().filter().branch;
    assert_eq!(
        before.as_deref(),
        Some("refs/heads/main...refs/heads/topic"),
        "it stays"
    );
    running.command(FILTER_BRANCHES, typed(" ")).unwrap();
    assert_eq!(source.state().filter(), Filter::default());
}

/// G44, GT-76: the commits of several authors, by a part of a name, and of several folders and files.
#[test]
fn g44_gt76_the_authors_and_the_paths_that_were_typed() {
    let fixture = Fixture::new();
    let root = branches(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    // The authors are the ones that the log has read.
    assert_eq!(ids(&source).len(), 6);
    running.command(FILTER_AUTHORS, typed("петр")).unwrap();
    assert_eq!(
        source.state().filter().author.as_deref(),
        Some("Анна Петрова")
    );
    assert_eq!(ids(&source).len(), 2);
    running
        .command(FILTER_AUTHORS, typed("Анна Петрова, tester"))
        .unwrap();
    let both = source.state().filter().author;
    assert_eq!(both.as_deref(), Some("Анна Петрова\nTester"));
    assert_eq!(ids(&source).len(), 6);
    running.command(FILTER_AUTHORS, typed("Clara")).unwrap();
    let refused = "ask-text git.log-users-prompt \"Clara\" error log.filter.author-unknown";
    assert_eq!(asked(&running), [refused]);
    running.command(FILTER_AUTHORS, typed("")).unwrap();

    running.command(FILTER_PATHS, typed("sub/, b.txt")).unwrap();
    assert_eq!(source.state().filter().path.as_deref(), Some("sub\nb.txt"));
    let arguments = [
        "log",
        "--all",
        "--topo-order",
        "--full-history",
        "--format=%H",
        "--",
    ];
    let of_git = fixture.git(&root, &[&arguments[..], &["sub", "b.txt"]].concat());
    let of_git: Vec<&str> = of_git.lines().collect();
    assert_eq!(of_git.len(), 3);
    assert_eq!(ids(&source), of_git);
}

/// G44: the fields open with what is chosen, as it may be typed again.
#[test]
fn g44_the_fields_have_what_is_chosen() {
    let fixture = Fixture::new();
    let root = branches(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let state = log::source(&running.git).state().clone();
    let opened = |running: &Running| {
        let mut opened = Vec::new();
        for command in [SELECT_BRANCHES, SELECT_USERS, SELECT_PATHS] {
            running.command(command, Vec::new()).unwrap();
            opened.extend(asked(running));
        }
        opened
    };
    let fields = |[branches, users, paths]: [&str; 3]| {
        [
            format!("ask-text git.log-branches-prompt \"{branches}\""),
            format!("ask-text git.log-users-prompt \"{users}\""),
            format!("ask-text git.log-paths-prompt \"{paths}\""),
        ]
    };
    assert_eq!(opened(&running), fields(["", "", ""]));
    state.set_branch(Some("refs/heads/main -refs/tags/v1".into()));
    state.set_author(Some("Анна Петрова\nTester".into()));
    state.set_path(Some("docs\nsub".into()));
    let chosen = ["main, -v1", "Анна Петрова, Tester", "docs, sub"];
    assert_eq!(opened(&running), fields(chosen));
}

/// G44, GT-74: a branch, a tag, a hash or its start is found, and the log goes to its commit; what git does not know is said
/// in the field.
#[test]
fn g44_gt74_go_to_a_hash_a_branch_a_tag() {
    let fixture = Fixture::new();
    let root = branches(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let state = log::source(&running.git).state().clone();
    running.command(GO_TO, Vec::new()).unwrap();
    assert_eq!(asked(&running), ["ask-text git.log-go-to-prompt \"\""]);
    let second = id(&fixture, &root, "v1");
    for (name, commit) in [
        ("v1", second.clone()),
        (" topic ", id(&fixture, &root, "topic")),
        (&second[..8], second.clone()),
        ("main~1", id(&fixture, &root, "main~1")),
    ] {
        let seen = state.seen();
        running.command(GO_TO_REVISION, typed(name)).unwrap();
        assert_eq!(state.news(seen).select, Some(commit), "{name}");
        assert_eq!(asked(&running), ["show git.log with focus"]);
        assert_eq!(state.filter(), Filter::default());
    }
    running.command(GO_TO_REVISION, typed("gone")).unwrap();
    let refused = "ask-text git.log-go-to-prompt \"gone\" error log.go-to.unknown";
    assert_eq!(asked(&running), [refused]);
}
