//! The repositories of one project (G51, GT-179, GT-180, docs/decisions/0199): the one the root of the project is in,
//! and the ones inside of the project — its submodules and the repositories in its directories. Each file belongs to the
//! innermost one: its status, its base, its annotations and its difference come from there. The repositories are read on
//! the threads of the plugin, the directories are listed by the core (AR-3).

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    manifest::Contribution,
    project::{DirectoryEntry, EntryKind},
    settings::Setting,
    values::{Value, ValueKind},
};

use crate::{
    Git,
    repository::{self, Opened, Read},
    status::{self, Statuses},
};

/// Whether the repositories in the directories of the project are looked for.
pub const INSIDE: &str = "git.repositories-inside";

/// How many directories below the root of the project a repository is looked for. A submodule is found at any depth.
const DEPTH: usize = 3;
/// How many directories one look reads at most.
const MOST_DIRECTORIES: usize = 2_000;
/// How many repositories inside of a project are read at most: each one costs a status after every change.
const MOST: usize = 32;
/// The directories with the packages and the builds: a repository in them is not one the person works on.
const SKIPPED: [&str; 2] = ["node_modules", "target"];

pub(crate) fn contributions() -> Vec<Contribution> {
    vec![
        Setting {
            key: INSIDE.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.repositories-inside".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    ]
}

/// The repositories inside of the project at `root`, by their paths; `main` is the one the root is in, `directories` are
/// the ones with a `.git`.
pub(crate) fn inside(
    root: &Path,
    trusted: bool,
    main: Option<&Opened>,
    directories: &[String],
) -> Vec<Arc<Opened>> {
    let mut places = VecDeque::from(main.map(submodules).unwrap_or_default());
    places.extend(directories.iter().map(|directory| root.join(directory)));
    let mut looked = BTreeSet::new();
    let mut found = BTreeMap::new();
    while let Some(place) = places.pop_front() {
        if found.len() == MOST {
            break;
        }
        if !looked.insert(place.clone()) || !is_inside(&place, root) {
            continue;
        }
        let Ok(opened) = repository::open_at(&place, root, trusted) else {
            continue; // git cannot read it: a directory like any other
        };
        // There is no repository, and git took the one above it.
        if opened.location.workdir != place {
            continue;
        }
        places.extend(submodules(&opened));
        found.insert(place, Arc::new(opened));
    }
    found.into_values().collect()
}

/// Whether a repository can be at `place`: a directory of the project itself, not a link that leads elsewhere.
fn is_inside(place: &Path, root: &Path) -> bool {
    place != root
        && place.starts_with(root)
        && gix::path::realpath(place).is_ok_and(|real| real == place)
}

/// Where the configuration of a repository puts its submodules; one that is not there yet has no repository.
fn submodules(opened: &Opened) -> Vec<PathBuf> {
    let repository = opened.repository.to_thread_local();
    let Ok(Some(submodules)) = repository.submodules() else {
        return Vec::new();
    };
    let places = submodules.filter_map(|submodule| {
        let path = submodule.path().ok()?;
        Some(opened.location.workdir.join(path.to_str().ok()?))
    });
    places.collect()
}

/// The repository a path of the project belongs to: the innermost one. The directory of a repository is a path of the
/// one above it, as git has it.
pub(crate) fn of_path<'a>(
    roots: &'a [Arc<Opened>],
    root: &Path,
    path: &str,
) -> Option<&'a Arc<Opened>> {
    let path = root.join(path);
    let above = roots.iter().filter(|it| {
        let workdir = &it.location.workdir;
        path.starts_with(workdir) && path != *workdir
    });
    above.max_by_key(|it| it.location.workdir.components().count())
}

/// The statuses of every repository, each without what belongs to one inside of it; `None` when `stop` was set.
/// A repository inside that cannot be read has none; `first`, the one the window works with, has to be read.
pub(crate) fn statuses(
    roots: &[Arc<Opened>],
    first: &Arc<Opened>,
    root: &Path,
    stop: &Arc<AtomicBool>,
) -> Read<Option<Vec<(Arc<Opened>, Statuses)>>> {
    let mut all = Vec::new();
    for opened in roots {
        let others = roots.iter().filter(|other| !Arc::ptr_eq(other, opened));
        let inner = others.filter_map(|other| {
            let workdir = other.location.workdir.to_str()?;
            opened.location.in_repository(workdir, root)
        });
        match status::statuses(opened, stop, &inner.collect::<Vec<_>>()) {
            Ok(Some(statuses)) => all.push((opened.clone(), statuses)),
            Ok(None) => return Ok(None),
            Err(error) if Arc::ptr_eq(opened, first) => return Err(error),
            Err(_) => {}
        }
    }
    Ok(Some(all))
}

/// Whether a path is this one or is in this directory.
pub(crate) fn is_in(path: &str, directory: &str) -> bool {
    let rest = path.strip_prefix(directory.trim_end_matches('/'));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn below(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        _ => format!("{directory}/{name}"),
    }
}

impl Git {
    pub(crate) fn looks_inside(&self) -> bool {
        !matches!(
            self.host.settings.get(INSIDE.into()),
            Ok(Value::Boolean(false))
        )
    }

    /// The directories of the project with a `.git` in them, the root without, as the core lists them (AR-3).
    pub(crate) async fn directories_with_git(&self) -> Vec<String> {
        let mut found = Vec::new();
        let mut waiting = VecDeque::from([(String::new(), 0)]);
        let mut read = 0;
        while let Some((directory, depth)) = waiting.pop_front() {
            if read == MOST_DIRECTORIES {
                break;
            }
            read += 1;
            let Ok(entries) = self.host.project.read_directory(directory.clone()).await else {
                continue;
            };
            if depth > 0 && entries.iter().any(|entry| entry.name == ".git") {
                found.push(directory.clone());
            }
            if depth == DEPTH {
                continue;
            }
            let is_wanted = |entry: &&DirectoryEntry| {
                entry.kind == EntryKind::Directory
                    && !entry.symbolic_link
                    && !entry.name.starts_with('.')
                    && !SKIPPED.contains(&entry.name.as_str())
            };
            let names = entries.iter().filter(is_wanted);
            let mut names: Vec<&str> = names.map(|entry| entry.name.as_str()).collect();
            names.sort_unstable();
            let inner = names
                .into_iter()
                .map(|name| (below(&directory, name), depth + 1));
            waiting.extend(inner);
        }
        found
    }

    /// What is in a directory of the project besides the repositories `inner` in it: the directory itself has no one
    /// status any more.
    pub(crate) async fn around(&self, directory: &str, inner: &[String]) -> Vec<String> {
        let mut found = Vec::new();
        let mut waiting = vec![directory.to_owned()];
        while let Some(path) = waiting.pop() {
            if inner.contains(&path) {
                continue;
            }
            if !inner.iter().any(|it| is_in(it, &path)) {
                found.push(path);
                continue;
            }
            let entries = self.host.project.read_directory(path.clone()).await;
            let entries = entries.unwrap_or_default().into_iter();
            waiting.extend(entries.map(|entry| below(&path, &entry.name)));
        }
        found
    }

    /// The repository a path of the project belongs to and the root of the project, once the plugin has looked for them.
    pub(crate) async fn known_repository_of(&self, path: &str) -> Option<(Arc<Opened>, PathBuf)> {
        let (current, root) = self.known_repository().await?;
        let state = self.state();
        let of_path = of_path(&state.roots, &root, path).cloned();
        Some((of_path.unwrap_or(current), root))
    }

    /// Where every repository of the project is, by their paths.
    pub fn locations(&self) -> Vec<repository::Location> {
        let state = self.state();
        let locations = state.roots.iter().map(|opened| opened.location.clone());
        locations.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g51_a_path_is_in_a_directory_by_whole_names() {
        assert!(is_in("lib/a.ts", "lib") && is_in("lib", "lib/") && is_in("lib/a.ts", "lib/"));
        assert!(!is_in("library/a.ts", "lib") && !is_in("li", "lib"));
    }
}
