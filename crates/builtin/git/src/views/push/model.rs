//! What the window Push Commits knows, without the screen (G24, docs/decisions/0199): the plan of the push, the target
//! that the person named, the selected row and the files of it.

use std::{collections::HashSet, path::PathBuf, sync::Arc};

use webcyclone_plugin_api::BoxFuture;

use super::super::alarm::Alarm;
use crate::{
    log::{ChangedFile, ObjectId},
    push::{Destination, Goes, Order, Plan, PushSource, Range},
};

type Waits<T> = Option<BoxFuture<'static, Result<T, String>>>;

/// The files of the selected row.
#[derive(Default)]
pub(super) struct Files {
    /// What they are of; `None`: nothing is sent.
    range: Option<Range>,
    /// `None` while they are read.
    pub(super) read: Option<Result<Vec<ChangedFile>, String>>,
    reading: Waits<Vec<ChangedFile>>,
    pub(super) selected: usize,
}

/// The name of the target while the person changes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Naming {
    pub(super) name: String,
    /// Git does not take it.
    pub(super) is_wrong: bool,
}

#[derive(Default)]
pub(super) struct Model {
    /// `None` until the first reading is done.
    pub(super) plan: Option<Result<Plan, String>>,
    reading: Waits<Plan>,
    /// The target that the person named; without it Push goes where it goes by itself.
    to: Option<Destination>,
    /// Whether the target becomes the upstream, as the person said.
    as_upstream: Option<bool>,
    pub(super) editing: Option<Naming>,
    /// The other repositories of the project that have something to push (G51): only for the current branch.
    pub(super) beside: Vec<Plan>,
    reading_beside: Option<BoxFuture<'static, Vec<Plan>>>,
    /// The repositories whose flag the person took away, by their roots.
    left_out: HashSet<Option<PathBuf>>,
    /// Whose commits are shown: 0 is the repository of the window, the others are after it.
    pub(super) shown: usize,
    /// The first row is all the commits, the others are the commits.
    pub(super) row: usize,
    pub(super) files: Files,
    /// Grows with what the rows show.
    pub(super) version: u64,
}

impl Model {
    /// Reads the plan again; the one there is stays until the new one comes.
    pub(super) fn read(&mut self, source: &dyn PushSource, key: &str) {
        self.reading = Some(source.plan(key, self.to.clone()));
        // A branch that the person chose, or a part of one, is of this repository.
        if key.is_empty() {
            self.reading_beside = Some(source.beside());
        }
    }

    /// Takes what came.
    pub(super) fn look(&mut self, source: &dyn PushSource, alarm: &Arc<Alarm>) {
        if let Some(reading) = &mut self.reading
            && let Some(plan) = alarm.look(reading.as_mut())
        {
            self.reading = None;
            let selected = self.selected_commit();
            self.plan = Some(plan);
            self.came(selected, source);
        }
        if let Some(reading) = &mut self.reading_beside
            && let Some(plans) = alarm.look(reading.as_mut())
        {
            self.reading_beside = None;
            let selected = self.selected_commit();
            let shown = self.shown_plan().map(|plan| plan.repository.clone());
            self.beside = plans;
            // The same repository stays shown; without it the one of the window is.
            let mut others = self.beside.iter();
            let at = others.position(|plan| Some(&plan.repository) == shown.as_ref());
            self.shown = at.filter(|_| self.shown > 0).map_or(0, |at| at + 1);
            self.came(selected, source);
        }
        if let Some(reading) = &mut self.files.reading
            && let Some(read) = alarm.look(reading.as_mut())
        {
            self.files.reading = None;
            self.files.read = Some(read);
            self.version += 1;
        }
    }

    /// The commits are others now: the same one stays selected; without it all of them are.
    fn came(&mut self, selected: Option<ObjectId>, source: &dyn PushSource) {
        // The repository of the window is on no branch: the first of the others is shown.
        if self.shown == 0 && matches!(self.plan, Some(Err(_))) && !self.beside.is_empty() {
            self.shown = 1;
        }
        let row = self.commit_ids().position(|id| Some(id) == selected);
        self.row = row.map_or(0, |at| at + 1);
        self.version += 1;
        self.read_the_files(source);
    }

    pub(super) fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    pub(super) fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref()?.as_ref().ok()
    }

    pub(super) fn goes(&self) -> Option<&Goes> {
        self.plan()?.goes.as_ref()
    }

    // The repositories (G51).

    /// The first row of the list of the repositories: the one of the window is there when it is on a branch.
    pub(super) fn first(&self) -> usize {
        usize::from(self.plan().is_none())
    }

    /// The plan of a repository: 0 is the one of the window.
    pub(super) fn of(&self, at: usize) -> Option<&Plan> {
        match at.checked_sub(1) {
            None => self.plan(),
            Some(at) => self.beside.get(at),
        }
    }

    /// The plan whose commits are shown.
    pub(super) fn shown_plan(&self) -> Option<&Plan> {
        self.of(self.shown)
    }

    pub(super) fn show(&mut self, at: usize, source: &dyn PushSource) {
        self.shown = at.max(self.first()).min(self.beside.len());
        self.row = 0;
        self.version += 1;
        self.read_the_files(source);
    }

    /// Whether Push sends the commits of a repository. With one repository there is no flag to take away.
    pub(super) fn sends(&self, at: usize) -> bool {
        let plan = self.of(at).filter(|plan| plan.can_push());
        plan.is_some_and(|plan| self.beside.is_empty() || !self.left_out.contains(&plan.repository))
    }

    pub(super) fn toggle(&mut self, at: usize) {
        let Some(root) = self.of(at).map(|plan| plan.repository.clone()) else {
            return;
        };
        if !self.left_out.remove(&root) {
            self.left_out.insert(root);
        }
        self.version += 1;
    }

    fn commit_ids(&self) -> impl Iterator<Item = ObjectId> {
        let commits = self.shown_plan().map_or(&[][..], |plan| &plan.commits);
        commits.iter().map(|commit| commit.id)
    }

    fn selected_commit(&self) -> Option<ObjectId> {
        self.commit_ids().nth(self.row.checked_sub(1)?)
    }

    /// How many rows the list of the commits has: none when nothing is sent.
    pub(super) fn rows(&self) -> usize {
        match self.commit_ids().count() {
            0 => 0,
            commits => commits + 1,
        }
    }

    // The selection.

    pub(super) fn select(&mut self, row: usize, source: &dyn PushSource) {
        self.row = row.min(self.rows().saturating_sub(1));
        self.version += 1;
        self.read_the_files(source);
    }

    /// The commits of the selected row, from the oldest to the newest.
    fn range(&self) -> Option<Range> {
        if let Some(id) = self.selected_commit() {
            return Some(Range {
                oldest: id,
                newest: id,
            });
        }
        let plan = self.shown_plan()?;
        Some(Range {
            oldest: plan.oldest?,
            newest: plan.tip,
        })
    }

    fn read_the_files(&mut self, source: &dyn PushSource) {
        let range = self.range();
        if self.files.range == range {
            return;
        }
        self.files = Files {
            range,
            reading: range.map(|range| source.files(range)),
            ..Files::default()
        };
    }

    /// The files that are read.
    pub(super) fn shown_files(&self) -> &[ChangedFile] {
        match &self.files.read {
            Some(Ok(files)) => files,
            _ => &[],
        }
    }

    pub(super) fn select_file(&mut self, file: usize) {
        self.files.selected = file.min(self.shown_files().len().saturating_sub(1));
        self.version += 1;
    }

    pub(super) fn move_file(&mut self, by: isize) {
        self.select_file(self.files.selected.saturating_add_signed(by));
    }

    pub(super) fn selected_file(&self) -> Option<(Range, &ChangedFile)> {
        let file = self.shown_files().get(self.files.selected)?;
        Some((self.files.range?, file))
    }

    // The target.

    pub(super) fn goes_to(&mut self, to: Destination) {
        self.to = Some(to);
        self.as_upstream = None;
        self.editing = None;
    }

    /// The name of the target to be changed; `None` without a remote.
    pub(super) fn edit(&mut self) -> Option<String> {
        let name = short(self.goes()?).to_owned();
        self.editing = Some(Naming {
            name: name.clone(),
            is_wrong: false,
        });
        Some(name)
    }

    pub(super) fn typed(&mut self, name: String) {
        if let Some(editing) = &mut self.editing {
            *editing = Naming {
                name,
                is_wrong: false,
            };
        }
    }

    /// Takes the name that was typed; `false` when git does not take it, and it is said.
    pub(super) fn finish_the_name(&mut self) -> bool {
        let remote = self.goes().map(|goes| goes.target.remote.clone());
        let Some((remote, editing)) = remote.zip(self.editing.as_mut()) else {
            return false;
        };
        let to = Destination {
            remote,
            branch: editing.name.trim().to_owned(),
        };
        if !to.is_valid() {
            editing.is_wrong = true;
            return false;
        }
        self.goes_to(to);
        true
    }

    /// Whether the push makes the target the upstream: `None` when it is one already.
    pub(super) fn makes_upstream(&self) -> Option<bool> {
        let goes = self.goes().filter(|goes| goes.may_be_upstream)?;
        Some(self.as_upstream.unwrap_or(goes.target.set_upstream))
    }

    pub(super) fn toggle_upstream(&mut self) {
        self.as_upstream = self.makes_upstream().map(|on| !on);
    }

    // The push.

    /// Whether Force Push is for this target: a branch that the remote has, and not a protected one.
    pub(super) fn may_force(&self) -> bool {
        let goes = self.goes();
        !self.is_reading()
            && self.editing.is_none()
            && goes.is_some_and(|goes| {
                !goes.is_new && !goes.is_protected && !goes.target.as_configured
            })
    }

    /// What Force Push sends: also a branch without a commit of its own, which takes the ones of the server away.
    pub(super) fn forced(&self) -> Option<Order> {
        self.may_force().then(|| self.ordered()).flatten()
    }

    /// What Push sends now; `None` when there is nothing to send, or when it is not read yet.
    pub(super) fn order(&self) -> Option<Order> {
        if self.is_reading() {
            return None;
        }
        self.plan().filter(|plan| plan.can_push())?;
        self.ordered()
    }

    /// How many commits go, in how many repositories, and whether there are more of them than are listed.
    pub(super) fn total(&self) -> (usize, usize, bool) {
        let going = (0..=self.beside.len()).filter(|at| self.sends(*at));
        let plans: Vec<&Plan> = going.filter_map(|at| self.of(at)).collect();
        let commits = plans.iter().map(|plan| plan.commits.len()).sum();
        (commits, plans.len(), plans.iter().any(|plan| plan.more))
    }

    /// What Push sends now in every repository that has its flag.
    pub(super) fn orders(&self) -> Vec<Order> {
        if self.is_reading() {
            return Vec::new();
        }
        let own = self.order().filter(|_| self.sends(0));
        let others = (1..=self.beside.len()).filter(|at| self.sends(*at));
        let others = others.filter_map(|at| {
            let plan = self.of(at)?;
            Some(Order {
                repository: plan.repository.clone(),
                branch: plan.branch.clone(),
                target: plan.goes.as_ref()?.target.clone(),
                up_to: plan.up_to(),
            })
        });
        own.into_iter().chain(others).collect()
    }

    /// The branch and its target with what the person said about the upstream.
    fn ordered(&self) -> Option<Order> {
        let plan = self.plan()?;
        let mut target = plan.goes.as_ref()?.target.clone();
        target.set_upstream = self.makes_upstream().unwrap_or(false);
        Some(Order {
            repository: plan.repository.clone(),
            branch: plan.branch.clone(),
            target,
            up_to: plan.up_to(),
        })
    }
}

/// The name of the branch of the target; empty when git itself finds it.
pub(super) fn short(goes: &Goes) -> &str {
    crate::operations::short(&goes.target.branch)
}
