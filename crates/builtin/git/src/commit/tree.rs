//! The tree of the window Commit (GIT-2): the changes in two sections — the changes of the repository and the
//! untracked files — and its rows as they are shown, with what is chosen. No GPUI: the view draws the rows it is
//! given, a few dozen of them a frame, also when there are thousands.
//!
//! The rows are a list by default: in each section its files by name, each with its directory beside it (UI-27,
//! decision 58 of docs/plans/stage-6b.md); grouped by directory they are the tree of the directories of step 6 of
//! stage 3. The tree is made when the statuses come, on the task of the plugin; the rows are made again when the
//! choice, what is collapsed or the grouping changes, in one walk over the files (`docs/decisions/0058`, 0153).

use std::{cmp::Ordering, collections::BTreeSet, ops::Range};

use super::{Change, Kind, choice::Check, choice::Choice, lists::Lists};

/// A section of the tree. The changes have one for each changelist (G37): the ids of their rows tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// The files with conflicts, over everything else: nothing is committed before they are resolved (GT-154).
    Conflicts,
    /// The changes of the files of the repository.
    Changes,
    /// The files git does not track: not chosen until the user chooses them.
    Untracked,
    /// The files of the last commit, while it is amended (G38).
    Amended,
    /// What the repository ignores, when the person wants to see it: nothing to choose (G6).
    Ignored,
}

impl Section {
    pub fn id(self) -> &'static str {
        match self {
            Self::Conflicts => "section:conflicts",
            Self::Changes => "section:changes",
            Self::Untracked => "section:untracked",
            Self::Amended => "section:amended",
            Self::Ignored => "section:ignored",
        }
    }

    fn of(kind: &Kind) -> Self {
        match kind {
            Kind::Untracked => Self::Untracked,
            Kind::Conflicted => Self::Conflicts,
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
    /// Of its row.
    id: String,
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
    /// A file of the last commit; its paths are the ones of the repository.
    Amended {
        change: Change,
    },
    /// A path of the project that the repository ignores; a directory ends with `/`.
    Ignored {
        path: String,
    },
    /// Another repository of the project with its changes; `waits`: a merge or a rebase waits there (G51).
    Repository {
        name: String,
        waits: bool,
    },
    /// A file of another repository.
    Elsewhere {
        change: Change,
    },
}

impl RowKind {
    /// Nothing is under the row.
    pub fn is_leaf(&self) -> bool {
        !matches!(
            self,
            Self::Section(_) | Self::Directory { .. } | Self::Repository { .. }
        )
    }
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

fn directory_id(section: &str, path: &str) -> String {
    format!("directory:{section}:{path}")
}

impl Tree {
    /// The tree of the changes; their order does not matter.
    pub fn new(changes: Vec<Change>) -> Self {
        Self::with_lists(changes, &Lists::default())
    }

    /// The same with the changes in their lists. One of several lists is there without a file too: files go into it.
    pub fn with_lists(mut changes: Vec<Change>, lists: &Lists) -> Self {
        changes.sort_by(|a, b| a.in_project.cmp(&b.in_project));
        let mut sections = Vec::new();
        let of_the_lists = lists.all().iter();
        let of_the_lists = of_the_lists.map(|list| (Section::Changes, list.row(), Some(list.id)));
        let of_none = |section: Section| (section, section.id().to_owned(), None);
        let all = [of_none(Section::Conflicts)].into_iter();
        let all = all.chain(of_the_lists).chain([of_none(Section::Untracked)]);
        for (section, id, list) in all {
            let is_in = |change: &Change| {
                let is_of_the_list = list.is_none_or(|id| lists.list_of(&change.in_project) == id);
                Section::of(&change.kind) == section && is_of_the_list
            };
            let files: Vec<usize> = (0..changes.len())
                .filter(|&index| is_in(&changes[index]))
                .collect();
            if files.is_empty() && !(list.is_some() && lists.are_several()) {
                continue;
            }
            let mut root = Directory::default();
            for (position, &index) in files.iter().enumerate() {
                let (parents, _) = split(&changes[index].in_project);
                root.put(&parents, position);
            }
            root.finish(&files, &changes);
            sections.push(SectionNode {
                id,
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
    /// `grouped`: the files of a section under its directories; else in a list by their names.
    pub fn rows(
        &self,
        choice: &Choice,
        locked: bool,
        collapsed: &BTreeSet<String>,
        grouped: bool,
    ) -> Rows {
        let mut rows = Rows::default();
        for section in &self.sections {
            let checks: Vec<Check> = section
                .files
                .iter()
                .map(|&index| choice.check(&self.changes[index], locked))
                .collect();
            let (check, chosen) = summed(&checks, 0..checks.len());
            let id = section.id.clone();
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
            match (expanded, grouped) {
                (false, _) => {}
                (true, true) => self.directory_rows(
                    section,
                    &section.root,
                    1,
                    &checks,
                    collapsed,
                    &mut rows.rows,
                ),
                (true, false) => self.list_rows(section, &checks, &mut rows.rows),
            }
        }
        rows
    }

    /// The files of a section in a list: by name, then by directory, as the reference lists them without grouping.
    fn list_rows(&self, section: &SectionNode, checks: &[Check], rows: &mut Vec<Row>) {
        let mut positions: Vec<usize> = (0..section.files.len()).collect();
        positions.sort_by(|a, b| {
            let path =
                |position: &usize| self.changes[section.files[*position]].in_project.as_str();
            by_name(path(a), path(b))
        });
        for position in positions {
            let change = section.files[position];
            rows.push(Row {
                id: file_id(&self.changes[change].in_project),
                depth: 1,
                what: RowKind::File { change },
                check: checks[position],
                expanded: false,
                files: 1,
                chosen: usize::from(checks[position] != Check::Unchecked),
            });
        }
    }

    /// The ids of every section and directory that can be collapsed: Collapse All collapses them all.
    pub fn collapsible(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for section in &self.sections {
            ids.push(section.id.clone());
            section.root.collect_ids(&section.id, &mut ids);
        }
        ids
    }

    /// The ids of the section and the directories a file is under: Select Opened File expands them.
    pub fn parents_of(&self, in_project: &str) -> Vec<String> {
        let is_it = |index: &usize| self.changes[*index].in_project == in_project;
        let mut sections = self.sections.iter();
        let Some(node) = sections.find(|node| node.files.iter().any(is_it)) else {
            return Vec::new();
        };
        let mut ids = vec![node.id.clone()];
        node.root.ids_on_the_way(&node.id, in_project, &mut ids);
        ids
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
            let id = directory_id(&section.id, &child.path);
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

    /// The path of the project of the row of a directory.
    pub fn directory_of<'a>(&self, id: &'a str) -> Option<&'a str> {
        let row = id.strip_prefix("directory:")?;
        self.sections
            .iter()
            .find_map(|section| row.strip_prefix(section.id.as_str())?.strip_prefix(':'))
    }

    /// The changes under a row: a file, every file of a directory or of a section.
    pub fn changes_under(&self, id: &str) -> Vec<&Change> {
        for section in &self.sections {
            let of = |positions: Range<usize>| {
                let files = section.files[positions].iter();
                files.map(|&index| &self.changes[index]).collect()
            };
            if section.id == id {
                return of(0..section.files.len());
            }
            if let Some(directory) = section.root.find(&section.id, id) {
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

/// The order of a list: by name, then by directory.
pub(super) fn by_name(one: &str, other: &str) -> Ordering {
    let name = |path| split(path).1;
    name(one).cmp(name(other)).then_with(|| one.cmp(other))
}

/// The check of the files at `positions` and how many of them are chosen.
pub(super) fn summed(checks: &[Check], positions: Range<usize>) -> (Check, usize) {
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

    fn collect_ids(&self, section: &str, ids: &mut Vec<String>) {
        for child in &self.directories {
            ids.push(directory_id(section, &child.path));
            child.collect_ids(section, ids);
        }
    }

    /// The ids of the directories under this one that `path` is in.
    fn ids_on_the_way(&self, section: &str, path: &str, ids: &mut Vec<String>) {
        for child in &self.directories {
            if path.starts_with(&format!("{}/", child.path)) {
                ids.push(directory_id(section, &child.path));
                child.ids_on_the_way(section, path, ids);
            }
        }
    }

    fn find(&self, section: &str, id: &str) -> Option<&Directory> {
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
                    RowKind::Ignored { path } => path.clone(),
                    RowKind::Amended { change } => change.path.clone(),
                    RowKind::Section(section) => {
                        format!("{section:?} {}/{}", row.chosen, row.files)
                    }
                    RowKind::Directory { name } => format!("{name}/ {}/{}", row.chosen, row.files),
                    RowKind::File { change } => format!("{}", change),
                    RowKind::Repository { name, .. } => name.clone(),
                    RowKind::Elsewhere { change } => change.in_project.clone(),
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
        let rows = tree.rows(&Choice::default(), false, &BTreeSet::new(), true);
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
        let rows = tree.rows(&Choice::default(), false, &collapsed, true);
        assert_eq!(rows.rows.len(), 10, "{:?}", shown(&rows));
        let under = tree.changes_under("directory:section:changes:src");
        let under: Vec<&str> = under.iter().map(|c| c.in_project.as_str()).collect();
        assert_eq!(under, ["src/core/a.ts", "src/core/b.ts", "src/ui/x.ts"]);
        let all = tree.changes_under("section:untracked");
        assert_eq!(all.len(), 2);
        assert_eq!(tree.changes_under("file:new/").len(), 1);
    }

    /// GIT-2: a directory is checked, unchecked or partly by its files.
    /// GT-154: the files with conflicts are in a section of their own over the lists, whichever list they are of; it goes
    /// with the last of them.
    #[test]
    fn g20_gt154_the_conflicts_have_a_section() {
        let tree = Tree::new(vec![
            change("b.ts", Kind::Modified),
            change("a.ts", Kind::Conflicted),
            change("c.ts", Kind::Untracked),
        ]);
        let ids = |tree: &Tree| {
            let rows = tree.rows(&Choice::default(), true, &BTreeSet::new(), false);
            rows.rows.into_iter().map(|row| row.id).collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&tree),
            [
                "section:conflicts",
                "file:a.ts",
                "section:changes",
                "file:b.ts",
                "section:untracked",
                "file:c.ts"
            ]
        );
        assert_eq!(tree.parents_of("a.ts"), ["section:conflicts"]);
        let resolved = Tree::new(vec![change("a.ts", Kind::Modified)]);
        assert_eq!(ids(&resolved), ["section:changes", "file:a.ts"]);
    }

    #[test]
    fn git2_a_directory_has_three_states() {
        let tree = Tree::new(vec![
            change("a/x.ts", Kind::Modified),
            change("a/y.ts", Kind::Modified),
        ]);
        let mut choice = Choice::default();
        choice.set(&tree.changes()[0], false);
        let rows = tree.rows(&choice, false, &BTreeSet::new(), true);
        assert_eq!(rows.rows[1].check, Check::Partial);
        choice.set(&tree.changes()[1], false);
        let rows = tree.rows(&choice, false, &BTreeSet::new(), true);
        assert_eq!(rows.rows[1].check, Check::Unchecked);
        assert_eq!(rows.chosen, 0);
    }

    /// UI-27 (decision 58): without grouping a section lists its files by name, then by directory, one level under
    /// it, without directories; the choice and the counts are the ones of the tree; Collapse All knows every
    /// section and directory, Select Opened File the ones a file is under.
    #[test]
    fn ui27_the_list_has_the_files_by_name_without_directories() {
        let tree = Tree::new(vec![
            change("src/core/b.ts", Kind::Modified),
            change("lib/b.ts", Kind::Modified),
            change("src/a.ts", Kind::Added),
            change("README.md", Kind::Deleted),
            change("new/", Kind::Untracked),
            change("src/core/n.ts", Kind::Untracked),
        ]);
        let mut choice = Choice::default();
        choice.set(&tree.changes()[0], false);
        let rows = tree.rows(&choice, false, &BTreeSet::new(), false);
        let shown: Vec<String> = rows
            .rows
            .iter()
            .map(|row| {
                let what = match &row.what {
                    RowKind::File { change } => tree.changes()[*change].in_project.clone(),
                    RowKind::Ignored { path } => path.clone(),
                    RowKind::Amended { change } => change.path.clone(),
                    RowKind::Section(section) => {
                        format!("{section:?} {}/{}", row.chosen, row.files)
                    }
                    RowKind::Directory { name } => format!("{name}/"),
                    RowKind::Repository { name, .. } => name.clone(),
                    RowKind::Elsewhere { change } => change.in_project.clone(),
                };
                format!("{}{what}", "  ".repeat(row.depth))
            })
            .collect();
        assert_eq!(
            shown,
            [
                "Changes 3/4",
                "  README.md",
                "  src/a.ts",
                "  lib/b.ts",
                "  src/core/b.ts",
                "Untracked 0/2",
                "  src/core/n.ts",
                "  new/",
            ]
        );
        assert_eq!(
            rows.rows[1].check,
            Check::Unchecked,
            "README.md is left out"
        );
        assert_eq!((rows.chosen, rows.total), (3, 6));
        let collapsed = BTreeSet::from(["section:changes".to_owned()]);
        let rows = tree.rows(&choice, false, &collapsed, false);
        assert_eq!(rows.rows.len(), 4, "Changes is collapsed");
        assert_eq!(
            tree.collapsible(),
            [
                "section:changes",
                "directory:section:changes:lib",
                "directory:section:changes:src",
                "directory:section:changes:src/core",
                "section:untracked",
                "directory:section:untracked:src/core",
            ]
        );
        assert_eq!(
            tree.parents_of("src/core/b.ts"),
            [
                "section:changes",
                "directory:section:changes:src",
                "directory:section:changes:src/core",
            ]
        );
        assert!(tree.parents_of("nothing.ts").is_empty());
    }
}
