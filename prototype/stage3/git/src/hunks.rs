//! Question 5: staging of one fragment, case by case.
//!
//! Way A (the one of the task): the patch of the chosen fragment, cut out of `git diff` and fed to
//! `git apply --cached`. Way B (to compare): the plugin applies the fragment to the text of the index itself
//! and writes the result with `git hash-object -w --stdin` and `git update-index --cacheinfo`.
//! Each case checks the index after the staging against the text it must have, byte by byte, and that the
//! rest of the change is still in the working tree.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{R, cli};

/// A line of a fragment: ' ', '+' or '-', its text without the end of the line, and whether the file has an end
/// of the line there (`\ No newline at end of file` says it has not).
#[derive(Clone, Debug)]
struct Line {
    kind: u8,
    body: Vec<u8>,
    eol: bool,
}

/// One fragment of a unified diff.
#[derive(Clone, Debug)]
struct Hunk {
    old_start: usize,
    new_start: usize,
    lines: Vec<Line>,
}

/// A diff of one file: the lines before the first `@@` and the fragments.
struct FileDiff {
    header: Vec<Vec<u8>>,
    hunks: Vec<Hunk>,
}

/// Splits the output of `git diff` on '\n' only: a '\r' stays a part of its line.
fn parse(diff: &[u8]) -> R<FileDiff> {
    let mut header = Vec::new();
    let mut hunks: Vec<Hunk> = Vec::new();
    for line in diff.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b"@@") {
            let text = String::from_utf8_lossy(line);
            let mut parts = text.split(' ');
            parts.next();
            let old = parts.next().ok_or("no old range")?.trim_start_matches('-');
            let new = parts.next().ok_or("no new range")?.trim_start_matches('+');
            let start =
                |range: &str| -> R<usize> { Ok(range.split(',').next().unwrap_or("0").parse()?) };
            hunks.push(Hunk {
                old_start: start(old)?,
                new_start: start(new)?,
                lines: Vec::new(),
            });
        } else if let Some(hunk) = hunks.last_mut() {
            let body = line.strip_suffix(b"\n").unwrap_or(line);
            match body.first() {
                Some(b'\\') => {
                    if let Some(last) = hunk.lines.last_mut() {
                        last.eol = false;
                    }
                }
                Some(&kind) => hunk.lines.push(Line {
                    kind,
                    body: body[1..].to_vec(),
                    eol: true,
                }),
                None => {}
            }
        } else {
            header.push(line.to_vec());
        }
    }
    Ok(FileDiff { header, hunks })
}

impl Hunk {
    /// Keeps the rows `keep` says yes to. A row is what a diff in two columns shows on one line: the n-th
    /// removed line of a block of changes next to its n-th added line. A row that is not kept keeps its old
    /// line as context and loses its new one.
    fn select(&self, keep: impl Fn(usize) -> bool) -> Hunk {
        let mut lines = Vec::new();
        let mut row = 0;
        let mut i = 0;
        while i < self.lines.len() {
            if self.lines[i].kind == b' ' {
                lines.push(self.lines[i].clone());
                i += 1;
                continue;
            }
            let mut old = Vec::new();
            while i < self.lines.len() && self.lines[i].kind == b'-' {
                old.push(self.lines[i].clone());
                i += 1;
            }
            let mut new = Vec::new();
            while i < self.lines.len() && self.lines[i].kind == b'+' {
                new.push(self.lines[i].clone());
                i += 1;
            }
            for r in 0..old.len().max(new.len()) {
                let kept = keep(row);
                row += 1;
                if kept {
                    lines.extend(old.get(r).cloned());
                    lines.extend(new.get(r).cloned());
                } else if let Some(line) = old.get(r) {
                    lines.push(Line {
                        kind: b' ',
                        ..line.clone()
                    });
                }
            }
        }
        Hunk {
            old_start: self.old_start,
            new_start: self.new_start,
            lines,
        }
    }

    fn is_partial_of(&self, whole: &Hunk) -> bool {
        self.lines.iter().filter(|l| l.kind != b' ').count()
            != whole.lines.iter().filter(|l| l.kind != b' ').count()
    }

    fn counts(&self) -> (usize, usize) {
        let old = self.lines.iter().filter(|l| l.kind != b'+').count();
        let new = self.lines.iter().filter(|l| l.kind != b'-').count();
        (old, new)
    }

    fn render(&self) -> Vec<u8> {
        // A selection keeps every old line ('-' or ' '), so the old range is the one git gave.
        let (old, new) = self.counts();
        let mut out = format!(
            "@@ -{},{old} +{},{new} @@\n",
            self.old_start, self.new_start
        )
        .into_bytes();
        for line in &self.lines {
            out.push(line.kind);
            out.extend_from_slice(&line.body);
            out.push(b'\n');
            if !line.eol {
                out.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        out
    }

    /// Applies this fragment to `text` (the side before it): way B.
    fn apply_to(&self, text: &[u8]) -> Vec<u8> {
        let lines: Vec<&[u8]> = text.split_inclusive(|b| *b == b'\n').collect();
        let (old, _) = self.counts();
        // A range of no lines names the line after which it is.
        let first = if old == 0 {
            self.old_start
        } else {
            self.old_start - 1
        };
        let mut out: Vec<u8> = lines[..first.min(lines.len())].concat();
        let mut index = first;
        for line in &self.lines {
            if line.kind != b'+' {
                index += 1;
            }
            if line.kind != b'-' {
                out.extend_from_slice(&line.body);
                if line.eol {
                    out.push(b'\n');
                }
            }
        }
        if index < lines.len() {
            out.extend_from_slice(&lines[index..].concat());
        }
        out
    }
}

/// The patch of one fragment. A part of the deletion of a file is a change of the file: git refuses a
/// «deleted file» that keeps lines.
fn patch(header: &[Vec<u8>], hunk: &Hunk, partial: bool) -> Vec<u8> {
    let deleted = header.iter().any(|l| l.starts_with(b"deleted file mode"));
    let mut out = Vec::new();
    if deleted && partial {
        let old = header
            .iter()
            .find(|l| l.starts_with(b"--- "))
            .cloned()
            .unwrap_or_default();
        for line in header {
            if line.starts_with(b"deleted file mode") || line.starts_with(b"index ") {
                continue;
            }
            if line.starts_with(b"+++ ") {
                // "--- a/path" → "+++ b/path"; a quoted path keeps its quotes.
                let mut new = b"+++ ".to_vec();
                let rest = &old[4..];
                let rest = if rest.starts_with(b"\"a/") {
                    [b"\"b/".as_slice(), &rest[3..]].concat()
                } else {
                    [b"b/".as_slice(), &rest[2..]].concat()
                };
                new.extend_from_slice(&rest);
                out.extend_from_slice(&new);
                continue;
            }
            out.extend_from_slice(line);
        }
    } else {
        out = header.concat();
    }
    out.extend_from_slice(&hunk.render());
    out
}

fn write(dir: &Path, path: &str, data: impl AsRef<[u8]>) -> R<()> {
    let path = dir.join(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, data)?;
    Ok(())
}

fn index_text(dir: &Path, path: &str) -> R<Vec<u8>> {
    let output = cli::run(dir, &["cat-file", "blob", &format!(":{path}")], None)?;
    Ok(if output.status.success() {
        output.stdout
    } else {
        Vec::new()
    })
}

fn diff(dir: &Path, args: &[&str]) -> R<Vec<u8>> {
    let mut full = vec!["diff", "--no-color", "--no-ext-diff"];
    full.extend_from_slice(args);
    let output = cli::run(dir, &full, None)?;
    // `--no-index` says 1 when the files differ.
    let no_index_differs = args.contains(&"--no-index") && output.status.code() == Some(1);
    if !output.status.success() && !no_index_differs {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(output.stdout)
}

/// A case: the repository is made by `setup`, then the fragment `hunk` of `git diff <args> -- path` (lines
/// chosen by `keep`) is staged; the index must then hold `expected`.
struct Case {
    name: &'static str,
    path: &'static str,
    setup: fn(&Path) -> R<()>,
    diff_args: &'static [&'static str],
    hunk: usize,
    keep: fn(usize) -> bool,
    expected: fn() -> Vec<u8>,
    /// `git apply` options beyond `--cached`.
    apply: &'static [&'static str],
    /// What to do before the staging, such as `add -N` for a new file.
    before: &'static [&'static str],
}

fn all(_: usize) -> bool {
    true
}
fn first_three(i: usize) -> bool {
    i < 3
}

fn init(root: &Path, name: &str) -> R<PathBuf> {
    let dir = root.join(name);
    cli::git(
        root,
        &["init", "-q", "-b", "main", dir.to_str().ok_or("path")?],
    )?;
    Ok(dir)
}

fn commit(dir: &Path) -> R<()> {
    cli::git(dir, &["add", "-A"])?;
    cli::git(dir, &["commit", "-q", "--no-verify", "-m", "base"])?;
    Ok(())
}

const TEN: &str = "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\n";

/// Twenty lines: changes on lines 2 and 19 are two fragments of `git diff -U3`.
fn twenty() -> String {
    (1..=20).map(|i| format!("l{i}\n")).collect()
}

/// `twenty()` with lines changed to upper case.
fn twenty_with(upper: &[usize]) -> String {
    (1..=20)
        .map(|i| {
            if upper.contains(&i) {
                format!("L{i}\n")
            } else {
                format!("l{i}\n")
            }
        })
        .collect()
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "два фрагмента, взят первый",
            path: "a.txt",
            setup: |dir| {
                write(dir, "a.txt", twenty())?;
                commit(dir)?;
                write(dir, "a.txt", twenty_with(&[2, 19]))
            },
            diff_args: &["-U3"],
            hunk: 0,
            keep: all,
            expected: || twenty_with(&[2]).into_bytes(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "два изменения через две строки: -U0 и --unidiff-zero",
            path: "a.txt",
            setup: |dir| {
                write(dir, "a.txt", TEN)?;
                commit(dir)?;
                write(
                    dir,
                    "a.txt",
                    TEN.replace("l3\n", "L3\n").replace("l6\n", "L6\n"),
                )
            },
            diff_args: &["-U0"],
            hunk: 1,
            keep: all,
            expected: || b"l1\nl2\nl3\nl4\nl5\nL6\nl7\nl8\nl9\nl10\n".to_vec(),
            apply: &["--unidiff-zero"],
            before: &[],
        },
        Case {
            name: "те же два изменения, -U3: git склеивает их в один фрагмент, взяты строки одного",
            path: "a.txt",
            setup: |dir| {
                write(dir, "a.txt", TEN)?;
                commit(dir)?;
                write(
                    dir,
                    "a.txt",
                    TEN.replace("l3\n", "L3\n").replace("l6\n", "L6\n"),
                )
            },
            diff_args: &["-U3"],
            hunk: 0,
            // Rows: l3/L3, l6/L6; the second one.
            keep: |i| i == 1,
            expected: || b"l1\nl2\nl3\nl4\nl5\nL6\nl7\nl8\nl9\nl10\n".to_vec(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "CRLF в репозитории (autocrlf=false)",
            path: "crlf.txt",
            setup: |dir| {
                write(dir, "crlf.txt", twenty().replace('\n', "\r\n"))?;
                commit(dir)?;
                write(dir, "crlf.txt", twenty_with(&[2, 19]).replace('\n', "\r\n"))
            },
            diff_args: &["-U3"],
            hunk: 1,
            keep: all,
            expected: || twenty_with(&[19]).replace('\n', "\r\n").into_bytes(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "CRLF в рабочем файле, core.autocrlf=true (в индексе LF)",
            path: "auto.txt",
            setup: |dir| {
                cli::git(dir, &["config", "core.autocrlf", "true"])?;
                write(dir, "auto.txt", twenty().replace('\n', "\r\n"))?;
                commit(dir)?;
                write(dir, "auto.txt", twenty_with(&[2, 19]).replace('\n', "\r\n"))
            },
            diff_args: &["-U3"],
            hunk: 0,
            keep: all,
            expected: || twenty_with(&[2]).into_bytes(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "без перевода строки в конце: изменена последняя строка",
            path: "no-eol.txt",
            setup: |dir| {
                write(dir, "no-eol.txt", format!("a\n{}h", twenty()))?;
                commit(dir)?;
                write(dir, "no-eol.txt", format!("A\n{}H", twenty()))
            },
            diff_args: &["-U3"],
            hunk: 1,
            keep: all,
            expected: || format!("a\n{}H", twenty()).into_bytes(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "без перевода строки в конце: добавлен перевод строки",
            path: "no-eol.txt",
            setup: |dir| {
                write(dir, "no-eol.txt", format!("a\n{}h", twenty()))?;
                commit(dir)?;
                write(dir, "no-eol.txt", format!("A\n{}h\n", twenty()))
            },
            diff_args: &["-U3"],
            hunk: 1,
            keep: all,
            expected: || format!("a\n{}h\n", twenty()).into_bytes(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "новый файл: три строки из десяти (после add -N)",
            path: "new.txt",
            setup: |dir| {
                write(dir, "keep.txt", "x\n")?;
                commit(dir)?;
                write(dir, "new.txt", TEN)
            },
            diff_args: &["-U3"],
            hunk: 0,
            keep: first_three,
            expected: || b"l1\nl2\nl3\n".to_vec(),
            apply: &[],
            before: &["add", "-N", "--", "new.txt"],
        },
        Case {
            name: "новый файл без add -N: патч из git diff --no-index /dev/null",
            path: "new.txt",
            setup: |dir| {
                write(dir, "keep.txt", "x\n")?;
                commit(dir)?;
                write(dir, "new.txt", TEN)
            },
            diff_args: &["--no-index", "/dev/null"],
            hunk: 0,
            keep: first_three,
            expected: || b"l1\nl2\nl3\n".to_vec(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "новый файл целиком (после add -N)",
            path: "new.txt",
            setup: |dir| {
                write(dir, "keep.txt", "x\n")?;
                commit(dir)?;
                write(dir, "new.txt", TEN)
            },
            diff_args: &["-U3"],
            hunk: 0,
            keep: all,
            expected: || TEN.as_bytes().to_vec(),
            apply: &[],
            before: &["add", "-N", "--", "new.txt"],
        },
        Case {
            name: "удалённый файл: удаление трёх первых строк",
            path: "gone.txt",
            setup: |dir| {
                write(dir, "gone.txt", TEN)?;
                commit(dir)?;
                fs::remove_file(dir.join("gone.txt"))?;
                Ok(())
            },
            diff_args: &["-U3"],
            hunk: 0,
            keep: first_three,
            expected: || b"l4\nl5\nl6\nl7\nl8\nl9\nl10\n".to_vec(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "удалённый файл целиком",
            path: "gone.txt",
            setup: |dir| {
                write(dir, "gone.txt", TEN)?;
                commit(dir)?;
                fs::remove_file(dir.join("gone.txt"))?;
                Ok(())
            },
            diff_args: &["-U3"],
            hunk: 0,
            keep: all,
            expected: || b"".to_vec(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "переименован (git mv) и изменён в двух местах",
            path: "moved.txt",
            setup: |dir| {
                write(dir, "a.txt", twenty())?;
                commit(dir)?;
                cli::git(dir, &["mv", "a.txt", "moved.txt"])?;
                write(dir, "moved.txt", twenty_with(&[2, 19]))
            },
            diff_args: &["-U3"],
            hunk: 1,
            keep: all,
            expected: || twenty_with(&[19]).into_bytes(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "кириллица и пробелы в имени (путь в кавычках, core.quotepath по умолчанию)",
            path: "docs/Отчёт за год.md",
            setup: |dir| {
                write(
                    dir,
                    "docs/Отчёт за год.md",
                    format!("один\n{}девять\n", twenty()),
                )?;
                commit(dir)?;
                write(
                    dir,
                    "docs/Отчёт за год.md",
                    format!("ОДИН\n{}ДЕВЯТЬ\n", twenty()),
                )
            },
            diff_args: &["-U3"],
            hunk: 1,
            keep: all,
            expected: || format!("один\n{}ДЕВЯТЬ\n", twenty()).into_bytes(),
            apply: &[],
            before: &[],
        },
        Case {
            name: "одна строка из фрагмента в три изменённые строки",
            path: "a.txt",
            setup: |dir| {
                write(dir, "a.txt", TEN)?;
                commit(dir)?;
                write(dir, "a.txt", TEN.replace("l4\nl5\nl6\n", "L4\nL5\nL6\n"))
            },
            diff_args: &["-U3"],
            hunk: 0,
            // Rows: l4/L4, l5/L5, l6/L6; the second one.
            keep: |i| i == 1,
            expected: || b"l1\nl2\nl3\nl4\nL5\nl6\nl7\nl8\nl9\nl10\n".to_vec(),
            apply: &[],
            before: &[],
        },
    ]
}

pub fn run(args: &[String]) -> R<bool> {
    let root = PathBuf::from(args.first().ok_or("hunks needs an empty directory")?);
    fs::create_dir_all(&root)?;
    if fs::read_dir(&root)?.next().is_some() {
        return Err(format!("{} is not empty", root.display()).into());
    }
    let root = root.canonicalize()?;
    let mut ok = true;
    println!(
        "| Случай | A: git apply --cached | B: hash-object + update-index | Остаток в рабочем каталоге |"
    );
    println!("| --- | --- | --- | --- |");
    for (number, case) in cases().iter().enumerate() {
        let mut results = Vec::new();
        for way in ['A', 'B'] {
            let dir = init(&root, &format!("{number:02}-{way}"))?;
            (case.setup)(&dir)?;
            if !case.before.is_empty() {
                cli::git(&dir, case.before)?;
            }
            let before_worktree = fs::read(dir.join(case.path)).unwrap_or_default();
            let mut diff_args: Vec<&str> = case.diff_args.to_vec();
            if !diff_args.contains(&"--no-index") {
                diff_args.push("--");
            }
            diff_args.push(case.path);
            let text = diff(&dir, &diff_args)?;
            let file = parse(&text)?;
            let whole = file.hunks.get(case.hunk).ok_or("no such fragment")?;
            let hunk = whole.select(case.keep);
            let partial = hunk.is_partial_of(whole);
            let outcome = match way {
                'A' => {
                    let mut args = vec!["apply", "--cached", "--whitespace=nowarn"];
                    args.extend_from_slice(case.apply);
                    args.push("-");
                    let output = cli::run(&dir, &args, Some(&patch(&file.header, &hunk, partial)))?;
                    if output.status.success() {
                        Ok(())
                    } else {
                        Err(String::from_utf8_lossy(&output.stderr)
                            .trim()
                            .replace('\n', " / "))
                    }
                }
                _ => stage_by_blob(&dir, case.path, &hunk, &file.header).map_err(|e| e.to_string()),
            };
            let result = match outcome {
                Err(error) => {
                    ok = false;
                    format!("**отказ**: {error}")
                }
                Ok(()) => {
                    let index = index_text(&dir, case.path)?;
                    let expected = (case.expected)();
                    let gone = expected.is_empty()
                        && !cli::git(&dir, &["ls-files", "--", case.path])?.contains(case.path);
                    if index == expected || gone {
                        "верно".to_owned()
                    } else {
                        ok = false;
                        format!(
                            "**неверно**: в индексе {:?}",
                            String::from_utf8_lossy(&index)
                        )
                    }
                }
            };
            let after_worktree = fs::read(dir.join(case.path)).unwrap_or_default();
            let left = diff(&dir, &["--stat=200", "--", case.path])?;
            let left = String::from_utf8_lossy(&left)
                .lines()
                .next()
                .unwrap_or("нет")
                .trim()
                .to_owned();
            if after_worktree != before_worktree {
                ok = false;
                results.push((result, "**рабочий файл изменился**".to_owned()));
            } else {
                results.push((result, left));
            }
        }
        println!(
            "| {} | {} | {} | {} |",
            case.name, results[0].0, results[1].0, results[0].1
        );
    }

    // Unstaging a fragment and reverting one in the working tree: the same patch, the other way.
    let dir = init(&root, "reverse")?;
    write(&dir, "a.txt", twenty())?;
    commit(&dir)?;
    write(&dir, "a.txt", twenty_with(&[2, 19]))?;
    cli::git(&dir, &["add", "a.txt"])?;
    let staged = parse(&diff(&dir, &["--cached", "--", "a.txt"])?)?;
    let output = cli::run(
        &dir,
        &["apply", "--cached", "-R", "-"],
        Some(&patch(&staged.header, &staged.hunks[0], false)),
    )?;
    let index = index_text(&dir, "a.txt")?;
    let unstaged = output.status.success() && index == twenty_with(&[19]).as_bytes();
    println!(
        "\nСнять фрагмент с индекса (`git apply --cached -R`): {}",
        if unstaged {
            "верно"
        } else {
            "**неверно**"
        }
    );
    ok &= unstaged;
    let changes = parse(&diff(&dir, &["--", "a.txt"])?)?;
    let output = cli::run(
        &dir,
        &["apply", "-R", "-"],
        Some(&patch(&changes.header, &changes.hunks[0], false)),
    )?;
    let worktree = fs::read(dir.join("a.txt"))?;
    let reverted = output.status.success() && worktree == twenty_with(&[19]).as_bytes();
    println!(
        "Откатить фрагмент в рабочем каталоге (`git apply -R`): {}",
        if reverted {
            "верно"
        } else {
            "**неверно**"
        }
    );
    ok &= reverted;
    Ok(ok)
}

/// Way B: the text of the index with the fragment applied, written as a blob and put into the index.
fn stage_by_blob(dir: &Path, path: &str, hunk: &Hunk, header: &[Vec<u8>]) -> R<()> {
    let deleted_whole = header.iter().any(|l| l.starts_with(b"deleted file mode"))
        && hunk.lines.iter().all(|l| l.kind != b' ');
    if deleted_whole {
        cli::git(dir, &["rm", "-q", "--cached", "--", path])?;
        return Ok(());
    }
    let index = index_text(dir, path)?;
    let text = hunk.apply_to(&index);
    let output = cli::run(dir, &["hash-object", "-w", "--stdin"], Some(&text))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let id = String::from_utf8(output.stdout)?.trim().to_owned();
    // The mode of the index entry, or of a new file.
    let staged = cli::git(dir, &["ls-files", "-s", "--", path])?;
    let mode = staged
        .split(' ')
        .next()
        .filter(|m| !m.is_empty())
        .unwrap_or("100644")
        .to_owned();
    cli::git(
        dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("{mode},{id},{path}"),
        ],
    )?;
    Ok(())
}
