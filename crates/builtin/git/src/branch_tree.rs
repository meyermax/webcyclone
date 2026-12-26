//! The tree of the branches at the left of the window Git (UI-24, docs/decisions/0149), without GPUI: what is read of
//! the repository ([`Listing`]), the nodes it makes, which are open, and the rows in sight with what a search found.
//!
//! - The row of HEAD, then the groups Local, Remote — a node for each remote — and Tags, when there are tags.
//! - A name with `/` is a path of folders: `feature/login` is the branch `login` in the folder `feature`. In a folder the
//!   folders come first, then the branches, each by name.
//! - The favorite ones of a level come before its folders, and the folders with a favorite one before the others (G32).
//! - A local branch with an upstream has the numbers of the commits the upstream has and it does not (behind) and the
//!   other way round (ahead), when they were counted (`branches::COUNTING`).
//! - A search keeps the branches and tags whose name has the text, without regard to case, and the folders and groups
//!   above them, all open; the places of the text in the shown names are given for the highlight.
//!
//! A row is named by an id: a branch or a tag by its full name (`refs/heads/a`), HEAD by `HEAD`, which the filter of
//! the log takes too; a group, a remote and a folder by ids of their own, which no reference has.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    ops::Range,
};

use crate::{
    branches::{LOCAL, Local, REMOTE, Remote},
    log::select,
};

/// The full name of a tag: `refs/tags/<name>`.
pub const TAG: &str = "refs/tags/";

/// The id of the row of HEAD; the filter of the log by it shows the commits HEAD reaches.
pub const HEAD: &str = "HEAD";

/// What HEAD is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Current {
    /// On a branch, also one without commits yet: its short name.
    Branch(String),
    /// On a commit: its short id.
    Detached(String),
    /// Not read yet, or no repository.
    #[default]
    Unknown,
}

impl Current {
    pub fn branch(&self) -> Option<&str> {
        match self {
            Self::Branch(name) => Some(name),
            _ => None,
        }
    }
}

/// The references the tree shows, as the plugin read them on its thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub current: Current,
    pub local: Vec<Local>,
    pub remote: Vec<Remote>,
    /// The names of the remotes of the configuration, also the ones without branches yet.
    pub remotes: Vec<String>,
    /// Short: `v1.0`.
    pub tags: Vec<String>,
    /// The full names of the ones a person wants first ([`crate::branch_options`]).
    pub favorites: BTreeSet<String>,
    /// Only these branches are shown, full names, and the current one (`crate::branches_together`).
    pub mine: Option<BTreeSet<String>>,
}

/// A group of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Local,
    Remote,
    Tags,
}

impl Group {
    fn id(self) -> &'static str {
        match self {
            Self::Local => "group:local",
            Self::Remote => "group:remote",
            Self::Tags => "group:tags",
        }
    }
}

/// What a reference is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefKind {
    Local {
        current: bool,
        /// Short: `origin/main`.
        upstream: Option<String>,
        /// Behind, ahead.
        counts: Option<(u32, u32)>,
    },
    Remote,
    Tag,
}

/// What a row is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKind {
    Head,
    Group(Group),
    /// A remote under the group Remote.
    Remote,
    Folder,
    Ref(RefKind),
}

/// A row in sight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// See the module.
    pub id: String,
    pub depth: usize,
    /// The name it shows: the last part of the name of a reference, the name of a folder or a remote; empty for
    /// HEAD and the groups, whose words are the view's.
    pub label: String,
    pub kind: RowKind,
    /// `None`: it has nothing below it.
    pub expanded: Option<bool>,
    /// Where the label has the text of the search, in bytes.
    pub matches: Vec<Range<usize>>,
    /// The id of the row it is in; `None` at the top.
    pub parent: Option<String>,
}

impl Row {
    /// Whether the log can show the commits of the row: a reference or HEAD.
    pub fn is_ref(&self) -> bool {
        matches!(self.kind, RowKind::Ref(_) | RowKind::Head)
    }
}

/// A folder or a reference under a group, by the parts of its name.
#[derive(Default)]
struct Trie {
    folders: BTreeMap<String, Trie>,
    /// The last part of the name, the full name, what it is; by the last part.
    refs: Vec<(String, String, RefKind)>,
}

impl Trie {
    fn put(&mut self, name: &str, full: String, kind: RefKind) {
        let mut parts: Vec<&str> = name.split('/').collect();
        let last = parts.pop().unwrap_or_default();
        let mut node = self;
        for part in parts {
            node = node.folders.entry(part.to_owned()).or_default();
        }
        node.refs.push((last.to_owned(), full, kind));
    }

    /// Whether a reference in it, at any depth, is such a one.
    fn has(&self, is: &impl Fn(&String) -> bool) -> bool {
        self.refs.iter().any(|(_, full, _)| is(full))
            || self.folders.values().any(|inner| inner.has(is))
    }
}

/// The tree: its nodes, which are open, what is searched.
#[derive(Default)]
pub struct Tree {
    refs: Listing,
    /// The ids of the nodes that are open.
    open: HashSet<String>,
    /// The ids of the nodes that were there before: a new one is open or not by [`opens_at_first`].
    seen: HashSet<String>,
    query: String,
    rows: Vec<Row>,
}

/// Whether a node that comes is open: the groups and the remotes are, the folders are not — except the ones of the
/// current branch, so that it is in sight.
fn opens_at_first(id: &str, current_folders: &[String]) -> bool {
    match id {
        "group:local" | "group:remote" => true,
        "group:tags" => false,
        id if id.starts_with("remote:") => true,
        id => current_folders.iter().any(|folder| folder == id),
    }
}

impl Tree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn refs(&self) -> &Listing {
        &self.refs
    }

    /// Takes what was read: the nodes that are new are open or not as at first, the others as they were.
    pub fn set_refs(&mut self, refs: Listing) {
        self.refs = refs;
        let current_folders = self.current_folders();
        for id in self.expandable_ids() {
            if self.seen.insert(id.clone()) && opens_at_first(&id, &current_folders) {
                self.open.insert(id);
            }
        }
        self.lay_out();
    }

    /// The text to search; empty for none.
    pub fn set_query(&mut self, query: &str) {
        let query = query.trim().to_owned();
        if query != self.query {
            self.query = query;
            self.lay_out();
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }

    /// Opens or closes a node; `false` when it has nothing below it or is not in sight. While a search is typed
    /// every node is open.
    pub fn set_open(&mut self, id: &str, open: bool) -> bool {
        let expandable = self
            .rows
            .iter()
            .any(|row| row.id == id && row.expanded.is_some());
        if !expandable || !self.query.is_empty() {
            return false;
        }
        let changed = match open {
            true => self.open.insert(id.to_owned()),
            false => self.open.remove(id),
        };
        if changed {
            self.lay_out();
        }
        changed
    }

    /// Expand All: every node.
    pub fn open_all(&mut self) {
        self.open = self.expandable_ids().into_iter().collect();
        self.lay_out();
    }

    /// Collapse All: every node.
    pub fn close_all(&mut self) {
        self.open.clear();
        self.lay_out();
    }

    /// Opens the folders and the group above a reference, so that its row is in sight; `false` without it.
    pub fn reveal(&mut self, full: &str) -> bool {
        if full == HEAD {
            return true;
        }
        let Some(parents) = self.parents_of(full) else {
            return false;
        };
        let mut changed = false;
        for parent in parents {
            changed |= self.open.insert(parent);
        }
        if changed {
            self.lay_out();
        }
        self.position(full).is_some()
    }

    /// The ids of the nodes above a reference, the group first; `None` when there is no such reference.
    fn parents_of(&self, full: &str) -> Option<Vec<String>> {
        let (group, name, remote) = if let Some(name) = full.strip_prefix(LOCAL) {
            self.refs.local.iter().find(|branch| branch.name == name)?;
            (Group::Local, name.to_owned(), None)
        } else if let Some(short) = full.strip_prefix(REMOTE) {
            let branch = self
                .refs
                .remote
                .iter()
                .find(|branch| branch.name == short)?;
            (
                Group::Remote,
                branch.branch.clone(),
                Some(branch.remote.clone()),
            )
        } else {
            let name = full.strip_prefix(TAG)?;
            self.refs.tags.iter().find(|tag| *tag == name)?;
            (Group::Tags, name.to_owned(), None)
        };
        let mut parents = vec![group.id().to_owned()];
        let mut base = match &remote {
            Some(remote) => {
                parents.push(format!("remote:{remote}"));
                format!("folder:remote:{remote}/")
            }
            None => format!("folder:{}:", group_name(group)),
        };
        let mut parts: Vec<&str> = name.split('/').collect();
        parts.pop();
        for part in parts {
            base.push_str(part);
            parents.push(base.clone());
            base.push('/');
        }
        Some(parents)
    }

    fn current_folders(&self) -> Vec<String> {
        let Some(current) = self.refs.current.branch() else {
            return Vec::new();
        };
        let full = format!("{LOCAL}{current}");
        self.parents_of(&full).unwrap_or_default()
    }

    /// The ids of every node with something below it.
    fn expandable_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for (group, trie, prefix) in self.tries() {
            if group == Group::Tags && self.refs.tags.is_empty() {
                continue;
            }
            ids.push(group.id().to_owned());
            folder_ids(&trie, &prefix, &mut ids);
        }
        for remote in &self.refs.remotes {
            ids.push(format!("remote:{remote}"));
        }
        ids
    }

    /// The tries of the groups with the prefix of the ids of their folders; the one of Remote has a trie for each
    /// remote below it, as folders of the remote.
    fn tries(&self) -> Vec<(Group, Trie, String)> {
        let current = self.refs.current.branch();
        let mine = self.refs.mine.as_ref();
        let is_shown = |full: &str| mine.is_none_or(|mine| mine.contains(full));
        let mut local = Trie::default();
        let locals = self.refs.local.iter().filter(|branch| {
            Some(branch.name.as_str()) == current || is_shown(&format!("{LOCAL}{}", branch.name))
        });
        for branch in locals {
            let kind = RefKind::Local {
                current: Some(branch.name.as_str()) == current,
                upstream: branch.upstream.clone(),
                counts: branch.ahead_behind.map(|(ahead, behind)| (behind, ahead)),
            };
            local.put(&branch.name, format!("{LOCAL}{}", branch.name), kind);
        }
        let mut remote = Trie::default();
        for name in &self.refs.remotes {
            remote.folders.entry(name.clone()).or_default();
        }
        let remotes = self.refs.remote.iter();
        for branch in remotes.filter(|branch| is_shown(&format!("{REMOTE}{}", branch.name))) {
            let node = remote.folders.entry(branch.remote.clone()).or_default();
            node.put(
                &branch.branch,
                format!("{REMOTE}{}", branch.name),
                RefKind::Remote,
            );
        }
        let mut tags = Trie::default();
        for tag in &self.refs.tags {
            tags.put(tag, format!("{TAG}{tag}"), RefKind::Tag);
        }
        vec![
            (Group::Local, local, "folder:local:".to_owned()),
            (Group::Remote, remote, "folder:remote:".to_owned()),
            (Group::Tags, tags, "folder:tags:".to_owned()),
        ]
    }

    /// The rows in sight, again.
    fn lay_out(&mut self) {
        let query = self.query.to_lowercase();
        let searching = !query.is_empty();
        let mut rows = Vec::new();
        if !searching || "head".contains(&query) {
            rows.push(Row {
                id: HEAD.into(),
                depth: 0,
                label: String::new(),
                kind: RowKind::Head,
                expanded: None,
                matches: Vec::new(),
                parent: None,
            });
        }
        let has_tags = !self.refs.tags.is_empty();
        for (group, trie, prefix) in self.tries() {
            if group == Group::Tags && !has_tags {
                continue;
            }
            let mut below = Vec::new();
            let shown = match group {
                Group::Remote => {
                    let mut any = false;
                    for (remote, inner) in &trie.folders {
                        let id = format!("remote:{remote}");
                        let mut rows_of_remote = Vec::new();
                        let prefix = format!("folder:remote:{remote}/");
                        let found =
                            self.lay_out_trie(inner, &prefix, &query, 2, &id, &mut rows_of_remote);
                        if searching && !found {
                            continue;
                        }
                        any = true;
                        let open = searching || self.open.contains(&id);
                        let expandable = !inner.refs.is_empty() || !inner.folders.is_empty();
                        below.push(Row {
                            id: id.clone(),
                            depth: 1,
                            label: remote.clone(),
                            kind: RowKind::Remote,
                            expanded: expandable.then_some(open),
                            matches: Vec::new(),
                            parent: Some(group.id().to_owned()),
                        });
                        if open {
                            below.extend(rows_of_remote);
                        }
                    }
                    any
                }
                _ => self.lay_out_trie(&trie, &prefix, &query, 1, group.id(), &mut below),
            };
            if searching && !shown {
                continue;
            }
            let open = searching || self.open.contains(group.id());
            rows.push(Row {
                id: group.id().to_owned(),
                depth: 0,
                label: String::new(),
                kind: RowKind::Group(group),
                expanded: Some(open),
                matches: Vec::new(),
                parent: None,
            });
            if open {
                rows.extend(below);
            }
        }
        self.rows = rows;
    }

    /// The rows of a trie at `depth`, only the open ones; `true` when something in it matches the search (or there
    /// is none).
    fn lay_out_trie(
        &self,
        trie: &Trie,
        id_prefix: &str,
        query: &str,
        depth: usize,
        parent: &str,
        rows: &mut Vec<Row>,
    ) -> bool {
        let searching = !query.is_empty();
        let is_favorite = |full: &String| self.refs.favorites.contains(full);
        let (first, others): (Vec<_>, Vec<_>) =
            trie.refs.iter().partition(|(_, full, _)| is_favorite(full));
        let mut found = self.lay_out_refs(first, query, depth, parent, rows);
        let mut folders: Vec<_> = trie.folders.iter().collect();
        // Stable: in each half they stay by their names.
        folders.sort_by_key(|(_, inner)| !inner.has(&is_favorite));
        for (name, inner) in folders {
            let id = format!("{id_prefix}{name}");
            let mut inner_rows = Vec::new();
            let inner_found = self.lay_out_trie(
                inner,
                &format!("{id}/"),
                query,
                depth + 1,
                &id,
                &mut inner_rows,
            );
            if searching && !inner_found {
                continue;
            }
            found = true;
            let open = searching || self.open.contains(&id);
            rows.push(Row {
                id: id.clone(),
                depth,
                label: name.clone(),
                kind: RowKind::Folder,
                expanded: Some(open),
                matches: Vec::new(),
                parent: Some(parent.to_owned()),
            });
            if open {
                rows.extend(inner_rows);
            }
        }
        found |= self.lay_out_refs(others, query, depth, parent, rows);
        found || !searching
    }

    /// The rows of the references of a folder, by their names; `true` when one of them matches the search.
    fn lay_out_refs(
        &self,
        mut refs: Vec<&(String, String, RefKind)>,
        query: &str,
        depth: usize,
        parent: &str,
        rows: &mut Vec<Row>,
    ) -> bool {
        let searching = !query.is_empty();
        let mut found = false;
        refs.sort_by(|a, b| a.0.cmp(&b.0));
        for (label, full, kind) in refs {
            let shown_name = shown_name(full);
            let matches = match searching {
                true => {
                    let all = find_all(&shown_name.to_lowercase(), query);
                    if all.is_empty() {
                        continue;
                    }
                    // The places in the label: the end of the shown name.
                    let start = shown_name.len() - label.len();
                    all.into_iter()
                        .filter(|range| range.end > start)
                        .map(|range| range.start.max(start) - start..range.end - start)
                        .collect()
                }
                false => Vec::new(),
            };
            found = true;
            rows.push(Row {
                id: full.clone(),
                depth,
                label: label.clone(),
                kind: RowKind::Ref(kind.clone()),
                expanded: None,
                matches,
                parent: Some(parent.to_owned()),
            });
        }
        found
    }
}

/// The references of the tree now, read with `gix` on a thread of the plugin: the branches with their upstreams and
/// what was counted of them in time (`branches::COUNTING`), the tags of commits, what HEAD is.
pub(crate) fn read(repository: &gix::Repository) -> crate::repository::Read<Listing> {
    use crate::repository::ReadError;
    use gix::bstr::ByteSlice as _;
    let branches = crate::branches::read(repository)?;
    let head = repository.head().map_err(ReadError::of)?;
    let current = match head.referent_name() {
        Some(name) => match name.shorten().to_str() {
            Ok(name) => Current::Branch(name.to_owned()),
            Err(_) => Current::Unknown,
        },
        None => match head.id() {
            Some(id) => Current::Detached(id.to_hex_with_len(8).to_string()),
            None => Current::Unknown,
        },
    };
    let mut tags = Vec::new();
    let platform = repository.references().map_err(ReadError::of)?;
    for reference in platform.tags().map_err(ReadError::of)? {
        let Ok(reference) = reference else { continue };
        if let Ok(name) = reference.name().shorten().to_str() {
            tags.push(name.to_owned());
        }
    }
    tags.sort();
    Ok(Listing {
        current,
        local: branches.local,
        remote: branches.remote,
        remotes: branches.remotes,
        tags,
        // The repository does not know them.
        favorites: BTreeSet::new(),
        mine: None,
    })
}

fn group_name(group: Group) -> &'static str {
    match group {
        Group::Local => "local",
        Group::Remote => "remote",
        Group::Tags => "tags",
    }
}

fn folder_ids(trie: &Trie, prefix: &str, ids: &mut Vec<String>) {
    for (name, inner) in &trie.folders {
        let id = format!("{prefix}{name}");
        // The remotes are nodes of their own (`remote:`), their folders are below them.
        ids.push(id.clone());
        folder_ids(inner, &format!("{id}/"), ids);
    }
}

/// The name a person reads of a reference: `feature/a`, `origin/feature/a`, `v1.0`.
pub fn shown_name(full: &str) -> &str {
    full.strip_prefix(LOCAL)
        .or_else(|| full.strip_prefix(REMOTE))
        .or_else(|| full.strip_prefix(TAG))
        .unwrap_or(full)
}

/// The filter of the log by a branch as the button of the filter shows it: `feature/a`, `HEAD`, and `a ⇄ main` for
/// a comparison (`<one>...<other>`).
pub fn shown_filter(branch: &str) -> String {
    let mut parts = select::parts(branch);
    match (parts.next(), parts.next()) {
        (Some(select::Part::Either { one, other }), None) => {
            format!("{} ⇄ {}", shown_name(one), shown_name(other))
        }
        _ => select::shown(branch),
    }
}

/// Every place of `query` in `text`, in bytes, without overlaps; both in lower case.
fn find_all(text: &str, query: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(query) {
        let start = from + at;
        found.push(start..start + query.len());
        from = start + query.len().max(1);
        if from > text.len() {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(name: &str, upstream: Option<&str>, ahead_behind: Option<(u32, u32)>) -> Local {
        Local {
            name: name.into(),
            upstream: upstream.map(str::to_owned),
            ahead_behind,
        }
    }

    fn remote(name: &str) -> Remote {
        let (remote, branch) = name.split_once('/').unwrap();
        Remote {
            name: name.into(),
            remote: remote.into(),
            branch: branch.into(),
        }
    }

    fn refs() -> Listing {
        Listing {
            current: Current::Branch("feature/login".into()),
            local: vec![
                local("main", Some("origin/main"), Some((2, 3))),
                local("feature/login", Some("origin/feature/login"), Some((0, 0))),
                local("feature/search/fast", None, None),
                local("topic", Some("origin/topic"), None),
            ],
            remote: vec![
                remote("origin/main"),
                remote("origin/feature/login"),
                remote("upstream/release"),
            ],
            remotes: vec!["origin".into(), "upstream".into()],
            tags: vec!["v1.0".into(), "v2.0".into()],
            favorites: BTreeSet::new(),
            mine: None,
        }
    }

    /// G32, GT-04: the favorite ones of a level are the first, then the folders, the ones with a favorite one before the
    /// others, then the rest; the search keeps the same order.
    #[test]
    fn g32_gt04_the_favorites_come_first() {
        let names = ["a/x", "b/c/y", "b/z", "main", "topic", "zeta"];
        let favorites = ["b/c/y", "zeta", "topic"].map(|name| format!("{LOCAL}{name}"));
        let mut tree = Tree::new();
        tree.set_refs(Listing {
            local: names.map(|name| local(name, None, None)).into(),
            favorites: favorites.into(),
            ..Listing::default()
        });
        tree.open_all();
        let labels = |tree: &Tree| -> Vec<String> {
            let rows = tree.rows().iter().filter(|row| row.depth > 0);
            rows.map(|row| row.label.clone()).collect()
        };
        assert_eq!(
            labels(&tree),
            ["topic", "zeta", "b", "c", "y", "z", "a", "x", "main"]
        );
        tree.set_query("a");
        assert_eq!(labels(&tree), ["zeta", "a", "x", "main"]);
    }

    /// The rows as text: the depth, an arrow for a node, the label or the id, a star for the current branch, the
    /// numbers behind and ahead, the places of the search in brackets.
    fn shown(tree: &Tree) -> Vec<String> {
        tree.rows()
            .iter()
            .map(|row| {
                let arrow = match row.expanded {
                    Some(true) => "v ",
                    Some(false) => "> ",
                    None => "",
                };
                let mut label = match row.kind {
                    RowKind::Head | RowKind::Group(_) => row.id.clone(),
                    _ => row.label.clone(),
                };
                for range in row.matches.iter().rev() {
                    label.insert(range.end, ']');
                    label.insert(range.start, '[');
                }
                let mark = match &row.kind {
                    RowKind::Ref(RefKind::Local {
                        current, counts, ..
                    }) => {
                        let star = if *current { " *" } else { "" };
                        let counts = match counts {
                            Some((behind, ahead)) => format!(" ↓{behind} ↑{ahead}"),
                            None => String::new(),
                        };
                        format!("{star}{counts}")
                    }
                    _ => String::new(),
                };
                format!("{}{arrow}{label}{mark}", "  ".repeat(row.depth))
            })
            .collect()
    }

    /// UI-24: HEAD, the groups Local and Remote with a node for each remote, Tags closed; names with `/` are folders,
    /// the folders first; the folder of the current branch is open, the current branch marked, the numbers of the
    /// commits behind and ahead of the upstream where they were counted.
    #[test]
    fn ui24_the_tree_has_head_the_groups_the_folders_and_the_current_branch() {
        let mut tree = Tree::new();
        tree.set_refs(refs());
        assert_eq!(
            shown(&tree),
            [
                "HEAD",
                "v group:local",
                "  v feature",
                "    > search",
                "    login * ↓0 ↑0",
                "  main ↓3 ↑2",
                "  topic",
                "v group:remote",
                "  v origin",
                "    > feature",
                "    main",
                "  v upstream",
                "    release",
                "> group:tags",
            ]
        );
        let row = &tree.rows()[tree.position("refs/heads/feature/login").unwrap()];
        assert_eq!(row.parent.as_deref(), Some("folder:local:feature"));
        assert!(row.is_ref());
        assert!(!tree.rows()[1].is_ref());
    }

    /// UI-24: nodes open and close, Expand All and Collapse All, and a reference is revealed with its folders; a node
    /// keeps what the person did with it when the references are read again, a new one comes as at first.
    #[test]
    fn ui24_nodes_open_and_close_and_keep_it_when_the_references_change() {
        let mut tree = Tree::new();
        tree.set_refs(refs());
        assert!(tree.set_open("folder:local:feature/search", true));
        assert!(tree.position("refs/heads/feature/search/fast").is_some());
        assert!(tree.set_open("group:remote", false));
        assert!(
            !tree.set_open("refs/heads/main", true),
            "a branch has nothing below it"
        );
        let mut more = refs();
        more.local.push(local("fix/crash", None, None));
        tree.set_refs(more);
        assert!(tree.position("refs/heads/feature/search/fast").is_some());
        assert!(
            tree.position("remote:origin").is_none(),
            "Remote stays closed"
        );
        assert_eq!(
            tree.rows()[tree.position("folder:local:fix").unwrap()].expanded,
            Some(false)
        );
        tree.close_all();
        assert_eq!(
            shown(&tree),
            ["HEAD", "> group:local", "> group:remote", "> group:tags"]
        );
        assert!(tree.reveal("refs/remotes/origin/feature/login"));
        assert_eq!(
            shown(&tree),
            [
                "HEAD",
                "> group:local",
                "v group:remote",
                "  v origin",
                "    v feature",
                "      login",
                "    main",
                "  > upstream",
                "> group:tags",
            ]
        );
        assert!(!tree.reveal("refs/heads/gone"));
        tree.open_all();
        assert_eq!(tree.rows().len(), 20, "{:#?}", shown(&tree));
    }

    /// UI-24: the search keeps what has the text, without regard to case, with the folders above it open, and says
    /// where the text is in the shown names; a text in a folder of a name highlights nothing in its last part.
    #[test]
    fn ui24_the_search_keeps_what_has_the_text_and_marks_it() {
        let mut tree = Tree::new();
        tree.set_refs(refs());
        tree.set_query("LOG");
        assert_eq!(
            shown(&tree),
            [
                "v group:local",
                "  v feature",
                "    [log]in * ↓0 ↑0",
                "v group:remote",
                "  v origin",
                "    v feature",
                "      [log]in",
            ]
        );
        tree.set_query("feature");
        let rows = shown(&tree);
        assert!(rows.contains(&"      fast".to_owned()), "{rows:?}");
        tree.set_query("v1");
        assert_eq!(shown(&tree), ["v group:tags", "  [v1].0"]);
        assert!(!tree.set_open("group:tags", false), "open while searching");
        tree.set_query("a");
        let rows = shown(&tree);
        assert!(rows.contains(&"  m[a]in ↓3 ↑2".to_owned()), "{rows:?}");
        assert!(rows.contains(&"HEAD".to_owned()), "HEAD has an a: {rows:?}");
        tree.set_query("nothing like it");
        assert!(tree.rows().is_empty());
        tree.set_query("  ");
        assert_eq!(tree.query(), "");
        assert_eq!(tree.rows()[0].id, HEAD);
    }

    /// G32, GT-70: of the branches the ones of the person and the current one; the tags stay.
    #[test]
    fn g32_gt70_only_the_branches_of_the_person() {
        let mut tree = Tree::new();
        let mine = ["refs/heads/topic", "refs/remotes/origin/main"];
        tree.set_refs(Listing {
            mine: Some(mine.map(str::to_owned).into()),
            ..refs()
        });
        let rows = tree.rows().iter().filter(|row| row.is_ref());
        let rows: Vec<&str> = rows.map(|row| row.id.as_str()).collect();
        assert_eq!(
            rows,
            [
                "HEAD",
                "refs/heads/feature/login",
                "refs/heads/topic",
                "refs/remotes/origin/main",
            ]
        );
    }

    /// UI-24: without remotes and tags the groups are there and empty or not shown; a branch of a remote that is not
    /// in the configuration any more is not lost.
    #[test]
    fn ui24_a_repository_without_remotes_and_tags() {
        let mut tree = Tree::new();
        tree.set_refs(Listing {
            current: Current::Detached("1234abcd".into()),
            local: vec![local("main", None, None)],
            ..Listing::default()
        });
        assert_eq!(
            shown(&tree),
            ["HEAD", "v group:local", "  main", "v group:remote"]
        );
        assert_eq!(shown_name("refs/remotes/origin/a/b"), "origin/a/b");
        assert_eq!(shown_name("refs/tags/v1"), "v1");
        assert_eq!(find_all("aaa", "a"), [0..1, 1..2, 2..3]);
    }
}
