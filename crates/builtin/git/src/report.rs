//! What `git push --porcelain` and `git fetch --porcelain` say they did (GIT-5): a line for every reference,
//! read into what the user is told.
//!
//! The reading of a line of `push --porcelain` (`parse_ref`) and of the range of commits of a fast-forward
//! (`count_commits`) are adapted from OpenIDEA (https://github.com/l0ng-ai/openidea, commit
//! 5006e1934da26a991b6369120aef39681755a997), `crates/ide-vcs/src/push_report.rs`, Copyright 2026 OpenIDEA
//! contributors, licensed under the Apache License, Version 2.0. Changed: a refused reference (`!`) is read
//! too, with its reason; the range is only read here, the commits are counted with `gix` instead of `git
//! rev-list`; the lines of `fetch --porcelain` are read as well.

/// What happened to a reference of the remote in a push.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// ` `: moved forward, `old..new`.
    FastForward { old: String, new: String },
    /// `+`: written over.
    Forced,
    /// `*`: a new branch of the remote.
    Created,
    /// `=`: it had the commits already.
    UpToDate,
    /// `-`: deleted.
    Deleted,
    /// `!`: refused; the reason in brackets and parentheses, as git writes it: `[rejected] (fetch first)`.
    Refused { reason: String },
}

/// A line of `git push --porcelain`: `<flag>\t<from>:<to>\t<summary>`. The reference is the one of the remote.
pub fn push_line(line: &str) -> Option<(String, Pushed)> {
    let (flag, fields) = line.split_once('\t')?;
    let (references, summary) = fields.split_once('\t')?;
    let (_, reference) = references.split_once(':')?;
    if !reference.starts_with("refs/") || reference.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    let summary = summary.trim();
    let pushed = match flag {
        " " => {
            let (old, new) = range(summary)?;
            Pushed::FastForward { old, new }
        }
        "+" => Pushed::Forced,
        "*" => Pushed::Created,
        "=" => Pushed::UpToDate,
        "-" => Pushed::Deleted,
        "!" => Pushed::Refused {
            reason: summary.to_owned(),
        },
        _ => return None,
    };
    Some((reference.to_owned(), pushed))
}

/// Every reference a push names in its standard output.
pub fn push_report(stdout: &str) -> Vec<(String, Pushed)> {
    stdout.lines().filter_map(push_line).collect()
}

/// The two ends of `abc1234..def5678`, each of hexadecimal digits.
fn range(summary: &str) -> Option<(String, String)> {
    let (old, new) = summary.split_once("..")?;
    let is_hex = |name: &str| {
        (4..=64).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    (is_hex(old) && is_hex(new)).then(|| (old.to_owned(), new.to_owned()))
}

/// What happened to a reference of this repository in a fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// ` `: moved forward.
    FastForward,
    /// `+`: written over.
    Forced,
    /// `*`: new.
    Created,
    /// `-`: its branch is gone from the remote, so it is deleted (`--prune`).
    Pruned,
    /// `t`: a tag that moved.
    Tag,
    /// `=`: as it was.
    UpToDate,
    /// `!`: not updated.
    Refused,
}

/// A line of `git fetch --porcelain`: `<flag> <old id> <new id> <reference>`.
pub fn fetch_line(line: &str) -> Option<(String, Fetched)> {
    let mut characters = line.chars();
    let flag = characters.next()?;
    let rest = characters.as_str().strip_prefix(' ')?;
    let mut fields = rest.split(' ');
    let (old, new, reference) = (fields.next()?, fields.next()?, fields.next()?);
    let is_id = |id: &str| id.len() >= 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_id(old) || !is_id(new) || !reference.starts_with("refs/") || fields.next().is_some() {
        return None;
    }
    let fetched = match flag {
        ' ' => Fetched::FastForward,
        '+' => Fetched::Forced,
        '*' => Fetched::Created,
        '-' => Fetched::Pruned,
        't' => Fetched::Tag,
        '=' => Fetched::UpToDate,
        '!' => Fetched::Refused,
        _ => return None,
    };
    Some((reference.to_owned(), fetched))
}

/// How many references a fetch changed.
pub fn fetch_changes(stdout: &str) -> usize {
    let lines = stdout.lines().filter_map(fetch_line);
    lines
        .filter(|(_, fetched)| !matches!(fetched, Fetched::UpToDate | Fetched::Refused))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-5: the lines of `push --porcelain` of git 2.50.1, as the probe and this step recorded them.
    #[test]
    fn git5_the_lines_of_a_push_are_read() {
        let output = "To ../origin.git\n*\trefs/heads/main:refs/heads/main\t[new branch]\n\
                      branch 'main' set up to track 'origin/main'.\nDone\n";
        assert_eq!(
            push_report(output),
            [("refs/heads/main".to_owned(), Pushed::Created)]
        );
        assert_eq!(
            push_line(" \trefs/heads/main:refs/heads/main\t32e0a78..8a68093"),
            Some((
                "refs/heads/main".to_owned(),
                Pushed::FastForward {
                    old: "32e0a78".into(),
                    new: "8a68093".into()
                }
            ))
        );
        assert_eq!(
            push_line("=\trefs/heads/main:refs/heads/main\t[up to date]"),
            Some(("refs/heads/main".to_owned(), Pushed::UpToDate))
        );
        assert_eq!(
            push_line("!\trefs/heads/main:refs/heads/main\t[rejected] (fetch first)"),
            Some((
                "refs/heads/main".to_owned(),
                Pushed::Refused {
                    reason: "[rejected] (fetch first)".into()
                }
            ))
        );
        assert_eq!(
            push_line("+\tHEAD:refs/heads/x\tabc1234...def5678 (forced update)"),
            Some(("refs/heads/x".to_owned(), Pushed::Forced))
        );
        for other in [
            "To ../origin.git",
            "Done",
            "?\trefs/heads/a:refs/heads/a\tx",
            " \trefs/heads/a:refs/heads/a\tnot..a-range",
            " \trefs/heads/a:refs/heads/a b\t1234567..89abcde",
            " \tmain:main\t1234567..89abcde",
        ] {
            assert_eq!(push_line(other), None, "{other}");
        }
    }

    /// GIT-5: the lines of `fetch --porcelain`: changed, new, pruned, the same.
    #[test]
    fn git5_the_lines_of_a_fetch_are_read() {
        let zero = "0".repeat(40);
        let (a, b) = (
            "8a680938de01bb1b23e9190fba44d48ec868d6c6",
            "8a135dc7ddc434c295f162987e008bc934ef6eec",
        );
        let output = format!(
            "  {a} {b} refs/remotes/origin/main\n* {zero} {b} refs/remotes/origin/side\n\
             - {b} {zero} refs/remotes/origin/old\n= {b} {b} refs/remotes/origin/same\n\
             remote: Total 3 (delta 0)\n"
        );
        assert_eq!(fetch_changes(&output), 3);
        assert_eq!(
            fetch_line(&format!("  {a} {b} refs/remotes/origin/main")),
            Some(("refs/remotes/origin/main".to_owned(), Fetched::FastForward))
        );
        assert_eq!(
            fetch_line(&format!("t {a} {b} refs/tags/v1")),
            Some(("refs/tags/v1".to_owned(), Fetched::Tag))
        );
        assert_eq!(fetch_changes("From ../origin\n"), 0);
        assert_eq!(fetch_line(&format!("  {a} {b} main")), None);
        assert_eq!(fetch_line(&format!("x {a} {b} refs/heads/a")), None);
    }
}
