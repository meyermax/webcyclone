//! The files of several selected commits as one list (G10, docs/decisions/0197), without the screen: a file that many of
//! them changed is there once, with what became of it from before the first of these changes to after the last one.

use std::collections::BTreeMap;

use super::{ChangeKind, ChangedFile, Details, ObjectId};
use crate::diff::DiffKey;

/// A file that the selected commits changed: what became of it between the first parent of `oldest` and `newest`. Of one
/// commit both are this commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combined {
    pub file: ChangedFile,
    pub oldest: ObjectId,
    pub newest: ObjectId,
    /// The parent of a merge that the file is compared with (G43); `None`: the first one of `oldest`.
    pub parent: Option<ObjectId>,
}

impl Combined {
    /// The file of one commit against a parent of it.
    pub fn of_one(commit: ObjectId, file: ChangedFile, parent: Option<ObjectId>) -> Self {
        Self {
            file,
            oldest: commit,
            newest: commit,
            parent,
        }
    }

    /// Its difference.
    pub fn key(&self) -> DiffKey {
        let (path, old_path) = (self.file.path.as_str(), self.file.old_path.clone());
        let newest = self.newest.to_string();
        match self.parent {
            Some(parent) => DiffKey::of_versions(&parent.to_string(), &newest, path, old_path),
            None => DiffKey::of_several(&self.oldest.to_string(), &newest, path, old_path),
        }
    }
}

/// The files of `commits`, which come the newest first, sorted by path. What one of them added and a later one deleted is
/// not there.
pub fn combined(commits: &[Details]) -> Vec<Combined> {
    let mut files: BTreeMap<String, Combined> = BTreeMap::new();
    for commit in commits.iter().rev() {
        // What was renamed leaves its old path before another file of the same commit comes there.
        let (renamed, others): (Vec<_>, Vec<_>) = commit
            .files
            .iter()
            .partition(|file| file.kind == ChangeKind::Renamed);
        let changes: Vec<_> = renamed
            .into_iter()
            .chain(others)
            .map(|file| {
                let source = match (file.kind, &file.old_path) {
                    (ChangeKind::Renamed, Some(old)) => old,
                    _ => &file.path,
                };
                (file, files.remove(source))
            })
            .collect();
        for (file, before) in changes {
            let now = match before {
                None => Some(Combined::of_one(commit.id, file.clone(), None)),
                Some(before) => changed_again(before.file, file).map(|file| Combined {
                    file,
                    oldest: before.oldest,
                    newest: commit.id,
                    parent: None,
                }),
            };
            if let Some(now) = now {
                files.insert(now.file.path.clone(), now);
            }
        }
    }
    files.into_values().collect()
}

/// Two changes of a file, one after the other, as one; `None` when nothing is left of them.
fn changed_again(was: ChangedFile, now: &ChangedFile) -> Option<ChangedFile> {
    use ChangeKind::{Added, Copied, Deleted, Modified, Renamed};
    let path = now.path.clone();
    let (kind, path, old_path) = match (was.kind, now.kind) {
        (Added | Copied, Deleted) => return None,
        (Added, _) => (Added, path, None),
        (Copied, _) => (Copied, path, was.old_path),
        (Deleted | Modified, Deleted) => (Deleted, path, None),
        // Gone, and there again.
        (Deleted, _) => (Modified, path, None),
        (Modified, Renamed) => (Renamed, path, Some(was.path)),
        (Modified, _) => (Modified, path, None),
        (Renamed, Deleted) => (Deleted, was.old_path.unwrap_or(was.path), None),
        (Renamed, _) if was.old_path.as_ref() == Some(&path) => (Modified, path, None),
        (Renamed, _) => (Renamed, path, was.old_path),
    };
    Some(ChangedFile {
        kind,
        path,
        old_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(number: u8) -> ObjectId {
        ObjectId::from_bytes_or_panic(&[number; 20])
    }

    /// `M a.ts`, `R old.ts > new.ts`.
    fn file(text: &str) -> ChangedFile {
        let (kind, path) = text.split_once(' ').unwrap();
        let (old_path, path) = match path.split_once(" > ") {
            Some((old, path)) => (Some(old.to_owned()), path),
            None => (None, path),
        };
        let kind = match kind {
            "A" => ChangeKind::Added,
            "M" => ChangeKind::Modified,
            "D" => ChangeKind::Deleted,
            "R" => ChangeKind::Renamed,
            _ => ChangeKind::Copied,
        };
        ChangedFile {
            kind,
            path: path.into(),
            old_path,
        }
    }

    /// The commits 1, 2, 3… with these files, as the log has them.
    fn commits(files: &[&[&str]]) -> Vec<Details> {
        let commits = (1..).zip(files).map(|(number, files)| Details {
            id: id(number),
            parents: Vec::new(),
            author: String::new(),
            email: String::new(),
            time: 0,
            committer: None,
            message: String::new(),
            hashes: Vec::new(),
            is_signed: false,
            against_parents: Vec::new(),
            files: files.iter().map(|text| file(text)).collect(),
        });
        let mut commits: Vec<Details> = commits.collect();
        commits.reverse();
        commits
    }

    /// The files as `1..3 M a.ts`, the commits by their numbers.
    fn shown(files: &[&[&str]]) -> Vec<String> {
        let number = |id: ObjectId| id.as_bytes()[0];
        let combined = combined(&commits(files)).into_iter();
        let shown = combined.map(
            |Combined {
                 file,
                 oldest,
                 newest,
                 ..
             }| {
                let kind = match file.kind {
                    ChangeKind::Added => "A",
                    ChangeKind::Modified => "M",
                    ChangeKind::Deleted => "D",
                    ChangeKind::Renamed => "R",
                    ChangeKind::Copied => "C",
                };
                let old = file.old_path.map(|old| format!("{old} > "));
                let (oldest, newest) = (number(oldest), number(newest));
                format!(
                    "{oldest}..{newest} {kind} {}{}",
                    old.unwrap_or_default(),
                    file.path
                )
            },
        );
        shown.collect()
    }

    /// G10, GT-73: a file is in the list once, from the first commit that changed it to the last one; the files of one
    /// commit are its own.
    #[test]
    fn g10_gt73_a_file_of_many_commits_is_there_once() {
        let files: [&[&str]; 3] = [&["M a.ts", "M b.ts"], &["M c.ts"], &["M a.ts", "A d.ts"]];
        let expected = ["1..3 M a.ts", "1..1 M b.ts", "2..2 M c.ts", "3..3 A d.ts"];
        assert_eq!(shown(&files), expected);
        let one: [&[&str]; 1] = [&["C a.ts > b.ts", "D c.ts", "R x.ts > y.ts"]];
        let expected = ["1..1 C a.ts > b.ts", "1..1 D c.ts", "1..1 R x.ts > y.ts"];
        assert_eq!(shown(&one), expected);
        assert!(shown(&[]).is_empty());
    }

    /// G10, GT-73: what two changes of a file are together.
    #[test]
    fn g10_gt73_two_changes_of_a_file_are_one() {
        let cases: [(&str, &str, &[&str]); 14] = [
            ("A a", "M a", &["1..2 A a"]),
            ("A a", "D a", &[]),
            ("A a", "R a > b", &["1..2 A b"]),
            ("M a", "D a", &["1..2 D a"]),
            ("M a", "R a > b", &["1..2 R a > b"]),
            ("D a", "A a", &["1..2 M a"]),
            ("R a > b", "M b", &["1..2 R a > b"]),
            ("R a > b", "R b > c", &["1..2 R a > c"]),
            ("R a > b", "R b > a", &["1..2 M a"]),
            ("R a > b", "D b", &["1..2 D a"]),
            ("C a > b", "M b", &["1..2 C a > b"]),
            ("C a > b", "D b", &[]),
            ("C a > b", "R b > c", &["1..2 C a > c"]),
            ("R a > b", "A a", &["2..2 A a", "1..1 R a > b"]),
        ];
        for (first, second, expected) in cases {
            assert_eq!(shown(&[&[first], &[second]]), expected, "{first}, {second}");
        }
        // A new file in the place of a renamed one, in the same commit.
        let swapped: [&[&str]; 2] = [&["M a"], &["A a", "R a > b"]];
        assert_eq!(shown(&swapped), ["2..2 A a", "1..2 R a > b"]);
    }
}
