//! What is installed for a `package.json`, and what installs it: read from the disk, never from the registry.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read as _,
    path::{Path, PathBuf},
};

use super::{
    list::{self, Dependency},
    range,
};

/// A longer file is not one a person wrote.
const LONGEST: u64 = 1024 * 1024;
/// How many directories up `node_modules` is looked for.
const LEVELS: usize = 32;
/// So many names are offered at most.
const NAMES: usize = 5000;

/// What is wrong with a package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    Missing,
    /// This version is there, and the range does not allow it.
    Other(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl Manager {
    /// The program, which is its name too.
    pub fn program(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }
}

/// How the packages are installed, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub manager: Manager,
    pub directory: PathBuf,
}

const LOCKS: [(&str, Manager); 6] = [
    ("pnpm-lock.yaml", Manager::Pnpm),
    ("yarn.lock", Manager::Yarn),
    ("bun.lock", Manager::Bun),
    ("bun.lockb", Manager::Bun),
    ("package-lock.json", Manager::Npm),
    ("npm-shrinkwrap.json", Manager::Npm),
];

/// Whether a change of this file of the project may change what is installed or what has to be.
pub fn is_about_packages(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_a_lock = LOCKS.iter().any(|(lock, _)| *lock == name);
    is_a_lock || name == "package.json" || path.split('/').any(|part| part == "node_modules")
}

pub fn read(file: &Path) -> Option<String> {
    let mut text = String::new();
    let file = File::open(file).ok()?;
    file.take(LONGEST).read_to_string(&mut text).ok()?;
    Some(text)
}

fn up(directory: &Path) -> impl Iterator<Item = &Path> {
    directory.ancestors().take(LEVELS)
}

/// The version of the nearest one, as Node looks for it.
pub fn version_of(directory: &Path, name: &str) -> Option<String> {
    let mut files = up(directory).map(|up| up.join("node_modules").join(name).join("package.json"));
    let text = files.find_map(|file| read(&file))?;
    Some(list::field(&text, "version").unwrap_or_default().to_owned())
}

/// The packages of the text of a `package.json` in `directory` that are not what it says.
pub fn wrong(text: &str, directory: &Path) -> Vec<(Dependency, Wrong)> {
    // Yarn without `node_modules`: what is installed is in its own archive.
    if up(directory).any(|up| up.join(".pnp.cjs").is_file()) {
        return Vec::new();
    }
    let dependencies = list::dependencies(text).into_iter();
    let wrong = dependencies.filter_map(|dependency| {
        let wrong = match version_of(directory, &dependency.name) {
            None if dependency.is_optional => return None,
            None => Wrong::Missing,
            Some(version) => {
                let is_allowed = range::allows(range_of(&dependency.wanted), &version);
                (is_allowed == Some(false)).then_some(Wrong::Other(version))?
            }
        };
        Some((dependency, wrong))
    });
    wrong.collect()
}

/// The range of what is written: `npm:other@^1` is another package under this name.
fn range_of(wanted: &str) -> &str {
    match wanted.strip_prefix("npm:") {
        // The first `@` may be the one of a scope.
        Some(other) => match other.rfind('@') {
            Some(at) if at > 0 => &other[at + 1..],
            _ => "*",
        },
        None => wanted,
    }
}

/// The manager that the project says or whose lock file is the nearest one, up to the root of the project; it runs there.
/// Without any it is npm beside the `package.json`.
pub fn install_of(directory: &Path, root: &Path) -> Install {
    let inside = up(directory).take_while(|up| up.starts_with(root));
    let mut found = inside.filter_map(|up| {
        let said = read(&up.join("package.json"));
        let said = said.as_deref().and_then(|text| {
            let name = list::field(text, "packageManager")?.split('@').next()?;
            let managers = [Manager::Npm, Manager::Pnpm, Manager::Yarn, Manager::Bun];
            managers.into_iter().find(|it| it.program() == name)
        });
        let by_lock = || {
            let mut locks = LOCKS.iter();
            let lock = locks.find(|(lock, _)| up.join(lock).is_file());
            lock.map(|(_, manager)| *manager)
        };
        let manager = said.or_else(by_lock)?;
        Some(Install {
            manager,
            directory: up.to_owned(),
        })
    });
    found.next().unwrap_or_else(|| Install {
        manager: Manager::Npm,
        directory: directory.to_owned(),
    })
}

/// The names of the packages that are installed: for a completion without the registry.
pub fn names(directory: &Path) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let folders = |directory: &Path| {
        let entries = fs::read_dir(directory).into_iter().flatten().flatten();
        entries.filter_map(|entry| entry.file_name().into_string().ok())
    };
    for up in up(directory) {
        let modules = up.join("node_modules");
        for name in folders(&modules) {
            match name.starts_with('@') {
                true => {
                    let scoped = folders(&modules.join(&name));
                    names.extend(scoped.map(|inside| format!("{name}/{inside}")));
                }
                false => {
                    names.insert(name);
                }
            }
            if names.len() >= NAMES {
                break;
            }
        }
    }
    names.retain(|name| list::is_a_name(name));
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let project = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let file = project.path().join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        project
    }

    const FILE: &str = r#"{"dependencies": {
        "right": "^1.0.0", "old": "^2.0.0", "none": "1", "tag": "latest", "alias": "npm:@a/b@^3", "own": "workspace:*"
    }, "optionalDependencies": {"maybe": "1", "bad": "2"}}"#;

    /// RN-87: what is not there and what is another version; one that a system may go without is no problem when it is not
    /// there, and what is no range allows any version.
    #[test]
    fn r26_rn87_what_is_not_what_the_file_says() {
        let version = |version: &str| format!("{{\"name\": \"x\", \"version\": \"{version}\"}}");
        let (one, four) = (version("1.4.0"), version("4.0.0"));
        let project = project(&[
            ("node_modules/right/package.json", &one),
            ("node_modules/old/package.json", &one),
            ("node_modules/tag/package.json", &four),
            ("node_modules/alias/package.json", &four),
            ("node_modules/own/package.json", "{}"),
            ("node_modules/bad/package.json", &one),
            ("web/node_modules/old/package.json", &version("2.1.0")),
        ]);
        let wrong_in = |directory: &str| {
            let wrong = wrong(FILE, &project.path().join(directory)).into_iter();
            wrong
                .map(|(it, wrong)| (it.name, wrong))
                .collect::<Vec<_>>()
        };
        let other = |name: &str, version: &str| (name.to_owned(), Wrong::Other(version.to_owned()));
        let missing = ("none".to_owned(), Wrong::Missing);
        assert_eq!(
            wrong_in(""),
            [
                other("old", "1.4.0"),
                missing.clone(),
                other("alias", "4.0.0"),
                other("bad", "1.4.0")
            ]
        );
        // The nearest one is the one that Node takes; the rest is found above.
        assert_eq!(
            wrong_in("web"),
            [missing, other("alias", "4.0.0"), other("bad", "1.4.0")]
        );
        fs::write(project.path().join(".pnp.cjs"), "").unwrap();
        assert_eq!(wrong_in("web"), []);
    }

    /// RN-86: the manager of the project, and it runs where its lock file is.
    #[test]
    fn r26_rn86_the_manager_of_the_project() {
        for (files, manager, directory) in [
            (vec![("web/package.json", "{}")], Manager::Npm, "web"),
            (vec![("package-lock.json", "")], Manager::Npm, ""),
            (vec![("pnpm-lock.yaml", "")], Manager::Pnpm, ""),
            (
                vec![("yarn.lock", ""), ("web/bun.lock", "")],
                Manager::Bun,
                "web",
            ),
            (
                vec![
                    ("package.json", "{\"packageManager\": \"yarn@4.1.0\"}"),
                    ("package-lock.json", ""),
                ],
                Manager::Yarn,
                "",
            ),
            (
                vec![("package.json", "{\"packageManager\": \"rm@1\"}")],
                Manager::Npm,
                "web",
            ),
        ] {
            let project = project(&files);
            let root = project.path();
            let install = install_of(&root.join("web"), root);
            let expected = Install {
                manager,
                directory: root.join(directory),
            };
            assert_eq!(install.manager, expected.manager, "{files:?}");
            assert!(
                install.directory == expected.directory,
                "{files:?}: {install:?}"
            );
        }
    }

    #[test]
    fn r26_the_names_that_are_installed() {
        let project = project(&[
            ("node_modules/react/package.json", "{}"),
            ("node_modules/@types/node/package.json", "{}"),
            ("node_modules/.bin/tsc", ""),
            ("web/node_modules/vite/package.json", "{}"),
        ]);
        let found = names(&project.path().join("web"));
        let of_the_project = ["@types/node", "react", "vite"];
        for name in of_the_project {
            assert!(found.contains(name), "{name}: {found:?}");
        }
        assert!(!found.contains(".bin"));
    }

    #[test]
    fn r26_the_files_that_are_about_packages() {
        for path in [
            "package.json",
            "web/package.json",
            "yarn.lock",
            "node_modules",
            "web/node_modules/a/b.js",
        ] {
            assert!(is_about_packages(path), "{path}");
        }
        for path in ["src/a.ts", "package.json5", "my_node_modules/a.js"] {
            assert!(!is_about_packages(path), "{path}");
        }
    }
}
