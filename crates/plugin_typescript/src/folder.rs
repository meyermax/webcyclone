//! The TypeScript files of the folder of a plugin, read with the limits of a conversion. Reading the disk
//! is the work of the lifecycle of plugins (step 4); this is the way for a caller that has only a folder.
//!
//! A path is checked by where it really is: a symbolic link that leads outside of the folder is the
//! error `plugin.outside` and is not read, a link inside is followed once. The folders `frozen` (the frozen
//! plugin, docs/decisions/0069) and those whose name starts with `.` are not read.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use webcyclone_plugin_api::positions::Lines;

use crate::{
    problem::{Code, Place, Problem},
    sandbox::Limits,
};

/// How many entries of folders the reading looks at, `.ts` or not: a folder of a plugin is no archive.
pub const MAX_ENTRIES: usize = 10_000;

/// The `.ts` files of the folder, by their paths from it with `/`, and their texts; or every problem
/// found. Blocking: call it in the background (AR-4), as [`crate::Converter::convert_folder`] does.
pub fn read_folder(root: &Path, limits: &Limits) -> Result<BTreeMap<String, String>, Vec<Problem>> {
    let real_root = fs::canonicalize(root).map_err(|error| {
        vec![Problem::new(
            Code::UnreadableFile,
            None,
            format!(
                "the folder of the plugin {} cannot be read: {error}",
                root.display()
            ),
            "a folder that exists and can be read",
            "check the folder of the plugin and its permissions",
        )]
    })?;
    let mut reader = Reader {
        real_root: real_root.clone(),
        limits,
        files: BTreeMap::new(),
        problems: Vec::new(),
        entries: 0,
        total: 0,
        visited: BTreeSet::from([real_root.clone()]),
    };
    let mut folders = vec![(real_root, String::new())];
    while let Some((folder, prefix)) = folders.pop() {
        if !reader.folder(&folder, &prefix, &mut folders) {
            break;
        }
    }
    if reader.problems.is_empty() {
        Ok(reader.files)
    } else {
        Err(reader.problems)
    }
}

struct Reader<'a> {
    real_root: PathBuf,
    limits: &'a Limits,
    files: BTreeMap<String, String>,
    problems: Vec<Problem>,
    entries: usize,
    total: usize,
    visited: BTreeSet<PathBuf>,
}

impl Reader<'_> {
    /// Reads one folder; `false` when a limit of the whole plugin stops the reading.
    fn folder(
        &mut self,
        folder: &Path,
        prefix: &str,
        folders: &mut Vec<(PathBuf, String)>,
    ) -> bool {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                self.unreadable(prefix.trim_end_matches('/'), &error.to_string());
                return true;
            }
        };
        let mut names = Vec::new();
        for entry in entries {
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                self.problems.push(Problem::new(
                    Code::TooBig,
                    None,
                    format!(
                        "the folder of the plugin has more than {MAX_ENTRIES} files and folders"
                    ),
                    format!("at most {} TypeScript files", self.limits.files),
                    "keep only the plugin in its folder",
                ));
                return false;
            }
            match entry {
                // A name that is not UTF-8 is no module: an import is a string.
                Ok(entry) => {
                    if let Ok(name) = entry.file_name().into_string() {
                        names.push(name);
                    }
                }
                Err(error) => self.unreadable(prefix.trim_end_matches('/'), &error.to_string()),
            }
        }
        names.sort();
        for name in names {
            if name.starts_with('.') || (prefix.is_empty() && name == "frozen") {
                continue;
            }
            let relative = format!("{prefix}{name}");
            let path = folder.join(&name);
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            let real = if metadata.file_type().is_symlink() {
                match fs::canonicalize(&path) {
                    Ok(real) => real,
                    Err(_) => {
                        if name.ends_with(".ts") {
                            self.problems.push(Problem::new(
                                Code::MissingFile,
                                Some(Place::file(relative)),
                                "the symbolic link leads to no file",
                                "a file of the plugin that exists",
                                "remove the link or the file it should lead to",
                            ));
                        }
                        continue;
                    }
                }
            } else {
                path.clone()
            };
            let Ok(metadata) = fs::metadata(&real) else {
                continue;
            };
            if !metadata.is_dir() && !name.ends_with(".ts") {
                continue;
            }
            if !real.starts_with(&self.real_root) {
                self.problems.push(Problem::new(
                    Code::Outside,
                    Some(Place::file(relative)),
                    format!(
                        "the symbolic link leads outside of the folder of the plugin, to {}",
                        real.display()
                    ),
                    "a file inside the folder of the plugin",
                    "copy the file into the folder of the plugin instead of linking to it",
                ));
                continue;
            }
            if metadata.is_dir() {
                // A link to a folder that was read already would read it again, or forever.
                if self.visited.insert(real.clone()) {
                    folders.push((real, format!("{relative}/")));
                }
                continue;
            }
            if !metadata.is_file() {
                continue;
            }
            if self.files.len() >= self.limits.files {
                self.problems.push(Problem::new(
                    Code::TooBig,
                    None,
                    format!(
                        "the plugin has more than {} TypeScript files",
                        self.limits.files
                    ),
                    format!("at most {} TypeScript files", self.limits.files),
                    "remove the files the plugin does not use",
                ));
                return false;
            }
            if !self.file(&real, relative, metadata.len()) {
                return false;
            }
        }
        true
    }

    /// Reads one file; `false` when the size of the whole plugin stops the reading.
    fn file(&mut self, real: &Path, relative: String, length: u64) -> bool {
        let limit = self.limits.file_bytes;
        let too_big = |relative: String, length: String| {
            Problem::new(
                Code::TooBig,
                Some(Place::file(relative)),
                format!("the file has {length} bytes, more than the limit of {limit}"),
                format!("a file of at most {limit} bytes"),
                "split the file into several modules",
            )
        };
        if length > limit as u64 {
            self.problems.push(too_big(relative, length.to_string()));
            return true;
        }
        let mut bytes = Vec::new();
        // The file may grow between the size and the reading: never more than the limit and one byte.
        let read = fs::File::open(real)
            .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes));
        if let Err(error) = read {
            self.unreadable(&relative, &error.to_string());
            return true;
        }
        if bytes.len() > limit {
            self.problems
                .push(too_big(relative, format!("more than {limit}")));
            return true;
        }
        self.total += bytes.len();
        if self.total > self.limits.plugin_bytes {
            self.problems.push(Problem::new(
                Code::TooBig,
                None,
                format!(
                    "the TypeScript files of the plugin have more than {} bytes",
                    self.limits.plugin_bytes
                ),
                format!("at most {} bytes of TypeScript", self.limits.plugin_bytes),
                "remove the files the plugin does not use",
            ));
            return false;
        }
        match String::from_utf8(bytes) {
            Ok(text) => {
                self.files.insert(relative, text);
            }
            Err(error) => {
                let at = error.utf8_error().valid_up_to();
                let valid = String::from_utf8_lossy(&error.as_bytes()[..at]).into_owned();
                let range = Lines::new(&valid).range(&valid, at..at);
                self.problems.push(Problem::new(
                    Code::NotText,
                    Some(Place::at(relative, range)),
                    "the file is not UTF-8 text",
                    "TypeScript in UTF-8",
                    "save the file in UTF-8",
                ));
            }
        }
        true
    }

    fn unreadable(&mut self, relative: &str, error: &str) {
        self.problems.push(Problem::new(
            Code::UnreadableFile,
            (!relative.is_empty()).then(|| Place::file(relative)),
            format!("cannot read it: {error}"),
            "a file that can be read",
            "check the permissions of the file",
        ));
    }
}
