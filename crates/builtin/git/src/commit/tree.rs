//! The tree of the window Commit (GIT-2): the changes by directories in two sections — the changes of the
//! repository and the untracked files — and its rows as they are shown, with what is chosen. No GPUI: the
//! view draws the rows it is given, a few dozen of them a frame, also when there are thousands.
//!
//! The tree is made when the statuses come, on the task of the plugin; the rows are made again when the
//! choice or what is collapsed changes, in one walk over the files (`docs/decisions/0058`).

use std::{collections::BTreeSet, ops::Range};

use super::{Change, Kind, choice::Check, choice::Choice};

/// A section of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// The changes of the files of the repository.
    Changes,
    /// The files git does not track: not chosen until the user chooses them.
    Untracked,
}

impl Section {
    pub fn id(self) -> &'static str {
        match self {
            Self::Changes => "section:changes",
            Self::Untracked => "section:untracked",
        }
    }

    fn of(kind: &Kind) -> Self {
        match kind {
            Kind::Untracked => Self::Untracked,
            _ => Self::Changes,
        }
    }
}

/// The changes, by section and directory.
#[derive(Debug, Default)]
pub struct Tree {
    changes: Vec<Change>,
    sections: Vec<SectionNode>,
}

#[derive(Debug)]
struct SectionNode {
    section: Section,
    /// The indexes of its changes in [`Tree::changes`], by path: the files of a directory are a range of it.
    files: Vec<usize>,
    root: Directory,
}

#[derive(Debug, Default)]
struct Directory {
    /// What is shown: a name, or names with `/` between them where a directory has only one directory in it.
    name: String,
    /// Of the project, `/` between the names; empty for the root of a section.
    path: String,
    directories: Vec<Directory>,
    /// The positions of its own files in [`SectionNode::files`].
    files: Vec<usize>,
    /// The positions of all the files under it in [`SectionNode::files`].
    under: Range<usize>,
}

/// One row of the tree as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Stable through new statuses: the expanded and the selected rows are found by it.
    pub id: String,
    pub depth: usize,
    pub what: RowKind,
    pub check: Check,
    /// A section or a directory is expanded.
    pub expanded: bool,
    /// The files under a section or a directory, and how many of them are chosen.
    pub files: usize,
    pub chosen: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKind {
    Section(Section),
    Directory {
        name: String,
    },
    /// The index of its change in [`Tree::changes`].
    File {
        change: usize,
    },
}

/// The rows to show and what is chosen in all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    pub rows: Vec<Row>,
    /// Files that are chosen, all of them or some of their groups.
    pub chosen: usize,
    pub total: usize,
}

impl Rows {
    pub fn position(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }
}

/// The id of the row of a file: its path of the project.
pub fn file_id(in_project: &str) -> String {
    format!("file:{in_project}")
}

fn directory_id(section: Section, path: &str) -> String {
    format!("directory:{}:{path}", section.id())
}

impl Tree {
    /// The tree of the changes; their order does not matter.
    pub fn new(mut changes: Vec<Change>) -> Self {
        changes.sort_by(|a, b| a.in_project.cmp(&b.in_project));
        let mut sections = Vec::new();
        for section in [Section::Changes, Section::Untracked] {
            let files: Vec<usize> = (0..changes.len())
                .filter(|&index| Section::of(&changes[index].kind) == section)
                .collect();
            if files.is_empty() {
                continue;
            }
            let mut root = Directory::default();
            for (position, &index) in files.iter().enumerate() {
                let (parents, _) = split(&changes[index].in_project);
                root.put(&parents, position);
            }
            root.finish(&files, &changes);
            sections.push(SectionNode {
                section,
                files,
                root,
            });
        }
        Self { changes, sections }
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// The change of a path of the project.
    pub fn change(&self, in_project: &str) -> Option<&Change> {
        let at = self
            .changes
            .binary_search_by(|change| change.in_project.as_str().cmp(in_project))
            .ok()?;
        self.changes.get(at)
    }

    /// The rows as shown: the children of what is collapsed are not; with the choice of every file and how
    /// many are chosen under every section and directory. `locked`: an operation such as a merge waits.
    pub fn rows(&self, choice: &Choice, locked: bool, collapsed: &BTreeSet<String>) -> Rows {
        let mut rows = Rows::default();
        for section in &self.sections {
            let checks: Vec<Check> = section
                .files
                .iter()
                .map(|&index| choice.check(&self.changes[index], locked))
                .collect();
            let (check, chosen) = summed(&checks, 0..checks.len());
            let id = section.section.id().to_owned();
            let expanded = !collapsed.contains(&id);
            rows.rows.push(Row {
                id,
                depth: 0,
                what: RowKind::Section(section.section),
                check,
                expanded,
                files: checks.len(),
                chosen,
            });
            rows.chosen += chosen;
            rows.total += checks.len();
            if expanded {
                self.directory_rows(
                    section,
                    &section.root,
                    1,
                    &checks,
                    collapsed,
                    &mut rows.rows,
                );
            }
        }
        rows
    }

    fn directory_rows(
        &self,
        section: &SectionNode,
        directory: &Directory,
        depth: usize,
        checks: &[Check],
        collapsed: &BTreeSet<String>,
        rows: &mut Vec<Row>,
    ) {
        for child in &directory.directories {
            let id = directory_id(section.section, &child.path);
            let (check, chosen) = summed(checks, child.under.clone());
            let expanded = !collapsed.contains(&id);
            rows.push(Row {
                id,
                depth,
                what: RowKind::Directory {
                    name: child.name.clone(),
                },
                check,
                expanded,
                files: child.under.len(),
                chosen,
            });
            if expanded {
                self.directory_rows(section, child, depth + 1, checks, collapsed, rows);
            }
        }
        for &position in &directory.files {
            let change = section.files[position];
            rows.push(Row {
                id: file_id(&self.changes[change].in_project),
                depth,
                what: RowKind::File { change },
                check: checks[position],
                expanded: false,
                files: 1,
                chosen: usize::from(checks[position] != Check::Unchecked),
            });
        }
    }

    /// The changes under a row: a file, every file of a directory or of a section.
    pub fn changes_under(&self, id: &str) -> Vec<&Change> {
        for section in &self.sections {
            let of = |positions: Range<usize>| {
                let files = section.files[positions].iter();
                files.map(|&index| &self.changes[index]).collect()
            };
            if section.section.id() == id {
                return of(0..section.files.len());
            }
            if let Some(directory) = section.root.find(section.section, id) {
                return of(directory.under.clone());
            }
        }
        let path = id.strip_prefix("file:");
        path.and_then(|path| self.change(path))
            .into_iter()
            .collect()
    }
}

/// The directories of a path and its name; a directory of untracked files keeps its `/` in the name.
fn split(path: &str) -> (Vec<&str>, &str) {
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    match trimmed.rsplit_once('/') {
        Some((parents, _)) => (parents.split('/').collect(), &path[parents.len() + 1..]),
        None => (Vec::new(), path),
    }
}

/// The check of the files at `positions` and how many of them are chosen.
fn summed(checks: &[Check], positions: Range<usize>) -> (Check, usize) {
    let checks = &checks[positions];
    let chosen = checks
        .iter()
        .filter(|check| **check != Check::Unchecked)
        .count();
    let all = checks.iter().all(|check| *check == Check::Checked);
    let check = match (all, chosen) {
        (true, _) if !checks.is_empty() => Check::Checked,
        (_, 0) => Check::Unchecked,
        _ => Check::Partial,
    };
    (check, chosen)
}

impl Directory {
    fn put(&mut self, parents: &[&str], position: usize) {
        let Some((first, rest)) = parents.split_first() else {
            self.files.push(position);
            return;
        };
        let at = match self
            .directories
            .iter()
            .position(|child| child.name == *first)
        {
            Some(at) => at,
            None => {
                let path = match self.path.is_empty() {
                    true => (*first).to_owned(),
                    false => format!("{}/{first}", self.path),
                };
                self.directories.push(Directory {
                    name: (*first).to_owned(),
                    path,
                    ..Directory::default()
                });
                self.directories.len() - 1
            }
        };
        self.directories[at].put(rest, position);
    }

    /// Sorts, joins the directories that have one directory and no files with it, and says which files are
    /// under each: they come in the order of the paths, so a directory has a range of them.
    fn finish(&mut self, files: &[usize], changes: &[Change]) -> Range<usize> {
        for child in &mut self.directories {
            while child.files.is_empty() && child.directories.len() == 1 {
                let only = child.directories.remove(0);
                child.name = format!("{}/{}", child.name, only.name);
                child.path = only.path;
                child.directories = only.directories;
                child.files = only.files;
            }
        }
        self.directories.sort_by(|a, b| a.name.cmp(&b.name));
        let name = |position: &usize| split(&changes[files[*position]].in_project).1.to_owned();
        self.files.sort_by_key(name);
        let (mut low, mut high) = (usize::MAX, 0);
        for child in &mut self.directories {
            let under = child.finish(files, changes);
            low = low.min(under.start);
            high = high.max(under.end);
        }
        for &position in &self.files {
            low = low.min(position);
            high = high.max(position + 1);
        }
        self.under = match low {
            usize::MAX => 0..0,
            low => low..high,
        };
        self.under.clone()
    }

    fn find(&self, section: Section, id: &str) -> Option<&Directory> {
        for child in &self.directories {
            if directory_id(section, &child.path) == id {
                return Some(child);
            }
            if let Some(found) = child.find(section, id) {
                return Some(found);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: Kind) -> Change {
        Change {
            path: path.into(),
            in_project: path.into(),
            kind,
        }
    }

    fn shown(rows: &Rows) -> Vec<String> {
        rows.rows
            .iter()
            .map(|row| {
                let check = match row.check {
                    Check::Checked => "[x]",
                    Check::Unchecked => "[ ]",
                    Check::Partial => "[-]",
                };
                let what = match &row.what {
                    RowKind::Section(section) => {
                        format!("{section:?} {}/{}", row.chosen, row.files)
                    }
                    RowKind::Directory { name } => format!("{name}/ {}/{}", row.chosen, row.files),
                    RowKind::File { change } => format!("{}", change),
                };
                format!("{}{check} {what}", "  ".repeat(row.depth))
            })
            .collect()
    }

    /// GIT-2: two sections, directories first, a directory with one directory in it shown with it, untracked
    /// files not chosen, the counts of what is chosen.
    #[test]
    fn git2_the_tree_has_the_changes_by_directories_in_two_sections() {
        let tree = Tree::new(vec![
            change("src/core/b.ts", Kind::Modified),
            change("src/core/a.ts", Kind::Added),
            change("README.md", Kind::Deleted),
            change("src/ui/x.ts", Kind::Modified),
            change("new/", Kind::Untracked),
            change("src/core/n.ts", Kind::Untracked),
        ]);
        let rows = tree.rows(&Choice::default(), false, &BTreeSet::new());
        let paths: Vec<&str> = tree
            .changes()
            .iter()
            .map(|c| c.in_project.as_str())
            .collect();
        assert_eq!(
            paths,
            [
                "README.md",
                "new/",
                "src/core/a.ts",
                "src/core/b.ts",
                "src/core/n.ts",
                "src/ui/x.ts"
            ]
        );
        assert_eq!(
            shown(&rows),
            [
                "[x] Changes 4/4",
                "  [x] src/ 3/3",
                "    [x] core/ 2/2",
                "      [x] 2",
                "      [x] 3",
                "    [x] ui/ 1/1",
                "      [x] 5",
                "  [x] 0",
                "[ ] Untracked 0/2",
                "  [ ] src/core/ 0/1",
                "    [ ] 4",
                "  [ ] 1",
            ]
        );
        assert_eq!((rows.chosen, rows.total), (4, 6));
        let collapsed = BTreeSet::from(["directory:section:changes:src/core".to_owned()]);
        let rows = tree.rows(&Choice::default(), false, &collapsed);
        assert_eq!(rows.rows.len(), 10, "{:?}", shown(&rows));
        let under = tree.changes_under("directory:section:changes:src");
        let under: Vec<&str> = under.iter().map(|c| c.in_project.as_str()).collect();
        assert_eq!(under, ["src/core/a.ts", "src/core/b.ts", "src/ui/x.ts"]);
        let all = tree.changes_under("section:untracked");
        assert_eq!(all.len(), 2);
        assert_eq!(tree.changes_under("file:new/").len(), 1);
    }

    /// GIT-2: a directory is checked, unchecked or partly by its files.
    #[test]
    fn git2_a_directory_has_three_states() {
        let tree = Tree::new(vec![
            change("a/x.ts", Kind::Modified),
            change("a/y.ts", Kind::Modified),
        ]);
        let mut choice = Choice::default();
        choice.set(&tree.changes()[0], false);
        let rows = tree.rows(&choice, false, &BTreeSet::new());
        assert_eq!(rows.rows[1].check, Check::Partial);
        choice.set(&tree.changes()[1], false);
        let rows = tree.rows(&choice, false, &BTreeSet::new());
        assert_eq!(rows.rows[1].check, Check::Unchecked);
        assert_eq!(rows.chosen, 0);
    }
}
