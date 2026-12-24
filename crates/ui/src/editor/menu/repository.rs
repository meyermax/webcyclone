//! What the files of a repository say of it (E9, docs/decisions/0177): where it begins, the commit it is at and its
//! remote. The files are read and git is not run: the menu is in an untrusted project too, where the settings of the
//! repository could name a program for git to start (SEC-2). Reads the disk: not for the thread that draws (AR-4).

use std::{
    fs::File,
    io::Read as _,
    path::{Path, PathBuf},
};

use super::references::repository_of;

/// A bigger file is not read: `packed-refs` of the largest repositories has some megabytes.
const LARGEST: u64 = 32 << 20;

/// The repository a file is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub root: PathBuf,
    /// The commit of `HEAD`; `None` before the first one.
    pub revision: Option<String>,
    /// The address of `origin`, or of the first remote without it.
    pub remote: Option<String>,
}

pub fn of(file: &Path) -> Option<Repository> {
    let root = repository_of(file)?.to_owned();
    let own = directory(&root)?;
    // A work tree of its own has the refs and the settings in the directory of the repository.
    let common = match read(&own.join("commondir")) {
        Some(common) => own.join(common.trim()),
        None => own.clone(),
    };
    Some(Repository {
        revision: revision(&own, &common),
        remote: read(&common.join("config")).and_then(|config| remote(&config)),
        root,
    })
}

/// The directory of git: `.git`, or the one that the file `.git` names.
fn directory(root: &Path) -> Option<PathBuf> {
    let git = root.join(".git");
    if git.is_dir() {
        return Some(git);
    }
    let named = read(&git)?;
    Some(root.join(named.strip_prefix("gitdir:")?.trim()))
}

fn revision(own: &Path, common: &Path) -> Option<String> {
    let head = read(&own.join("HEAD"))?;
    let Some(name) = head.trim().strip_prefix("ref:") else {
        return commit(&head);
    };
    let name = name.trim();
    if !name.starts_with("refs/") || name.split('/').any(|part| part == "..") {
        return None;
    }
    let loose = read(&common.join(name)).and_then(|text| commit(&text));
    loose.or_else(|| {
        let packed = read(&common.join("packed-refs"))?;
        let mut lines = packed.lines().filter_map(|line| line.split_once(' '));
        let (revision, _) = lines.find(|(_, packed)| *packed == name)?;
        commit(revision)
    })
}

/// The name of a commit and nothing else.
fn commit(text: &str) -> Option<String> {
    let text = text.trim();
    let is_a_name = matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit());
    is_a_name.then(|| text.to_owned())
}

/// The address of `origin` in the settings of a repository, or the one of the first remote.
fn remote(config: &str) -> Option<String> {
    let mut section: Option<&str> = None;
    let mut first = None;
    for line in config.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let name = header.strip_prefix("remote \"");
            section = name.and_then(|name| name.split_once('"').map(|(name, _)| name));
            continue;
        }
        let (Some(name), Some((key, value))) = (section, line.split_once('=')) else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("url") {
            continue;
        }
        let url = value.trim().trim_matches('"').to_owned();
        if name == "origin" {
            return Some(url);
        }
        first = first.or(Some(url));
    }
    first
}

fn read(file: &Path) -> Option<String> {
    let mut text = String::new();
    let file = File::open(file).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > LARGEST {
        return None;
    }
    file.take(LARGEST).read_to_string(&mut text).ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const ONE: &str = "1111111111111111111111111111111111111111";
    const TWO: &str = "2222222222222222222222222222222222222222";

    fn write(file: PathBuf, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    #[test]
    fn e9_a_repository_says_its_commit_and_its_remote() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let git = root.join(".git");
        write(git.join("HEAD"), "ref: refs/heads/feature/x\n");
        write(
            git.join("config"),
            "[core]\n\tbare = false\n[remote \"fork\"]\n\turl = git@github.com:me/p.git\n[remote \"origin\"]\n\t\
             fetch = +refs/heads/*:refs/remotes/origin/*\n\turl = git@github.com:owner/p.git\n[branch \"main\"]\n\t\
             url = no\n",
        );
        let file = root.join("src/a.ts");
        let found = || of(&file).unwrap();
        assert_eq!(found().revision, None, "before the first commit");
        assert_eq!(found().root, root);
        assert_eq!(
            found().remote.as_deref(),
            Some("git@github.com:owner/p.git")
        );
        let packed = format!(
            "# pack-refs with: peeled\n{TWO} refs/heads/main\n{ONE} refs/heads/feature/x\n"
        );
        write(git.join("packed-refs"), &packed);
        assert_eq!(found().revision.as_deref(), Some(ONE));
        // A ref of its own is newer than the packed one.
        write(git.join("refs/heads/feature/x"), &format!("{TWO}\n"));
        assert_eq!(found().revision.as_deref(), Some(TWO));
        write(git.join("HEAD"), &format!("{ONE}\n"));
        assert_eq!(
            found().revision.as_deref(),
            Some(ONE),
            "a commit is checked out"
        );
        write(
            git.join("config"),
            "[remote \"fork\"]\nurl = \"git@github.com:me/p.git\"\n",
        );
        assert_eq!(found().remote.as_deref(), Some("git@github.com:me/p.git"));
    }

    /// A work tree of its own has a `HEAD` of its own, and the refs and the remotes of the repository.
    #[test]
    fn e9_a_work_tree_is_a_part_of_its_repository() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let git = root.join("main/.git");
        write(git.join("HEAD"), "ref: refs/heads/main\n");
        write(git.join("refs/heads/main"), ONE);
        write(git.join("refs/heads/side"), TWO);
        write(
            git.join("config"),
            "[remote \"origin\"]\n\turl = https://github.com/o/p\n",
        );
        write(git.join("worktrees/side/HEAD"), "ref: refs/heads/side\n");
        write(git.join("worktrees/side/commondir"), "../..\n");
        let side = root.join("side");
        let named = format!("gitdir: {}\n", git.join("worktrees/side").display());
        write(side.join(".git"), &named);
        let found = of(&side.join("a.ts")).unwrap();
        let expected = Repository {
            root: side,
            revision: Some(TWO.into()),
            remote: Some("https://github.com/o/p".into()),
        };
        assert_eq!(found, expected);
    }

    /// What a repository names is a commit or nothing: a ref does not lead to another file of the disk.
    #[test]
    fn e9_sec2_a_ref_does_not_lead_out_of_the_repository() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        write(root.join("secret"), ONE);
        write(root.join(".git/refs/heads/main"), "not a commit");
        for head in [
            "ref: ../secret",
            "ref: refs/../../secret",
            "ref: refs/heads/main",
            "x",
        ] {
            write(root.join(".git/HEAD"), head);
            assert_eq!(of(&root.join("a.ts")).unwrap().revision, None, "{head}");
        }
        assert_eq!(of(Path::new("/nowhere/at/all/a.ts")), None);
    }
}
