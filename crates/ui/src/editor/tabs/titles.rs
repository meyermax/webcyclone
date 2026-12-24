//! The folders beside the names of the tabs whose files are called the same (ED-06): `a/index.ts` and `b/index.ts`, as
//! WebStorm writes them. The folder is the nearest one that tells a file from the others; when there are folders between
//! it and the file, an ellipsis is in their place: `a/…/index.ts`.

use std::collections::{BTreeMap, HashMap};

/// The folders of a path from the file up, and its name.
fn parts(path: &str) -> (&str, Vec<&str>) {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or(path);
    (name, parts.collect())
}

/// How many folders from the file up two paths share.
fn shared(one: &[&str], other: &[&str]) -> usize {
    one.iter().zip(other).take_while(|(a, b)| a == b).count()
}

/// What a path has in front of the name of its file, with the last `/`: only the paths whose name another file has too, and
/// not the ones without folders. A file that is open in two splits is there twice and is one file.
pub fn folders<'a>(paths: impl IntoIterator<Item = &'a str>) -> HashMap<&'a str, String> {
    let mut by_name: HashMap<&str, BTreeMap<Vec<&str>, &str>> = HashMap::new();
    for path in paths {
        let (name, folders) = parts(path);
        by_name.entry(name).or_default().insert(folders, path);
    }
    let mut found = HashMap::new();
    for files in by_name.into_values() {
        // They are in the order of their folders: beside each other are the ones that share the most.
        let files: Vec<(Vec<&str>, &str)> = files.into_iter().collect();
        for (index, (folders, path)) in files.iter().enumerate() {
            let before = index.checked_sub(1).map(|before| &files[before]);
            let beside = before.into_iter().chain(files.get(index + 1));
            let Some(shared) = beside.map(|(other, _)| shared(folders, other)).max() else {
                // The only one of its name.
                continue;
            };
            // A path whose folders are all shared shows its first one.
            let level = shared.min(folders.len().saturating_sub(1));
            if let Some(folder) = folders.get(level) {
                let shown = match level {
                    0 => format!("{folder}/"),
                    _ => format!("{folder}/…/"),
                };
                found.insert(*path, shown);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(paths: &[&str]) -> Vec<String> {
        let folders = folders(paths.iter().copied());
        let folder = |path: &str| folders.get(path).cloned().unwrap_or_default();
        let shown = paths.iter().map(|path| folder(path) + parts(path).0);
        shown.collect()
    }

    /// ED-06: only the names that are there twice have a folder, the nearest one that tells them apart.
    #[test]
    fn e3_files_with_one_name_have_the_folder_that_tells_them_apart() {
        let paths = ["src/a/index.ts", "src/b/index.ts", "src/main.ts"];
        assert_eq!(shown(&paths), ["a/index.ts", "b/index.ts", "main.ts"]);
        let deep = ["one/src/lib/index.ts", "two/src/lib/index.ts"];
        assert_eq!(shown(&deep), ["one/…/index.ts", "two/…/index.ts"]);
    }

    /// The nearest folder is enough for a file whose folder no other has; a file at the root has none to show.
    #[test]
    fn e3_each_file_has_the_folder_it_needs() {
        // The two that share a folder are not beside each other in the bar.
        let paths = ["a/x/index.ts", "b/y/index.ts", "index.ts", "b/x/index.ts"];
        let expected = ["a/…/index.ts", "y/index.ts", "index.ts", "b/…/index.ts"];
        assert_eq!(shown(&paths), expected);
        // All the folders of the first one are folders of the second.
        let inside = ["x/index.ts", "a/x/index.ts"];
        assert_eq!(shown(&inside), ["x/index.ts", "a/…/index.ts"]);
    }

    /// A file open in two splits is no reason for a folder; beside another file of its name both its tabs have the same.
    #[test]
    fn e3_a_file_in_two_splits_is_one_file() {
        let twice = ["src/a/index.ts", "src/a/index.ts"];
        assert_eq!(shown(&twice), ["index.ts", "index.ts"]);
        let and_another = ["src/a/index.ts", "src/b/index.ts", "src/a/index.ts"];
        assert_eq!(
            shown(&and_another),
            ["a/index.ts", "b/index.ts", "a/index.ts"]
        );
    }

    #[test]
    fn e3_no_tabs_and_one_tab_have_no_folders() {
        assert!(folders([]).is_empty());
        assert!(folders(["a/b.ts"]).is_empty());
    }
}
