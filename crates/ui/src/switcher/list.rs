//! The list of projects without its look (UI-9, docs/decisions/0048): Open… first; the open projects in their order, the
//! one of the window marked, the ones that wait for the person too (REL-3); the recent projects that are not open, the
//! last one first, the ones whose directory is gone marked and not chosen.
//!
//! Typing looks for a project by its name and its path: the projects whose name matches come before the ones whose path
//! only matches, and among equal ones the one opened last comes first.

use std::path::{Path, PathBuf};

use rust_i18n::t;
use webcyclone_core::fuzzy_score;

use crate::projects::{
    OpenProject,
    titles::{Names, name_of},
};

/// What the disk says about the directory of a project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The directory is there.
    pub is_there: bool,
    /// The branch of the repository of the directory, if it has one: its name, or the short hash of a commit.
    pub branch: Option<String>,
}

/// A project of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub root: PathBuf,
    /// The window of an open project, also of one that waits.
    pub window: Option<String>,
    /// The name of the directory: the badge.
    pub name: String,
    /// What the row calls it: the title of its window for an open project, else the name.
    pub title: String,
    /// Where it is, the home directory as `~`.
    pub path: String,
    /// The project of the window over which the list is open.
    pub is_current: bool,
    /// The place in the list of recent projects, the last opened first; the open projects it does not have come after
    /// it.
    pub recency: usize,
    /// What the disk said, once it did in time.
    pub look: Option<Look>,
}

impl Row {
    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub(crate) fn is_gone(&self) -> bool {
        !self.is_open() && self.look.as_ref().is_some_and(|look| !look.is_there)
    }

    pub(crate) fn branch(&self) -> Option<&str> {
        self.look.as_ref()?.branch.as_deref()
    }

    /// What the row says of the project besides its name.
    pub(crate) fn mark(&self, searching: bool) -> Option<String> {
        let mark = if self.is_current {
            t!("project_list.current")
        } else if self.is_open() && searching {
            t!("project_list.open")
        } else if self.is_gone() {
            t!("project_list.gone")
        } else {
            return None;
        };
        Some(mark.into_owned())
    }

    /// What a screen reader says and a test sees.
    pub(crate) fn label(&self, searching: bool) -> String {
        let mut label = t!("project_list.row", name = self.title, path = self.path).into_owned();
        if let Some(branch) = self.branch() {
            label = t!("project_list.row_with_branch", row = label, branch = branch).into_owned();
        }
        match self.mark(searching) {
            Some(mark) => format!("{label} ({mark})"),
            None => label,
        }
    }
}

/// What a line of the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// Open…: asks the system for a directory.
    Open,
    /// A row of [`List::rows`].
    Project(usize),
}

/// A line of the list, under its heading when it is the first of a part of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub heading: Option<String>,
    pub entry: Entry,
}

/// The list as it is shown for a query.
#[derive(Debug, Default)]
pub(crate) struct List {
    pub rows: Vec<Row>,
    query: String,
    pub lines: Vec<Line>,
    /// The highlighted line: the one Enter chooses.
    pub selected: Option<usize>,
    /// What was wrong with the file of the recent projects when it was read.
    problem: Option<String>,
    /// The window has a button Open Project… of its own beside the list.
    has_no_open: bool,
}

impl List {
    /// The projects are called as the person says (UI-10). A window that is open has its title already.
    pub(crate) fn call_as(&mut self, names: &Names) {
        for row in &mut self.rows {
            if let Some((_, name)) = names.iter().find(|(root, _)| *root == row.root) {
                row.name.clone_from(name);
                if row.window.is_none() {
                    row.title.clone_from(name);
                }
            }
        }
        let query = std::mem::take(&mut self.query);
        self.find(&query);
    }

    /// The list over the window `here`: the open projects in their order, then the recent ones that are not open.
    pub(crate) fn new(
        here: &str,
        open: Vec<OpenProject>,
        recent: Vec<PathBuf>,
        problem: Option<String>,
    ) -> Self {
        let shown = |root: &Path| crate::shell::title_bar::home_relative(root);
        let mut rows = Vec::new();
        let mut roots = Vec::new();
        for (place, project) in open.into_iter().enumerate() {
            let recency = recent.iter().position(|known| *known == project.root);
            rows.push(Row {
                name: name_of(&project.root),
                path: shown(&project.root),
                title: project.title,
                is_current: project.key == here,
                window: Some(project.key),
                recency: recency.unwrap_or(recent.len() + place),
                look: None,
                root: project.root.clone(),
            });
            roots.push(project.root);
        }
        for (recency, root) in recent.into_iter().enumerate() {
            if roots.contains(&root) {
                continue;
            }
            rows.push(Row {
                name: name_of(&root),
                title: name_of(&root),
                path: shown(&root),
                window: None,
                is_current: false,
                recency,
                look: None,
                root,
            });
        }
        let mut list = Self {
            rows,
            problem,
            ..Self::default()
        };
        list.find("");
        list
    }

    /// The same without the line Open….
    pub(crate) fn without_open(mut self) -> Self {
        self.has_no_open = true;
        self.find("");
        self
    }

    /// The list goes on from the one before, whose projects were others: with what the disk said of the ones that are in
    /// both, the query and the place of the highlight.
    pub(crate) fn go_on(&mut self, before: &Self) {
        for row in &mut self.rows {
            let known = before.rows.iter().find(|known| known.root == row.root);
            row.look = known.and_then(|known| known.look.clone());
        }
        self.find(&before.query);
        let last = self.lines.len().saturating_sub(1);
        let place = before.selected.map(|line| line.min(last));
        self.selected = place
            .filter(|&line| self.can_choose(line))
            .or(self.selected);
    }

    pub(crate) fn is_searching(&self) -> bool {
        !self.query.is_empty()
    }

    /// The disk said this about the project of a row. The highlighted line stays, unless it cannot be chosen now.
    pub(crate) fn saw(&mut self, row: usize, look: Look) {
        let Some(found) = self.rows.get_mut(row) else {
            return;
        };
        found.look = Some(look);
        let selected = self.selected.filter(|&line| self.can_choose(line));
        self.selected = selected.or_else(|| self.first());
    }

    pub(crate) fn can_choose(&self, line: usize) -> bool {
        self.lines.get(line).is_some_and(|line| match line.entry {
            Entry::Open => true,
            Entry::Project(row) => !self.rows[row].is_gone(),
        })
    }

    /// The lines for a query, and the one to highlight.
    pub(crate) fn find(&mut self, query: &str) {
        self.query = query.trim().to_owned();
        self.lines = match self.is_searching() {
            true => self.found(),
            false => self.everything(),
        };
        self.selected = self.first();
    }

    /// Without a query: Open…, the open projects, the recent ones.
    fn everything(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        if !self.has_no_open {
            lines.push(Line {
                heading: None,
                entry: Entry::Open,
            });
        }
        for (is_open, heading) in [
            (true, t!("project_list.open_projects")),
            (false, t!("project_list.recent_projects")),
        ] {
            let mut heading = Some(heading.into_owned());
            for (row, _) in self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.is_open() == is_open)
            {
                lines.push(Line {
                    heading: heading.take(),
                    entry: Entry::Project(row),
                });
            }
        }
        lines
    }

    /// With a query: the projects whose name matches, then the ones whose path matches, the last opened first among
    /// equals.
    fn found(&self) -> Vec<Line> {
        let kind = |row: &Row| {
            let named = fuzzy_score(&self.query, &row.title).map(|_| 0);
            named.or_else(|| fuzzy_score(&self.query, &row.path).map(|_| 1))
        };
        let rows = self.rows.iter().enumerate();
        let mut found: Vec<(u8, usize, usize)> = rows
            .filter_map(|(index, row)| Some((kind(row)?, row.recency, index)))
            .collect();
        found.sort_unstable();
        let lines = found.into_iter().map(|(_, _, row)| Line {
            heading: None,
            entry: Entry::Project(row),
        });
        lines.collect()
    }

    /// The first project other than the one of the window — the list is most often opened to go to another one —, else
    /// the first line that can be chosen: Open… without a query, the project of the window with one.
    fn first(&self) -> Option<usize> {
        let is_other = |line: &usize| match self.lines[*line].entry {
            Entry::Open => false,
            Entry::Project(row) => !self.rows[row].is_gone() && !self.rows[row].is_current,
        };
        let mut lines = 0..self.lines.len();
        lines
            .clone()
            .find(is_other)
            .or_else(|| lines.find(|&line| self.can_choose(line)))
    }

    /// Moves the highlight by `by` lines that can be chosen, around the ends for one line.
    pub(crate) fn step(&mut self, by: isize) {
        let lines: Vec<usize> = (0..self.lines.len())
            .filter(|&line| self.can_choose(line))
            .collect();
        let count = lines.len() as isize;
        if count == 0 {
            return;
        }
        let at = lines.iter().position(|&line| Some(line) == self.selected);
        let next = match at {
            None => 0,
            Some(at) if by.abs() == 1 => (at as isize + by).rem_euclid(count),
            Some(at) => (at as isize + by).clamp(0, count - 1),
        };
        self.selected = Some(lines[next as usize]);
    }

    /// Why there is nothing to choose, or what is wrong with the file of the recent projects.
    pub(crate) fn note(&self) -> Option<String> {
        if let Some(problem) = &self.problem {
            return Some(t!("project_list.unreadable", reason = problem).into_owned());
        }
        match (self.rows.is_empty(), self.is_searching()) {
            (_, true) if self.lines.is_empty() => Some(t!("project_list.nothing").into_owned()),
            (true, false) => Some(t!("project_list.none").into_owned()),
            _ => None,
        }
    }

    pub(crate) fn label(&self, line: &Line) -> String {
        match line.entry {
            Entry::Open => t!("project_list.open_directory").into_owned(),
            Entry::Project(row) => self.rows[row].label(self.is_searching()),
        }
    }

    /// The lines as a screen reader says them, a heading as `# Heading`: for the tests.
    pub(crate) fn labels(&self) -> Vec<String> {
        let mut shown = Vec::new();
        for line in &self.lines {
            shown.extend(line.heading.as_ref().map(|heading| format!("# {heading}")));
            shown.push(self.label(line));
        }
        shown
    }

    /// The line that Enter chooses now, as [`Self::labels`] has it: for the tests.
    pub(crate) fn highlighted(&self) -> Option<String> {
        self.lines.get(self.selected?).map(|line| self.label(line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(key: &str, root: &str) -> OpenProject {
        OpenProject {
            key: key.into(),
            root: root.into(),
            title: name_of(Path::new(root)),
        }
    }

    fn list() -> List {
        List::new(
            "1",
            vec![open("1", "/w/alpha"), open("2", "/w/beta")],
            ["/w/gamma", "/w/beta", "/x/betamax", "/w/alpha"]
                .map(PathBuf::from)
                .into(),
            None,
        )
    }

    /// UI-9: Open… first, the open projects in their order with the one of the window marked, then the recent ones that
    /// are not open, the last one first; Enter goes to the other open project.
    #[test]
    fn rs3_ui9_the_list_has_the_open_projects_in_order_then_the_recent_ones() {
        let mut list = list();
        let all = [
            "Open…",
            "# Open Projects",
            "alpha — /w/alpha (this window)",
            "beta — /w/beta",
            "# Recent Projects",
            "gamma — /w/gamma",
            "betamax — /x/betamax",
        ];
        assert_eq!(list.labels(), all);
        assert_eq!(list.highlighted().as_deref(), Some("beta — /w/beta"));
        // Round, past the headings.
        for expected in ["gamma", "betamax", "Open…", "alpha", "beta"] {
            list.step(1);
            let highlighted = list.highlighted().unwrap();
            assert!(highlighted.starts_with(expected), "{highlighted}");
        }
        list.step(-10);
        assert_eq!(list.highlighted().as_deref(), Some("Open…"));
    }

    /// UI-9: the projects whose name matches come before the ones whose path only does, the last opened first among
    /// equals; a project that is open says so.
    #[test]
    fn rs3_ui9_typing_finds_names_before_paths_the_last_opened_first() {
        let mut list = List::new(
            "1",
            vec![open("1", "/w/alpha"), open("2", "/w/server")],
            ["/server/one", "/w/web-server", "/w/server"]
                .map(PathBuf::from)
                .into(),
            None,
        );
        list.find(" server ");
        let found = [
            "web-server — /w/web-server",
            "server — /w/server (open)",
            "one — /server/one",
        ];
        assert_eq!(list.labels(), found);
        assert_eq!(list.highlighted().as_deref(), Some(found[0]));
        list.find("alpha");
        let current = "alpha — /w/alpha (this window)";
        assert_eq!(list.highlighted().as_deref(), Some(current), "nothing else");
        list.find("nothing like it");
        assert_eq!((list.labels().len(), list.highlighted()), (0, None));
        assert_eq!(list.note().as_deref(), Some("No project matches"));
    }

    /// UI-9: a project whose directory is gone is marked and not chosen; an open one is never gone. An answer of the disk
    /// keeps the highlight, unless its line cannot be chosen any more.
    #[test]
    fn rs3_ui9_a_project_that_is_not_on_the_disk_is_marked_and_not_chosen() {
        let mut list = list();
        let gone = Look::default;
        list.find("max");
        list.saw(3, gone());
        let label = "betamax — /x/betamax (not on the disk)";
        assert_eq!(list.labels(), [label]);
        assert_eq!(list.highlighted(), None);
        list.step(1);
        assert_eq!(list.highlighted(), None);

        list.find("");
        list.step(1);
        assert_eq!(list.highlighted().as_deref(), Some("gamma — /w/gamma"));
        let there = Look {
            is_there: true,
            branch: Some("main".into()),
        };
        list.saw(2, there);
        let with_branch = "gamma — /w/gamma — main";
        assert_eq!(list.highlighted().as_deref(), Some(with_branch));
        list.saw(2, gone());
        assert_eq!(list.highlighted().as_deref(), Some("beta — /w/beta"));
        list.saw(1, gone());
        assert_eq!(
            list.highlighted().as_deref(),
            Some("beta — /w/beta"),
            "it is open"
        );
    }

    /// UI-9: without a project the list says so, and Open… can be chosen; a file that cannot be read is said.
    #[test]
    fn rs3_ui9_the_list_says_why_there_is_nothing_to_choose() {
        let list = List::new("welcome", Vec::new(), Vec::new(), None);
        assert_eq!(list.labels(), ["Open…"]);
        assert_eq!(list.highlighted().as_deref(), Some("Open…"));
        assert_eq!(list.note().as_deref(), Some("No project was opened yet"));
        let list = List::new("welcome", Vec::new(), Vec::new(), Some("line 3".into()));
        assert!(list.note().unwrap().contains("(line 3)"));
        assert_eq!(self::list().note(), None);
    }
}
