//! The system `git`: runs it and reads its output into the forms of `read.rs`.

use std::{
    path::Path,
    process::{Command, Output, Stdio},
};

use crate::R;

/// `git args…` in `dir`; fails when git does.
pub fn git(dir: &Path, args: &[&str]) -> R<String> {
    let output = run(dir, args, None)?;
    if !output.status.success() {
        return Err(format!(
            "git {} in {}: {}",
            args.join(" "),
            dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// `git args…` with `input` on the standard input; the whole output, whatever the code.
pub fn run(dir: &Path, args: &[&str], input: Option<&[u8]>) -> R<Output> {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(dir)
        // Reads in the background never take the lock of the index (question 4).
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    if let Some(input) = input {
        use std::io::Write;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        stdin.write_all(input)?;
    }
    Ok(child.wait_with_output()?)
}

/// `git status --porcelain=v2 -z` in the forms of [`crate::read::status`]: untracked files one by one,
/// ignored ones collapsed into their directories, as the tree of the project wants them. git gives that in two
/// runs: `-uall` lists the ignored files of an ignored directory one by one too.
pub fn status(dir: &Path, ignored: bool) -> R<Vec<String>> {
    let mut lines = porcelain(dir, &["--untracked-files=all", "--ignored=no"])?;
    if ignored {
        let collapsed = porcelain(dir, &["--untracked-files=normal", "--ignored=traditional"])?;
        lines.extend(collapsed.into_iter().filter(|line| line.starts_with("! ")));
    }
    lines.sort();
    Ok(lines)
}

fn porcelain(dir: &Path, options: &[&str]) -> R<Vec<String>> {
    let mut args = vec!["status", "--porcelain=v2", "-z"];
    args.extend_from_slice(options);
    let output = git(dir, &args)?;
    let mut fields = output.split('\0');
    let mut lines = Vec::new();
    while let Some(record) = fields.next() {
        if record.is_empty() {
            continue;
        }
        let kind = &record[..1];
        match kind {
            "1" => {
                let parts: Vec<&str> = record.splitn(9, ' ').collect();
                lines.push(format!("1 {} {}", parts[1], parts[8]));
            }
            "2" => {
                let parts: Vec<&str> = record.splitn(10, ' ').collect();
                let from = fields.next().unwrap_or_default();
                lines.push(format!("2 {} {}\t{}", parts[1], parts[9], from));
            }
            "u" => {
                let parts: Vec<&str> = record.splitn(11, ' ').collect();
                lines.push(format!("u {} {}", parts[1], parts[10]));
            }
            "?" | "!" => lines.push(record.to_owned()),
            _ => lines.push(format!("unknown {record}")),
        }
    }
    Ok(lines)
}

/// The lines `# branch.head`, `# branch.upstream`, `# branch.ab` of `git status --porcelain=v2 --branch`.
pub fn branch(dir: &Path) -> R<Vec<String>> {
    let output = git(
        dir,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=no",
        ],
    )?;
    Ok(output
        .lines()
        .filter(|line| {
            line.starts_with("# branch.head")
                || line.starts_with("# branch.upstream")
                || line.starts_with("# branch.ab")
        })
        .map(str::to_owned)
        .collect())
}

/// `refname id peeled` of every branch, remote branch and tag.
pub fn refs(dir: &Path) -> R<Vec<String>> {
    let format = "%(refname) %(objectname) %(*objectname)";
    let output = git(
        dir,
        &[
            "for-each-ref",
            &format!("--format={format}"),
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
    )?;
    let mut lines: Vec<String> = output
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(' ').collect();
            // A symbolic ref (origin/HEAD) is no branch of its own; gix leaves it out too.
            if parts.len() < 3 || parts[0].ends_with("/HEAD") {
                return None;
            }
            let peeled = if parts[2].is_empty() {
                parts[1]
            } else {
                parts[2]
            };
            Some(format!("{} {} {}", parts[0], parts[1], peeled))
        })
        .collect();
    lines.sort();
    Ok(lines)
}

/// `head` as in [`crate::read::head`].
pub fn head(dir: &Path) -> R<String> {
    let symbolic = run(dir, &["symbolic-ref", "-q", "HEAD"], None)?;
    let id = run(dir, &["rev-parse", "-q", "--verify", "HEAD"], None)?;
    let name = String::from_utf8(symbolic.stdout)?
        .trim()
        .trim_start_matches("refs/heads/")
        .to_owned();
    Ok(match (symbolic.status.success(), id.status.success()) {
        (true, true) => format!("branch {name}"),
        (true, false) => format!("unborn {name}"),
        _ => format!("detached {}", String::from_utf8(id.stdout)?.trim()),
    })
}
