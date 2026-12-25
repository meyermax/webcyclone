//! The log (GIT-6, step 8 of stage 3, docs/decisions/0059) on real repositories: the order of `git log
//! --topo-order` with the graph laid out by parts, the filters by branch and by author against `git log`, the
//! details of a commit against `git show`, the references the log is read again for.

use std::{path::Path, sync::Arc};

use webcyclone_builtin_git::log::{
    self, ChangeKind, DateFilter, Fed, Filter, LabelKind, LogSource, ObjectId, TextFilter,
    commands::{
        CHOOSE_DATE, FILTER_DATE, FILTER_DATE_RANGE, FILTER_TEXT, LOG_AUTHORS, LOG_DATES, LOG_LOOK,
        LOG_PATHS,
    },
    graph::{EdgeKind, Graph},
    look,
};
use webcyclone_core::{
    api::{commands::Argument, texts::Label},
    testing::wait,
};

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
    assert_eq!(read_author.graph.map(|graph| graph.len()), Some(1));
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

/// UI-26, AR-4: what a filter finds comes while the walk goes on, not when it ends: two commits found far apart in a
/// history of 5000 come in two parts.
#[test]
fn ar4_ui26_what_is_found_comes_before_the_walk_ends() {
    let fixture = Fixture::new();
    let root = long_history(&fixture, "found", 5_000);
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let filter = Filter {
        text: text("^commit (4999|7)$", true, false),
        ..Filter::default()
    };
    let reading = source.read(&filter);
    let mut parts = Vec::new();
    while let Some(fed) = wait(reading.next()) {
        if let Fed::Part(part) = fed {
            parts.push(part.commits.len());
        }
    }
    assert_eq!(
        parts,
        [1, 1],
        "the second near the root, the first long before it"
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

/// The ids of the log of `filter`; the words of `regex` when the query is not a regular expression.
fn ids_of(source: &Arc<dyn LogSource>, filter: &Filter) -> Result<Vec<String>, String> {
    let reading = source.read(filter);
    let mut ids = Vec::new();
    while let Some(fed) = wait(reading.next()) {
        match fed {
            Fed::Part(part) => ids.extend(part.commits.iter().map(|commit| commit.id.to_string())),
            Fed::WrongPattern(reason) => return Err(reason),
            Fed::Failed(reason) => panic!("failed: {reason}"),
            _ => {}
        }
    }
    Ok(ids)
}

fn text(query: &str, regex: bool, match_case: bool) -> Option<TextFilter> {
    Some(TextFilter {
        query: query.into(),
        regex,
        match_case,
    })
}

/// Every branch, every tag, the remotes and HEAD, as the log reads them without a filter of a branch.
const ALL: [&str; 4] = ["--branches", "--tags", "--remotes", "HEAD"];

/// UI-26: each filter of the bar takes what `git log` takes, on the history of the graph: the text in the subject and
/// the body with and without case (`--grep -F -i`), a regular expression (`--grep -E`), the start of an id, the author,
/// a folder and a file (`--full-history -- <path>`), and all of them together; a flat list then.
#[test]
fn ui26_each_filter_takes_what_git_log_takes() {
    let fixture = Fixture::new();
    let root = history(&fixture, "filters");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let git_ids = |arguments: &[&str]| {
        git_log(
            &fixture,
            &root,
            &[&ALL[..], &["--format=%H"], arguments].concat(),
        )
    };
    let ids = |filter: &Filter| ids_of(&source, filter).unwrap();
    let with_text = |query: &str, regex: bool, match_case: bool| Filter {
        text: text(query, regex, match_case),
        ..Filter::default()
    };
    // Without case: ASCII, the one `git -i` folds in the locale C.
    assert_eq!(
        ids(&with_text("FEATURE", false, false)),
        git_ids(&["-F", "-i", "--grep=FEATURE"])
    );
    assert!(!ids(&with_text("FEATURE", false, false)).is_empty());
    assert_eq!(
        ids(&with_text("FEATURE", false, true)),
        git_ids(&["-F", "--grep=FEATURE"])
    );
    assert_eq!(
        ids(&with_text("feature", false, true)),
        git_ids(&["-F", "--grep=feature"])
    );
    // Cyrillic without case: the plugin folds it, `git` in the locale C would not.
    assert_eq!(
        ids(&with_text("ВТОРОЙ", false, false)),
        git_ids(&["-F", "--grep=второй"])
    );
    assert_eq!(
        ids(&with_text("^octopus o[12]$", true, true)),
        git_ids(&["-E", "--grep=^octopus o[12]$"])
    );
    assert_eq!(ids(&with_text("^octopus o[12]$", true, true)).len(), 2);
    assert_eq!(
        ids(&with_text("o.1", true, false)),
        git_ids(&["-E", "-i", "--grep=o.1"])
    );
    // A regular expression without case: the messages are in lower case.
    assert_eq!(
        ids(&with_text("^OCTOPUS O[12]$", true, false)),
        git_ids(&["-E", "-i", "--grep=^OCTOPUS O[12]$"])
    );
    assert_eq!(ids(&with_text("^OCTOPUS O[12]$", true, false)).len(), 2);
    // The commits of the text have the lines between them (G45).
    let reading = source.read(&with_text("feature", false, false));
    while let Some(fed) = wait(reading.next()) {
        if let Fed::Part(part) = fed {
            assert_eq!(
                part.graph.map(|graph| graph.len()),
                Some(part.commits.len())
            );
        }
    }
    // The start of an id: the commit, also in upper case.
    let commit = fixture.git(&root, &["rev-parse", "feature~1"]);
    for start in [&commit[..7], &commit[..4].to_uppercase()] {
        let found = ids(&with_text(start, false, false));
        assert!(found.contains(&commit), "{start}: {found:?}");
        assert!(found.len() < 3, "{start}: {found:?}");
    }
    // A folder or a file: the commits that changed it.
    for path in ["f.txt", "o1.txt", "b.txt"] {
        let filter = Filter {
            path: Some(path.into()),
            ..Filter::default()
        };
        assert_eq!(
            ids(&filter),
            git_ids(&["--full-history", "--", path]),
            "{path}"
        );
    }
    // All of them: the text, the author, the path and a branch.
    let together = Filter {
        branch: Some("refs/heads/feature".into()),
        author: Some("Tester".into()),
        text: text("feature", false, false),
        path: Some("f.txt".into()),
        ..Filter::default()
    };
    let expected = git_log(
        &fixture,
        &root,
        &[
            "feature",
            "--format=%H",
            "--author=Tester",
            "-F",
            "-i",
            "--grep=feature",
            "--full-history",
            "--",
            "f.txt",
        ],
    );
    assert_eq!(ids(&together), expected);
    assert_eq!(
        expected.len(),
        3,
        "feature one, feature two and the merge of sub into feature"
    );
    // The merge and the two commits of its first parent are a line (G45).
    let graph = read(&source, &together).graph.expect("a graph");
    let parents: Vec<_> = (0..3).map(|row| graph.parent_of(row)).collect();
    assert_eq!(parents, [Some(1), Some(2), None]);
    // What an agent gives instead of typing: the text of the field.
    running
        .command(FILTER_TEXT, vec![Argument::new("text", "feature")])
        .unwrap();
    let state = running.git.log_state();
    assert_eq!(state.query().0, "feature");
    assert_eq!(state.filter().text, text("feature", false, false));
    // A wrong expression says why and reads nothing.
    let wrong = ids_of(&source, &with_text("(", true, false));
    assert!(wrong.is_err_and(|reason| reason.contains("unclosed group")));
}

/// UI-26: a day is a whole day in the time zone of the user: a commit a second before its midnight is of the day
/// before, one at its midnight of the day; the last 24 hours count back from now.
#[test]
fn ui26_the_days_are_whole_days_in_the_zone_of_the_user() {
    let fixture = Fixture::new();
    let root = fixture.path("days");
    std::fs::create_dir_all(&root).unwrap();
    fixture.git(&root, &["init", "-q", "-b", "main"]);
    let zone = log::Zone::system();
    let day = log::Date::new(2026, 3, 10).unwrap();
    let midnight = day
        .to_zoned_datetime(zone.clone())
        .unwrap()
        .timestamp()
        .as_second();
    let now = log::Timestamp::now().as_second();
    let commit = |seconds: i64, message: &str| {
        let date = format!("@{seconds} +0000");
        let output = std::process::Command::new("git")
            .args(["commit", "-q", "--allow-empty", "-m", message])
            .current_dir(&root)
            .envs(fixture.environment())
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    commit(midnight - 1, "a second before");
    commit(midnight, "at midnight");
    commit(midnight + 24 * 60 * 60 - 1, "the last second");
    commit(midnight + 24 * 60 * 60, "the next day");
    commit(now - 60, "a minute ago");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let subjects = |date: DateFilter| {
        let filter = Filter {
            date: Some(date),
            ..Filter::default()
        };
        let ids = ids_of(&source, &filter).unwrap();
        let mut subjects: Vec<String> = ids
            .iter()
            .map(|id| fixture.git(&root, &["log", "-1", "--format=%s", id]))
            .collect();
        subjects.reverse();
        subjects
    };
    let between = |since, until| DateFilter::Between { since, until };
    assert_eq!(
        subjects(between(Some(day), Some(day))),
        ["at midnight", "the last second"]
    );
    let before = day.yesterday().unwrap();
    assert_eq!(subjects(between(None, Some(before))), ["a second before"]);
    assert_eq!(
        subjects(between(Some(day.tomorrow().unwrap()), None)),
        ["the next day", "a minute ago"]
    );
    assert_eq!(subjects(DateFilter::Last24Hours), ["a minute ago"]);
    // The field of Select…: what is typed, and the same field again with what is wrong.
    running
        .command(
            FILTER_DATE_RANGE,
            vec![Argument::new("text", " 2026-03-10 .. 2026-03-11 ")],
        )
        .unwrap();
    assert_eq!(
        running.git.log_state().filter().date,
        Some(between(Some(day), Some(day.tomorrow().unwrap())))
    );
    for (typed, why) in [
        ("2026-03-11..2026-03-10", "log.filter.date-backwards"),
        ("10.03.2026", "log.filter.date-not-a-date"),
        ("..", "log.filter.date-empty"),
    ] {
        running
            .command(FILTER_DATE_RANGE, vec![Argument::new("text", typed)])
            .unwrap();
        assert_eq!(
            running.host.take_log(),
            [format!(
                "ask-text git.log-date-prompt \"{typed}\" error {why}"
            )]
        );
    }
    running
        .command(FILTER_DATE, vec![Argument::new("date", "select")])
        .unwrap();
    assert_eq!(
        running.host.take_log(),
        ["ask-text git.log-date-prompt \"\""]
    );
    running
        .command(FILTER_DATE, vec![Argument::new("date", "7d")])
        .unwrap();
    assert_eq!(
        running.git.log_state().filter().date,
        Some(DateFilter::Last7Days)
    );
    running.command(CHOOSE_DATE, Vec::new()).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["show-list git.log-dates - center"]
    );
    assert_eq!(
        items(&running, LOG_DATES),
        [
            "Any Date",
            "Last 24 Hours",
            "Last 7 Days (shown)",
            "Last 30 Days",
            "Select…",
        ]
    );
}

/// The items of a list of the plugin as the user reads them, pinned with `!`.
fn items(running: &super::support::Running, list: &str) -> Vec<String> {
    let items = running.host.calls.pick_list_items(list, None);
    let items = wait(items.unwrap()).unwrap();
    items
        .into_iter()
        .map(|item| {
            let label = match &item.label {
                Label::Message(message) => running.host.registry.message("git", message, "en"),
                Label::Data(data) => data.clone(),
            };
            let pinned = if item.pinned { "!" } else { "" };
            format!("{pinned}{label}")
        })
        .collect()
}

/// UI-26: the filter of a path takes what `git log --full-history -- <path>` takes across a rename: the new path from
/// the commit that renamed it, the old one up to it, a folder a file was moved into; the list of Paths has the folders
/// and the files of the project in the index.
#[test]
fn ui26_paths_across_a_rename_and_the_list_of_paths() {
    let fixture = Fixture::new();
    let root = fixture.repository("renamed");
    let commit = |message: &str| fixture.git(&root, &["commit", "-q", "-m", message]);
    super::support::write(&root.join("a.txt"), "one\ntwo\nthree\nfour\n");
    fixture.git(&root, &["add", "a.txt"]);
    commit("a goes on");
    fixture.git(&root, &["mv", "a.txt", "b.txt"]);
    commit("a is b now");
    super::support::write(&root.join("b.txt"), "one\ntwo\nthree\nfour\nfive\n");
    fixture.git(&root, &["add", "b.txt"]);
    commit("b goes on");
    std::fs::create_dir_all(root.join("docs/deep")).unwrap();
    fixture.git(&root, &["mv", "b.txt", "docs/deep/b.txt"]);
    commit("b into docs");
    super::support::write(&root.join("docs/other.md"), "other\n");
    fixture.git(&root, &["add", "docs/other.md"]);
    commit("other docs");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    for path in ["a.txt", "b.txt", "docs", "docs/deep", "docs/deep/b.txt"] {
        let filter = Filter {
            path: Some(path.into()),
            ..Filter::default()
        };
        let expected = git_log(
            &fixture,
            &root,
            &["--all", "--format=%H", "--full-history", "--", path],
        );
        assert_eq!(ids_of(&source, &filter).unwrap(), expected, "{path}");
    }
    let subjects = |path: &str| {
        let filter = Filter {
            path: Some(path.into()),
            ..Filter::default()
        };
        let ids = ids_of(&source, &filter).unwrap();
        ids.iter()
            .map(|id| fixture.git(&root, &["log", "-1", "--format=%s", id]))
            .collect::<Vec<_>>()
    };
    assert_eq!(subjects("a.txt"), ["a is b now", "a goes on", "first"]);
    assert_eq!(
        subjects("b.txt"),
        ["b into docs", "b goes on", "a is b now"]
    );
    assert_eq!(subjects("docs"), ["other docs", "b into docs"]);
    assert_eq!(
        items(&running, LOG_PATHS),
        [
            "All Folders and Files",
            "Select…",
            "docs",
            "docs/deep",
            "docs/deep/b.txt",
            "docs/other.md"
        ]
    );
}

/// UI-26: "me" in the list of User is the `user.name` of the configuration of git, above the others, when it has one
/// value; with two there is no "me".
#[test]
fn ui26_me_is_the_one_name_of_the_configuration() {
    let fixture = Fixture::new();
    let root = history(&fixture, "me");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    ids_of(&source, &Filter::default()).unwrap();
    assert_eq!(
        items(&running, LOG_AUTHORS),
        [
            "All Authors",
            "Select…",
            "!me (Tester)",
            "Tester",
            "Пётр Иванов"
        ]
    );
    running.git.log_state().set_author(Some("Tester".into()));
    assert_eq!(items(&running, LOG_AUTHORS)[2], "!me (Tester) (shown)");
    fixture.git(&root, &["config", "--add", "user.name", "Other"]);
    fixture.git(&root, &["config", "--add", "user.name", "Third"]);
    assert_eq!(
        items(&running, LOG_AUTHORS),
        ["All Authors", "Select…", "Tester (shown)", "Пётр Иванов"]
    );
}

/// G45, GT-79: First Parent and No Merges take what `git log` takes, with a row of the graph for each commit.
#[test]
fn g45_gt79_the_first_parents_and_the_merges_of_git_log() {
    let fixture = Fixture::new();
    let root = history(&fixture, "parents");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let of_git: [(bool, bool, &[&str]); 3] = [
        (true, false, &["--first-parent"]),
        (false, true, &["--no-merges"]),
        (true, true, &["--first-parent", "--no-merges"]),
    ];
    for (first_parent, no_merges, arguments) in of_git {
        let filter = Filter {
            branch: Some("refs/heads/main".into()),
            first_parent,
            no_merges,
            ..Filter::default()
        };
        let read = read(&source, &filter);
        let arguments = [&["main", "--format=%H"][..], arguments].concat();
        assert_eq!(read.ids, git_log(&fixture, &root, &arguments));
        let graph = read.graph.expect("a graph");
        assert_eq!(graph.len(), read.ids.len());
        if first_parent {
            assert_eq!(graph.width, 1, "one line");
            let last = graph.len() - 1;
            assert!((0..last).all(|row| graph.parent_of(row) == Some(row + 1)));
        }
    }
}

/// G45, GT-81: the commits that the current branch has are the ones of `git log HEAD`, also under the filters; another
/// branch has its own.
#[test]
fn g45_gt81_the_commits_of_the_current_branch() {
    let fixture = Fixture::new();
    let root = history(&fixture, "current");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let marked = |filter: &Filter| {
        let reading = source.read(filter);
        let mut marked = Vec::new();
        while let Some(fed) = wait(reading.next()) {
            if let Fed::Part(part) = fed {
                let commits = part.commits.iter().filter(|commit| commit.is_current);
                marked.extend(commits.map(|commit| commit.id.to_string()));
            }
        }
        marked.sort();
        marked
    };
    let of_head = |arguments: &[&str]| {
        let arguments = [&["HEAD", "--format=%H"][..], arguments].concat();
        let mut ids = git_log(&fixture, &root, &arguments);
        ids.sort();
        ids
    };
    let everything = Filter::default();
    assert_eq!(marked(&everything), of_head(&[]));
    let count = ids_of(&source, &everything).unwrap().len();
    assert!(marked(&everything).len() < count, "not the one of `left`");
    let octopus = Filter {
        text: text("octopus", false, false),
        ..Filter::default()
    };
    let of_text = of_head(&["-i", "--grep=octopus"]);
    assert!(!of_text.is_empty());
    assert_eq!(marked(&octopus), of_text);
    let first = Filter {
        first_parent: true,
        ..Filter::default()
    };
    assert_eq!(marked(&first), of_head(&["--first-parent"]));
    let on_main = of_head(&[]);
    fixture.git(&root, &["switch", "-q", "left"]);
    assert_eq!(marked(&everything), of_head(&[]));
    assert_ne!(marked(&everything), on_main);
}

/// G45: View Options has what the log shows and what it does not, each under its heading.
#[test]
fn g45_the_list_of_the_view_options() {
    let fixture = Fixture::new();
    let root = history(&fixture, "options");
    let running = start_in(&fixture, &root, Start::default());
    let headings = || {
        let items = running.host.calls.pick_list_items(LOG_LOOK, None);
        let items = wait(items.unwrap()).unwrap().into_iter();
        let shown = items.filter(|item| item.group_key.as_deref() == Some("log.look.shown"));
        shown.count()
    };
    let shown = ["Author", "Date", "Details", "Group Files by Directory"];
    let hidden = [
        "Hash",
        "References on the Left",
        "Highlight My Commits",
        "Highlight Current Branch",
        "First Parent Only",
        "No Merges",
        "Diff Preview",
    ];
    assert_eq!(items(&running, LOG_LOOK), [&shown[..], &hidden].concat());
    assert_eq!(headings(), shown.len());
    let state = running.git.log_state();
    state.toggle(look::Part::Hash);
    state.toggle(look::Part::Date);
    let now = items(&running, LOG_LOOK);
    assert_eq!(now[..4], ["Author", "Hash", "Details", shown[3]]);
    assert_eq!(now[4], "Date");
    assert_eq!(headings(), 4);
}

/// QA-1, AR-4, UI-26: the filters of the bar on a history of 100 thousand commits by `git fast-import`, in the build of
/// the tests: how long `read` takes to return, the first part, every commit; ten readings one after another as when a
/// person types, each dropping the one before; and the details of a commit and the references while one reads.
/// `cargo nextest run -p webcyclone-app --test builtin --run-ignored only qa1_ui26 --no-capture`.
#[test]
#[ignore = "a measure: 100 thousand commits, about a minute"]
fn qa1_ui26_the_filters_on_100_thousand_commits() {
    let fixture = Fixture::new();
    let began = std::time::Instant::now();
    let root = long_history(&fixture, "long", 100_000);
    println!("the history: {:.1} s", began.elapsed().as_secs_f64());
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.;
    let filters = [
        ("every commit", Filter::default()),
        (
            "text, one commit",
            Filter {
                text: text("commit 54321", false, false),
                ..Filter::default()
            },
        ),
        (
            "text without case, 11 111 commits",
            Filter {
                text: text("COMMIT 9", false, false),
                ..Filter::default()
            },
        ),
        (
            "regular expression",
            Filter {
                text: text("^commit 1[0-9]{4}$", true, false),
                ..Filter::default()
            },
        ),
        (
            "the start of a hash",
            Filter {
                text: text(&head[..8], false, false),
                ..Filter::default()
            },
        ),
        (
            "last 7 days, none",
            Filter {
                date: Some(DateFilter::Last7Days),
                ..Filter::default()
            },
        ),
        (
            "the path f.txt, every commit",
            Filter {
                path: Some("f.txt".into()),
                ..Filter::default()
            },
        ),
    ];
    // Without a commit-graph, as `git fast-import` leaves it, `gix` walks the whole history before the first row;
    // then with one, as `git gc` and `git fetch` write it.
    for graph in [false, true] {
        if graph {
            fixture.git(&root, &["commit-graph", "write", "--reachable"]);
        }
        println!("with a commit-graph: {graph}");
        for (name, filter) in filters.clone() {
            let began = std::time::Instant::now();
            let reading = source.read(&filter);
            let returned = began.elapsed();
            let (mut first, mut rows, mut took) = (None, 0, None);
            while let Some(fed) = wait(reading.next()) {
                match fed {
                    Fed::Part(part) => {
                        first.get_or_insert_with(|| began.elapsed());
                        rows += part.commits.len();
                    }
                    Fed::Done { took: done } => took = Some(done),
                    _ => {}
                }
            }
            println!(
                "{name}: {rows} commits; read returned after {:.3} ms, the first part after {}, all after {:.0} ms (on the \
                 thread {:.0} ms)",
                ms(returned),
                first.map_or("-".to_owned(), |first| format!("{:.0} ms", ms(first))),
                ms(began.elapsed()),
                took.map_or(0., ms),
            );
        }
    }
    // Typing: every key a reading that drops the one before.
    let mut calls = Vec::new();
    let mut reading = None;
    let typed = "commit 9999";
    for end in 1..=10 {
        let filter = Filter {
            text: text(&typed[..end], false, false),
            ..Filter::default()
        };
        let began = std::time::Instant::now();
        reading = Some(source.read(&filter));
        calls.push(ms(began.elapsed()));
    }
    let began = std::time::Instant::now();
    let details = wait(source.details(ObjectId::from_hex(head.as_bytes()).unwrap())).unwrap();
    assert_eq!(details.message, "commit 100000");
    assert!(wait(source.refs()).is_some());
    let answered = began.elapsed();
    let reading = reading.unwrap();
    let mut rows = 0;
    while let Some(fed) = wait(reading.next()) {
        if let Fed::Part(part) = fed {
            rows += part.commits.len();
        }
    }
    println!(
        "typing: the calls of read took {calls:.3?} ms; the details and the references answered after {:.1} ms while \
         the last reading went on; it found {rows}",
        ms(answered)
    );
}
