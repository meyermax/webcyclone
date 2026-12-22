//! The branch of a project, as the list of projects shows it (UI-9, docs/decisions/0046, 0048): read from the
//! file `HEAD` of the repository of its root, without running `git`. Only the root is looked at: a project
//! whose root has no `.git` has no branch in the list. This reads the disk: it runs in the background, with a
//! limit of time (`list`), never in the thread that draws (AR-4).

use std::{
    fs::File,
    io::Read as _,
    path::{Path, PathBuf},
};

/// What `HEAD` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Branch {
    /// `ref: refs/heads/<name>`: the name, with its `/` if it has some.
    Named(String),
    /// A commit and no branch: the first seven characters of its hash.
    Detached(String),
}

impl Branch {
    /// What the row shows.
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Named(name) | Self::Detached(name) => name,
        }
    }
}

/// The most a file of the repository is read: `HEAD` and `.git` are a line each.
const LARGEST: u64 = 4096;

/// The branch of the repository whose working tree is `root`. `.git` is the directory of the repository, or a
/// file that names it (`gitdir: <path>`) — a working tree of `git worktree`, a submodule. Nothing when there
/// is no `.git`, when a file cannot be read, or when `HEAD` says something else.
pub(crate) fn read(root: &Path) -> Option<Branch> {
    let dot_git = root.join(".git");
    let found = std::fs::metadata(&dot_git).ok()?;
    let repository = if found.is_dir() {
        dot_git
    } else if found.is_file() {
        gitdir(root, &read_small(&dot_git)?)?
    } else {
        return None;
    };
    parse_head(&read_small(&repository.join("HEAD"))?)
}

/// The directory a file `.git` names, relative to the directory the file is in.
fn gitdir(root: &Path, text: &str) -> Option<PathBuf> {
    let line = text.lines().next()?;
    let path = line.strip_prefix("gitdir:")?.trim();
    if path.is_empty() {
        return None;
    }
    Some(root.join(path))
}

/// The branch `HEAD` names.
fn parse_head(text: &str) -> Option<Branch> {
    let head = text.lines().next()?.trim();
    if let Some(reference) = head.strip_prefix("ref:") {
        let reference = reference.trim();
        let name = reference.strip_prefix("refs/heads/").unwrap_or(reference);
        return (!name.is_empty()).then(|| Branch::Named(name.to_owned()));
    }
    let is_hash = head.len() >= 7 && head.chars().all(|character| character.is_ascii_hexdigit());
    is_hash.then(|| Branch::Detached(head[..7].to_owned()))
}

fn read_small(path: &Path) -> Option<String> {
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(LARGEST)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn repository(head: &str) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".git/refs/heads")).unwrap();
        fs::write(root.path().join(".git/HEAD"), head).unwrap();
        root
    }

    /// UI-9: a branch, also one with `/` in its name.
    #[test]
    fn rs3_ui9_the_branch_of_a_repository() {
        let root = repository("ref: refs/heads/main\n");
        assert_eq!(read(root.path()), Some(Branch::Named("main".into())));
        let root = repository("ref: refs/heads/feature/project-switcher\n");
        assert_eq!(
            read(root.path()).as_ref().map(Branch::text),
            Some("feature/project-switcher")
        );
    }

    /// UI-9: a detached head is the first seven characters of its hash.
    #[test]
    fn rs3_ui9_a_detached_head_is_a_short_hash() {
        let root = repository("8ac4ff7d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b\n");
        assert_eq!(read(root.path()), Some(Branch::Detached("8ac4ff7".into())));
    }

    /// UI-9: a working tree of `git worktree` and a submodule have a file `.git` that names the repository,
    /// by an absolute or a relative path.
    #[test]
    fn rs3_ui9_a_file_dot_git_names_the_repository() {
        let main = repository("ref: refs/heads/main\n");
        let linked = main.path().join(".git/worktrees/other");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join("HEAD"), "ref: refs/heads/other-branch\n").unwrap();
        let tree = tempfile::tempdir().unwrap();
        fs::write(
            tree.path().join(".git"),
            format!("gitdir: {}\n", linked.display()),
        )
        .unwrap();
        assert_eq!(
            read(tree.path()),
            Some(Branch::Named("other-branch".into()))
        );

        let module = main.path().join("module");
        fs::create_dir_all(main.path().join(".git/modules/module")).unwrap();
        fs::write(
            main.path().join(".git/modules/module/HEAD"),
            "0123456789abcdef0123456789abcdef01234567",
        )
        .unwrap();
        fs::create_dir_all(&module).unwrap();
        fs::write(module.join(".git"), "gitdir: ../.git/modules/module\n").unwrap();
        assert_eq!(read(&module), Some(Branch::Detached("0123456".into())));
    }

    /// UI-9: no `.git`, a `.git` that names nothing, a `HEAD` that says something else: no branch.
    #[test]
    fn rs3_ui9_without_a_repository_there_is_no_branch() {
        let plain = tempfile::tempdir().unwrap();
        assert_eq!(read(plain.path()), None);
        fs::write(plain.path().join(".git"), "gitdir: /there/is/no/such\n").unwrap();
        assert_eq!(read(plain.path()), None);
        fs::write(plain.path().join(".git"), "something else\n").unwrap();
        assert_eq!(read(plain.path()), None);
        assert_eq!(read(repository("").path()), None);
        assert_eq!(read(repository("not a head\n").path()), None);
        assert_eq!(read(repository("abc12\n").path()), None);
        assert_eq!(read(Path::new("/there/is/no/such/directory")), None);
    }

    /// UI-9: a `HEAD` the system does not let the application read.
    #[cfg(unix)]
    #[test]
    fn rs3_ui9_a_head_that_cannot_be_read_has_no_branch() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = repository("ref: refs/heads/main\n");
        let head = root.path().join(".git/HEAD");
        fs::set_permissions(&head, fs::Permissions::from_mode(0o000)).unwrap();
        let read_anyway = File::open(&head).is_ok();
        let found = read(root.path());
        fs::set_permissions(&head, fs::Permissions::from_mode(0o644)).unwrap();
        if !read_anyway {
            assert_eq!(found, None);
        }
    }
}
