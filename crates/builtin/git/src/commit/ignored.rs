//! Ignored Files of the window Commit (G6, GT-31, docs/decisions/0196): what the repository ignores, in a section of its
//! own after the changes when the person wants to see it. Nothing there has a flag: a commit takes none of it until it is
//! added to git ([`crate::files`]). A directory that is ignored whole is one row.

use std::collections::BTreeSet;

use webcyclone_plugin_api::{errors::ApiError, storage::Store};

use super::{Commit, Row, RowKind, Section, State, choice::Check};
use crate::Git;

pub const SHOW_IGNORED: &str = "git.show-ignored-files";
/// The key of the store of the plugin (the project): `true` when the section is shown.
const KEPT: &str = "commit.ignored";

/// What the last status says beside the changes: paths of the project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outside {
    /// What the repository ignores; a directory ends with `/`.
    pub ignored: Vec<String>,
    /// The outermost directories where git tracks nothing.
    pub new_directories: Vec<String>,
}

/// The rows of the section.
pub(super) fn rows(ignored: &[String], collapsed: &BTreeSet<String>) -> Vec<Row> {
    if ignored.is_empty() {
        return Vec::new();
    }
    let id = Section::Ignored.id();
    let row = |id: String, depth: usize, what: RowKind| Row {
        id,
        depth,
        what,
        check: Check::Unchecked,
        expanded: false,
        files: 1,
        chosen: 0,
    };
    let expanded = !collapsed.contains(id);
    let section = Row {
        expanded,
        files: ignored.len(),
        ..row(id.to_owned(), 0, RowKind::Section(Section::Ignored))
    };
    let shown = ignored.iter().filter(|_| expanded).map(|path| {
        let what = RowKind::Ignored { path: path.clone() };
        row(format!("ignored:{path}"), 1, what)
    });
    std::iter::once(section).chain(shown).collect()
}

/// Whether a path is another one or in it; a directory may have its `/`.
fn is_in(path: &str, outer: &str) -> bool {
    let rest = path.strip_prefix(outer.trim_end_matches('/'));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl State {
    /// The section Ignored Files has rows.
    pub fn shows_ignored(&self) -> bool {
        self.show_ignored && !self.outside.ignored.is_empty()
    }

    /// What the row the person is on is about, as paths of the project: a file, a directory, every file of a section.
    pub fn paths_at_cursor(&self) -> Vec<String> {
        let Some(cursor) = &self.cursor else {
            return Vec::new();
        };
        let tree = self.tree.clone().unwrap_or_default();
        // The section of a directory may be gone by now with the last of its files.
        let first = format!("directory:{}:", Section::Changes.id());
        let directory = tree
            .directory_of(cursor)
            .or_else(|| cursor.strip_prefix(first.as_str()));
        let one = cursor.strip_prefix("file:").or(directory);
        if let Some(path) = one.or(cursor.strip_prefix("ignored:")) {
            return vec![path.to_owned()];
        }
        let elsewhere = self.under_elsewhere(cursor);
        let changes = tree.changes_under(cursor).into_iter().chain(&elsewhere);
        changes.map(|change| change.in_project.clone()).collect()
    }
}

impl Commit {
    pub fn set_outside(&self, outside: Outside) {
        let mut state = self.lock();
        if state.outside != outside {
            state.outside = outside;
            self.changed(state);
        }
    }

    pub fn set_show_ignored(&self, shown: bool) {
        let mut state = self.lock();
        if state.show_ignored != shown {
            state.show_ignored = shown;
            self.changed(state);
        }
    }

    /// The ones of these paths that the repository ignores, themselves or with a directory above them.
    pub(crate) fn ignored_among(&self, paths: &[String]) -> Vec<String> {
        let state = self.lock();
        let ignored = &state.outside.ignored;
        let is_ignored = |path: &&String| {
            ignored
                .iter()
                .any(|outer| is_in(path.trim_end_matches('/'), outer))
        };
        paths.iter().filter(is_ignored).cloned().collect()
    }
}

impl Git {
    /// Show Ignored Files: the section comes or goes, kept in the store of the project for the next start.
    pub(super) fn toggle_ignored(&self) -> Result<(), ApiError> {
        let shown = !self.commit.lock().show_ignored;
        self.commit.set_show_ignored(shown);
        let value = shown.then(|| "true".to_owned());
        // A store that cannot keep it leaves it to this run.
        let _ = self.host.storage.set(Store::Project, KEPT.into(), value);
        Ok(())
    }

    pub(crate) fn read_show_ignored(&self) {
        let kept = self.host.storage.get(Store::Project, KEPT.into());
        let shown = matches!(kept, Ok(Some(value)) if value == "true");
        self.commit.set_show_ignored(shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::{Kind, tests::change};

    fn outside(ignored: &[&str]) -> Outside {
        Outside {
            ignored: ignored.iter().map(|path| (*path).into()).collect(),
            new_directories: Vec::new(),
        }
    }

    fn ids(commit: &Commit) -> Vec<String> {
        let rows = commit.lock().rows();
        rows.rows.iter().map(|row| row.id.clone()).collect()
    }

    /// G6, GT-31: the section of the ignored files is there when the person wants it, after the changes; it counts for no
    /// commit, and it collapses as the others.
    #[test]
    fn g6_gt31_the_ignored_files_have_a_section() {
        let commit = Commit::new();
        commit.set_changes(vec![change("a.ts", Kind::Modified)]);
        commit.set_outside(outside(&["dist/", "log.txt"]));
        let changes = ["section:changes", "file:a.ts"];
        assert_eq!(ids(&commit), changes);
        commit.set_show_ignored(true);
        let mut all = changes.to_vec();
        all.extend(["section:ignored", "ignored:dist/", "ignored:log.txt"]);
        assert_eq!(ids(&commit), all);
        let rows = commit.lock().rows();
        assert_eq!((rows.total, rows.chosen), (1, 1));
        commit.toggle("ignored:log.txt");
        commit.toggle("section:ignored");
        assert_eq!(commit.lock().rows().chosen, 1, "nothing to choose there");
        commit.set_all_expanded(false);
        assert_eq!(ids(&commit), ["section:changes", "section:ignored"]);
        assert!(commit.lock().shows_ignored());
        // Without one there is no section, and the window says that nothing changed.
        commit.set_outside(outside(&[]));
        assert!(!commit.lock().shows_ignored());
        assert_eq!(ids(&commit), ["section:changes"]);
    }

    /// G6: a path is ignored itself or by a directory above it, not by a name that begins so; what a row is about.
    #[test]
    fn g6_what_is_ignored_and_what_a_row_is_about() {
        let commit = Commit::new();
        commit.set_changes(vec![
            change("a.ts", Kind::Modified),
            change("new/b.ts", Kind::Untracked),
            change("new/c.ts", Kind::Untracked),
        ]);
        commit.set_outside(outside(&["dist/", "log.txt"]));
        let among = |paths: &[&str]| {
            let paths: Vec<String> = paths.iter().map(|path| (*path).into()).collect();
            commit.ignored_among(&paths)
        };
        let paths = ["dist", "dist/", "dist/a/b.js", "log.txt"];
        assert_eq!(among(&paths), paths);
        assert_eq!(among(&["", "a.ts", "district", "log.txt.old"]), [""; 0]);

        let about = |row: &str| {
            commit.set_cursor(Some(row.into()));
            commit.lock().paths_at_cursor()
        };
        assert_eq!(about("file:a.ts"), ["a.ts"]);
        assert_eq!(about("directory:section:untracked:new"), ["new"]);
        assert_eq!(about("ignored:dist/"), ["dist/"]);
        assert_eq!(about("section:untracked"), ["new/b.ts", "new/c.ts"]);
    }
}
