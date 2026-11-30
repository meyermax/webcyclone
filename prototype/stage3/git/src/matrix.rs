//! Question 2: every function of the plugin, read with `gix` and with `git` on the same temporary
//! repositories; prints a table of cases and whether they agree.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use crate::{
    R,
    cli::{self, git},
    read::{self, Order, StatusRequest},
};

struct Table {
    rows: Vec<Row>,
}

struct Row {
    function: &'static str,
    case: String,
    agree: bool,
    detail: String,
    gix_ms: f64,
    git_ms: f64,
}

impl Table {
    /// Compares what gix and git said and keeps the times.
    fn check(
        &mut self,
        function: &'static str,
        case: &str,
        gix: impl FnOnce() -> R<Vec<String>>,
        git: impl FnOnce() -> R<Vec<String>>,
    ) {
        let began = Instant::now();
        let ours = gix();
        let gix_ms = began.elapsed().as_secs_f64() * 1000.0;
        let began = Instant::now();
        let theirs = git();
        let git_ms = began.elapsed().as_secs_f64() * 1000.0;
        let (agree, detail) = match (ours, theirs) {
            (Ok(ours), Ok(theirs)) if ours == theirs => (true, summary(&ours)),
            (Ok(ours), Ok(theirs)) => (false, difference(&ours, &theirs)),
            (Err(error), Ok(theirs)) => (
                false,
                format!("gix failed: {error}; git: {}", summary(&theirs)),
            ),
            (Ok(ours), Err(error)) => (
                false,
                format!("git failed: {error}; gix: {}", summary(&ours)),
            ),
            (Err(ours), Err(theirs)) => {
                (true, format!("both failed: gix «{ours}», git «{theirs}»"))
            }
        };
        println!(
            "{} | {function} | {case} | {detail}",
            if agree { "ok  " } else { "DIFF" }
        );
        self.rows.push(Row {
            function,
            case: case.into(),
            agree,
            detail,
            gix_ms,
            git_ms,
        });
    }
}

fn summary(lines: &[String]) -> String {
    let mut text: String = lines
        .iter()
        .take(6)
        .map(|line| line.replace('\t', " ← "))
        .collect::<Vec<_>>()
        .join("; ");
    if lines.len() > 6 {
        text.push_str(&format!("; … {} lines", lines.len()));
    }
    if text.chars().count() > 300 {
        text = text.chars().take(300).collect::<String>() + "…";
    }
    text
}

fn difference(ours: &[String], theirs: &[String]) -> String {
    let only_ours: Vec<String> = ours
        .iter()
        .filter(|line| !theirs.contains(line))
        .cloned()
        .collect();
    let only_theirs: Vec<String> = theirs
        .iter()
        .filter(|line| !ours.contains(line))
        .cloned()
        .collect();
    if only_ours.is_empty() && only_theirs.is_empty() {
        let first = ours
            .iter()
            .zip(theirs)
            .position(|(a, b)| a != b)
            .unwrap_or(ours.len().min(theirs.len()));
        return format!(
            "same lines, other order or count ({} vs {}); first difference at {first}: gix «{}» git «{}»",
            ours.len(),
            theirs.len(),
            ours.get(first).map(String::as_str).unwrap_or("-"),
            theirs.get(first).map(String::as_str).unwrap_or("-"),
        );
    }
    format!(
        "only gix: {}; only git: {}",
        summary(&only_ours),
        summary(&only_theirs)
    )
}

/// `compare <repo>`: the same comparisons on a repository that is there already, such as the big one.
pub fn compare(args: &[String]) -> R<bool> {
    let dir = PathBuf::from(args.first().ok_or("compare needs a repository")?).canonicalize()?;
    let mut table = Table { rows: Vec::new() };
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    table.check(
        "статус",
        &name,
        || read::status(&open(&dir)?, &StatusRequest::default()),
        || cli::status(&dir, true),
    );
    table.check(
        "ветка, upstream, впереди/позади",
        &name,
        || read::branch(&open(&dir)?),
        || cli::branch(&dir),
    );
    table.check(
        "ветки и метки",
        &name,
        || read::refs(&open(&dir)?),
        || cli::refs(&dir),
    );
    let rev_list = |args: &[&str]| -> R<Vec<String>> {
        let mut full = vec!["rev-list"];
        full.extend_from_slice(args);
        Ok(git(&dir, &full)?.lines().map(str::to_owned).collect())
    };
    let head = || -> R<gix::ObjectId> { Ok(open(&dir)?.head_id()?.detach()) };
    table.check(
        "лог",
        &format!("{name}: --topo-order от HEAD"),
        || read::log(&open(&dir)?, &[head()?], Order::Topo, usize::MAX, None),
        || rev_list(&["--topo-order", "--parents", "HEAD"]),
    );
    table.check(
        "лог",
        &format!("{name}: --date-order от HEAD"),
        || read::log(&open(&dir)?, &[head()?], Order::Date, usize::MAX, None),
        || rev_list(&["--date-order", "--parents", "HEAD"]),
    );
    table.check(
        "лог",
        &format!("{name}: все ветки и метки"),
        || {
            let repo = open(&dir)?;
            read::log(
                &repo,
                &read::all_tips(&repo)?,
                Order::Topo,
                usize::MAX,
                None,
            )
        },
        || {
            rev_list(&[
                "--topo-order",
                "--parents",
                "--branches",
                "--tags",
                "--remotes",
                "HEAD",
            ])
        },
    );
    if let Some(path) = args.get(1) {
        let porcelain = || -> R<Vec<String>> {
            let output = git(&dir, &["blame", "--porcelain", "HEAD", "--", path])?;
            Ok(output
                .lines()
                .filter(|line| {
                    line.len() > 40
                        && line.as_bytes()[40] == b' '
                        && line[..40].bytes().all(|b| b.is_ascii_hexdigit())
                })
                .map(|line| line[..40].to_owned())
                .collect())
        };
        table.check(
            "blame",
            &format!("{name}: {path}"),
            || read::blame(&open(&dir)?, path, true),
            porcelain,
        );
    }
    for row in &table.rows {
        println!(
            "{} | {} | {:.1} ms | {:.1} ms",
            if row.agree { "ok" } else { "DIFF" },
            row.case,
            row.gix_ms,
            row.git_ms
        );
    }
    Ok(table.rows.iter().all(|row| row.agree))
}

pub fn run(args: &[String]) -> R<bool> {
    let root = PathBuf::from(args.first().ok_or("matrix needs an empty directory")?);
    fs::create_dir_all(&root)?;
    if fs::read_dir(&root)?.next().is_some() {
        return Err(format!("{} is not empty", root.display()).into());
    }
    let root = root.canonicalize()?;
    let mut table = Table { rows: Vec::new() };
    discover(&root, &mut table)?;
    branches(&root, &mut table)?;
    status(&root, &mut table)?;
    blobs(&root, &mut table)?;
    log(&root, &mut table)?;
    changes(&root, &mut table)?;
    blame(&root, &mut table)?;
    stash_and_state(&root, &mut table)?;

    println!();
    println!("| Функция | Случай | gix = git | Что | gix, мс | git, мс |");
    println!("| --- | --- | :-: | --- | --: | --: |");
    for row in &table.rows {
        println!(
            "| {} | {} | {} | {} | {:.1} | {:.1} |",
            row.function,
            row.case,
            if row.agree { "да" } else { "**нет**" },
            row.detail.replace('|', "\\|"),
            row.gix_ms,
            row.git_ms
        );
    }
    let failed = table.rows.iter().filter(|row| !row.agree).count();
    println!("\n{} cases, {} differ", table.rows.len(), failed);
    Ok(failed == 0)
}

// Building the repositories.

fn write(dir: &Path, path: &str, data: impl AsRef<[u8]>) -> R<()> {
    let path = dir.join(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, data)?;
    Ok(())
}

fn init(dir: &Path) -> R<PathBuf> {
    git(
        dir.parent().ok_or("no parent")?,
        &["init", "-q", "-b", "main", dir.to_str().ok_or("path")?],
    )?;
    Ok(dir.to_owned())
}

/// A repository with a few committed files.
fn base(root: &Path, name: &str) -> R<PathBuf> {
    let dir = init(&root.join(name))?;
    write(&dir, "a.txt", "one\ntwo\nthree\n")?;
    write(
        &dir,
        "b.txt",
        "alpha\nbeta\ngamma\ndelta\nepsilon\nzeta\neta\ntheta\n",
    )?;
    write(&dir, "src/main.ts", "export const x = 1;\n")?;
    commit_all(&dir, "base")?;
    Ok(dir)
}

fn commit_all(dir: &Path, message: &str) -> R<()> {
    git(dir, &["add", "-A"])?;
    git(dir, &["commit", "-q", "--no-verify", "-m", message])?;
    Ok(())
}

fn open(dir: &Path) -> R<gix::Repository> {
    Ok(gix::open(dir)?)
}

// 1. Where the repository is.

fn discover(root: &Path, table: &mut Table) -> R<()> {
    let plain = base(root, "discover")?;
    write(&plain, "packages/web/index.ts", "1\n")?;
    commit_all(&plain, "web")?;
    let below = plain.join("packages/web");
    let worktree = root.join("discover-worktree");
    git(
        &plain,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "wt",
            worktree.to_str().ok_or("path")?,
        ],
    )?;
    let library = base(root, "library")?;
    git(
        &plain,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            library.to_str().ok_or("path")?,
            "lib",
        ],
    )?;
    git(&plain, &["commit", "-q", "-m", "submodule"])?;
    let submodule = plain.join("lib");
    let empty = init(&root.join("empty"))?;
    let detached = root.join("detached");
    git(
        root,
        &[
            "clone",
            "-q",
            plain.to_str().ok_or("path")?,
            detached.to_str().ok_or("path")?,
        ],
    )?;
    git(&detached, &["checkout", "-q", "--detach", "HEAD~1"])?;
    let outside = root.join("outside");
    fs::create_dir_all(&outside)?;

    let cases: [(&str, &Path); 7] = [
        ("корень проекта = корень репозитория", &plain),
        ("проект ниже корня (packages/web)", &below),
        ("рабочая копия git worktree (файл .git)", &worktree),
        ("подмодуль", &submodule),
        ("пустой репозиторий", &empty),
        ("отделённая голова", &detached),
        ("вне репозитория", &outside),
    ];
    for (case, dir) in cases {
        table.check(
            "поиск репозитория",
            case,
            || found_by_gix(dir),
            || found_by_git(dir),
        );
    }
    Ok(())
}

fn found_by_gix(dir: &Path) -> R<Vec<String>> {
    let found = read::discover(dir)?;
    Ok(vec![
        format!(
            "workdir {}",
            found
                .workdir
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        ),
        format!("git-dir {}", found.git_dir.display()),
        format!("common-dir {}", found.common_dir.display()),
        format!("kind {}", found.kind),
        found.head,
    ])
}

fn found_by_git(dir: &Path) -> R<Vec<String>> {
    let output = git(
        dir,
        &[
            "rev-parse",
            "--show-toplevel",
            "--absolute-git-dir",
            "--git-common-dir",
            "--show-superproject-working-tree",
        ],
    )?;
    let lines: Vec<&str> = output.lines().collect();
    let common = read::canonical(&dir.join(lines[2]));
    let git_dir = read::canonical(Path::new(lines[1]));
    let kind = if lines.len() > 3 && !lines[3].is_empty() {
        "submodule"
    } else if git_dir != common {
        "worktree"
    } else {
        "common"
    };
    Ok(vec![
        format!("workdir {}", read::canonical(Path::new(lines[0])).display()),
        format!("git-dir {}", git_dir.display()),
        format!("common-dir {}", common.display()),
        format!("kind {kind}"),
        cli::head(dir)?,
    ])
}

// 2. Branches, upstream, ahead and behind, tags.

fn branches(root: &Path, table: &mut Table) -> R<()> {
    let origin = root.join("origin.git");
    git(
        root,
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            origin.to_str().ok_or("path")?,
        ],
    )?;
    let seed = base(root, "seed")?;
    git(
        &seed,
        &["push", "-q", origin.to_str().ok_or("path")?, "main"],
    )?;
    let mine = root.join("mine");
    let theirs = root.join("theirs");
    for clone in [&mine, &theirs] {
        git(
            root,
            &[
                "clone",
                "-q",
                origin.to_str().ok_or("path")?,
                clone.to_str().ok_or("path")?,
            ],
        )?;
    }
    for i in 0..3 {
        write(&theirs, &format!("theirs-{i}.txt"), "x\n")?;
        commit_all(&theirs, &format!("theirs {i}"))?;
    }
    git(&theirs, &["push", "-q", "origin", "main"])?;
    for i in 0..2 {
        write(&mine, &format!("mine-{i}.txt"), "y\n")?;
        commit_all(&mine, &format!("mine {i}"))?;
    }
    git(&mine, &["fetch", "-q"])?;
    git(&mine, &["tag", "light"])?;
    git(
        &mine,
        &["tag", "-a", "annotated", "-m", "release", "HEAD~1"],
    )?;
    git(&mine, &["branch", "кириллица/ветка"])?;
    let mine_view = || read::branch(&open(&mine)?);
    table.check(
        "ветка, upstream, впереди/позади",
        "2 впереди, 3 позади",
        mine_view,
        || cli::branch(&mine),
    );

    git(&mine, &["switch", "-q", "-c", "local-only"])?;
    table.check(
        "ветка, upstream, впереди/позади",
        "ветка без upstream",
        || read::branch(&open(&mine)?),
        || cli::branch(&mine),
    );

    git(&mine, &["switch", "-q", "-c", "gone"])?;
    git(&mine, &["config", "branch.gone.remote", "origin"])?;
    git(&mine, &["config", "branch.gone.merge", "refs/heads/gone"])?;
    table.check(
        "ветка, upstream, впереди/позади",
        "upstream не получен (нет origin/gone)",
        || read::branch(&open(&mine)?),
        || cli::branch(&mine),
    );
    git(&mine, &["checkout", "-q", "--detach"])?;
    table.check(
        "ветка, upstream, впереди/позади",
        "отделённая голова",
        || read::branch(&open(&mine)?),
        || cli::branch(&mine),
    );
    git(&mine, &["switch", "-q", "main"])?;

    let empty = init(&root.join("empty-branch"))?;
    table.check(
        "ветка, upstream, впереди/позади",
        "пустой репозиторий",
        || read::branch(&open(&empty)?),
        || cli::branch(&empty),
    );

    table.check(
        "ветки и метки",
        "локальные, удалённые, лёгкая и аннотированная метки, кириллица",
        || read::refs(&open(&mine)?),
        || cli::refs(&mine),
    );
    Ok(())
}

// 3. Status.

fn status(root: &Path, table: &mut Table) -> R<()> {
    let both = |table: &mut Table, case: &str, dir: &Path| {
        table.check(
            "статус",
            case,
            || read::status(&open(dir)?, &StatusRequest::default()),
            || cli::status(dir, true),
        );
    };

    let dir = base(root, "st-modified")?;
    write(&dir, "a.txt", "one\ntwo\nTHREE\n")?;
    both(table, "изменён в рабочем каталоге", &dir);

    let dir = base(root, "st-staged")?;
    write(&dir, "a.txt", "one\ntwo\nTHREE\n")?;
    git(&dir, &["add", "a.txt"])?;
    write(&dir, "b.txt", "changed\n")?;
    git(&dir, &["add", "b.txt"])?;
    write(&dir, "b.txt", "changed again\n")?;
    both(table, "в индексе (M.) и в индексе и после него (MM)", &dir);

    let dir = base(root, "st-added")?;
    write(&dir, "new.txt", "new\n")?;
    git(&dir, &["add", "new.txt"])?;
    write(&dir, "intent.txt", "intent\n")?;
    git(&dir, &["add", "-N", "intent.txt"])?;
    both(table, "добавлен (A.) и --intent-to-add (.A)", &dir);

    let dir = base(root, "st-deleted")?;
    fs::remove_file(dir.join("a.txt"))?;
    git(&dir, &["rm", "-q", "b.txt"])?;
    both(
        table,
        "удалён в рабочем каталоге (.D) и в индексе (D.)",
        &dir,
    );

    let dir = base(root, "st-renamed")?;
    git(&dir, &["mv", "b.txt", "renamed.txt"])?;
    fs::rename(dir.join("a.txt"), dir.join("moved.txt"))?;
    both(
        table,
        "переименован в индексе (R.) и в рабочем каталоге (.D + ?)",
        &dir,
    );

    let dir = base(root, "st-similar-rename")?;
    git(&dir, &["mv", "b.txt", "similar.txt"])?;
    write(
        &dir,
        "similar.txt",
        "alpha\nbeta\ngamma\ndelta\nepsilon\nzeta\neta\nTHETA\n",
    )?;
    git(&dir, &["add", "similar.txt"])?;
    both(table, "переименован с правкой (R. по сходству)", &dir);

    let dir = base(root, "st-untracked")?;
    write(&dir, "dir/one.txt", "1\n")?;
    write(&dir, "dir/two/three.txt", "3\n")?;
    fs::create_dir_all(dir.join("empty-dir"))?;
    both(
        table,
        "неотслеживаемые файлы в каталогах, пустой каталог",
        &dir,
    );

    let dir = base(root, "st-ignored")?;
    write(&dir, ".gitignore", "node_modules/\n*.log\n")?;
    write(&dir, "sub/.gitignore", "*.tmp\n!keep.tmp\n")?;
    commit_all(&dir, "ignores")?;
    for i in 0..2000 {
        write(
            &dir,
            &format!("node_modules/pkg-{}/index-{i}.js", i / 100),
            "x\n",
        )?;
    }
    write(&dir, "debug.log", "log\n")?;
    write(&dir, "sub/a.tmp", "tmp\n")?;
    write(&dir, "sub/keep.tmp", "keep\n")?;
    write(&dir, "sub/deeper/b.tmp", "tmp\n")?;
    both(
        table,
        "игнорируемые: node_modules на 2000 файлов, *.log, вложенный .gitignore с !",
        &dir,
    );

    let dir = base(root, "st-cyrillic")?;
    write(&dir, "docs/Отчёт за год.md", "текст\n")?;
    write(&dir, "my file.ts", "1\n")?;
    commit_all(&dir, "names")?;
    write(&dir, "docs/Отчёт за год.md", "другой текст\n")?;
    write(&dir, "новый файл.txt", "новый\n")?;
    both(table, "кириллица и пробелы в именах", &dir);

    let dir = base(root, "st-nfd")?;
    // "й" as и + combining breve: the form some tools write on macOS.
    write(&dir, "file-\u{438}\u{306}.txt", "nfd\n")?;
    both(
        table,
        "имя в NFD (и + U+0306), core.precomposeunicode",
        &dir,
    );

    let dir = init(&root.join("st-crlf-auto"))?;
    git(&dir, &["config", "core.autocrlf", "true"])?;
    write(&dir, "win.txt", "one\r\ntwo\r\nthree\r\n")?;
    write(&dir, "other.txt", "a\r\nb\r\n")?;
    commit_all(&dir, "crlf")?;
    write(&dir, "win.txt", "one\r\ntwo\r\nthree\r\n")?; // the same text, a new time
    write(&dir, "other.txt", "a\r\nB\r\n")?;
    both(
        table,
        "CRLF, core.autocrlf=true: переписан тем же текстом и изменён",
        &dir,
    );

    let dir = init(&root.join("st-crlf-raw"))?;
    write(&dir, ".gitattributes", "*.crlf text eol=crlf\n")?;
    write(&dir, "raw.txt", "one\r\ntwo\r\n")?;
    write(&dir, "attr.crlf", "x\r\ny\r\n")?;
    commit_all(&dir, "crlf raw")?;
    write(&dir, "raw.txt", "one\r\nTWO\r\n")?;
    write(&dir, "attr.crlf", "x\r\ny\r\n")?;
    both(
        table,
        "CRLF в репозитории (autocrlf=false) и eol=crlf в .gitattributes",
        &dir,
    );

    let dir = init(&root.join("st-no-eol"))?;
    write(&dir, "no-eol.txt", "one\ntwo")?;
    commit_all(&dir, "no eol")?;
    write(&dir, "no-eol.txt", "one\nTWO")?;
    both(table, "файл без перевода строки в конце", &dir);

    let dir = base(root, "st-symlink")?;
    std::os::unix::fs::symlink("a.txt", dir.join("link"))?;
    std::os::unix::fs::symlink("b.txt", dir.join("becomes-link"))?;
    fs::remove_file(dir.join("becomes-link"))?;
    write(&dir, "becomes-link", "file\n")?;
    commit_all(&dir, "links")?;
    fs::remove_file(dir.join("link"))?;
    std::os::unix::fs::symlink("b.txt", dir.join("link"))?;
    fs::remove_file(dir.join("becomes-link"))?;
    std::os::unix::fs::symlink("a.txt", dir.join("becomes-link"))?;
    both(
        table,
        "символическая ссылка: другая цель (.M), файл стал ссылкой (.T)",
        &dir,
    );

    let dir = base(root, "st-exec")?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir.join("a.txt"), fs::Permissions::from_mode(0o755))?;
    both(table, "бит исполнения", &dir);

    let dir = init(&root.join("st-case"))?;
    write(&dir, "Readme.md", "readme\n")?;
    commit_all(&dir, "readme")?;
    fs::rename(dir.join("Readme.md"), dir.join("README.md"))?;
    both(
        table,
        "смена регистра имени (Readme.md → README.md), core.ignorecase",
        &dir,
    );

    let dir = base(root, "st-touched")?;
    write(&dir, "a.txt", "one\ntwo\nthree\n")?;
    both(table, "файл переписан тем же текстом (racy)", &dir);

    let dir = conflict(root, "st-conflict")?;
    both(table, "конфликт merge: UU, AA, UD, DU", &dir);

    // The repositories of the search above.
    let plain = root.join("discover");
    let worktree = root.join("discover-worktree");
    write(&worktree, "a.txt", "worktree\n")?;
    write(&worktree, "new in worktree.txt", "new\n")?;
    both(table, "в рабочей копии git worktree", &worktree);
    write(&plain, "packages/web/index.ts", "2\n")?;
    write(&plain, "a.txt", "root\n")?;
    let below = plain.join("packages/web");
    table.check(
        "статус",
        "проект ниже корня: gix::discover(packages/web), git -C packages/web",
        || read::status(&gix::discover(&below)?, &StatusRequest::default()),
        || cli::status(&below, true),
    );
    write(&plain, "lib/a.txt", "changed in the submodule\n")?;
    both(
        table,
        "изменён файл внутри подмодуля (у надпроекта)",
        &plain,
    );
    Ok(())
}

/// A merge stopped by conflicts of four kinds.
fn conflict(root: &Path, name: &str) -> R<PathBuf> {
    let dir = base(root, name)?;
    write(&dir, "deleted-by-them.txt", "base\n")?;
    write(&dir, "deleted-by-us.txt", "base\n")?;
    commit_all(&dir, "more")?;
    git(&dir, &["switch", "-q", "-c", "other"])?;
    write(&dir, "a.txt", "one\ntwo\nTHEIRS\n")?;
    write(&dir, "both-added.txt", "theirs\n")?;
    fs::remove_file(dir.join("deleted-by-them.txt"))?;
    write(&dir, "deleted-by-us.txt", "theirs\n")?;
    commit_all(&dir, "theirs")?;
    git(&dir, &["switch", "-q", "main"])?;
    write(&dir, "a.txt", "one\ntwo\nOURS\n")?;
    write(&dir, "both-added.txt", "ours\n")?;
    write(&dir, "deleted-by-them.txt", "ours\n")?;
    fs::remove_file(dir.join("deleted-by-us.txt"))?;
    commit_all(&dir, "ours")?;
    let merge = cli::run(&dir, &["merge", "other"], None)?;
    if merge.status.success() {
        return Err("the merge did not conflict".into());
    }
    Ok(dir)
}

// 4. The text of a file in HEAD and in the index, and the working tree as git stores it.

fn blobs(root: &Path, table: &mut Table) -> R<()> {
    let dir = init(&root.join("blobs"))?;
    git(&dir, &["config", "core.autocrlf", "true"])?;
    write(
        &dir,
        ".gitattributes",
        "*.crlf text eol=crlf\n*.bin binary\n",
    )?;
    write(&dir, "crlf-auto.txt", "one\r\ntwo\r\n")?;
    write(&dir, "eol.crlf", "a\r\nb\r\n")?;
    write(&dir, "no-eol.txt", "one\ntwo")?;
    write(&dir, "Отчёт за год.md", "текст\n")?;
    write(&dir, "data.bin", [0u8, 1, 2, 13, 10, 255])?;
    std::os::unix::fs::symlink("no-eol.txt", dir.join("link"))?;
    write(&dir, "staged.txt", "head\n")?;
    commit_all(&dir, "blobs")?;
    write(&dir, "staged.txt", "index\n")?;
    git(&dir, &["add", "staged.txt"])?;
    write(&dir, "staged.txt", "worktree\r\n")?;
    write(&dir, "crlf-auto.txt", "one\r\nTWO\r\n")?;

    let paths = [
        "crlf-auto.txt",
        "eol.crlf",
        "no-eol.txt",
        "Отчёт за год.md",
        "data.bin",
        "link",
        "staged.txt",
    ];
    let dir_ = dir.clone();
    table.check(
        "текст файла из HEAD",
        "CRLF (autocrlf, eol=crlf), без EOL, кириллица, двоичный, ссылка",
        || {
            let repo = open(&dir_)?;
            paths
                .iter()
                .map(|path| {
                    Ok(format!(
                        "{path} {}",
                        hex(&read::head_blob(&repo, path)?.unwrap_or_default())
                    ))
                })
                .collect()
        },
        || {
            paths
                .iter()
                .map(|path| {
                    Ok(format!(
                        "{path} {}",
                        hex(&cat(&dir_, &format!("HEAD:{path}"))?)
                    ))
                })
                .collect()
        },
    );
    table.check(
        "текст файла из индекса",
        "то же; staged.txt отличается от HEAD",
        || {
            let repo = open(&dir_)?;
            paths
                .iter()
                .map(|path| {
                    Ok(format!(
                        "{path} {}",
                        hex(&read::index_blob(&repo, path)?.unwrap_or_default())
                    ))
                })
                .collect()
        },
        || {
            paths
                .iter()
                .map(|path| Ok(format!("{path} {}", hex(&cat(&dir_, &format!(":{path}"))?))))
                .collect()
        },
    );
    let files = [
        "crlf-auto.txt",
        "eol.crlf",
        "no-eol.txt",
        "Отчёт за год.md",
        "data.bin",
        "staged.txt",
    ];
    table.check(
        "рабочий файл в виде git (фильтры, autocrlf)",
        "то же, что git hash-object --path",
        || {
            let repo = open(&dir_)?;
            files
                .iter()
                .map(|path| {
                    let data = read::worktree_as_git(&repo, path)?;
                    let id = gix::objs::compute_hash(
                        gix::hash::Kind::Sha1,
                        gix::object::Kind::Blob,
                        &data,
                    )?;
                    Ok(format!("{path} {id}"))
                })
                .collect()
        },
        || {
            files
                .iter()
                .map(|path| {
                    Ok(format!(
                        "{path} {}",
                        git(&dir_, &["hash-object", "--path", path, path])?.trim()
                    ))
                })
                .collect()
        },
    );
    Ok(())
}

fn cat(dir: &Path, spec: &str) -> R<Vec<u8>> {
    let output = cli::run(dir, &["cat-file", "blob", spec], None)?;
    if !output.status.success() {
        return Ok(Vec::new());
    }
    Ok(output.stdout)
}

fn hex(data: &[u8]) -> String {
    // Short enough for the table, exact enough to compare.
    let id = gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::object::Kind::Blob, data)
        .map(|id| id.to_string())
        .unwrap_or_default();
    format!("{} bytes {}", data.len(), &id[..12.min(id.len())])
}

// 5. The log.

fn log(root: &Path, table: &mut Table) -> R<()> {
    let dir = root.join("log");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/make-big-repository.py");
    let status = std::process::Command::new("python3")
        .args([
            script.to_str().ok_or("path")?,
            dir.to_str().ok_or("path")?,
            "--commits",
            "3000",
            "--files",
            "300",
        ])
        .stdout(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        return Err("make-big-repository.py failed".into());
    }
    // Commits whose dates go back: the clock of somebody was wrong.
    git(&dir, &["switch", "-q", "-c", "skew", "main~40"])?;
    for (i, date) in [
        "2001-01-01T00:00:00",
        "2030-01-01T00:00:00",
        "1999-06-01T00:00:00",
    ]
    .iter()
    .enumerate()
    {
        write(&dir, &format!("skew-{i}.txt"), "x\n")?;
        git(&dir, &["add", "-A"])?;
        let output = std::process::Command::new("git")
            .args(["commit", "-q", "-m", "skew"])
            .current_dir(&dir)
            .env("GIT_COMMITTER_DATE", date)
            .env("GIT_AUTHOR_DATE", date)
            .output()?;
        if !output.status.success() {
            return Err("commit with a date failed".into());
        }
    }
    git(&dir, &["switch", "-q", "main"])?;
    git(&dir, &["merge", "-q", "--no-edit", "skew"])?;

    let repo = open(&dir)?;
    let head = repo.head_id()?.detach();
    let all = read::all_tips(&repo)?;
    let feature = git(
        &dir,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "--count=1",
            "refs/heads/feature",
        ],
    )?;
    let feature = feature.trim().to_owned();
    let feature_id = repo
        .find_reference(feature.as_str())?
        .peel_to_id()?
        .detach();
    let rev_list = |args: &[&str]| -> R<Vec<String>> {
        let mut full = vec!["rev-list"];
        full.extend_from_slice(args);
        Ok(git(&dir, &full)?.lines().map(str::to_owned).collect())
    };
    let ours = |tips: &[gix::ObjectId],
                order: Order,
                limit: usize,
                author: Option<&str>|
     -> R<Vec<String>> { read::log(&open(&dir)?, tips, order, limit, author) };
    table.check(
        "лог",
        "--topo-order от HEAD, весь (3003 коммита, слияния, неверные даты)",
        || ours(&[head], Order::Topo, usize::MAX, None),
        || rev_list(&["--topo-order", "--parents", "HEAD"]),
    );
    table.check(
        "лог",
        "--topo-order, первые 1000",
        || ours(&[head], Order::Topo, 1000, None),
        || rev_list(&["--topo-order", "--parents", "-n", "1000", "HEAD"]),
    );
    table.check(
        "лог",
        "--date-order от HEAD",
        || ours(&[head], Order::Date, usize::MAX, None),
        || rev_list(&["--date-order", "--parents", "HEAD"]),
    );
    table.check(
        "лог",
        "по времени коммита (порядок git log по умолчанию)",
        || ours(&[head], Order::Time, usize::MAX, None),
        || rev_list(&["--parents", "HEAD"]),
    );
    table.check(
        "лог",
        "--topo-order --branches --tags --remotes HEAD",
        || ours(&all, Order::Topo, usize::MAX, None),
        || {
            rev_list(&[
                "--topo-order",
                "--parents",
                "--branches",
                "--tags",
                "--remotes",
                "HEAD",
            ])
        },
    );
    table.check(
        "лог",
        &format!("фильтр по ветке ({feature})"),
        || ours(&[feature_id], Order::Topo, usize::MAX, None),
        || rev_list(&["--topo-order", "--parents", &feature]),
    );
    let ids = |lines: R<Vec<String>>| -> R<Vec<String>> {
        Ok(lines?
            .into_iter()
            .map(|line| line.split(' ').next().unwrap_or_default().to_owned())
            .collect())
    };
    table.check(
        "лог",
        "фильтр по автору «Елена» (кириллица)",
        || ids(ours(&[head], Order::Topo, usize::MAX, Some("Елена"))),
        || rev_list(&["--topo-order", "--fixed-strings", "--author=Елена", "HEAD"]),
    );
    table.check(
        "лог",
        "фильтр по автору (почта, ветка feature)",
        || {
            ids(ours(
                &[feature_id],
                Order::Topo,
                usize::MAX,
                Some("bob@example"),
            ))
        },
        || {
            rev_list(&[
                "--topo-order",
                "--fixed-strings",
                "--author=bob@example",
                &feature,
            ])
        },
    );
    git(&dir, &["commit-graph", "write", "--reachable"])?;
    table.check(
        "лог",
        "--topo-order с commit-graph",
        || ours(&[head], Order::Topo, usize::MAX, None),
        || rev_list(&["--topo-order", "--parents", "HEAD"]),
    );
    table.check(
        "лог",
        "--date-order с commit-graph",
        || ours(&[head], Order::Date, usize::MAX, None),
        || rev_list(&["--date-order", "--parents", "HEAD"]),
    );
    table.check(
        "ветка, upstream, впереди/позади",
        &format!("впереди/позади main и {feature} (через commit-graph)"),
        || {
            let repo = open(&dir)?;
            let counts = repo.ahead_behind_counts(head, feature_id)?;
            Ok(vec![format!("{} {}", counts.ahead, counts.behind)])
        },
        || {
            let text = git(
                &dir,
                &[
                    "rev-list",
                    "--left-right",
                    "--count",
                    &format!("HEAD...{feature}"),
                ],
            )?;
            Ok(vec![text.split_whitespace().collect::<Vec<_>>().join(" ")])
        },
    );
    Ok(())
}

// 6. The changes of one commit.

fn changes(root: &Path, table: &mut Table) -> R<()> {
    let dir = base(root, "changes")?;
    write(
        &dir,
        "long.txt",
        (0..50).map(|i| format!("line {i}\n")).collect::<String>(),
    )?;
    write(&dir, "type.txt", "file\n")?;
    commit_all(&dir, "more")?;
    write(&dir, "a.txt", "one\nTWO\nthree\n")?;
    write(&dir, "новый файл.md", "новый\n")?;
    fs::remove_file(dir.join("src/main.ts"))?;
    git(&dir, &["mv", "b.txt", "renamed b.txt"])?;
    fs::rename(dir.join("long.txt"), dir.join("long-moved.txt"))?;
    write(
        &dir,
        "long-moved.txt",
        (0..50)
            .map(|i| format!("line {i}{}\n", if i == 7 { "!" } else { "" }))
            .collect::<String>(),
    )?;
    fs::remove_file(dir.join("type.txt"))?;
    std::os::unix::fs::symlink("a.txt", dir.join("type.txt"))?;
    commit_all(&dir, "changes")?;
    git(&dir, &["switch", "-q", "-c", "side", "HEAD~1"])?;
    write(&dir, "side.txt", "side\n")?;
    commit_all(&dir, "side")?;
    git(&dir, &["switch", "-q", "main"])?;
    git(&dir, &["merge", "-q", "--no-edit", "side"])?;

    let name_status = |spec: &str| -> R<Vec<String>> {
        let output = git(
            &dir,
            &[
                "diff-tree",
                "-r",
                "-M",
                "--root",
                "--name-status",
                "-z",
                "--no-commit-id",
                spec,
            ],
        )?;
        let fields: Vec<&str> = output.split('\0').filter(|f| !f.is_empty()).collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < fields.len() {
            let status = fields[i];
            if status.starts_with('R') || status.starts_with('C') {
                out.push(format!(
                    "{} {}\t{}",
                    &status[..1],
                    fields[i + 1],
                    fields[i + 2]
                ));
                i += 3;
            } else {
                out.push(format!("{status} {}", fields[i + 1]));
                i += 2;
            }
        }
        Ok(out)
    };
    let first_parent = |spec: &str| -> R<Vec<String>> {
        let output = git(
            &dir,
            &[
                "diff-tree",
                "-r",
                "-M",
                "--name-status",
                "-z",
                &format!("{spec}^1"),
                spec,
            ],
        )?;
        let fields: Vec<&str> = output.split('\0').filter(|f| !f.is_empty()).collect();
        Ok(fields
            .chunks(2)
            .map(|pair| format!("{} {}", pair[0], pair[1]))
            .collect())
    };
    let id = |spec: &str| -> R<gix::ObjectId> { Ok(open(&dir)?.rev_parse_single(spec)?.detach()) };
    // gix gives the changes in the order of its walk of the trees, git in the order of the paths: the plugin
    // sorts them anyway, so the order is not compared.
    let sorted = |lines: R<Vec<String>>| -> R<Vec<String>> {
        let mut lines = lines?;
        lines.sort();
        Ok(lines)
    };
    table.check(
        "изменения коммита",
        "правка, добавление, удаление, переименование точное и с правкой, кириллица, файл → ссылка (без порядка)",
        || sorted(read::commit_changes(&open(&dir)?, id("HEAD~1")?)),
        || sorted(name_status("HEAD~1")),
    );
    table.check(
        "изменения коммита",
        "первый коммит",
        || read::commit_changes(&open(&dir)?, id("HEAD~3")?),
        || name_status("HEAD~3"),
    );
    table.check(
        "изменения коммита",
        "слияние (против первого родителя)",
        || read::commit_changes(&open(&dir)?, id("HEAD")?),
        || first_parent("HEAD"),
    );

    let log_dir = root.join("log");
    let ids = git(&log_dir, &["rev-list", "--no-merges", "-n", "300", "HEAD"])?;
    let ids: Vec<String> = ids.lines().map(str::to_owned).collect();
    table.check(
        "изменения коммита",
        "300 коммитов сгенерированного репозитория",
        || {
            let repo = open(&log_dir)?;
            let mut out = Vec::new();
            for commit in &ids {
                out.extend(read::commit_changes(
                    &repo,
                    gix::ObjectId::from_hex(commit.as_bytes())?,
                )?);
            }
            Ok(out)
        },
        || {
            let mut out = Vec::new();
            for commit in &ids {
                let output = git(
                    &log_dir,
                    &[
                        "diff-tree",
                        "-r",
                        "-M",
                        "--name-status",
                        "--no-commit-id",
                        commit,
                    ],
                )?;
                out.extend(output.lines().map(|line| line.replacen('\t', " ", 1)));
            }
            Ok(out)
        },
    );
    Ok(())
}

// 7. Blame.

fn blame(root: &Path, table: &mut Table) -> R<()> {
    let dir = init(&root.join("blame"))?;
    let mut lines: Vec<String> = (0..20).map(|i| format!("line {i}")).collect();
    let save = |lines: &[String], name: &str| write(&dir, name, lines.join("\n") + "\n");
    save(&lines, "file.txt")?;
    commit_all(&dir, "one")?;
    lines[3] = "changed 3".into();
    lines.insert(10, "inserted".into());
    save(&lines, "file.txt")?;
    commit_all(&dir, "two")?;
    git(&dir, &["mv", "file.txt", "renamed.txt"])?;
    commit_all(&dir, "rename")?;
    lines[15] = "after the rename".into();
    lines.remove(0);
    save(&lines, "renamed.txt")?;
    commit_all(&dir, "three")?;
    git(&dir, &["switch", "-q", "-c", "side", "HEAD~1"])?;
    let mut side = lines.clone();
    side[18] = "from side".into();
    save(&side, "renamed.txt")?;
    commit_all(&dir, "side")?;
    git(&dir, &["switch", "-q", "main"])?;
    git(&dir, &["merge", "-q", "--no-edit", "side"])?;
    write(&dir, "crlf.txt", "a\r\nb\r\nc\r\n")?;
    write(&dir, "Отчёт.md", "первая\nвторая\n")?;
    commit_all(&dir, "more")?;
    write(&dir, "crlf.txt", "a\r\nB\r\nc\r\n")?;
    write(&dir, "Отчёт.md", "первая\nВТОРАЯ\n")?;
    commit_all(&dir, "more 2")?;

    let porcelain = |dir: &Path, path: &str| -> R<Vec<String>> {
        let output = git(dir, &["blame", "--porcelain", "HEAD", "--", path])?;
        Ok(output
            .lines()
            .filter(|line| {
                line.len() > 40
                    && line.as_bytes()[40] == b' '
                    && line[..40].bytes().all(|b| b.is_ascii_hexdigit())
            })
            .map(|line| line[..40].to_owned())
            .collect())
    };
    table.check(
        "blame",
        "переименование, слияние, gix с rewrites",
        || read::blame(&open(&dir)?, "renamed.txt", true),
        || porcelain(&dir, "renamed.txt"),
    );
    table.check(
        "blame",
        "то же, gix без rewrites (по умолчанию в gix): ожидаемо расходится",
        || read::blame(&open(&dir)?, "renamed.txt", false),
        || porcelain(&dir, "renamed.txt"),
    );
    table.check(
        "blame",
        "CRLF и кириллица в имени",
        || {
            let repo = open(&dir)?;
            let mut out = read::blame(&repo, "crlf.txt", true)?;
            out.extend(read::blame(&repo, "Отчёт.md", true)?);
            Ok(out)
        },
        || {
            let mut out = porcelain(&dir, "crlf.txt")?;
            out.extend(porcelain(&dir, "Отчёт.md")?);
            Ok(out)
        },
    );
    let log_dir = root.join("log");
    table.check(
        "blame",
        "long-history.ts сгенерированного репозитория",
        || read::blame(&open(&log_dir)?, "src/core/long-history.ts", true),
        || porcelain(&log_dir, "src/core/long-history.ts"),
    );
    Ok(())
}

// 8. Stash and the operation in progress.

fn stash_and_state(root: &Path, table: &mut Table) -> R<()> {
    let dir = base(root, "stash")?;
    write(&dir, "a.txt", "first stash\n")?;
    git(&dir, &["stash", "push", "-q"])?;
    write(&dir, "b.txt", "second\n")?;
    git(&dir, &["stash", "push", "-q", "-m", "с сообщением"])?;
    write(&dir, "untracked.txt", "u\n")?;
    git(&dir, &["stash", "push", "-q", "-u", "-m", "with untracked"])?;
    table.check(
        "stash",
        "три записи, кириллица, -u",
        || read::stashes(&open(&dir)?),
        || {
            Ok(git(&dir, &["stash", "list", "--format=%H %gs"])?
                .lines()
                .map(str::to_owned)
                .collect())
        },
    );
    let empty = base(root, "no-stash")?;
    table.check(
        "stash",
        "нет записей",
        || read::stashes(&open(&empty)?),
        || {
            Ok(git(&empty, &["stash", "list", "--format=%H %gs"])?
                .lines()
                .map(str::to_owned)
                .collect())
        },
    );

    let state_of_git = |dir: &Path| -> R<Vec<String>> {
        let text = git(dir, &["status"])?;
        let state = if text.contains("You are currently rebasing")
            || text.contains("interactive rebase in progress")
        {
            "rebase"
        } else if text.contains("You are currently cherry-picking") {
            "cherry-pick"
        } else if text.contains("You are currently reverting") {
            "revert"
        } else if text.contains("You have unmerged paths")
            || text.contains("All conflicts fixed but you are still merging")
        {
            "merge"
        } else {
            "none"
        };
        Ok(vec![state.to_owned()])
    };
    let state_of_gix = |dir: &Path| -> R<Vec<String>> { Ok(vec![read::state(&open(dir)?)]) };

    let dir = conflict(root, "state-merge")?;
    table.check(
        "идёт операция",
        "merge с конфликтом",
        || state_of_gix(&dir),
        || state_of_git(&dir),
    );
    git(&dir, &["merge", "--abort"])?;
    table.check(
        "идёт операция",
        "после merge --abort",
        || state_of_gix(&dir),
        || state_of_git(&dir),
    );

    let dir = conflict(root, "state-rebase")?;
    git(&dir, &["merge", "--abort"])?;
    let rebase = cli::run(&dir, &["rebase", "other"], None)?;
    if rebase.status.success() {
        return Err("the rebase did not conflict".into());
    }
    table.check(
        "идёт операция",
        "rebase с конфликтом",
        || state_of_gix(&dir),
        || state_of_git(&dir),
    );

    let dir = conflict(root, "state-pick")?;
    git(&dir, &["merge", "--abort"])?;
    let pick = cli::run(&dir, &["cherry-pick", "other"], None)?;
    if pick.status.success() {
        return Err("the cherry-pick did not conflict".into());
    }
    table.check(
        "идёт операция",
        "cherry-pick с конфликтом",
        || state_of_gix(&dir),
        || state_of_git(&dir),
    );

    let dir = conflict(root, "state-revert")?;
    git(&dir, &["merge", "--abort"])?;
    write(&dir, "a.txt", "one\ntwo\nOURS AGAIN\n")?;
    commit_all(&dir, "again")?;
    let revert = cli::run(&dir, &["revert", "--no-edit", "HEAD~1"], None)?;
    if revert.status.success() {
        return Err("the revert did not conflict".into());
    }
    table.check(
        "идёт операция",
        "revert с конфликтом",
        || state_of_gix(&dir),
        || state_of_git(&dir),
    );
    Ok(())
}
