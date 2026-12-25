//! The pages on GitLab and GitHub (G31, docs/decisions/0199) on real repositories: which page the commands open and copy
//! for the file in front, for a row of the window Project and for a commit of the log, and what they say where there is
//! none. The remotes have addresses that nobody asks: nothing goes over the network, the links are only written down.

use std::path::Path;

use webcyclone_builtin_git::hosting::{COPY, COPY_COMMIT, OPEN, OPEN_COMMIT};
use webcyclone_core::{
    api::{
        commands::Argument,
        text::{Position, Range},
    },
    testing::take,
};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

const REMOTE: &str = "git@gitlab.example.com:group/project.git";
const PAGE: &str = "https://gitlab.example.com/group/project/-";

/// `main` is on `origin` as it is now.
fn pushed(fixture: &Fixture, root: &Path) {
    fixture.git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
}

fn commit(fixture: &Fixture, root: &Path, file: &str, text: &str) -> String {
    write(&root.join(file), text);
    fixture.git(root, &["add", file]);
    fixture.git(root, &["commit", "-q", "-m", file]);
    fixture.git(root, &["rev-parse", "HEAD"])
}

/// A repository whose first commit, with `a.txt` and `src/shop.ts`, is on a remote.
fn hosted(fixture: &Fixture, name: &str, remote: &str) -> (std::path::PathBuf, String) {
    let root = fixture.repository(name);
    let id = commit(fixture, &root, "src/shop.ts", "one\ntwo\nthree\n");
    fixture.git(&root, &["remote", "add", "origin", remote]);
    pushed(fixture, &root);
    (root, id)
}

/// What a command did: the page it opened, the link it copied, the notification it showed.
fn done(running: &Running, command: &str, element: Option<&str>) -> Vec<String> {
    take(&running.host.log);
    let element = element.map(|element| Argument::new("element", element));
    running
        .command(command, element.into_iter().collect())
        .unwrap();
    let copied = running.copied.take().map(|link| format!("copied {link}"));
    let told = std::mem::take(&mut *running.told.shown.lock().unwrap());
    let told = told.into_iter().map(|(id, arguments)| {
        let arguments = arguments
            .iter()
            .map(|it| format!(" {}={}", it.name, it.value));
        format!("{id}{}", arguments.collect::<String>())
    });
    let log = take(&running.host.log).into_iter();
    let opened = log.filter(|line| line.starts_with("open-url "));
    opened.chain(copied).chain(told).collect()
}

/// G31, GT-191: the file in front at the selected lines, and a row of the window Project — a file, a directory, the root
/// of the project — in the commit of HEAD.
#[test]
fn g31_gt191_the_page_of_a_place() {
    let fixture = Fixture::new();
    let (root, id) = hosted(&fixture, "places", REMOTE);
    let running = start_in(&fixture, &root, Start::default());
    let documents = &running.host.documents;
    documents.add_file("src/shop.ts", "one\ntwo\nthree\n");
    documents.open("src/shop.ts");
    documents.select(Range::new(Position::new(0, 1), Position::new(2, 0)));
    let page = format!("{PAGE}/blob/{id}/src/shop.ts");
    assert_eq!(
        done(&running, OPEN, None),
        [format!("open-url {page}#L1-2")]
    );
    assert_eq!(done(&running, COPY, None), [format!("copied {page}#L1-2")]);
    let of_a_row = |path: &str| done(&running, OPEN, Some(path));
    assert_eq!(of_a_row("src/shop.ts"), [format!("open-url {page}")]);
    assert_eq!(of_a_row("src"), [format!("open-url {PAGE}/tree/{id}/src")]);
    assert_eq!(of_a_row(""), [format!("open-url {PAGE}/tree/{id}")]);
}

/// G31, GT-197: the project is a directory of a repository on GitHub, and the branch is of another remote than `origin`.
#[test]
fn g31_gt197_a_project_inside_a_repository_on_github() {
    let fixture = Fixture::new();
    let (root, id) = hosted(&fixture, "inside", "git@github.com:somebody/fork.git");
    let upstream = "https://person:secret@github.com/owner/project.git";
    fixture.git(&root, &["remote", "add", "upstream", upstream]);
    fixture.git(&root, &["config", "branch.main.remote", "upstream"]);
    fixture.git(&root, &["config", "branch.main.merge", "refs/heads/main"]);
    let running = start_in(&fixture, &root.join("src"), Start::default());
    let page = "https://github.com/owner/project";
    let copied = |path: &str| done(&running, COPY, Some(path));
    assert_eq!(
        copied("shop.ts"),
        [format!("copied {page}/blob/{id}/src/shop.ts")]
    );
    assert_eq!(copied(""), [format!("copied {page}/tree/{id}/src")]);
}

/// G31, GT-191: HEAD is not on the remote yet. A file that is the same in the last commit there is shown in that one; for
/// another one the person is told to push: the browser is not opened, the link is copied for later.
#[test]
fn g31_gt191_a_commit_that_is_not_pushed() {
    let fixture = Fixture::new();
    let (root, there) = hosted(&fixture, "ahead", REMOTE);
    let own = commit(&fixture, &root, "a.txt", "changed\n");
    let running = start_in(&fixture, &root, Start::default());
    let page = format!("open-url {PAGE}/blob/{there}/src/shop.ts");
    assert_eq!(done(&running, OPEN, Some("src/shop.ts")), [page]);
    let short = &own[..8];
    assert_eq!(
        done(&running, OPEN, Some("a.txt")),
        [format!("git.page-not-pushed commit={short} remote=origin")]
    );
    assert_eq!(
        done(&running, COPY, Some("a.txt")),
        [
            format!("copied {PAGE}/blob/{own}/a.txt"),
            format!("git.link-not-pushed commit={short} remote=origin")
        ]
    );
    // It is there after a push.
    pushed(&fixture, &root);
    let page = format!("open-url {PAGE}/blob/{own}/a.txt");
    assert_eq!(done(&running, OPEN, Some("a.txt")), [page]);
}

/// G31, GT-102: a commit of the log, and one that is on no branch of the remote; without one nothing happens.
#[test]
fn g31_gt102_the_page_of_a_commit() {
    let fixture = Fixture::new();
    let (root, there) = hosted(&fixture, "commits", REMOTE);
    let before = fixture.git(&root, &["rev-parse", "HEAD^"]);
    let own = commit(&fixture, &root, "b.txt", "b\n");
    let running = start_in(&fixture, &root, Start::default());
    for id in [&there, &before] {
        let page = format!("{PAGE}/commit/{id}");
        assert_eq!(
            done(&running, OPEN_COMMIT, Some(id)),
            [format!("open-url {page}")]
        );
        assert_eq!(
            done(&running, COPY_COMMIT, Some(id)),
            [format!("copied {page}")]
        );
    }
    let not_there = format!("git.page-not-pushed commit={} remote=origin", &own[..8]);
    assert_eq!(done(&running, OPEN_COMMIT, Some(&own)), [not_there]);
    assert_eq!(done(&running, OPEN_COMMIT, None), [""; 0]);
}

/// G31: where there is no page the person is told why.
#[test]
fn g31_gt191_there_is_no_page() {
    let fixture = Fixture::new();
    let (root, _) = hosted(&fixture, "other", "git@bitbucket.org:owner/project.git");
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(
        done(&running, OPEN, Some("a.txt")),
        ["git.page-of-another-hosting host=bitbucket.org"]
    );

    let (root, _) = hosted(&fixture, "new", REMOTE);
    write(&root.join("new.txt"), "new\n");
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(
        done(&running, COPY, Some("new.txt")),
        ["git.page-not-committed path=new.txt"]
    );

    let root = fixture.repository("alone");
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(
        done(&running, OPEN, Some("a.txt")),
        ["git.page-of-no-hosting"]
    );

    let elsewhere = fixture.path("plain");
    write(&elsewhere.join("a.txt"), "a\n");
    let running = start_in(&fixture, &elsewhere, Start::default());
    assert_eq!(
        done(&running, OPEN, Some("a.txt")),
        ["git.no-repository-page"]
    );
}
