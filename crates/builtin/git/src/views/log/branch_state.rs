//! What the tree of the branches at the left of the log knows, without the screen (UI-24, docs/decisions/0149, 0167).
//!
//! The selected row and the filter of the log by a branch are one state: choosing a branch or HEAD — a press, the
//! arrows, Enter — shows its commits in the log, a group or a folder shows them all; the filter chosen elsewhere selects
//! its row here, once for each filter. The references are read when the window opens and whenever the log looks at the
//! repository again. Whether the tree is hidden and how wide it is are kept for the next start in the store of the
//! plugin.

use std::{collections::BTreeSet, rc::Rc, sync::Arc};

use webcyclone_plugin_api::BoxFuture;

use super::super::{alarm::Alarm, rows::Place};
use crate::{
    branch_actions::MenuOf,
    branch_tree::{Current, Group, HEAD, Listing, RefKind, Row, RowKind, TAG, Tree, shown_name},
    branches::{LOCAL, REMOTE},
    branches_together::Several,
    log::{
        LogSource, News, TreeRequest,
        select::{self, Part},
    },
};

/// The keys of the store of the plugin: `true` when the tree is hidden, and its width in points.
pub(super) const HIDDEN_KEY: &str = "log.branches.hidden";
pub(super) const WIDTH_KEY: &str = "log.branches.width";

/// What the buttons of the strip can do now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Can {
    /// There is a repository with references.
    pub(super) repository: bool,
    pub(super) update: bool,
    pub(super) delete: bool,
    pub(super) compare: bool,
}

pub(super) struct BranchState {
    source: Arc<dyn LogSource>,
    alarm: Arc<Alarm>,
    pub(super) tree: Tree,
    /// The selected row, by the id of its node.
    pub(super) selected: Option<String>,
    /// The other selected branches and tags, by their full names, and where a range begins (GT-17).
    others: BTreeSet<String>,
    anchor: Option<String>,
    /// The filter of the log by a branch the tree followed last: it follows it again only when it changes.
    followed: Option<Option<String>>,
    reading: Option<BoxFuture<'static, Option<Result<Listing, String>>>>,
    /// News came while the references were read.
    again: bool,
    /// What reading went wrong with; none without a repository too.
    pub(super) problem: Option<String>,
    /// The references were read at least once.
    pub(super) read_once: bool,
    pub(super) hidden: bool,
    pub(super) place: Rc<Place>,
    /// The branch whose last commit the log is to go to (G44).
    pub(super) goes_to: Option<String>,
    /// Grows with every change of what the rows show.
    pub(super) version: u64,
}

impl BranchState {
    /// A tree whose references are read at once.
    pub(super) fn new(source: Arc<dyn LogSource>, alarm: Arc<Alarm>) -> Self {
        let hidden = source.remembered(HIDDEN_KEY);
        let mut refs = Self {
            hidden: hidden.is_some_and(|hidden| hidden == "true"),
            source,
            alarm,
            tree: Tree::new(),
            selected: None,
            others: BTreeSet::new(),
            anchor: None,
            followed: None,
            reading: None,
            again: false,
            problem: None,
            read_once: false,
            place: Rc::default(),
            goes_to: None,
            version: 0,
        };
        refs.read();
        refs
    }

    pub(super) fn is_busy(&self) -> bool {
        self.reading.is_some()
    }

    fn read(&mut self) {
        if self.reading.is_some() {
            self.again = true;
            return;
        }
        self.reading = Some(self.source.branches());
        self.alarm.ring();
    }

    /// Takes the references once they are read; `true` when something the window shows changed.
    pub(super) fn look(&mut self) -> bool {
        let Some(reading) = &mut self.reading else {
            return false;
        };
        let Some(read) = self.alarm.look(reading.as_mut()) else {
            return false;
        };
        self.reading = None;
        self.read_once = true;
        self.problem = None;
        match read {
            Some(Ok(refs)) => self.tree.set_refs(refs),
            // The tree that was read before stays for its selection; the words are in its place.
            Some(Err(reason)) => self.problem = Some(reason),
            None => self.tree.set_refs(Listing::default()),
        }
        self.version += 1;
        self.follow_the_filter();
        if std::mem::take(&mut self.again) {
            self.read();
        }
        true
    }

    /// What the commands of the plugin tell the tree.
    pub(super) fn take_news(&mut self, news: &News) {
        if let Some(request) = news.tree {
            self.take_request(request);
        }
        if news.repository || news.reload {
            self.read();
        }
        self.follow_the_filter();
    }

    fn take_request(&mut self, request: TreeRequest) {
        self.version += 1;
        match request {
            TreeRequest::ExpandAll => self.tree.open_all(),
            TreeRequest::CollapseAll => {
                self.tree.close_all();
                // A selected row that is not in sight any more: its group is, and the log shows every branch.
                if let Some(selected) = self.selected.clone()
                    && self.tree.position(&selected).is_none()
                {
                    self.selected = group_of(&selected).and_then(|group| {
                        let mut rows = self.tree.rows().iter();
                        let row = rows.find(|row| row.kind == RowKind::Group(group));
                        row.map(|row| row.id.clone())
                    });
                    self.set_filter(None);
                }
            }
            TreeRequest::Toggle => {
                self.hidden = !self.hidden;
                let value = self.hidden.then(|| "true".to_owned());
                self.source.remember(HIDDEN_KEY, value);
            }
        }
    }

    /// The filter of the log chose a branch elsewhere, such as in its list: its row is selected and in sight. A filter
    /// that is none any more leaves a selected group or folder.
    fn follow_the_filter(&mut self) {
        // Before the first reading there is no row to select and no folder to open.
        if !self.read_once {
            return;
        }
        let filter = self.source.state().filter();
        // Once for each filter: a folder the person closed over the selected branch stays closed.
        if self.followed.as_ref() == Some(&filter.branch) {
            return;
        }
        self.followed = Some(filter.branch.clone());
        match filter.branch.as_deref() {
            Some(branch) => {
                // Compare with Current shows two branches, and a filter may have several (G44): the row is the first one.
                let branch = match select::parts(branch).next() {
                    Some(Part::Take(name) | Part::Leave(name)) => name,
                    Some(Part::After { from: name, .. } | Part::Either { one: name, .. }) => name,
                    None => branch,
                };
                if self.selected.as_deref() == Some(branch) {
                    return;
                }
                self.tree.reveal(branch);
                self.others.clear();
                self.selected = Some(branch.to_owned());
                if let Some(row) = self.tree.position(branch) {
                    self.place.show(row);
                }
            }
            None => {
                let selected = self.selected.as_deref();
                if !selected.is_some_and(|id| id == HEAD || group_of(id).is_some()) {
                    return;
                }
                self.others.clear();
                self.selected = None;
            }
        }
        self.version += 1;
    }

    /// The filter of the log by the selected branch; the tree does not follow it back. When the setting says so, the log
    /// goes to the last commit of the branch and stays as it is (G44).
    fn set_filter(&mut self, branch: Option<String>) {
        if self.source.goes_to_branches() {
            self.goes_to = branch;
            self.alarm.ring();
            return;
        }
        self.followed = Some(branch.clone());
        self.source.state().set_branch(branch);
    }

    pub(super) fn selected_row(&self) -> Option<usize> {
        self.tree.position(self.selected.as_deref()?)
    }

    fn row_of_selected(&self) -> Option<&Row> {
        self.tree.rows().get(self.selected_row()?)
    }

    /// The full name of the selected branch or tag, or HEAD, or the row of a remote: what the commands of the tree get.
    pub(super) fn element(&self) -> Option<&str> {
        let row = self.row_of_selected()?;
        let is_named = row.is_ref() || row.kind == RowKind::Remote;
        is_named.then_some(row.id.as_str())
    }

    /// Whether the menu of the selected row is the one of a remote (`true`) or of the group Remote (G50, GT-72).
    pub(super) fn remote_of_selected(&self) -> Option<bool> {
        match self.row_of_selected()?.kind {
            RowKind::Remote => Some(true),
            RowKind::Group(Group::Remote) => Some(false),
            _ => None,
        }
    }

    /// Selects a row; the log shows the commits of a branch, of every branch for a node.
    pub(super) fn choose(&mut self, row: usize) {
        let Some(last) = self.tree.rows().len().checked_sub(1) else {
            return;
        };
        let row = row.min(last);
        let chosen = &self.tree.rows()[row];
        let id = chosen.id.clone();
        let branch = chosen.is_ref().then(|| id.clone());
        self.place.show(row);
        self.others.clear();
        self.anchor = Some(id.clone());
        self.selected = Some(id);
        self.version += 1;
        self.set_filter(branch);
    }

    pub(super) fn is_selected(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id) || self.others.contains(id)
    }

    /// Every selected branch and tag in the order of the tree, when they are several.
    pub(super) fn elements(&self) -> Vec<String> {
        if self.others.is_empty() {
            return Vec::new();
        }
        let rows = self.tree.rows().iter();
        let selected = rows.filter(|row| is_named(row) && self.is_selected(&row.id));
        let selected: Vec<String> = selected.map(|row| row.id.clone()).collect();
        match selected.len() {
            0 | 1 => Vec::new(),
            _ => selected,
        }
    }

    /// A press with Cmd: the row is selected too, or no more. HEAD, a group and a folder are selected alone.
    pub(super) fn choose_also(&mut self, row: usize) {
        let Some(chosen) = self.tree.rows().get(row) else {
            return;
        };
        let (id, alone) = (chosen.id.clone(), !is_named(chosen));
        let leads = self.row_of_selected().filter(|row| is_named(row));
        let leads = leads.map(|row| row.id.clone());
        if self.is_selected(&id) {
            if !self.others.remove(&id) {
                // The leading one goes: another one leads, if there is one.
                match self.others.pop_last() {
                    Some(next) => {
                        // A range goes on from the one that leads now.
                        self.anchor = Some(next.clone());
                        self.selected = Some(next);
                    }
                    None => return self.deselect(),
                }
            }
        } else {
            match leads {
                Some(leads) if !alone => self.others.insert(leads),
                _ => return self.choose(row),
            };
            self.anchor = Some(id.clone());
            self.selected = Some(id);
        }
        self.show_the_selected();
    }

    /// A press or an arrow with Shift: the branches from where the selection began to this row.
    pub(super) fn choose_up_to(&mut self, row: usize) {
        let anchor = self.anchor.as_deref();
        let Some(from) = anchor.and_then(|id| self.tree.position(id)) else {
            return self.choose(row);
        };
        let row = row.min(self.tree.rows().len().saturating_sub(1));
        let range = &self.tree.rows()[from.min(row)..=from.max(row)];
        let named = range.iter().filter(|row| is_named(row));
        let mut named: Vec<String> = named.map(|row| row.id.clone()).collect();
        // The one at the end of the range leads.
        let leads = match row < from {
            true => (!named.is_empty()).then(|| named.remove(0)),
            false => named.pop(),
        };
        let Some(leads) = leads else {
            return;
        };
        self.place.show(row);
        self.selected = Some(leads);
        self.others = named.into_iter().collect();
        self.show_the_selected();
    }

    /// Shift with Up and Down.
    pub(super) fn extend_by(&mut self, delta: isize) {
        let Some(from) = self.selected_row() else {
            return self.move_by(delta);
        };
        let rows = self.tree.rows();
        // Over the folders and the groups to the next branch.
        let mut on_the_way = (1..).map_while(|step| {
            let at = from.checked_add_signed(delta * step)?;
            rows.get(at).map(|row| (at, row))
        });
        if let Some((at, _)) = on_the_way.find(|(_, row)| is_named(row)) {
            self.choose_up_to(at);
        }
    }

    /// The log shows the commits of all the selected branches.
    fn show_the_selected(&mut self) {
        self.version += 1;
        let several = self.elements();
        let filter = match several.is_empty() || self.source.goes_to_branches() {
            true => self.selected.clone(),
            false => Some(several.join(" ")),
        };
        self.set_filter(filter);
    }

    /// What can be done with the selected ones when they are several.
    pub(super) fn several(&self) -> Option<Several> {
        let several = self.elements();
        let current = self.current().map(|name| format!("{LOCAL}{name}"));
        let goes = |id: &String| !id.starts_with(REMOTE) && Some(id) != current.as_ref();
        (!several.is_empty()).then(|| Several {
            count: several.len(),
            update: several.iter().any(|id| id.starts_with(LOCAL)),
            delete: several.iter().all(goes),
        })
    }

    /// A press with Cmd on the selected row: nothing is selected, the log shows every branch.
    pub(super) fn deselect(&mut self) {
        self.others.clear();
        self.selected = None;
        self.version += 1;
        self.set_filter(None);
    }

    pub(super) fn move_by(&mut self, delta: isize) {
        let row = self.selected_row();
        self.choose(row.map_or(0, |row| row.saturating_add_signed(delta)));
    }

    /// Down in the field of the search: the first branch or tag it found.
    pub(super) fn choose_the_first(&mut self) {
        let first = self.tree.rows().iter().position(Row::is_ref);
        self.choose(first.unwrap_or(0));
    }

    /// Left closes an open node, else goes to the node above.
    pub(super) fn left(&mut self) {
        let Some(row) = self.row_of_selected() else {
            return;
        };
        if row.expanded == Some(true) {
            let id = row.id.clone();
            return self.set_open(&id, false);
        }
        let parent = row.parent.as_deref();
        if let Some(parent) = parent.and_then(|parent| self.tree.position(parent)) {
            self.choose(parent);
        }
    }

    /// Right opens a closed node, else goes to the first row below it.
    pub(super) fn right(&mut self) {
        let Some(row) = self.row_of_selected() else {
            return;
        };
        match row.expanded {
            Some(false) => {
                let id = row.id.clone();
                self.set_open(&id, true);
            }
            Some(true) => self.move_by(1),
            None => {}
        }
    }

    /// Enter and a double click: a node opens or closes, a branch filters the log by it again.
    pub(super) fn activate(&mut self) {
        let Some((at, row)) = self.selected_row().zip(self.row_of_selected()) else {
            return;
        };
        match row.expanded {
            Some(open) => {
                let id = row.id.clone();
                self.set_open(&id, !open);
            }
            None => self.choose(at),
        }
    }

    pub(super) fn set_open(&mut self, id: &str, open: bool) {
        self.tree.set_open(id, open);
        self.version += 1;
    }

    pub(super) fn set_query(&mut self, query: &str) {
        if self.tree.query() != query.trim() {
            self.tree.set_query(query);
            self.version += 1;
        }
    }

    pub(super) fn can(&self) -> Can {
        let refs = self.tree.refs();
        let current = refs.current.branch();
        let has_branches = self.problem.is_none() && !refs.local.is_empty();
        let repository = has_branches || refs.current != Current::Unknown;
        if let Some(several) = self.several() {
            return Can {
                repository,
                update: several.update,
                delete: several.delete,
                compare: several.count == 2,
            };
        }
        let Some(row) = self.row_of_selected() else {
            return Can {
                repository,
                ..Can::default()
            };
        };
        let is_current = match &row.kind {
            RowKind::Head => current.is_some(),
            RowKind::Ref(RefKind::Local { current, .. }) => *current,
            _ => false,
        };
        let is_local = matches!(row.kind, RowKind::Ref(RefKind::Local { .. }));
        Can {
            repository,
            update: is_local,
            // Of a remote: on the server (G3).
            delete: is_local && !is_current || matches!(row.kind, RowKind::Ref(RefKind::Remote)),
            compare: row.is_ref() && !is_current && current.is_some(),
        }
    }

    /// What the menu of the selected row is of, with the name of its branch and of the current one; none for a group
    /// and a folder.
    /// The current branch, short; `None` with HEAD on a commit.
    pub(super) fn current(&self) -> Option<&str> {
        self.tree.refs().current.branch()
    }

    /// Whether the selected branch is a favorite one; the row of HEAD is its branch.
    pub(super) fn is_favorite(&self) -> bool {
        let Some(row) = self.row_of_selected() else {
            return false;
        };
        let refs = self.tree.refs();
        match (&row.kind, refs.current.branch()) {
            (RowKind::Head, Some(name)) => refs.favorites.contains(&format!("{LOCAL}{name}")),
            _ => refs.favorites.contains(&row.id),
        }
    }

    pub(super) fn menu_of_selected(&self) -> Option<(MenuOf, String, String)> {
        let row = self.row_of_selected()?;
        let current = self.tree.refs().current.branch();
        let of = match &row.kind {
            RowKind::Head if current.is_some() => MenuOf::Current,
            RowKind::Head => MenuOf::Detached,
            RowKind::Ref(RefKind::Local { current: true, .. }) => MenuOf::Current,
            RowKind::Ref(RefKind::Local { .. }) => MenuOf::Local,
            RowKind::Ref(RefKind::Remote) => MenuOf::Remote,
            RowKind::Ref(RefKind::Tag) => MenuOf::Tag,
            RowKind::Group(_) | RowKind::Remote | RowKind::Folder => return None,
        };
        let current = current.unwrap_or(HEAD).to_owned();
        let name = match &row.kind {
            RowKind::Head => current.clone(),
            _ => shown_name(&row.id).to_owned(),
        };
        Some((of, name, current))
    }
}

/// Whether a row is a branch or a tag: several of them may be selected.
fn is_named(row: &Row) -> bool {
    matches!(row.kind, RowKind::Ref(_))
}

/// `↓3 ↑2`: the commits behind and ahead of the upstream that are not zero; none when both are.
pub(super) fn counts_text(behind: u32, ahead: u32) -> Option<String> {
    match (behind, ahead) {
        (0, 0) => None,
        (behind, 0) => Some(format!("↓{behind}")),
        (0, ahead) => Some(format!("↑{ahead}")),
        (behind, ahead) => Some(format!("↓{behind} ↑{ahead}")),
    }
}

/// The group of a reference by its full name.
fn group_of(full: &str) -> Option<Group> {
    if full.starts_with(LOCAL) {
        Some(Group::Local)
    } else if full.starts_with(REMOTE) {
        Some(Group::Remote)
    } else if full.starts_with(TAG) {
        Some(Group::Tags)
    } else {
        None
    }
}
