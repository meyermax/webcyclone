//! The changes of the other repositories of the project in the window Commit (G51, GT-179, docs/decisions/0199): a section
//! for each of them under the changes of the one the window works with, and one message for the commit of each.
//!
//! They are not in the [`super::Tree`]: Rollback, Shelve, the changelists and the patches are about the repository of the
//! window. Nothing of them is chosen until the person chooses it: a commit in a repository nobody looked at costs more than
//! a flag. A file goes whole, its groups are chosen when the window works with its repository. While the last commit is
//! amended and while a merge waits the commit is of the repository of the window alone, and the sections are not there.

use std::{collections::BTreeMap, sync::Arc};

use super::{
    Change, Check, Commit, Kind, Plan, Planned, Row, RowKind, Rows, State,
    tree::{by_name, file_id, summed},
    write::{refused_by_checks, subject},
};
use crate::{
    Git,
    failure::{Failure, Reason},
    files::is_about,
    operations::{Operation, Told},
    push::commands::WINDOW as PUSH_WINDOW,
    repository::{Location, Opened, Snapshot},
    roots,
};

/// Another repository with changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    /// Where its working tree is in the project; empty for the one the root of the project is in.
    pub place: String,
    pub name: String,
    /// By their names, as the list has them.
    pub changes: Vec<Change>,
    /// A merge, a rebase, a cherry-pick or a revert waits there, or there are conflicts: the person ends it with the window
    /// at that repository, and no change of it is here.
    pub waits: bool,
}

impl Elsewhere {
    pub(crate) fn new(location: &Location, mut changes: Vec<Change>, waits: bool) -> Self {
        let waits = waits || changes.iter().any(|it| it.kind == Kind::Conflicted);
        changes.sort_by(|one, other| by_name(&one.in_project, &other.in_project));
        if waits {
            changes.clear();
        }
        Self {
            place: location.inside.clone(),
            name: roots::name(location),
            changes,
            waits,
        }
    }

    /// The id of its row.
    fn row(&self) -> String {
        format!("section:in:{}", self.place)
    }
}

/// What a commit takes of another repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub place: String,
    pub name: String,
    pub files: Vec<Planned>,
}

fn is_one_of(change: &Change, paths: &[String]) -> bool {
    paths.iter().any(|path| is_about(&change.in_project, path))
}

impl State {
    /// The other repositories the next commit may be about.
    pub fn elsewhere(&self) -> &[Elsewhere] {
        match self.amend || self.amend_of.is_some() || self.is_locked() {
            true => &[],
            false => &self.others,
        }
    }

    /// The name of the repository of the window, while there are changes of others beside its own.
    pub fn here(&self) -> Option<&str> {
        let is_told = !self.elsewhere().is_empty();
        self.here.as_deref().filter(|_| is_told)
    }

    fn changes_elsewhere(&self) -> impl Iterator<Item = &Change> {
        self.elsewhere().iter().flat_map(|other| &other.changes)
    }

    pub(super) fn rows_elsewhere(&self, rows: &mut Rows) {
        for other in self.elsewhere() {
            let checks = other.changes.iter();
            let checks: Vec<Check> = checks
                .map(|change| self.choice.check_elsewhere(change))
                .collect();
            let (check, chosen) = summed(&checks, 0..checks.len());
            let id = other.row();
            let expanded = !self.collapsed.contains(&id);
            rows.rows.push(Row {
                id,
                depth: 0,
                what: RowKind::Repository {
                    name: other.name.clone(),
                    waits: other.waits,
                },
                check,
                expanded,
                files: checks.len(),
                chosen,
            });
            rows.chosen += chosen;
            rows.total += checks.len();
            if !expanded {
                continue;
            }
            let files = other.changes.iter().zip(checks);
            rows.rows.extend(files.map(|(change, check)| Row {
                id: file_id(&change.in_project),
                depth: 1,
                what: RowKind::Elsewhere {
                    change: change.clone(),
                },
                check,
                expanded: false,
                files: 1,
                chosen: usize::from(check != Check::Unchecked),
            }));
        }
    }

    /// The ids of the rows of the repositories: Collapse All collapses them.
    pub(super) fn repositories(&self) -> impl Iterator<Item = String> {
        self.elsewhere().iter().map(Elsewhere::row)
    }

    /// The row of the repository that has a change of this path.
    pub(super) fn repository_of(&self, in_project: &str) -> Option<String> {
        let has = |other: &&Elsewhere| {
            let mut changes = other.changes.iter();
            changes.any(|change| change.in_project == in_project)
        };
        self.elsewhere().iter().find(has).map(Elsewhere::row)
    }

    /// The change of the row of a file of another repository.
    pub fn change_elsewhere(&self, id: &str) -> Option<&Change> {
        let path = id.strip_prefix("file:")?;
        let mut changes = self.changes_elsewhere();
        changes.find(|change| change.in_project == path)
    }

    /// The changes under a row of another repository: a file, or all of them.
    pub(super) fn under_elsewhere(&self, id: &str) -> Vec<Change> {
        if let Some(change) = self.change_elsewhere(id) {
            return vec![change.clone()];
        }
        let mut others = self.elsewhere().iter();
        let other = others.find(|other| other.row() == id);
        other.map(|other| other.changes.clone()).unwrap_or_default()
    }

    /// The first change of these paths of the project: of the files, and of what is in the directories.
    pub(super) fn first_elsewhere(&self, paths: &[String]) -> Option<Change> {
        let mut changes = self.changes_elsewhere();
        changes.find(|change| is_one_of(change, paths)).cloned()
    }

    /// The changes of these paths are in the commit, and no others.
    pub(super) fn choose_elsewhere(&mut self, paths: &[String]) {
        let changes: Vec<Change> = self.changes_elsewhere().cloned().collect();
        for change in &changes {
            self.choice.set_elsewhere(change, is_one_of(change, paths));
        }
    }

    pub(super) fn set_all_elsewhere(&mut self, chosen: bool) {
        let changes: Vec<Change> = self.changes_elsewhere().cloned().collect();
        for change in &changes {
            self.choice.set_elsewhere(change, chosen);
        }
    }

    /// What the next commit takes of the other repositories.
    pub(super) fn taken_elsewhere(&self) -> Vec<Taken> {
        let taken = self.elsewhere().iter().map(|other| {
            let changes = other.changes.iter();
            let chosen =
                changes.filter(|change| self.choice.check_elsewhere(change) == Check::Checked);
            Taken {
                place: other.place.clone(),
                name: other.name.clone(),
                files: chosen.cloned().map(Planned::whole).collect(),
            }
        });
        taken.filter(|taken| !taken.files.is_empty()).collect()
    }
}

impl Commit {
    /// The changes of the other repositories, and the name of the one the window works with.
    pub fn set_elsewhere(&self, here: Option<String>, others: Vec<Elsewhere>) {
        let mut state = self.lock();
        if state.here == here && state.others == others {
            return;
        }
        state.here = here;
        state.others = others;
        self.changed(state);
    }

    /// Puts a file of another repository in or leaves it out, or all of its files; `false`: the row is not of one.
    pub(super) fn toggle_elsewhere(&self, id: &str) -> bool {
        let mut state = self.lock();
        let changes = state.under_elsewhere(id);
        if changes.is_empty() {
            return state.repositories().any(|row| row == id);
        }
        let mut of_them = changes.iter();
        let all = of_them.all(|change| state.choice.check_elsewhere(change) == Check::Checked);
        for change in &changes {
            state.choice.set_elsewhere(change, !all);
        }
        self.changed(state);
        true
    }

    /// These files were committed in another repository: they are no changes any more, before the statuses say so.
    fn committed_elsewhere(&self, place: &str, plan: &Plan) {
        let mut state = self.lock();
        let paths = plan.paths();
        state.choice.committed(&paths, &BTreeMap::new());
        for other in &mut state.others {
            if other.place == place {
                let changes = &mut other.changes;
                changes.retain(|change| !paths.contains(&change.in_project));
            }
        }
        let is_there = |other: &Elsewhere| other.waits || !other.changes.is_empty();
        state.others.retain(is_there);
        self.changed(state);
    }
}

/// The commit in one of the repositories of a plan.
struct Step {
    opened: Arc<Opened>,
    snapshot: Option<Snapshot>,
    plan: Plan,
    /// In the repository the window works with.
    is_own: bool,
}

/// The first refusal: the name of the repository, and nothing when no repository was asked yet.
type Refusal = (Option<String>, Failure);

impl Git {
    /// The sections of the other repositories, of their statuses.
    pub(crate) async fn elsewhere(
        &self,
        others: Vec<(Arc<Opened>, Vec<Change>)>,
    ) -> Vec<Elsewhere> {
        let mut sections = Vec::new();
        for (opened, changes) in others {
            if changes.is_empty() {
                continue;
            }
            let snapshot = self.snapshot_of(&opened).await;
            let waits = snapshot.is_some_and(|snapshot| snapshot.operation.is_some());
            sections.push(Elsewhere::new(&opened.location, changes, waits));
        }
        sections
    }

    /// The commit of a plan that is about other repositories too: a commit in each with the same message. The ones inside
    /// of another are first, so a repository takes the new commit of its submodule when the submodule is chosen. The first
    /// refusal ends it; what was made stays, and the person is told where.
    pub(super) async fn commit_in_each(&self, plan: &Plan) -> Option<Told> {
        let mut made = Vec::new();
        let ended = match self.steps_of(plan).await {
            Ok(steps) => {
                let ended = self.take_the_steps(plan, &steps, &mut made).await;
                ended.map(|()| steps)
            }
            Err(refusal) => Err(refusal),
        };
        // Also when the commit is stopped and this is never reached: `Git::operation_over`.
        self.commit.set_busy(false);
        // The statuses and the bases of the others are read again too.
        self.bases_changed();
        let steps = match ended {
            Ok(steps) => steps,
            Err((repository, failure)) => {
                self.commit_refused(failure);
                let told = match made.is_empty() {
                    true => Told::new("git.committed-nowhere"),
                    false => Told::new("git.committed-in-part").with("made", made.join(", ")),
                };
                return repository.map(|repository| told.with("repository", repository));
            }
        };
        self.remember_message(&plan.message);
        let (made, subject) = (made.join(", "), subject(&plan.message));
        let commit = &self.commit;
        commit.committed(plan, made.clone(), subject.clone(), &BTreeMap::new());
        if plan.push {
            self.push_what_was_committed(&steps).await;
        }
        let told = Told::new("git.committed-in-each").with("repositories", made);
        Some(told.with("subject", subject))
    }

    /// The commits of a plan, the one of the innermost repository first.
    async fn steps_of(&self, plan: &Plan) -> Result<Vec<Step>, Refusal> {
        let (current, roots) = {
            let state = self.state();
            (state.repository.clone(), state.roots.clone())
        };
        let mut steps = Vec::new();
        if let Some(opened) = current.filter(|_| !plan.files.is_empty()) {
            steps.push(Step {
                opened,
                snapshot: self.snapshot(),
                plan: Plan {
                    others: Vec::new(),
                    ..plan.clone()
                },
                is_own: true,
            });
        }
        for taken in &plan.others {
            let mut all = roots.iter();
            let opened = all.find(|opened| opened.location.inside == taken.place);
            let Some(opened) = opened.cloned() else {
                let gone = Failure::new(Reason::Other, "the project has no such repository now");
                return Err((Some(taken.name.clone()), gone));
            };
            let snapshot = self.snapshot_of(&opened).await;
            // It began after the statuses were read: git would commit all of it.
            if snapshot.as_ref().is_some_and(|it| it.operation.is_some()) {
                let waits = Failure::new(Reason::Other, "a merge or a rebase waits there");
                return Err((Some(taken.name.clone()), waits));
            }
            steps.push(Step {
                opened,
                snapshot,
                plan: Plan {
                    files: taken.files.clone(),
                    others: Vec::new(),
                    changes: Vec::new(),
                    ..plan.clone()
                },
                is_own: false,
            });
        }
        let depth = |step: &Step| step.opened.location.workdir.components().count();
        steps.sort_by_key(|step| std::cmp::Reverse(depth(step)));
        // What is about all of it is said once.
        for step in steps.iter_mut().skip(1) {
            step.plan
                .found
                .retain(|finding| !finding.is_of_the_commit());
        }
        Ok(steps)
    }

    async fn take_the_steps(
        &self,
        plan: &Plan,
        steps: &[Step],
        made: &mut Vec<String>,
    ) -> Result<(), Refusal> {
        // What is known before git is asked is said of every repository at once, and nothing is committed.
        let mut found = Vec::new();
        for step in steps {
            let snapshot = step.snapshot.as_ref();
            found.extend(self.found_before(&step.plan, snapshot).await);
        }
        if !found.is_empty() {
            return Err((None, refused_by_checks(found, plan)));
        }
        for step in steps {
            let (opened, snapshot) = (&step.opened, step.snapshot.as_ref());
            let name = roots::name(&opened.location);
            let committed = self.commit_plan_in(opened, snapshot, &step.plan).await;
            let committed = committed.map_err(|failure| (Some(name.clone()), failure))?;
            self.tell_about(&step.plan, &committed);
            match step.is_own {
                true => self.commit.forget_the_choice(&step.plan, &committed.left),
                false => {
                    let place = &opened.location.inside;
                    self.commit.committed_elsewhere(place, &step.plan);
                }
            }
            made.push(format!("{name} {}", committed.commit));
        }
        Ok(())
    }

    /// Commit and Push: the window Push Commits with every repository, as the settings say (GT-168), or the push of the
    /// ones that have a new commit.
    async fn push_what_was_committed(&self, steps: &[Step]) {
        let others = steps.iter().filter(|step| !step.is_own);
        let others: Vec<Arc<Opened>> = others.map(|step| step.opened.clone()).collect();
        if self.main_thread.is_some() && self.asks_before_push_of(&others).await {
            let views = &self.host.native_views;
            let _ = views.open(PUSH_WINDOW.into(), String::new(), true);
            return;
        }
        let (mut orders, mut nowhere) = (Vec::new(), Vec::new());
        for opened in &others {
            match self.order_of(opened).await {
                Some(order) => orders.push(order),
                None => nowhere.push(roots::name(&opened.location)),
            }
        }
        if !orders.is_empty() {
            let _ = self.enqueue(Operation::PushEach(orders));
        }
        if steps.iter().any(|step| step.is_own) {
            let _ = self.enqueue(Operation::Push);
        }
        if !nowhere.is_empty() {
            let told = Told::new("git.nowhere-to-push");
            self.tell(told.with("repositories", nowhere.join(", ")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{commit::tests::change, repository::Operation};

    fn elsewhere(place: &str, changes: Vec<Change>) -> Elsewhere {
        Elsewhere {
            place: place.into(),
            name: place.to_uppercase(),
            changes,
            waits: false,
        }
    }

    /// The window at `shop`, with a change of its own and the ones of a repository in `ui`.
    fn commit() -> Arc<Commit> {
        let commit = Commit::new();
        commit.set_changes(vec![change("a.ts", Kind::Modified)]);
        let there = vec![
            change("ui/b.ts", Kind::Modified),
            change("ui/new.ts", Kind::Untracked),
        ];
        commit.set_elsewhere(Some("shop".into()), vec![elsewhere("ui", there)]);
        commit.set_message("Fix".into());
        commit
    }

    fn shown(commit: &Commit) -> Vec<(String, Check)> {
        let rows = commit.lock().rows();
        let rows = rows.rows.iter().map(|row| (row.id.clone(), row.check));
        rows.collect()
    }

    fn taken(commit: &Commit) -> Vec<(String, Vec<String>)> {
        let plan = commit.plan(false).unwrap();
        let others = plan.others.iter().map(|taken| {
            let paths = taken.files.iter();
            let paths = paths.map(|planned| planned.change.in_project.clone());
            (taken.place.clone(), paths.collect())
        });
        others.collect()
    }

    /// GT-179: the changes of another repository have a section with its name, and none is in the commit by itself.
    #[test]
    fn g51_gt179_another_repository_has_a_section() {
        let commit = commit();
        assert_eq!(
            shown(&commit),
            [
                ("section:changes".to_owned(), Check::Checked),
                ("file:a.ts".into(), Check::Checked),
                ("section:in:ui".into(), Check::Unchecked),
                ("file:ui/b.ts".into(), Check::Unchecked),
                ("file:ui/new.ts".into(), Check::Unchecked),
            ]
        );
        {
            let mut state = commit.lock();
            let rows = state.rows();
            assert_eq!((rows.chosen, rows.total), (1, 3));
            assert_eq!(state.here(), Some("shop"));
        }
        assert_eq!(taken(&commit), []);

        commit.toggle("file:ui/b.ts");
        assert_eq!(shown(&commit)[2].1, Check::Partial);
        assert_eq!(
            taken(&commit),
            [("ui".to_owned(), vec!["ui/b.ts".to_owned()])]
        );
        commit.toggle("section:in:ui");
        assert_eq!(taken(&commit)[0].1, ["ui/b.ts", "ui/new.ts"]);
        commit.toggle("section:in:ui");
        assert_eq!(taken(&commit), []);
        commit.set_all(true);
        assert_eq!(
            taken(&commit)[0].1.len(),
            2,
            "Include All is about them too"
        );
        // Commit File…: this one and nothing else.
        assert!(commit.choose_only(&["ui/new.ts".to_owned()]));
        assert!(commit.plan(false).unwrap().files.is_empty());
        assert_eq!(taken(&commit)[0].1, ["ui/new.ts"]);
        assert_eq!(
            commit.lock().cursor.as_deref(),
            Some("file:ui/new.ts"),
            "the cursor is at it"
        );
        commit.set_all(false);
        assert_eq!(
            commit.plan(false).unwrap_err().reason,
            Reason::NothingChosen
        );
    }

    /// GT-179: an amend and the end of a merge are of one repository: the others are not in them, whatever was chosen.
    #[test]
    fn g51_gt179_an_amend_and_a_merge_are_of_one_repository() {
        let commit = commit();
        commit.set_all(true);
        commit.set_last_commit(Some(crate::commit::LastCommit {
            id: "1".repeat(40),
            message: "Before".into(),
            has_parent: true,
        }));
        assert!(commit.set_amend(true));
        assert_eq!(shown(&commit).len(), 2);
        assert_eq!(commit.lock().here(), None);
        assert_eq!(taken(&commit), []);
        commit.set_amend(false);
        assert_eq!(taken(&commit).len(), 1, "what was chosen is chosen still");
        commit.set_operation(Some(Operation::Merge));
        assert_eq!(taken(&commit), []);
    }

    /// GT-179: while a merge waits in another repository, its section says so and has nothing to choose.
    #[test]
    fn g51_gt179_a_merge_waits_in_another_repository() {
        let commit = commit();
        let waits = Elsewhere {
            waits: true,
            ..elsewhere("ui", Vec::new())
        };
        commit.set_elsewhere(Some("shop".into()), vec![waits]);
        commit.toggle("section:in:ui");
        commit.set_all(true);
        assert_eq!(taken(&commit), []);
        let rows = commit.lock().rows();
        let row = rows.rows.last().unwrap();
        assert_eq!(
            row.what,
            RowKind::Repository {
                name: "UI".into(),
                waits: true
            }
        );
    }

    /// GT-179: what was committed in another repository goes from the window at once; the rest stays as it was chosen.
    #[test]
    fn g51_gt179_a_commit_elsewhere_takes_its_files_away() {
        let commit = commit();
        commit.toggle("file:ui/b.ts");
        let plan = commit.plan(false).unwrap();
        let there = Plan {
            files: plan.others[0].files.clone(),
            ..plan
        };
        commit.committed_elsewhere("ui", &there);
        let ids = |commit: &Commit| -> Vec<String> {
            shown(commit).into_iter().map(|(id, _)| id).collect()
        };
        assert_eq!(
            ids(&commit)[2..],
            ["section:in:ui".to_owned(), "file:ui/new.ts".into()]
        );
        commit.toggle("file:ui/new.ts");
        let plan = commit.plan(false).unwrap();
        let there = Plan {
            files: plan.others[0].files.clone(),
            ..plan
        };
        commit.committed_elsewhere("ui", &there);
        assert_eq!(ids(&commit).len(), 2, "nothing is left there");
    }
}
