//! The pages on GitLab and GitHub (G31, docs/decisions/0199) on real repositories: which page the commands open and copy
//! for the lines of a file, for a row of the window Project and for a commit of the log, and what they say where there is
//! none. The remotes have addresses that nobody asks: nothing goes over the network, the links are only written down.

use std::path::Path;

use webcyclone_builtin_git::{
    blame::options::{OPEN_ISSUE, OPEN_PAGE},
    hosting::{COPY, COPY_COMMIT, OPEN, OPEN_COMMIT},
};
use webcyclone_core::{api::commands::Argument, testing::take};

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
    let element = element.map(|element| Argument::new("element", element));
    done_with(running, command, element.into_iter().collect())
}

fn done_with(running: &Running, command: &str, arguments: Vec<Argument>) -> Vec<String> {
    take(&running.host.log);
    running.command(command, arguments).unwrap();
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

/// G31, GT-191: the lines of a file that the window gives, and a row of the window Project — a file, a directory, the
/// root of the project — in the commit of HEAD.
#[test]
fn g31_gt191_the_page_of_a_place() {
    let fixture = Fixture::new();
    let (root, id) = hosted(&fixture, "places", REMOTE);
    let running = start_in(&fixture, &root, Start::default());
    let page = format!("{PAGE}/blob/{id}/src/shop.ts");
    let at = |first: i64, last: i64| {
        let mut arguments = vec![Argument::new("element", "src/shop.ts")];
        arguments.push(Argument::new("first-line", first));
        arguments.push(Argument::new("last-line", last));
        done_with(&running, OPEN, arguments)
    };
    assert_eq!(at(1, 2), [format!("open-url {page}#L1-2")]);
    assert_eq!(at(2, 2), [format!("open-url {page}#L2")]);
    let copied = done(&running, COPY, Some("src/shop.ts"));
    assert_eq!(copied, [format!("copied {page}")]);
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

/// G13, G31, GT-201: a line of the annotations leads to the issue that the whole message of its commit names, and to the
/// page of the commit; a commit without an issue is told of, and what is no commit does nothing.
#[test]
fn g13_g31_gt201_the_issue_and_the_page_of_an_annotated_line() {
    let fixture = Fixture::new();
    let (root, without) = hosted(&fixture, "annotated", REMOTE);
    write(&root.join("src/shop.ts"), "one\ntwo\nfour\n");
    let message = "The last line\n\nCloses PDU-12, see PDU-13";
    fixture.git(&root, &["commit", "-q", "-am", message]);
    let with = fixture.git(&root, &["rev-parse", "HEAD"]);
    pushed(&fixture, &root);
    let running = start_in(&fixture, &root, Start::default());
    let of = |command: &str, revision: &str| {
        let arguments = vec![
            Argument::new("path", "src/shop.ts"),
            Argument::new("revision", revision),
        ];
        done_with(&running, command, arguments)
    };
    let told = |commit: &str| [format!("git.no-issue-of-revision commit={}", &commit[..8])];
    assert_eq!(
        of(OPEN_ISSUE, &with),
        told(&with),
        "nobody said what an issue is"
    );
    let links = vec![r"[A-Z]+-\d+ ;; https://jira.example.com/browse/$0".to_owned()];
    running.host.settings.set("git.issue-links", links);
    let issue = "open-url https://jira.example.com/browse/PDU-12";
    assert_eq!(of(OPEN_ISSUE, &with), [issue]);
    assert_eq!(of(OPEN_ISSUE, &without), told(&without));
    assert_eq!(
        of(OPEN_PAGE, &with),
        [format!("open-url {PAGE}/commit/{with}")]
    );
    for command in [OPEN_ISSUE, OPEN_PAGE] {
        assert_eq!(of(command, "--all"), [""; 0]);
    }
}

/// G31, G51: the issue and the page of an annotated line are looked for in the repository its file is in, whichever the
/// window works with.
#[test]
fn g31_g51_the_page_of_a_line_in_a_repository_inside() {
    let fixture = Fixture::new();
    let (root, own) = hosted(&fixture, "around", REMOTE);
    let (library, _) = hosted(&fixture, "around/ui", "git@github.com:owner/ui.git");
    fixture.git(&library, &["commit", "-q", "--allow-empty", "-m", "See #7"]);
    let inner = fixture.git(&library, &["rev-parse", "HEAD"]);
    pushed(&fixture, &library);
    // The one around has the commit as well: the file says whose it is.
    fixture.git(&root, &["fetch", "-q", library.to_str().unwrap(), "HEAD"]);
    let running = start_in(&fixture, &root, Start::default());
    let links = vec![r"#(\d+) ;; https://github.com/owner/ui/issues/$1".to_owned()];
    running.host.settings.set("git.issue-links", links);
    let of = |command: &str, path: &str, revision: &str| {
        let arguments = [("path", path), ("revision", revision)];
        let arguments = arguments.map(|(name, value)| Argument::new(name, value));
        done_with(&running, command, arguments.into())
    };
    let page = format!("open-url {PAGE}/commit/{own}");
    assert_eq!(of(OPEN_PAGE, "src/shop.ts", &own), [page]);
    let page = format!("open-url https://github.com/owner/ui/commit/{inner}");
    assert_eq!(of(OPEN_PAGE, "ui/src/shop.ts", &inner), [page]);
    let issue = "open-url https://github.com/owner/ui/issues/7";
    assert_eq!(of(OPEN_ISSUE, "ui/src/shop.ts", &inner), [issue]);
}
