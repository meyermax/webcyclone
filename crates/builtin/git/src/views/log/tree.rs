//! The changed files of a commit as a tree (UI-26, decision 50 of docs/plans/stage-6b.md, docs/decisions/0151, 0167):
//! the rows of the panel of the commit, without the screen.

use std::collections::HashSet;

use crate::log::ChangedFile;

/// A row of the tree of the changed files (decision 50 of docs/plans/stage-6b.md): the root, a folder (several names
/// joined when each has one folder and no file in it, as `src/components`) or a file, with how deep it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::views) struct TreeRow {
    pub(in crate::views) depth: usize,
    pub(in crate::views) name: String,
    /// The file of the row; none for a folder.
    pub(in crate::views) file: Option<usize>,
    /// A folder: its path from the root of the repository (empty for the root) and how many files are in it, deep.
    pub(in crate::views) folder: Option<(String, usize)>,
}

/// The rows of the tree of `files`: the root with every file, then in each folder its folders first, then its files,
/// each by name; a folder that has one folder and no file in it is one row with it (`docs/a/b`).
pub(in crate::views) fn tree_of(files: &[ChangedFile]) -> Vec<TreeRow> {
    #[derive(Default)]
    struct Node {
        directories: std::collections::BTreeMap<String, Node>,
        files: Vec<(String, usize)>,
    }
    fn count(node: &Node) -> usize {
        node.files.len() + node.directories.values().map(count).sum::<usize>()
    }
    fn put(rows: &mut Vec<TreeRow>, node: &Node, path: &str, depth: usize) {
        for (name, child) in &node.directories {
            let (mut name, mut child) = (name.clone(), child);
            while child.files.is_empty() && child.directories.len() == 1 {
                let Some((next, inner)) = child.directories.iter().next() else {
                    break;
                };
                name = format!("{name}/{next}");
                child = inner;
            }
            let full = match path.is_empty() {
                true => name.clone(),
                false => format!("{path}/{name}"),
            };
            rows.push(TreeRow {
                depth,
                name,
                file: None,
                folder: Some((full.clone(), count(child))),
            });
            put(rows, child, &full, depth + 1);
        }
        let mut files = node.files.clone();
        files.sort();
        for (name, file) in files {
            rows.push(TreeRow {
                depth,
                name,
                file: Some(file),
                folder: None,
            });
        }
    }
    let mut root = Node::default();
    for (index, file) in files.iter().enumerate() {
        let mut names: Vec<&str> = file.path.split('/').collect();
        let name = names.pop().unwrap_or_default();
        let mut node = &mut root;
        for directory in names {
            node = node.directories.entry(directory.to_owned()).or_default();
        }
        node.files.push((name.to_owned(), index));
    }
    let mut rows = vec![TreeRow {
        depth: 0,
        name: String::new(),
        file: None,
        folder: Some((String::new(), files.len())),
    }];
    put(&mut rows, &root, "", 1);
    rows
}

/// The rows of `tree` in sight: the ones of no closed folder.
pub(in crate::views) fn visible_rows(tree: &[TreeRow], collapsed: &HashSet<String>) -> Vec<usize> {
    let mut visible = Vec::with_capacity(tree.len());
    // The depth of the closed folder the rows are in, while they are deeper.
    let mut inside: Option<usize> = None;
    for (index, row) in tree.iter().enumerate() {
        if let Some(depth) = inside {
            if row.depth > depth {
                continue;
            }
            inside = None;
        }
        visible.push(index);
        if let Some((path, _)) = &row.folder
            && collapsed.contains(path)
        {
            inside = Some(row.depth);
        }
    }
    visible
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::ChangeKind;

    fn file(path: &str) -> ChangedFile {
        ChangedFile {
            kind: ChangeKind::Modified,
            path: path.into(),
            old_path: None,
        }
    }

    fn shown(rows: &[TreeRow], visible: &[usize]) -> Vec<String> {
        visible
            .iter()
            .map(|&index| {
                let row = &rows[index];
                let mark = match &row.folder {
                    Some((_, count)) => format!("/ {count}"),
                    None => String::new(),
                };
                format!("{}{}{mark}", "  ".repeat(row.depth), row.name)
            })
            .collect()
    }

    /// GIT-6, UI-26: the files of a commit as a tree under its root: a folder with one folder and no file in it is one
    /// row with it, the folders before the files; the root and each folder with the count of the files in it.
    #[test]
    fn rs5_git6_ui26_the_files_of_a_commit_are_a_tree_with_counts() {
        let files = [
            file("src/views/log.rs"),
            file("README.md"),
            file("src/lib.rs"),
            file("src/views/mod.rs"),
            file("docs/a/b/c.md"),
        ];
        let rows = tree_of(&files);
        let all: Vec<usize> = (0..rows.len()).collect();
        assert_eq!(
            shown(&rows, &all),
            [
                "/ 5",
                "  docs/a/b/ 1",
                "    c.md",
                "  src/ 3",
                "    views/ 2",
                "      log.rs",
                "      mod.rs",
                "    lib.rs",
                "  README.md",
            ]
        );
        // A later sibling splits a folder that was alone.
        let files = [file("a/b/y.rs"), file("a/c/z.rs")];
        let rows = tree_of(&files);
        let all: Vec<usize> = (0..rows.len()).collect();
        assert_eq!(
            shown(&rows, &all),
            [
                "/ 2",
                "  a/ 2",
                "    b/ 1",
                "      y.rs",
                "    c/ 1",
                "      z.rs"
            ]
        );
        // A closed folder hides what is in it, deep; the ones after it stay.
        let collapsed: HashSet<String> = ["a/b".to_owned()].into();
        assert_eq!(
            shown(&rows, &visible_rows(&rows, &collapsed)),
            ["/ 2", "  a/ 2", "    b/ 1", "    c/ 1", "      z.rs"]
        );
        let collapsed: HashSet<String> = ["a".to_owned()].into();
        assert_eq!(
            shown(&rows, &visible_rows(&rows, &collapsed)),
            ["/ 2", "  a/ 2"]
        );
    }
}
