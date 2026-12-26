//! The variables of the files `.env` for the code of a project (L24, LG-070, docs/decisions/0207): the files in the directory
//! of a file and in the ones above it, up to the root. They are read when a code opens, and again when one of them
//! changes. The values are never shown: they may be secrets.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_core::{
    Runtime,
    api::{Host, languages::Location, positions::Lines, project::EntryKind},
    data_files::dotenv,
};

/// A file with its variables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvFile {
    pub path: String,
    pub variables: Vec<(String, Location)>,
}

type Known = HashMap<String, Arc<Vec<EnvFile>>>;

/// What the plugin and the window share.
#[derive(Clone)]
pub struct Envs {
    host: Host,
    runtime: Arc<dyn Runtime>,
    /// By the directory, from the root of the project; the root is empty.
    known: Arc<Mutex<Known>>,
}

/// The directory of a file and the ones above it, the nearest first; `None` for a file outside of the project.
fn directories(path: &str) -> Option<Vec<String>> {
    if path.starts_with('/') {
        return None;
    }
    let mut found = Vec::new();
    let mut rest = path;
    while let Some((directory, _)) = rest.rsplit_once('/') {
        found.push(directory.to_owned());
        rest = directory;
    }
    found.push(String::new());
    Some(found)
}

fn in_directory(directory: &str, name: &str) -> String {
    match directory.is_empty() {
        true => name.to_owned(),
        false => format!("{directory}/{name}"),
    }
}

impl Envs {
    pub fn new(host: Host, runtime: Arc<dyn Runtime>) -> Self {
        Self {
            host,
            runtime,
            known: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A code is open: the variables it may ask for are read.
    pub fn look_for(&self, path: &str) {
        let (own, path) = (self.clone(), path.to_owned());
        self.runtime.spawn(Box::pin(async move {
            let _ = own.for_file(&path).await;
        }));
    }

    /// The files whose variables a code sees, the nearest first.
    pub async fn for_file(&self, path: &str) -> Vec<Arc<Vec<EnvFile>>> {
        let mut found = Vec::new();
        for directory in directories(path).unwrap_or_default() {
            let known = self.lock().get(&directory).cloned();
            let files = match known {
                Some(files) => files,
                None => {
                    let files = Arc::new(self.read(&directory).await);
                    self.lock().insert(directory, files.clone());
                    files
                }
            };
            found.push(files);
        }
        found
    }

    async fn read(&self, directory: &str) -> Vec<EnvFile> {
        let entries = self.host.project.read_directory(directory.to_owned()).await;
        let names = entries.unwrap_or_default().into_iter();
        let names = names
            .filter(|entry| matches!(entry.kind, EntryKind::File) && dotenv::is_one(&entry.name));
        let mut names: Vec<String> = names.map(|entry| entry.name).collect();
        names.sort_unstable();
        let mut files = Vec::with_capacity(names.len());
        for name in names {
            let path = in_directory(directory, &name);
            // One that is no text has no variables.
            let Ok(text) = self.host.documents.read(path.clone()).await else {
                continue;
            };
            let lines = Lines::new(&text);
            let variables = dotenv::parse(&text).0.into_iter().map(|one| {
                let range = lines.range(&text, one.range);
                let path = path.clone();
                (one.name, Location { path, range })
            });
            files.push(EnvFile {
                variables: variables.collect(),
                path,
            });
        }
        files
    }

    /// Files changed: the directories of the ones with variables are read again.
    pub fn changed<'a>(&self, paths: impl Iterator<Item = &'a str>) {
        for path in paths.filter(|path| dotenv::is_one(path)) {
            let directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
            // Nobody asked for the ones that are not known.
            if self.lock().contains_key(directory) {
                let (own, directory) = (self.clone(), directory.to_owned());
                self.runtime.spawn(Box::pin(async move {
                    let files = Arc::new(own.read(&directory).await);
                    own.lock().insert(directory, files);
                }));
            }
        }
    }

    /// The names that a code may ask for, with the files that have them, as far as they are read.
    pub fn names_for(&self, path: &str) -> Vec<(String, String)> {
        let known = self.lock();
        let directories = directories(path).unwrap_or_default().into_iter();
        let files = directories.filter_map(|directory| known.get(&directory).cloned());
        let mut names: Vec<(String, String)> = Vec::new();
        for file in files.flat_map(|files| files.as_ref().clone()) {
            for (name, _) in file.variables {
                match names.iter_mut().find(|(known, _)| *known == name) {
                    Some((_, of)) => {
                        if !of.split(", ").any(|known| known == file.path) {
                            of.push_str(", ");
                            of.push_str(&file.path);
                        }
                    }
                    None => names.push((name, file.path.clone())),
                }
            }
        }
        names
    }

    /// Where a variable is, the nearest file first.
    pub async fn places_of(&self, path: &str, name: &str) -> Vec<Location> {
        let files = self.for_file(path).await.into_iter();
        let files = files.flat_map(|files| files.as_ref().clone());
        let places = files.flat_map(|file| file.variables);
        let places = places.filter(|(own, _)| own == name);
        places.map(|(_, place)| place).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l24_the_directories_of_a_file() {
        let of = |path: &str| directories(path).unwrap_or_default();
        assert_eq!(of("a/b/c.ts"), ["a/b", "a", ""]);
        assert_eq!(of("c.ts"), [""]);
        assert_eq!(directories("/x/c.ts"), None);
        assert_eq!(in_directory("", ".env"), ".env");
        assert_eq!(in_directory("a", ".env"), "a/.env");
    }
}
