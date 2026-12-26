//! Update Project and Fetch in every repository of the project (G51, GT-179, GT-180, docs/decisions/0199). The one the
//! window works with is updated as before, with its own messages; the others come after it, and one message says what
//! became of them; the push of several is here too. A submodule that is on no branch follows the commit that the repository around it names.

use std::{path::Path, sync::Arc};

use crate::{
    Git,
    failure::Failure,
    operations::{Operation, Told, push_arguments},
    push::{Order, rejected::How},
    repository::{self, Head, Kind, Opened, Snapshot},
    roots,
    run::{Access, GitRun},
};

/// What became of the other repositories.
#[derive(Default)]
struct Others {
    updated: Vec<String>,
    failed: Vec<String>,
    /// What git said of the first one that failed.
    said: Option<String>,
}

impl Others {
    fn failed(&mut self, opened: &Opened, failure: &Failure) {
        self.failed.push(roots::name(&opened.location));
        self.said
            .get_or_insert_with(|| failure.text.trim().to_owned());
    }
}

/// Whether the repository around a submodule says which commit it is at: a submodule on a branch is the person's.
fn follows(opened: &Opened, snapshot: Option<&Snapshot>) -> bool {
    let head = snapshot.map(|snapshot| &snapshot.head);
    opened.location.kind == Kind::Submodule && matches!(head, Some(Head::Detached { .. }))
}

impl Git {
    /// Update Project; `before` is the state of the repository the window works with.
    pub(crate) async fn update_every(
        &self,
        operation: &Operation,
        how: Option<How>,
        before: Option<&Snapshot>,
    ) -> Option<Told> {
        let (current, roots) = {
            let state = self.state();
            (state.repository.clone(), state.roots.clone())
        };
        let Some(current) = current.filter(|_| roots.len() > 1) else {
            return self.pull(operation, how, before).await;
        };
        let follows_another = follows(&current, before);
        let told = match follows_another {
            true => None,
            false => self.pull(operation, how, before).await,
        };
        let mut others = Others::default();
        // A repository is before the ones inside of it: they follow what it names now.
        for opened in &roots {
            if Arc::ptr_eq(opened, &current) && !follows_another {
                continue;
            }
            match self.update_another(operation, opened, &roots, how).await {
                Ok(true) => others.updated.push(roots::name(&opened.location)),
                Ok(false) => {}
                Err(failure) => others.failed(opened, &failure),
            }
        }
        self.bases_changed();
        if !others.updated.is_empty() {
            let updated = others.updated.join(", ");
            self.tell(Told::new("git.others-updated").with("repositories", updated));
        }
        self.tell_of_failed("git.others-not-updated", &others);
        told
    }

    /// Downloads what is new for the repositories besides the one the window works with.
    pub(crate) async fn fetch_the_others(&self, operation: &Operation) {
        let (current, roots) = {
            let state = self.state();
            (state.repository.clone(), state.roots.clone())
        };
        let mut others = Others::default();
        for opened in &roots {
            if current.as_ref().is_some_and(|it| Arc::ptr_eq(it, opened)) {
                continue;
            }
            let words = ["fetch", "--all", "--prune", "--progress"].into_iter();
            let run = GitRun::new(Access::Network, words.chain(self.tags_option()));
            if let Err(failure) = self.run_git_in(&opened.target(), operation, run).await {
                others.failed(opened, &failure);
            }
        }
        self.tell_of_failed("git.others-not-fetched", &others);
    }

    /// The pushes of several repositories. The ones inside of another are first, so that the server has the commit that a
    /// repository names for its submodule. The one the window works with is told about as after Push, the others in one
    /// message.
    pub(crate) async fn push_each(&self, operation: &Operation, orders: &[Order]) -> Option<Told> {
        let (current, roots) = {
            let state = self.state();
            (state.repository.clone(), state.roots.clone())
        };
        let depth = |order: &&Order| {
            let root = order.repository.as_ref();
            root.map_or(0, |root| root.components().count())
        };
        let mut orders: Vec<&Order> = orders.iter().collect();
        orders.sort_by_key(|order| std::cmp::Reverse(depth(order)));
        let mut told = None;
        let mut others = Others::default();
        for order in orders {
            let is_its = |opened: &&Arc<Opened>| {
                let root = order.repository.as_ref();
                root.is_none_or(|root| *root == opened.location.workdir)
            };
            if current.as_ref().is_some_and(|opened| is_its(&opened)) {
                told = self.send(operation, order, None).await;
                continue;
            }
            // The directory went from the project after the window was read.
            let Some(opened) = roots.iter().find(is_its) else {
                let root = order.repository.as_deref().unwrap_or(Path::new(""));
                others.failed.push(root.display().to_string());
                others
                    .said
                    .get_or_insert_with(|| "not in the project now".to_owned());
                continue;
            };
            let run = GitRun::new(Access::Network, push_arguments(order, None));
            match self.run_git_in(&opened.target(), operation, run).await {
                Ok(_) => {
                    let name = roots::name(&opened.location);
                    let (branch, target) = (&order.branch, &order.target.shown);
                    others.updated.push(format!("{name} ({branch} → {target})"));
                    self.push_the_tags_too(operation, &opened.target(), branch, &order.target)
                        .await;
                }
                Err(failure) => others.failed(opened, &failure),
            }
        }
        if !others.updated.is_empty() {
            let pushed = others.updated.join(", ");
            self.tell(Told::new("git.pushed-others").with("repositories", pushed));
        }
        self.tell_of_failed("git.others-not-pushed", &others);
        told
    }

    fn tell_of_failed(&self, notification: &'static str, others: &Others) {
        if let Some(said) = &others.said {
            let told = Told::new(notification).with("repositories", others.failed.join(", "));
            self.tell(told.with("git", said.as_str()));
        }
    }

    /// `false`: there was nothing new, or nowhere to take it from.
    async fn update_another(
        &self,
        operation: &Operation,
        opened: &Arc<Opened>,
        roots: &[Arc<Opened>],
        how: Option<How>,
    ) -> Result<bool, Failure> {
        let Some(before) = self.snapshot_of(opened).await else {
            return Ok(false);
        };
        let (target, run) = if follows(opened, Some(&before)) {
            let Some((around, path)) = self.around_a_submodule(opened, roots) else {
                return Ok(false);
            };
            let arguments = ["submodule", "update", "--init", "--progress", "--"];
            let arguments = arguments.map(str::to_owned).into_iter().chain([path]);
            (around.target(), GitRun::new(Access::Network, arguments))
        } else if before.upstream.is_some() {
            let arguments = ["pull", "--no-edit", "--progress"].into_iter();
            let arguments = arguments.chain(how.map(|how| match how {
                How::Merge => "--no-rebase",
                How::Rebase => "--rebase",
            }));
            (opened.target(), GitRun::new(Access::Network, arguments))
        } else {
            return Ok(false);
        };
        self.run_git_in(&target, operation, run).await?;
        let after = self.snapshot_of(opened).await;
        Ok(after.is_some_and(|after| after.head.commit() != before.head.commit()))
    }

    pub(crate) async fn snapshot_of(&self, opened: &Arc<Opened>) -> Option<Snapshot> {
        let opened = opened.clone();
        let read = self
            .read
            .run(move |_| repository::snapshot(&opened.repository.to_thread_local()));
        read.await.ok()?.ok()
    }

    /// The repository that has a submodule, and the path of the submodule in it.
    fn around_a_submodule<'a>(
        &self,
        submodule: &Opened,
        roots: &'a [Arc<Opened>],
    ) -> Option<(&'a Arc<Opened>, String)> {
        let root = self.state().root.clone()?;
        let around = roots::of_path(roots, &root, &submodule.location.inside)?;
        let workdir = submodule.location.workdir.to_str()?;
        let path = around.location.in_repository(workdir, &root)?;
        Some((around, path))
    }
}
