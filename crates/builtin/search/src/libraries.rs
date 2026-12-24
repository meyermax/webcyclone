//! The files of the libraries (NV-59, N34, docs/decisions/0185): everything in the directories `node_modules`, which the
//! rules of a project leave out of its list. They are many, so they are read when somebody asks for them for the first
//! time, by a background task that shows them as it finds them; again, when a file that says which libraries there are
//! changed.
//!
//! The source of the names of files looks here for a query whose directory is [`DIRECTORY`].

use webcyclone_plugin_api::{Host, project::FileChange, search::SearchQuery};

use crate::files::{Files, join, name, parent};

/// The directory of the libraries, beside the file of a package.
pub(crate) const DIRECTORY: &str = "node_modules";
const PACKAGE: &str = "package.json";
/// The files that change when the libraries do.
const LISTS: [&str; 5] = [
    PACKAGE,
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
];

/// Whether a query is about the libraries and not about the project.
pub(crate) fn is_wanted(query: &SearchQuery) -> bool {
    query.options.directory.as_deref() == Some(DIRECTORY)
}

/// Whether the libraries may be other ones after these changes.
pub(crate) fn are_changed(changes: &[FileChange]) -> bool {
    changes
        .iter()
        .any(|change| LISTS.contains(&name(&change.path)))
}

/// Reads the libraries of the packages of the project, once its own files are known.
pub(crate) async fn work(libraries: &Files, project: &Files, host: &Host) {
    libraries
        .work_on(host, || async {
            loop {
                let known = project.snapshot();
                if known.complete {
                    break directories(known.list.iter().map(|path| &**path));
                }
                project.changed(known.generation).await;
            }
        })
        .await;
}

/// The directories of the libraries of the root and of each package of the project.
fn directories<'a>(files: impl Iterator<Item = &'a str>) -> Vec<String> {
    let packages = files.filter(|path| name(path) == PACKAGE);
    let mut packages: Vec<&str> = packages.map(parent).chain([""]).collect();
    packages.sort_unstable();
    packages.dedup();
    let packages = packages.into_iter();
    packages.map(|package| join(package, DIRECTORY)).collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::project::ChangeKind;

    use super::*;

    /// N34, NV-59: the libraries are beside each package, and always beside the root.
    #[test]
    fn n34_nv59_the_libraries_are_beside_the_packages() {
        let files = [
            "src/main.ts",
            "packages/shop/package.json",
            "packages/shop/src/package.json.ts",
            "package.json",
        ];
        assert_eq!(
            directories(files.into_iter()),
            ["node_modules", "packages/shop/node_modules"]
        );
        assert_eq!(directories(["src/main.ts"].into_iter()), ["node_modules"]);
    }

    /// N34, NV-59: the list of the packages says when the libraries are other ones.
    #[test]
    fn n34_nv59_a_change_of_the_packages_is_seen() {
        let changed = |path: &str| {
            are_changed(&[FileChange {
                path: path.into(),
                kind: ChangeKind::Changed,
            }])
        };
        assert!(changed("package.json") && changed("packages/shop/yarn.lock"));
        assert!(!changed("src/main.ts") && !changed("src/package.json.ts"));
    }
}
