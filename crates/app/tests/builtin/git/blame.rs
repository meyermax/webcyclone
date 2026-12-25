//! Blame (GIT-6, step 8 of stage 3, docs/decisions/0059) on real repositories: the answer of the plugin to
//! `vcs-handler.annotations` against `git blame` of the same file — Cyrillic, CRLF, a renamed file, several
//! authors; a new, an untracked and a binary file are told so; a project that is not trusted is annotated
//! without the programs of its repository; the command of an annotation shows its commit in the log.

use webcyclone_builtin_git::{PROVIDER, log::commands::SHOW_COMMIT};
use webcyclone_core::{
    api::{commands::Argument, errors::ApiError, vcs::Annotation, vcs_handler::VcsHandler},
    testing::wait,
};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

fn annotations(running: &Running, path: &str) -> Result<Vec<Annotation>, ApiError> {
    wait(running.git.annotations(PROVIDER.into(), path.into()))
}

/// The commit of each line, by the annotations.
fn by_line(annotations: &[Annotation]) -> Vec<String> {
    let mut lines = Vec::new();
    for annotation in annotations {
        assert_eq!(
            annotation.lines.start.line as usize,
            lines.len(),
            "the runs follow each other"
        );
        for _ in annotation.lines.start.line..annotation.lines.end.line {
            lines.push(annotation.revision.clone());
        }
    }
    lines
}

/// The commit of each line as `git blame -l -s` says it.
fn git_blame(fixture: &Fixture, root: &std::path::Path, path: &str) -> Vec<String> {
    let output = fixture.git(root, &["blame", "--root", "-l", "-s", "HEAD", "--", path]);
    output
        .lines()
        .map(|line| line.trim_start_matches('^').chars().take(40).collect())
        .collect()
}

/// A commit by another author.
fn commit_as(
    fixture: &Fixture,
    root: &std::path::Path,
    author: &str,
    file: &str,
    text: &str,
    message: &str,
) {
    write(&root.join(file), text);
    fixture.git(root, &["add", file]);
    let name = format!("user.name={author}");
    fixture.git(root, &["-c", &name, "commit", "-q", "-m", message]);
}

/// GIT-6: the commit, the author, the time and the summary of every line are the ones of `git blame`: lines of
/// three commits by two authors with Cyrillic names, CRLF line breaks, the lines of a file that was renamed
/// since they were written.
#[test]
fn git6_the_annotations_are_the_blame_of_git() {
    let fixture = Fixture::new();
    let root = fixture.repository("blame");
    commit_as(
        &fixture,
        &root,
        "Анна Петрова",
        "src/old.ts",
        "один\r\nдва\r\nтри\r\n",
        "Первая версия",
    );
    commit_as(
        &fixture,
        &root,
        "Boris",
        "src/old.ts",
        "один\r\nДВА\r\nтри\r\nчетыре\r\n",
        "Second",
    );
    fixture.git(&root, &["mv", "src/old.ts", "src/new.ts"]);
    fixture.git(&root, &["commit", "-q", "-m", "rename"]);
    commit_as(
        &fixture,
        &root,
        "Анна Петрова",
        "src/new.ts",
        "один\r\nДВА\r\nтри\r\nчетыре\r\nпять\r\n",
        "Пятая строка",
    );
    let running = start_in(&fixture, &root, Start::default());
    let found = annotations(&running, "src/new.ts").unwrap();
    assert_eq!(by_line(&found), git_blame(&fixture, &root, "src/new.ts"));
    let described: Vec<String> = found
        .iter()
        .map(|annotation| {
            format!(
                "{}..{} {} {}",
                annotation.lines.start.line,
                annotation.lines.end.line,
                annotation.author,
                annotation.summary
            )
        })
        .collect();
    assert_eq!(
        described,
        [
            "0..1 Анна Петрова Первая версия",
            "1..2 Boris Second",
            "2..3 Анна Петрова Первая версия",
            "3..4 Boris Second",
            "4..5 Анна Петрова Пятая строка",
        ],
        "the lines before the rename keep their commits"
    );
    let first = fixture.git(
        &root,
        &[
            "log",
            "--format=%H %at",
            "--diff-filter=A",
            "--follow",
            "--",
            "src/new.ts",
        ],
    );
    let (id, time) = first.split_once(' ').unwrap();
    assert_eq!(found[0].revision, id);
    assert_eq!(found[0].time, time.parse::<i64>().unwrap());
    // The file of the project is named as the core names it: relative to the root, or absolute.
    let absolute = root.join("src/new.ts");
    let again = annotations(&running, absolute.to_str().unwrap()).unwrap();
    assert_eq!(again, found);
}

/// GIT-6: a file HEAD does not have and a binary one get an answer that says why there is nothing to annotate;
/// so does a project without a repository.
#[test]
fn git6_new_untracked_and_binary_files_are_told_so() {
    let fixture = Fixture::new();
    let root = fixture.repository("kinds");
    std::fs::write(root.join("image.bin"), [0u8, 1, 2, 0, 255]).unwrap();
    fixture.git(&root, &["add", "image.bin"]);
    fixture.git(&root, &["commit", "-q", "-m", "binary"]);
    write(&root.join("staged.txt"), "new\n");
    fixture.git(&root, &["add", "staged.txt"]);
    write(&root.join("untracked.txt"), "untracked\n");
    let running = start_in(&fixture, &root, Start::default());
    let code = |path: &str| {
        let annotated = annotations(&running, path);
        annotated
            .expect_err(&format!("{path} has nothing to annotate"))
            .code
    };
    assert_eq!(code("staged.txt"), "git.not-committed");
    assert_eq!(code("untracked.txt"), "git.not-committed");
    assert_eq!(code("image.bin"), "git.binary");
    let error = annotations(&running, "staged.txt").unwrap_err();
    assert!(error.message.contains("new or not tracked"), "{error:?}");

    let elsewhere = fixture.path("plain");
    std::fs::create_dir_all(&elsewhere).unwrap();
    write(&elsewhere.join("a.txt"), "a\n");
    let without = start_in(&fixture, &elsewhere, Start::default());
    assert_eq!(
        annotations(&without, "a.txt").unwrap_err().code,
        "git.no-repository"
    );
}

/// SEC-2, GIT-6: a project that is not trusted is annotated, and the filter of its repository does not run.
#[test]
fn sec2_an_untrusted_project_is_annotated_without_its_programs() {
    let fixture = Fixture::new();
    let root = fixture.repository("untrusted");
    let trace = fixture.path("trace");
    fixture.git(
        &root,
        &[
            "config",
            "filter.probe.clean",
            &format!("sh -c 'echo clean >> {}; cat'", trace.display()),
        ],
    );
    fixture.git(
        &root,
        &[
            "config",
            "diff.probe.textconv",
            &format!("sh -c 'echo textconv >> {}; cat $0'", trace.display()),
        ],
    );
    write(
        &root.join(".gitattributes"),
        "*.txt filter=probe diff=probe\n",
    );
    fixture.git(&root, &["add", ".gitattributes"]);
    fixture.git(&root, &["commit", "-q", "-m", "attributes"]);
    let _ = std::fs::remove_file(&trace);
    let running = start_in(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    let found = annotations(&running, "a.txt").unwrap();
    assert_eq!(by_line(&found), git_blame(&fixture, &root, "a.txt"));
    // `git blame` of the test runs the programs of the repository: the plugin does not.
    assert!(
        trace.exists(),
        "the program of the repository runs for git blame"
    );
    let _ = std::fs::remove_file(&trace);
    annotations(&running, "a.txt").unwrap();
    assert!(
        !trace.exists(),
        "no program of the repository ran: {:?}",
        std::fs::read_to_string(&trace)
    );
}

/// GIT-6: the command of an annotation asks the log to select its commit and shows the window Git with the
/// focus.
#[test]
fn git6_the_command_of_an_annotation_shows_its_commit_in_the_log() {
    let fixture = Fixture::new();
    let root = fixture.repository("command");
    let running = start_in(&fixture, &root, Start::default());
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let state = running.git.log_state().clone();
    let seen = state.seen();
    let arguments = vec![
        Argument::new("path", "a.txt"),
        Argument::new("revision", head.as_str()),
    ];
    running.command(SHOW_COMMIT, arguments).unwrap();
    assert_eq!(state.news(seen).select.as_deref(), Some(head.as_str()));
    assert_eq!(running.host.take_log(), ["show git.log with focus"]);
}

/// GT-130, GT-132: with the setting other spaces are no change of a line; a commit that is hidden gives its lines back to
/// the ones that wrote them, until the hidden ones come back; an id the repository does not have hides nothing and breaks
/// nothing.
#[test]
fn g47_gt130_gt132_a_commit_that_only_formats_is_looked_behind() {
    let fixture = Fixture::new();
    let root = fixture.repository("formatted");
    commit_as(
        &fixture,
        &root,
        "Anna",
        "a.js",
        "if (a) {\nb();\n}\n",
        "Written",
    );
    commit_as(
        &fixture,
        &root,
        "Boris",
        "a.js",
        "if (a) {\n  b();\n}\n",
        "Formatted",
    );
    let formatted = fixture.git(&root, &["rev-parse", "HEAD"]);
    let running = start_in(&fixture, &root, Start::default());
    let author = |running: &Running| {
        let found = annotations(running, "a.js").unwrap();
        let line = found
            .iter()
            .find(|one| one.lines.start.line <= 1 && 1 < one.lines.end.line);
        line.unwrap().author.clone()
    };
    assert_eq!(author(&running), "Boris");
    running
        .host
        .settings
        .set("git.blame-ignore-whitespace", true);
    assert_eq!(author(&running), "Anna");
    running
        .host
        .settings
        .set("git.blame-ignore-whitespace", false);
    assert_eq!(author(&running), "Boris");

    let hide = |revision: &str| {
        let args = vec![
            Argument::new("path", "a.js"),
            Argument::new("revision", revision),
        ];
        running.command("git.hide-revision", args).unwrap();
    };
    hide("1234567890123456789012345678901234567890");
    assert_eq!(author(&running), "Boris");
    hide(&formatted);
    assert_eq!(author(&running), "Anna");
    running
        .command("git.restore-hidden-revisions", Vec::new())
        .unwrap();
    assert_eq!(author(&running), "Boris");
    running
        .command("git.restore-hidden-revisions", Vec::new())
        .unwrap();
    assert!(running.the_told().starts_with("git.no-hidden-revisions:"));
}

/// GT-128: from a line of the column to what its commit did to the file, also under its old name, and to the page of the
/// commit on the server; words that are no id of a commit do nothing.
#[test]
fn g16_gt128_the_difference_and_the_page_of_a_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("from-the-column");
    commit_as(&fixture, &root, "Anna", "old.js", "one\ntwo\n", "Written");
    let written = fixture.git(&root, &["rev-parse", "HEAD"]);
    fixture.git(&root, &["mv", "old.js", "a.js"]);
    fixture.git(&root, &["commit", "-q", "-m", "Renamed"]);
    let address = "git@gitlab.example.com:group/project.git";
    fixture.git(&root, &["remote", "add", "origin", address]);
    let there = "refs/remotes/origin/main";
    fixture.git(&root, &["update-ref", there, "HEAD"]);
    let running = start_in(&fixture, &root, Start::default());
    let done = |command: &str, revision: &str| {
        running.host.take_log();
        let args = vec![
            Argument::new("path", "a.js"),
            Argument::new("revision", revision),
        ];
        running.command(command, args).unwrap();
        running.host.take_log()
    };
    let difference = done("git.show-diff-of-revision", &written);
    let expected = format!("open-view git.diff {written}^ {written} old.js with focus");
    assert_eq!(difference, [expected]);
    let page = format!("open-url https://gitlab.example.com/group/project/-/commit/{written}");
    assert_eq!(done("git.open-revision-on-hosting", &written), [page]);
    for command in ["git.show-diff-of-revision", "git.open-revision-on-hosting"] {
        assert!(done(command, "--all").is_empty());
    }
}

/// GT-123: the commits that changed the selected lines, the newest first, with what each did to them; a commit that changed
/// other lines is not among them.
#[test]
fn g47_gt123_the_history_of_some_lines() {
    use webcyclone_builtin_git::lines_history::{self, Lines};

    let fixture = Fixture::new();
    let root = fixture.repository("history-of-lines");
    commit_as(
        &fixture,
        &root,
        "Anna",
        "a.js",
        "one\ntwo\nthree\n",
        "Written",
    );
    commit_as(
        &fixture,
        &root,
        "Boris",
        "a.js",
        "one\ntwo\nTHREE\n",
        "Another line",
    );
    commit_as(
        &fixture,
        &root,
        "Clara",
        "a.js",
        "zero\none\nTWO\nTHREE\n",
        "The line",
    );
    let running = start_in(&fixture, &root, Start::default());
    let of = Lines {
        path: "a.js".into(),
        lines: 2..3,
    };
    let entries = wait(lines_history::source(&running.git).read(&of)).unwrap();
    let told: Vec<(&str, &str)> = entries
        .iter()
        .map(|entry| (entry.author.as_str(), entry.summary.as_str()))
        .collect();
    assert_eq!(told, [("Clara", "The line"), ("Anna", "Written")]);
    assert!(entries[0].patch.contains(&"-two".to_owned()), "{entries:?}");
    assert!(entries[0].patch.contains(&"+TWO".to_owned()));
}
