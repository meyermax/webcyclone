//! The log (GIT-6, step 8 of stage 3, docs/decisions/0059) on real repositories: the order of `git log
//! --topo-order` with the graph laid out by parts, the filters by branch and by author against `git log`, the
//! details of a commit against `git show`, the references the log is read again for.

use std::{path::Path, sync::Arc};

use webcyclone_builtin_git::log::{
    self, ChangeKind, Fed, Filter, LabelKind, LogSource, ObjectId,
    graph::{EdgeKind, Graph},
};
use webcyclone_core::testing::wait;

use super::{
    branching::start_in,
    support::{Fixture, Start},
};

/// What a reading gave: the rows, their authors, the graph, the labels.
struct Read {
    ids: Vec<String>,
    lines: Vec<String>,
    graph: Option<Graph>,
    parts: usize,
    labels: Vec<String>,
}

fn read(source: &Arc<dyn LogSource>, filter: &Filter) -> Read {
    let reading = source.read(filter);
    let mut read = Read {
        ids: Vec::new(),
        lines: Vec::new(),
        graph: Some(Graph::default()),
        parts: 0,
        labels: Vec::new(),
    };
    let mut authors: Vec<String> = Vec::new();
    let mut started = false;
    let mut done = false;
    while let Some(fed) = wait(reading.next()) {
        match fed {
            Fed::Start { refs, .. } => {
                started = true;
                let mut labels: Vec<String> = refs
                    .labels
                    .values()
                    .flatten()
                    .map(|label| {
                        let kind = match label.kind {
                            LabelKind::Current => "current",
                            LabelKind::Head => "head",
                            LabelKind::Local => "local",
                            LabelKind::Remote => "remote",
                            LabelKind::Tag => "tag",
                        };
                        format!("{kind} {}", label.name)
                    })
                    .collect();
                labels.sort();
                read.labels = labels;
            }
            Fed::Part(part) => {
                read.parts += 1;
                authors.extend(part.authors);
                for commit in &part.commits {
                    read.ids.push(commit.id.to_string());
                    let author = &authors[commit.author as usize];
                    read.lines.push(format!("{author}\t{}", commit.subject));
                }
                match (&mut read.graph, part.graph) {
                    (Some(graph), Some(part)) => graph.append(part),
                    (graph, None) => *graph = None,
                    _ => {}
                }
            }
            Fed::Done { .. } => done = true,
            Fed::NoRepository => panic!("no repository"),
            Fed::Failed(reason) => panic!("failed: {reason}"),
            Fed::WrongPattern(reason) => panic!("not a regular expression: {reason}"),
        }
    }
    assert!(started && done, "a reading starts and ends");
    read
}

/// A history with what a graph meets: a branch merged back, a branch with a branch of its own, an octopus merge,
/// a history without a common commit merged in, a tag, an upstream, and a branch left unmerged. Cyrillic in the
/// names and the messages.
fn history(fixture: &Fixture, name: &str) -> std::path::PathBuf {
    let root = fixture.repository(name);
    // Each commit a minute after the one before: `git` and `gix` order the tips of the log by time, and commits
    // of the same second would be in an order of chance.
    let clock = std::cell::Cell::new(1_700_000_000_i64);
    let git = |arguments: &[&str]| {
        clock.set(clock.get() + 60);
        let date = format!("@{} +0000", clock.get());
        let mut all = vec!["-c", "core.hooksPath=/dev/null"];
        all.extend(arguments);
        let output = std::process::Command::new("git")
            .args(&all)
            .current_dir(&root)
            .envs(fixture.environment())
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
    };
    let commit = |file: &str, text: &str, message: &str| {
        std::fs::write(root.join(file), text).unwrap();
        git(&["add", file]);
        git(&["commit", "-q", "-m", message]);
    };
    commit("b.txt", "b\n", "второй коммит");
    git(&["switch", "-q", "-c", "feature"]);
    commit("f.txt", "f\n", "feature one");
    git(&["switch", "-q", "-c", "sub"]);
    commit("s.txt", "s\n", "sub of feature");
    git(&["switch", "-q", "feature"]);
    commit("f.txt", "f2\n", "feature two");
    git(&["merge", "-q", "--no-edit", "--no-ff", "sub"]);
    git(&["switch", "-q", "main"]);
    commit("m.txt", "m\n", "main goes on");
    git(&["merge", "-q", "--no-edit", "--no-ff", "feature"]);
    git(&["tag", "v1.0"]);
    // Three branches into main at once.
    for branch in ["o1", "o2", "o3"] {
        git(&["switch", "-q", "-c", branch, "main"]);
        commit(
            &format!("{branch}.txt"),
            "o\n",
            &format!("octopus {branch}"),
        );
    }
    git(&["switch", "-q", "main"]);
    git(&["merge", "-q", "--no-edit", "o1", "o2", "o3"]);
    // Another root.
    // `switch --orphan` empties the index and the working tree.
    git(&["switch", "-q", "--orphan", "other"]);
    git(&[
        "-c",
        "user.name=Пётр Иванов",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "другой корень",
    ]);
    git(&["switch", "-q", "main"]);
    git(&[
        "merge",
        "-q",
        "--no-edit",
        "--allow-unrelated-histories",
        "other",
    ]);
    git(&["update-ref", "refs/remotes/origin/main", "main~1"]);
    git(&["switch", "-q", "-c", "left", "main~2"]);
    commit("l.txt", "l\n", "left unmerged");
    git(&["switch", "-q", "main"]);
    root
}

fn git_log(fixture: &Fixture, root: &Path, arguments: &[&str]) -> Vec<String> {
    let mut all = vec!["log", "--topo-order"];
    all.extend(arguments);
    let output = fixture.git(root, &all);
    output.lines().map(str::to_owned).collect()
}

/// GIT-6: the log of every branch is the order of `git log --topo-order` row by row, with the authors and the
/// subjects of `git log`, a row of the graph for each commit, and the labels of the references.
#[test]
fn git6_the_log_is_the_topo_order_of_git_with_its_graph() {
    let fixture = Fixture::new();
    let root = history(&fixture, "log");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let read = read(&source, &Filter::default());
    let all = ["--branches", "--tags", "--remotes", "HEAD"];
    let ids = git_log(&fixture, &root, &[&all[..], &["--format=%H"]].concat());
    assert_eq!(read.ids, ids, "the order of git log --topo-order");
    let lines = git_log(
        &fixture,
        &root,
        &[&all[..], &["--format=%aN%x09%s"]].concat(),
    );
    assert_eq!(read.lines, lines);
    assert!(
        read.lines
            .iter()
            .any(|line| line == "Пётр Иванов\tдругой корень")
    );
    let graph = read.graph.expect("a graph");
    assert_eq!(graph.len(), ids.len());
    // The octopus opens a lane for each of its three branches.
    let octopus = ids
        .iter()
        .position(|id| {
            let parents = fixture.git(&root, &["rev-list", "--parents", "-n", "1", id]);
            parents.split(' ').count() == 4
        })
        .expect("the octopus merge");
    let out = graph
        .edges(octopus)
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Out);
    assert_eq!(out.count(), 3, "three lines out of the octopus");
    // Two roots: two rows end every lane that comes into them, and nothing goes out.
    let roots: Vec<usize> = (0..graph.len())
        .filter(|&row| {
            !graph
                .edges(row)
                .iter()
                .any(|edge| edge.kind == EdgeKind::Out)
        })
        .collect();
    assert_eq!(roots.len(), 2, "{roots:?}");
    assert!(graph.width >= 3, "{}", graph.width);
    assert_eq!(
        read.labels,
        [
            "current main",
            "local feature",
            "local left",
            "local o1",
            "local o2",
            "local o3",
            "local other",
            "local sub",
            "remote origin/main",
            "tag v1.0",
        ]
    );
}

/// GIT-6: the filter of a branch is `git log --topo-order <branch>` with its own graph; the one of an author is
/// `git log --author` of every branch, a flat list; the list of the filter has the authors of the log of the
/// branch read last.
#[test]
fn git6_the_filters_by_branch_and_by_author() {
    let fixture = Fixture::new();
    let root = history(&fixture, "filters");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let feature = Filter {
        branch: Some("refs/heads/feature".into()),
        author: None,
        ..Filter::default()
    };
    let read_feature = read(&source, &feature);
    assert_eq!(
        read_feature.ids,
        git_log(&fixture, &root, &["feature", "--format=%H"])
    );
    assert_eq!(
        read_feature.graph.expect("a graph").len(),
        read_feature.ids.len()
    );
    let remote = Filter {
        branch: Some("refs/remotes/origin/main".into()),
        author: None,
        ..Filter::default()
    };
    assert_eq!(
        read(&source, &remote).ids,
        git_log(&fixture, &root, &["origin/main", "--format=%H"])
    );
    let author = Filter {
        branch: None,
        author: Some("Пётр Иванов".into()),
        ..Filter::default()
    };
    let read_author = read(&source, &author);
    assert_eq!(read_author.lines, ["Пётр Иванов\tдругой корень"]);
    assert!(read_author.graph.is_none(), "a flat list");
    let tester = Filter {
        branch: Some("refs/heads/feature".into()),
        author: Some("Tester".into()),
        ..Filter::default()
    };
    assert_eq!(
        read(&source, &tester).ids,
        git_log(
            &fixture,
            &root,
            &["feature", "--author=Tester", "--format=%H"]
        )
    );
    // The authors of the log of every branch, for the list of the filter.
    read(&source, &Filter::default());
    assert_eq!(running.git.log_state().authors(), ["Tester", "Пётр Иванов"]);
}

/// GIT-6: the details of a commit: its message, author and files against the first parent as `git show
/// --name-status` has them; a merge against its first parent.
#[test]
fn git6_the_details_of_a_commit_are_the_ones_of_git() {
    let fixture = Fixture::new();
    let root = fixture.repository("details");
    fixture.commit(
        &root,
        "keep.txt",
        "one\ntwo\nthree\nfour\nfive\nsix\n",
        "keep",
    );
    fixture.commit(&root, "gone.txt", "gone\n", "gone");
    std::fs::rename(root.join("keep.txt"), root.join("kept.txt")).unwrap();
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    std::fs::write(root.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    std::fs::write(root.join("new.txt"), "new\n").unwrap();
    fixture.git(&root, &["add", "-A"]);
    fixture.git(
        &root,
        &[
            "commit",
            "-q",
            "-m",
            "Много изменений\n\nВторой абзац\nс двумя строками",
        ],
    );
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let id = ObjectId::from_hex(head.as_bytes()).unwrap();
    let details = wait(source.details(id)).unwrap();
    assert_eq!(details.author, "Tester");
    assert_eq!(details.email, "tester@example.org");
    assert_eq!(
        details.message,
        "Много изменений\n\nВторой абзац\nс двумя строками"
    );
    assert_eq!(details.committer, None);
    let files: Vec<String> = details
        .files
        .iter()
        .map(|file| {
            let kind = match file.kind {
                ChangeKind::Added => "A",
                ChangeKind::Modified => "M",
                ChangeKind::Deleted => "D",
                ChangeKind::Renamed => "R",
                ChangeKind::Copied => "C",
            };
            match &file.old_path {
                Some(old) => format!("{kind} {old} {}", file.path),
                None => format!("{kind} {}", file.path),
            }
        })
        .collect();
    let shown = fixture.git(&root, &["show", "--name-status", "-M", "--format=", "HEAD"]);
    let mut expected: Vec<String> = shown
        .lines()
        .map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            let kind = &parts[0][..1];
            parts[1..]
                .iter()
                .fold(kind.to_owned(), |line, part| format!("{line} {part}"))
        })
        .collect();
    expected.sort_by_key(|line| line.rsplit(' ').next().unwrap_or_default().to_owned());
    assert_eq!(files, expected);

    // A merge: against its first parent.
    fixture.git(&root, &["switch", "-q", "-c", "side", "HEAD~1"]);
    fixture.commit(&root, "side.txt", "side\n", "side");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.git(&root, &["merge", "-q", "--no-edit", "side"]);
    let merge = fixture.git(&root, &["rev-parse", "HEAD"]);
    let details = wait(source.details(ObjectId::from_hex(merge.as_bytes()).unwrap())).unwrap();
    assert_eq!(details.parents.len(), 2);
    let paths: Vec<&str> = details
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(paths, ["side.txt"]);
}

/// GIT-6: the references the log compares to tell whether it changed: a commit moves the tips, a new branch on
/// HEAD only adds a label, and the news reach the log through the plugin.
#[test]
fn git6_the_log_hears_that_the_references_changed() {
    let fixture = Fixture::new();
    let root = fixture.repository("follows");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let state = running.git.log_state().clone();
    let before = wait(source.refs()).unwrap();
    let seen = state.seen();
    fixture.commit(&root, "b.txt", "b\n", "second");
    running.settled();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !state.news(seen).repository {
        assert!(
            std::time::Instant::now() < deadline,
            "no news of the repository"
        );
        running.settled();
    }
    let after = wait(source.refs()).unwrap();
    assert_ne!(after.tips(None), before.tips(None));
    fixture.git(&root, &["branch", "label"]);
    running.settled();
    let labelled = wait(source.refs()).unwrap();
    assert_eq!(labelled.tips(None), after.tips(None), "the same commits");
    assert_ne!(labelled.labels, after.labels, "another label");
}

/// A history of `count` commits of one file on `main`, made at once by `git fast-import`.
fn long_history(fixture: &Fixture, name: &str, count: u32) -> std::path::PathBuf {
    use std::io::Write as _;
    let root = fixture.path(name);
    std::fs::create_dir_all(&root).unwrap();
    fixture.git(&root, &["init", "-q", "-b", "main"]);
    let mut stream = String::new();
    for number in 1..=count {
        let time = 1_700_000_000 + i64::from(number) * 60;
        let message = format!("commit {number}");
        let content = format!("line {number}\n");
        stream.push_str(&format!(
            "commit refs/heads/main\nmark :{number}\nauthor Tester <tester@example.org> {time} +0000\n\
             committer Tester <tester@example.org> {time} +0000\ndata {}\n{message}\n",
            message.len()
        ));
        if number > 1 {
            stream.push_str(&format!("from :{}\n", number - 1));
        }
        stream.push_str(&format!(
            "M 644 inline f.txt\ndata {}\n{content}\n",
            content.len()
        ));
    }
    let mut command = std::process::Command::new("git");
    command
        .args(["fast-import", "--quiet"])
        .current_dir(&root)
        .envs(fixture.environment())
        .stdin(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stream.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success(), "fast-import");
    fixture.git(&root, &["checkout", "-q", "main"]);
    root
}

/// AR-4: the log is read on a thread of its own: while 20 thousand commits are read, the base of a file, the
/// details of a commit and the list of the branches answer, long before the log ends.
#[test]
fn ar4_the_other_calls_answer_while_the_log_is_read() {
    let fixture = Fixture::new();
    let root = long_history(&fixture, "long", 20_000);
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let began = std::time::Instant::now();
    let reading = source.read(&Filter::default());
    let base = running.base("f.txt").unwrap().expect("a base");
    assert_eq!(base.content, b"line 20000\n");
    let details = wait(source.details(ObjectId::from_hex(head.as_bytes()).unwrap())).unwrap();
    assert_eq!(details.message, "commit 20000");
    assert!(!running.picks(None).is_empty());
    let answered = began.elapsed();
    let mut took = None;
    let mut rows = 0;
    while let Some(fed) = wait(reading.next()) {
        match fed {
            Fed::Part(part) => rows += part.commits.len(),
            Fed::Done { took: done } => took = Some(done),
            _ => {}
        }
    }
    assert_eq!(rows, 20_000);
    let took = took.expect("the log ends");
    assert!(
        answered < took,
        "the other calls answered in {answered:?}, after the log of {took:?}: they waited for it"
    );
}

/// QA-1, GIT-6: the numbers of the log and of blame on the repository of `scripts/make-big-repository.py` (criterion
/// 3 of stage 3). `WEBCYCLONE_BIG_REPOSITORY=<dir> cargo nextest run [--release] -p webcyclone-app --test builtin
/// --run-ignored only qa1_the_log --no-capture`.
#[test]
#[ignore = "needs the big repository of scripts/make-big-repository.py"]
fn qa1_the_log_and_blame_on_the_repository_of_50_thousand_commits() {
    use webcyclone_core::api::vcs_handler::VcsHandler as _;
    let Ok(root) = std::env::var("WEBCYCLONE_BIG_REPOSITORY") else {
        panic!("set WEBCYCLONE_BIG_REPOSITORY to the directory of scripts/make-big-repository.py");
    };
    let root = std::path::PathBuf::from(root).canonicalize().unwrap();
    let fixture = Fixture::new();
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    for filter in [
        Filter::default(),
        Filter {
            branch: Some("refs/heads/main".into()),
            author: None,
            ..Filter::default()
        },
        Filter {
            branch: None,
            author: Some("Елена Смирнова".into()),
            ..Filter::default()
        },
    ] {
        let began = std::time::Instant::now();
        let reading = source.read(&filter);
        let (mut first, mut rows, mut graph) = (None, 0, Graph::default());
        let mut took = None;
        while let Some(fed) = wait(reading.next()) {
            match fed {
                Fed::Part(part) => {
                    first.get_or_insert_with(|| began.elapsed());
                    rows += part.commits.len();
                    if let Some(part) = part.graph {
                        graph.append(part);
                    }
                }
                Fed::Done { took: done } => took = Some(done),
                _ => {}
            }
        }
        let rows_bytes = rows * (std::mem::size_of::<log::Commit>() + 48);
        println!(
            "{filter:?}: {rows} commits, the first part after {:.1} ms, all after {:.1} ms (on the thread {:.1} ms); \
             graph {} columns, {:.2} MiB; rows about {:.2} MiB",
            first.unwrap_or_default().as_secs_f64() * 1000.,
            began.elapsed().as_secs_f64() * 1000.,
            took.unwrap_or_default().as_secs_f64() * 1000.,
            graph.width,
            graph.bytes() as f64 / 1_048_576.,
            rows_bytes as f64 / 1_048_576.,
        );
    }
    for _ in 0..3 {
        let began = std::time::Instant::now();
        let annotations = wait(running.git.annotations(
            webcyclone_builtin_git::PROVIDER.into(),
            "src/core/long-history.ts".into(),
        ))
        .unwrap();
        println!(
            "blame of src/core/long-history.ts: {} runs of lines in {:.1} ms",
            annotations.len(),
            began.elapsed().as_secs_f64() * 1000.
        );
    }
}
