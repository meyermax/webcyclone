//! The changed files of the Commit window as a tree with check marks (GIT-2), without GPUI.
//!
//! The tree is flat, in the order of a walk from the top: the subtree of a node is the range of nodes after
//! it while their depth is greater. A directory and the root ("all") count the files under them and how many
//! of them are checked, so their state of three is known at once and a click on a file changes only the
//! counts above it.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    All,
    Some,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// "Changes": every file.
    Root,
    Directory,
    File {
        status: Status,
        checked: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub depth: usize,
    pub kind: Kind,
    pub expanded: bool,
    /// The files under it and the checked ones; 1 and 0 or 1 for a file.
    files: usize,
    checked: usize,
    /// The node after its subtree.
    end: usize,
    parent: Option<usize>,
}

impl Node {
    pub fn check(&self) -> Check {
        match self.checked {
            0 => Check::None,
            checked if checked == self.files => Check::All,
            _ => Check::Some,
        }
    }

    pub fn is_file(&self) -> bool {
        matches!(self.kind, Kind::File { .. })
    }

    pub fn file_count(&self) -> usize {
        self.files
    }
}

pub struct ChangeTree {
    nodes: Vec<Node>,
    /// The nodes that are shown: the ones whose ancestors are all expanded.
    rows: Vec<usize>,
}

impl ChangeTree {
    /// Untracked files are not checked at first, as in the reference IDE; the rest are.
    pub fn new(changes: &[Change]) -> Self {
        // Directories first, then files, each by name.
        #[derive(Default)]
        struct Dir {
            dirs: BTreeMap<String, Dir>,
            files: BTreeMap<String, Status>,
        }
        let mut top = Dir::default();
        for change in changes {
            let mut dir = &mut top;
            let mut parts: Vec<&str> = change.path.split('/').collect();
            let file = parts.pop().unwrap_or_default();
            for part in parts {
                dir = dir.dirs.entry(part.to_owned()).or_default();
            }
            dir.files.insert(file.to_owned(), change.status);
        }
        let mut nodes = vec![Node {
            name: String::new(),
            depth: 0,
            kind: Kind::Root,
            expanded: true,
            files: 0,
            checked: 0,
            end: 0,
            parent: None,
        }];
        fn walk(dir: &Dir, depth: usize, parent: usize, nodes: &mut Vec<Node>) {
            for (name, sub) in &dir.dirs {
                // A directory with one directory in it is shown as one row: `src/views`.
                let (mut name, mut sub) = (name.clone(), sub);
                while sub.files.is_empty() && sub.dirs.len() == 1 {
                    let (inner, deeper) = sub.dirs.iter().next().expect("one");
                    name = format!("{name}/{inner}");
                    sub = deeper;
                }
                let index = nodes.len();
                nodes.push(Node {
                    name,
                    depth,
                    kind: Kind::Directory,
                    expanded: true,
                    files: 0,
                    checked: 0,
                    end: 0,
                    parent: Some(parent),
                });
                walk(sub, depth + 1, index, nodes);
                nodes[index].end = nodes.len();
            }
            for (name, &status) in &dir.files {
                let checked = status != Status::Untracked;
                nodes.push(Node {
                    name: name.clone(),
                    depth,
                    kind: Kind::File { status, checked },
                    expanded: false,
                    files: 1,
                    checked: usize::from(checked),
                    end: nodes.len() + 1,
                    parent: Some(parent),
                });
            }
        }
        walk(&top, 1, 0, &mut nodes);
        nodes[0].end = nodes.len();
        // The counts, from the bottom: a node's parent comes before it.
        for index in (1..nodes.len()).rev() {
            let (files, checked) = (nodes[index].files, nodes[index].checked);
            let parent = nodes[index].parent.expect("not the root");
            nodes[parent].files += files;
            nodes[parent].checked += checked;
        }
        let mut tree = Self {
            nodes,
            rows: Vec::new(),
        };
        tree.update_rows();
        tree
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn node_at(&self, row: usize) -> Option<(usize, &Node)> {
        let index = *self.rows.get(row)?;
        Some((index, &self.nodes[index]))
    }

    pub fn node(&self, index: usize) -> &Node {
        &self.nodes[index]
    }

    pub fn row_of(&self, index: usize) -> Option<usize> {
        self.rows.iter().position(|&node| node == index)
    }

    /// The path of a file node.
    pub fn path(&self, index: usize) -> String {
        let mut parts = vec![self.nodes[index].name.as_str()];
        let mut at = self.nodes[index].parent;
        while let Some(parent) = at {
            if parent != 0 {
                parts.push(self.nodes[parent].name.as_str());
            }
            at = self.nodes[parent].parent;
        }
        parts.reverse();
        parts.join("/")
    }

    /// The paths of the checked files: what goes into the commit.
    pub fn checked_paths(&self) -> Vec<String> {
        let files = self.nodes.iter().enumerate();
        files
            .filter(|(_, node)| matches!(node.kind, Kind::File { checked: true, .. }))
            .map(|(index, _)| self.path(index))
            .collect()
    }

    pub fn checked_count(&self) -> usize {
        self.nodes[0].checked
    }

    /// A click on a check mark or Space: a file flips; a directory or the root with every file checked
    /// clears them all, else checks them all.
    pub fn toggle(&mut self, index: usize) {
        let to = self.nodes[index].check() != Check::All;
        let before = self.nodes[index].checked;
        let end = self.nodes[index].end;
        for node in &mut self.nodes[index..end] {
            node.checked = if to { node.files } else { 0 };
            if let Kind::File { checked, .. } = &mut node.kind {
                *checked = to;
            }
        }
        let after = self.nodes[index].checked;
        let mut at = self.nodes[index].parent;
        while let Some(parent) = at {
            self.nodes[parent].checked = self.nodes[parent].checked + after - before;
            at = self.nodes[parent].parent;
        }
    }

    pub fn set_expanded(&mut self, index: usize, expanded: bool) {
        if self.nodes[index].is_file() {
            return;
        }
        self.nodes[index].expanded = expanded;
        self.update_rows();
    }

    /// Removes the committed files and the directories left empty.
    pub fn remove_checked(&mut self) {
        let changes: Vec<Change> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(index, node)| match node.kind {
                Kind::File {
                    status,
                    checked: false,
                } => Some(Change {
                    path: self.path(index),
                    status,
                }),
                _ => None,
            })
            .collect();
        // What is left was not checked, and stays so.
        *self = Self::new(&changes);
        if self.nodes[0].check() != Check::None {
            if self.nodes[0].check() == Check::Some {
                self.toggle(0);
            }
            self.toggle(0);
        }
    }

    fn update_rows(&mut self) {
        self.rows.clear();
        let mut index = 0;
        while index < self.nodes.len() {
            self.rows.push(index);
            let node = &self.nodes[index];
            index = if node.expanded || node.is_file() {
                index + 1
            } else {
                node.end
            };
        }
    }
}

/// Changed files of a working tree with nested directories and every status, made of a seed.
pub fn sample(count: usize) -> Vec<Change> {
    let dirs = [
        "src",
        "src/views",
        "src/views/log",
        "src/model",
        "packages/app/src",
        "packages/app/test",
        "docs",
        "",
    ];
    let names = [
        "index", "router", "store", "graph", "commit", "button", "theme", "schema",
    ];
    let mut seed = 7_u64;
    let mut changes: Vec<Change> = (0..count)
        .map(|number| {
            seed = crate::graph::history::splitmix(seed);
            let dir = dirs[(seed % dirs.len() as u64) as usize];
            let name = names[((seed >> 8) % names.len() as u64) as usize];
            let status = [
                Status::Modified,
                Status::Modified,
                Status::Added,
                Status::Deleted,
                Status::Renamed,
                Status::Untracked,
            ][((seed >> 16) % 6) as usize];
            let file = format!("{name}{number}.ts");
            let path = if dir.is_empty() {
                file
            } else {
                format!("{dir}/{file}")
            };
            Change { path, status }
        })
        .collect();
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, status: Status) -> Change {
        Change {
            path: path.into(),
            status,
        }
    }

    #[test]
    fn git2_a_directory_has_three_states_and_all_of_them_toggle() {
        let mut tree = ChangeTree::new(&[
            change("src/a.ts", Status::Modified),
            change("src/b.ts", Status::Untracked),
            change("README.md", Status::Added),
        ]);
        let names: Vec<_> = (0..tree.row_count())
            .map(|row| tree.node_at(row).unwrap().1.name.clone())
            .collect();
        assert_eq!(names, ["", "src", "a.ts", "b.ts", "README.md"]);
        let src = 1;
        assert_eq!(tree.node(src).check(), Check::Some, "untracked unchecked");
        assert_eq!(tree.node(0).check(), Check::Some);
        tree.toggle(src);
        assert_eq!(tree.node(src).check(), Check::All);
        assert_eq!(tree.checked_count(), 3);
        assert_eq!(tree.node(0).check(), Check::All);
        tree.toggle(0);
        assert_eq!(tree.node(0).check(), Check::None);
        assert_eq!(tree.node(src).check(), Check::None);
        tree.toggle(2);
        assert_eq!(tree.node(src).check(), Check::Some);
        assert_eq!(tree.checked_paths(), ["src/a.ts"]);
        tree.remove_checked();
        assert_eq!(tree.node(0).file_count(), 2);
        assert_eq!(
            tree.node(0).check(),
            Check::None,
            "what is left stays unchecked"
        );
    }

    #[test]
    fn git2_a_collapsed_directory_hides_its_rows_and_one_child_directories_join() {
        let mut tree = ChangeTree::new(&[
            change("packages/app/src/a.ts", Status::Modified),
            change("packages/app/src/b.ts", Status::Modified),
            change("x.ts", Status::Deleted),
        ]);
        assert_eq!(tree.node_at(1).unwrap().1.name, "packages/app/src");
        assert_eq!(tree.row_count(), 5);
        tree.set_expanded(1, false);
        assert_eq!(tree.row_count(), 3);
        assert_eq!(tree.path(2), "packages/app/src/a.ts");
    }
}
