//! The titles of the windows of the projects (UI-8, docs/decisions/0040): the name of the directory; when another open
//! project has a directory of the same name, as much of the path above as tells them apart. The title of a window is the
//! title of its tab of the system too.

use std::path::{Path, PathBuf};

use rust_i18n::t;

/// The name of a project: the name of its directory.
pub fn name_of(root: &Path) -> String {
    let name = root.file_name().unwrap_or(root.as_os_str());
    name.to_string_lossy().into_owned()
}

/// The titles of the windows of the projects with these roots, in the same order.
pub fn titles(roots: &[PathBuf]) -> Vec<String> {
    roots
        .iter()
        .map(|root| {
            let own = name_of(root);
            let namesakes: Vec<&PathBuf> = roots
                .iter()
                .filter(|other| *other != root && name_of(other) == own)
                .collect();
            if namesakes.is_empty() {
                return own;
            }
            let above = |root: &Path, depth: usize| -> String {
                let parent = root.parent().unwrap_or(Path::new(""));
                let components: Vec<_> = parent.components().collect();
                let start = components.len().saturating_sub(depth);
                let tail: PathBuf = components[start..].iter().collect();
                tail.to_string_lossy().into_owned()
            };
            let deepest = root.components().count();
            let depth = (1..=deepest)
                .find(|depth| {
                    let mine = above(root, *depth);
                    namesakes.iter().all(|other| above(other, *depth) != mine)
                })
                .unwrap_or(deepest);
            let parent = above(root, depth);
            t!("projects.title", name = own, parent = parent).into_owned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(roots: &[&str]) -> Vec<String> {
        let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        titles(&roots)
    }

    /// UI-8: the name of the directory; namesakes with as much of the path above as tells them apart.
    #[test]
    fn rs3_ui8_namesakes_are_told_apart_by_the_path_above() {
        assert_eq!(of(&["/work/app", "/work/lib"]), ["app", "lib"]);
        assert_eq!(
            of(&["/work/app", "/home/app", "/work/lib"]),
            ["app — work", "app — home", "lib"]
        );
        assert_eq!(of(&["/a/x/app", "/b/x/app"]), ["app — a/x", "app — b/x"]);
        assert_eq!(of(&["/app", "/x/app"]), ["app — /", "app — x"]);
        assert_eq!(of(&["/"]), ["/"]);
    }
}
