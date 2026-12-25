//! Add of Git ▸ (G4): the new files of what is selected go into the index, so that git tracks them. What the repository
//! ignores is none of them.

use super::{NOTHING_TO_ADD, named, run_about};
use crate::{
    Git,
    commit::{Change, Kind},
    operations::{Operation, Told},
};

/// Whether a change is about a path of the project: it is that file, it is in that directory, or it is the new directory
/// the path is in.
pub(crate) fn is_about(changed: &str, path: &str) -> bool {
    is_in(changed, path) || changed.ends_with('/') && is_in(path, changed)
}

/// Whether a path is another one or in it; the empty one is the whole project.
fn is_in(path: &str, outer: &str) -> bool {
    let outer = outer.trim_end_matches('/');
    let rest = path.strip_prefix(outer);
    outer.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The paths of the repository to add for these ones of the project: a new directory has one status, and what is selected
/// may be only a part of it.
fn to_add(changes: &[Change], paths: &[String]) -> Vec<String> {
    let new = changes
        .iter()
        .filter(|change| change.kind == Kind::Untracked);
    let mut found: Vec<String> = new
        .flat_map(|change| {
            paths.iter().filter_map(|path| {
                if is_in(&change.in_project, path) {
                    return Some(change.path.clone());
                }
                let rest = path.strip_prefix(change.in_project.as_str())?;
                change
                    .in_project
                    .ends_with('/')
                    .then(|| format!("{}{rest}", change.path))
            })
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

impl Git {
    /// The operation. The color of the files says that it is done.
    pub(super) async fn add_files(&self, operation: &Operation, paths: &[String]) -> Option<Told> {
        let tree = self.commit.lock().tree.clone().unwrap_or_default();
        let new = to_add(tree.changes(), paths);
        if new.is_empty() {
            return Some(Told::new(NOTHING_TO_ADD).with("files", named(paths)));
        }
        let ran = self.run_git_as(operation, run_about(["add"], &new)).await;
        ran.err().map(|failure| self.failed(&failure, operation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G4, GT-32: a change is about its file, the directories above it and what is in a new directory, not about a name
    /// that only begins so.
    #[test]
    fn g4_gt32_a_change_is_about_its_file_and_its_directories() {
        assert!(is_about("src/a.ts", "src/a.ts"));
        assert!(is_about("src/a/b.ts", "src"));
        assert!(is_about("src/a.ts", ""), "the whole project");
        assert!(is_about("new/", "new"));
        assert!(is_about("new/", "new/deep/a.ts"));
        assert!(!is_about("src/a.tsx", "src/a.ts"));
        assert!(!is_about("source/a.ts", "src"));
        assert!(!is_about("newer/", "new"));
        assert!(!is_about("src", "src/a.ts"), "a file has nothing in it");
    }

    /// G4: only new files are added, a part of a new directory too, by their paths in the repository.
    #[test]
    fn g4_what_is_added_of_the_selected_files() {
        let change = |path: &str, kind| Change {
            path: format!("app/{path}"),
            in_project: path.into(),
            kind,
        };
        let changes = [
            change("a.ts", Kind::Modified),
            change("new/", Kind::Untracked),
            change("src/b.ts", Kind::Untracked),
            change("src/c.ts", Kind::Untracked),
        ];
        let added = |paths: &[&str]| {
            let paths: Vec<String> = paths.iter().map(|path| (*path).into()).collect();
            to_add(&changes, &paths)
        };
        assert_eq!(added(&["a.ts"]), [""; 0], "git has it already");
        assert_eq!(added(&["src"]), ["app/src/b.ts", "app/src/c.ts"]);
        assert_eq!(added(&["src/b.ts", "src"]).len(), 2, "each one once");
        assert_eq!(added(&["new/deep/d.ts"]), ["app/new/deep/d.ts"]);
        assert_eq!(added(&["new"]), ["app/new/"]);
        assert_eq!(added(&[""]).len(), 3);
    }
}
