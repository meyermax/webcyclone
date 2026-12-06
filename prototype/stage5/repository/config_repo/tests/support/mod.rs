//! What the tests share: a directory of the settings and a data directory in a temporary place, the `git` of
//! the machine run as the probe runs it, the methods of an agent as the control API would call them.

#![allow(dead_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use webcyclone_stage5_config_repo::{
    Actor, Applied, Change, Git, Kind, Layout, Refusal, Repository, Written,
    repository::{remove_file, write_file},
};

/// The `git` of this machine, found as the product would find it.
pub fn git() -> Git {
    Git::find(None, std::env::var_os("PATH").as_deref()).expect("a git on this machine")
}

pub fn agent() -> Actor {
    Actor::Agent("test-agent".into())
}

/// The folder of an example of the SDK.
pub fn example(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../plugins/examples")
        .join(id)
}

pub struct World {
    pub root: tempfile::TempDir,
    pub settings: PathBuf,
    pub data: PathBuf,
    pub repo: Repository,
}

impl World {
    /// The repository in the data directory (what the probe recommends).
    pub fn new() -> Self {
        Self::with(Layout::separate, git())
    }

    /// `.git` in the directory of the settings (what the plan said).
    pub fn inside() -> Self {
        Self::with(|settings, _| Layout::inside(settings), git())
    }

    pub fn with(layout: impl FnOnce(&Path, &Path) -> Layout, git: Git) -> Self {
        let root = tempfile::Builder::new()
            .prefix("config-repo-")
            .tempdir()
            .expect("a temporary directory");
        // The real path: macOS names /var as /private/var, and the comparisons of paths need one name.
        let base = fs::canonicalize(root.path()).expect("the real path");
        let settings = base.join("settings");
        let data = base.join("data");
        fs::create_dir_all(&settings).unwrap();
        fs::create_dir_all(&data).unwrap();
        let repo = Repository::new(git, layout(&settings, &data));
        Self {
            root,
            settings,
            data,
            repo,
        }
    }

    /// Another repository over the same directories: another process of WebCyclone.
    pub fn another(&self, git: Git) -> Repository {
        Repository::new(git, self.repo.layout().clone())
    }

    pub fn base(&self) -> PathBuf {
        self.settings.parent().unwrap().to_path_buf()
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.settings.join(path)
    }

    /// A person (or the agent with its own tools) writes a file.
    pub fn write(&self, path: &str, text: &str) {
        let file = self.path(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    pub fn exists(&self, path: &str) -> bool {
        self.path(path).exists()
    }

    /// The method `settings.set`: one line `key = value` of `settings.toml`, the others as they are.
    pub fn set(&self, key: &str, value: &str) -> Result<Applied, Refusal> {
        self.set_in("settings.toml", key, value, "settings.set")
    }

    /// The method `keymap.set`.
    pub fn bind(&self, key: &str, command: &str) -> Result<Applied, Refusal> {
        self.set_in("keymap.toml", key, command, "keymap.set")
    }

    fn set_in(&self, file: &str, key: &str, value: &str, method: &str) -> Result<Applied, Refusal> {
        let subject = format!("{method}: {key} = {value}");
        self.repo
            .change(&agent(), method, &subject, &[file], |root| {
                let old = fs::read_to_string(root.join(file)).unwrap_or_default();
                let mut lines: Vec<String> = old.lines().map(str::to_owned).collect();
                let line = format!("{key} = {value}");
                match lines
                    .iter_mut()
                    .find(|line| line.split('=').next().map(str::trim) == Some(key))
                {
                    Some(existing) => *existing = line,
                    None => lines.push(line),
                }
                let text = lines.join("\n") + "\n";
                Ok(vec![write_file(root, file, text.as_bytes())?])
            })
    }

    /// The method `plugins.create`: the files of an example under another id.
    pub fn create_plugin(&self, id: &str, from: &str) -> Result<Applied, Refusal> {
        let folder = format!("plugins/{id}");
        let files = files_of(&example(from));
        self.repo.change(
            &agent(),
            "plugins.create",
            &format!("plugins.create: {id}"),
            &[&folder],
            |root| {
                let mut written = Vec::new();
                for (relative, bytes) in &files {
                    let bytes = if relative == "plugin.toml" {
                        String::from_utf8_lossy(bytes)
                            .replace(&format!("\"{from}"), &format!("\"{id}"))
                            .into_bytes()
                    } else {
                        bytes.clone()
                    };
                    written.push(write_file(root, &format!("{folder}/{relative}"), &bytes)?);
                }
                Ok(written)
            },
        )
    }

    /// The method `plugins.freeze` as the host does it: `frozen/` with the snapshot.
    pub fn freeze(&self, id: &str) -> Result<Applied, Refusal> {
        let folder = format!("plugins/{id}");
        let files: Vec<(String, Vec<u8>)> = files_of(&self.path(&folder))
            .into_iter()
            .filter(|(path, _)| {
                path == "plugin.toml" || path.starts_with("src/") || path.starts_with("strings/")
            })
            .collect();
        self.repo.change(
            &agent(),
            "plugins.freeze",
            &format!("plugins.freeze: {id}"),
            &[&folder],
            |root| {
                let mut written = Vec::new();
                for (relative, bytes) in &files {
                    written.push(write_file(
                        root,
                        &format!("{folder}/frozen/{relative}"),
                        bytes,
                    )?);
                }
                let toml = format!("format = 1\nid = \"{id}\"\nfingerprint = \"x\"\n");
                written.push(write_file(
                    root,
                    &format!("{folder}/frozen/frozen.toml"),
                    toml.as_bytes(),
                )?);
                Ok(written)
            },
        )
    }

    /// A method that removes a file.
    pub fn remove(&self, path: &str) -> Result<Applied, Refusal> {
        self.repo.change(
            &agent(),
            "files.remove",
            &format!("remove {path}"),
            &[path],
            |root| Ok(vec![remove_file(root, path)?]),
        )
    }

    pub fn changes(&self) -> Vec<Change> {
        self.repo.changes(1000).expect("the list of changes")
    }

    /// The kinds of the commits, newest first.
    pub fn kinds(&self) -> Vec<Kind> {
        self.changes()
            .iter()
            .map(|change| change.marks.as_ref().expect("marks").kind)
            .collect()
    }

    /// Runs the `git` of the machine on the repository, for what the tests look at.
    pub fn git(&self, arguments: &[&str]) -> String {
        let layout = self.repo.layout();
        let output = Command::new("git")
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin")
            .env("HOME", self.base())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .arg(format!("--git-dir={}", layout.git_dir.display()))
            .arg(format!("--work-tree={}", layout.work_tree.display()))
            .args(arguments)
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// The text of a file in a commit.
    pub fn show(&self, revision: &str, path: &str) -> String {
        self.git(&["show", &format!("{revision}:{path}")])
    }

    /// The paths a commit changed.
    pub fn paths_of(&self, revision: &str) -> Vec<String> {
        self.git(&[
            "diff-tree",
            "--no-commit-id",
            "--name-only",
            "-r",
            "--root",
            revision,
        ])
        .lines()
        .map(str::to_owned)
        .collect()
    }

    /// `git status --porcelain` of the configuration: empty when the disk is the last commit.
    pub fn dirty(&self) -> String {
        self.git(&[
            "status",
            "--porcelain",
            "-uall",
            "--",
            "settings.toml",
            "keymap.toml",
            "plugins",
        ])
    }
}

/// The files of a folder, relative, `/` between parts, without hidden names; sorted.
pub fn files_of(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    collect(folder, "", &mut files);
    files.sort();
    files
}

fn collect(folder: &Path, prefix: &str, into: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let relative = format!("{prefix}{name}");
        if entry.file_type().unwrap().is_dir() {
            collect(&entry.path(), &format!("{relative}/"), into);
        } else {
            into.push((relative, fs::read(entry.path()).unwrap()));
        }
    }
}

/// Copies a folder of an example into the directory of the settings, as a person would.
pub fn copy_example(world: &World, id: &str) {
    for (relative, bytes) in files_of(&example(id)) {
        let target = world.path(&format!("plugins/{id}/{relative}"));
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
    }
}

pub fn written(path: &str, text: &str) -> Written {
    Written {
        path: path.to_owned(),
        bytes: Some(text.as_bytes().to_vec()),
    }
}
