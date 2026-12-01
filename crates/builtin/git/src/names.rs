//! The names of files: the one git keeps and the one on the disk, in the tree of the project and in its tabs
//! (GIT-1; review A, findings 15 and 18; docs/decisions/0062). This is the one place that puts them together,
//! both ways.
//!
//! On macOS one file has several names: its name in NFC and in NFD, and the name in any case of its letters. Git
//! keeps the name it was given — in NFC with `core.precomposeUnicode`, the first spelling with `core.ignoreCase`
//! — and the disk keeps its own: a name made by Finder is often in NFD, `mv Main.ts main.ts` changes only the
//! disk. So:
//!
//! - what the plugin tells the core and the window Commit (the statuses, the files of the changes) gets the
//!   names of the disk, read with the service `project` (AR-3) — the tree and the tabs find them;
//! - what the core asks about a file of the disk (the base, the annotations, the difference) is looked for in
//!   the index under its name there.
//!
//! Two names are of one file when they are equal after [`Names::fold`]: in NFC with `core.precomposeUnicode`, in
//! lower case with `core.ignoreCase`; without either, only when they are equal.

use std::collections::HashMap;

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::project::{DirectoryEntry, Project};

/// How many directories one renaming of the names of a status reads at most: the statuses of thousands of
/// directories keep the names of git beyond it.
const MOST_DIRECTORIES: usize = 256;

/// How the file system of the repository tells names apart, as git was told by its configuration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// `core.precomposeUnicode`: a name in NFD on the disk is the name in NFC.
    pub precompose: bool,
    /// `core.ignoreCase`: the disk does not tell the cases of letters apart.
    pub ignore_case: bool,
}

impl Names {
    /// As the configuration of the repository says.
    pub(crate) fn of(repository: &gix::Repository) -> Self {
        let config = repository.config_snapshot();
        Self {
            precompose: config.boolean("core.precomposeUnicode").unwrap_or(false),
            ignore_case: config.boolean("core.ignoreCase").unwrap_or(false),
        }
    }

    /// Whether every name is the one file it says.
    fn is_exact(self) -> bool {
        !self.precompose && !self.ignore_case
    }

    /// The form in which two names of one file are equal.
    pub fn fold(self, name: &str) -> String {
        let name = match self.precompose {
            true => gix::utils::str::precompose(name.into()).into_owned(),
            false => name.to_owned(),
        };
        match self.ignore_case {
            true => name.to_lowercase(),
            false => name,
        }
    }
}

/// The name in the index of the file named `path` (of the repository, as on the disk): itself when the index
/// has it, else the entry of the index that is the same file; `path` when there is none, as for a new file.
pub(crate) fn in_index(repository: &gix::Repository, path: &str) -> String {
    let names = Names::of(repository);
    if names.is_exact() {
        return path.to_owned();
    }
    let Ok(index) = repository.index_or_empty() else {
        return path.to_owned();
    };
    if index.entry_by_path(path.as_bytes().as_bstr()).is_some() {
        return path.to_owned();
    }
    let wanted = names.fold(path);
    let found = index.entries().iter().find_map(|entry| {
        let name = entry.path(&index).to_str().ok()?;
        (names.fold(name) == wanted).then(|| name.to_owned())
    });
    found.unwrap_or_else(|| path.to_owned())
}

/// The names of the disk of paths of the project (`/` between the names, a directory may end with `/`), by
/// reading the directories on the way with the service `project`. A name the disk does not have, and every name
/// after [`MOST_DIRECTORIES`] directories, stays as it is.
pub(crate) struct OnDisk<'a> {
    project: &'a dyn Project,
    names: Names,
    /// The names of a directory by their folded form; `None` when it cannot be read.
    read: HashMap<String, Option<HashMap<String, String>>>,
}

impl<'a> OnDisk<'a> {
    pub(crate) fn new(project: &'a dyn Project, names: Names) -> Self {
        Self {
            project,
            names,
            read: HashMap::new(),
        }
    }

    /// The name of `path` on the disk.
    pub(crate) async fn name(&mut self, path: &str) -> String {
        if self.names.is_exact() || path.is_empty() {
            return path.to_owned();
        }
        let (bare, slash) = match path.strip_suffix('/') {
            Some(bare) => (bare, "/"),
            None => (path, ""),
        };
        let mut directory = String::new();
        for part in bare.split('/') {
            let found = self.in_directory(&directory, part).await;
            let part = found.unwrap_or_else(|| part.to_owned());
            if !directory.is_empty() {
                directory.push('/');
            }
            directory.push_str(&part);
        }
        directory.push_str(slash);
        directory
    }

    async fn in_directory(&mut self, directory: &str, name: &str) -> Option<String> {
        if !self.read.contains_key(directory) {
            let names = match self.read.len() < MOST_DIRECTORIES {
                true => self
                    .project
                    .read_directory(directory.to_owned())
                    .await
                    .ok()
                    .map(|entries| self.by_fold(entries)),
                false => None,
            };
            self.read.insert(directory.to_owned(), names);
        }
        let names = self.read.get(directory)?.as_ref()?;
        names.get(&self.names.fold(name)).cloned()
    }

    fn by_fold(&self, entries: Vec<DirectoryEntry>) -> HashMap<String, String> {
        let mut names = HashMap::new();
        for entry in entries {
            // Two names of one fold on a disk that tells them apart: neither is renamed.
            let fold = self.names.fold(&entry.name);
            names
                .entry(fold)
                .and_modify(|seen: &mut String| seen.clear())
                .or_insert(entry.name);
        }
        names.retain(|_, name| !name.is_empty());
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-1 (findings 15 and 18): the names of one file are equal after the fold, by the configuration.
    #[test]
    fn git1_the_names_of_one_file_fold_alike() {
        let mac = Names {
            precompose: true,
            ignore_case: true,
        };
        assert_eq!(mac.fold("cafe\u{301}.txt"), mac.fold("caf\u{e9}.txt"));
        assert_eq!(mac.fold("Main.ts"), mac.fold("main.ts"));
        assert_eq!(mac.fold("отчёт.md"), mac.fold("отче\u{308}т.md"));
        let linux = Names::default();
        assert_ne!(linux.fold("Main.ts"), linux.fold("main.ts"));
        assert_ne!(linux.fold("cafe\u{301}.txt"), linux.fold("caf\u{e9}.txt"));
    }
}
