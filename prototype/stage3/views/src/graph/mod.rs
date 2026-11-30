//! The log graph without GPUI: a synthetic history, the layout of its lines, the filters (GIT-6). In the
//! product this is the part of the plugin `git` that has no GPUI: it runs in the background and gives
//! the view ready rows.

pub mod history;
pub mod layout;

use std::ops::Range;

use history::{History, RefKind};
use layout::{Graph, Layout};

/// What the list shows: all commits or a part of them, with the graph of what it shows.
pub struct Shown {
    /// Places in the history, in the order of the list.
    pub commits: Vec<u32>,
    /// `None` when the part is not closed under parents, such as the commits of one author: the list
    /// is flat then.
    pub graph: Option<Graph>,
}

impl Shown {
    pub fn len(&self) -> usize {
        self.commits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commits.is_empty()
    }
}

/// The whole history with its graph, by parts of `chunk` commits; `each` is told the time of each part.
pub fn lay_out_all(history: &History, chunk: usize, each: impl FnMut(Range<usize>)) -> Shown {
    lay_out(history, chunk, Layout::default(), each)
}

/// The same with lanes as segments ([`Layout::compact`]).
pub fn lay_out_compact(history: &History, chunk: usize, each: impl FnMut(Range<usize>)) -> Shown {
    lay_out(history, chunk, Layout::compact(), each)
}

fn lay_out(
    history: &History,
    chunk: usize,
    mut layout: Layout,
    mut each: impl FnMut(Range<usize>),
) -> Shown {
    let mut start = 0;
    while start < history.len() {
        let end = (start + chunk).min(history.len());
        for commit in start..end {
            layout.push(commit as u32, history.parents(commit));
        }
        each(start..end);
        start = end;
    }
    layout.finish();
    Shown {
        commits: (0..history.len() as u32).collect(),
        graph: Some(layout.graph),
    }
}

/// The commits reachable from a ref (the branch filter): closed under parents, so the graph is the same
/// layout over them, with the places of the part.
pub fn branch(history: &History, head: u32) -> Shown {
    let mut reachable = vec![false; history.len()];
    let mut stack = vec![head];
    while let Some(commit) = stack.pop() {
        if std::mem::replace(&mut reachable[commit as usize], true) {
            continue;
        }
        stack.extend(history.parents(commit as usize));
    }
    let commits: Vec<u32> = (0..history.len() as u32)
        .filter(|&commit| reachable[commit as usize])
        .collect();
    let mut place = vec![u32::MAX; history.len()];
    for (index, &commit) in commits.iter().enumerate() {
        place[commit as usize] = index as u32;
    }
    let mut layout = Layout::compact();
    let mut parents = Vec::new();
    for (index, &commit) in commits.iter().enumerate() {
        parents.clear();
        parents.extend(
            history
                .parents(commit as usize)
                .iter()
                .map(|&p| place[p as usize]),
        );
        layout.push(index as u32, &parents);
    }
    layout.finish();
    Shown {
        commits,
        graph: Some(layout.graph),
    }
}

/// The commits of one author: a flat list.
pub fn author(history: &History, author: u16) -> Shown {
    let commits = (0..history.len() as u32)
        .filter(|&commit| history.commits[commit as usize].author == author)
        .collect();
    Shown {
        commits,
        graph: None,
    }
}

/// The head of a local branch by its name.
pub fn head_of(history: &History, name: &str) -> Option<u32> {
    let found = history
        .refs
        .iter()
        .find(|r| r.name == name && matches!(r.kind, RefKind::Local | RefKind::Head));
    found.map(|r| r.commit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use history::{Shape, generate};

    #[test]
    fn git6_the_branch_filter_keeps_its_commits_with_a_graph() {
        let history = generate(Shape {
            commits: 3_000,
            open_branches: 24,
            seed: 7,
        });
        let all = lay_out_all(&history, 500, |_| {});
        assert_eq!(all.len(), 3_000);
        let main = head_of(&history, "HEAD").expect("HEAD");
        let shown = branch(&history, main);
        assert!(shown.len() < history.len(), "{}", shown.len());
        let graph = shown.graph.as_ref().expect("graph");
        assert_eq!(graph.rows.len(), shown.len());
        let author = author(&history, 0);
        assert!(author.graph.is_none() && !author.is_empty());
    }

    /// The same rows whether the commits come at once or by parts.
    #[test]
    fn git6_the_layout_by_parts_is_the_layout_at_once() {
        let history = generate(Shape {
            commits: 2_000,
            open_branches: 24,
            seed: 11,
        });
        let whole = lay_out_all(&history, 2_000, |_| {});
        let parts = lay_out_all(&history, 7, |_| {});
        let (whole, parts) = (whole.graph.unwrap(), parts.graph.unwrap());
        assert_eq!(whole.rows, parts.rows);
        assert_eq!(whole.edges, parts.edges);
    }
}
