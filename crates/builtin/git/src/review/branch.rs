//! The branch of a merge request in the repository of the person (G28, GT-190, docs/decisions/0200): it is fetched by
//! `git`, then checked out or shown in the log. A review of a fork, or one that is over and whose branch the server may
//! have deleted, has a reference of its own on the server, by its number.

use webcyclone_plugin_api::hosting::Kind;

use super::{Selected, model::Stage};
use crate::{
    Git,
    branches::LOCAL,
    hosting::remote_of,
    log::commands::WINDOW,
    operations::{Operation, Told},
    run::Access,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Checkout,
    ShowInLog,
    /// It is checked out and the target is merged into it: the conflicts are resolved as the ones of any merge, and the
    /// person pushes what came of it.
    MergeTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewBranch {
    kind: Kind,
    number: u64,
    source: String,
    target: String,
    /// The branch is not one of the project any more, or never was.
    is_by_number: bool,
    pub then: Then,
}

impl ReviewBranch {
    pub(super) fn new(review: &Selected, then: Then) -> Self {
        Self {
            kind: review.project.account.kind,
            number: review.number,
            source: review.source.clone(),
            target: review.target.clone(),
            is_by_number: review.is_of_a_fork || review.stage != Stage::Open,
            then,
        }
    }

    /// The local branch it is checked out as.
    pub fn local(&self) -> String {
        match self.is_by_number {
            true => format!("review/{}", self.number),
            false => self.source.clone(),
        }
    }

    /// What is fetched, and the reference that it is kept as.
    fn fetched(&self, remote: &str) -> (String, String) {
        let number = self.number;
        let (from, to) = match (self.is_by_number, self.kind) {
            (false, _) => (format!("refs/heads/{}", self.source), self.source.clone()),
            (true, Kind::GitLab) => (
                format!("refs/merge-requests/{number}/head"),
                format!("merge-requests/{number}"),
            ),
            (true, Kind::GitHub) => (format!("refs/pull/{number}/head"), format!("pull/{number}")),
        };
        let kept = format!("refs/remotes/{remote}/{to}");
        (format!("+{from}:{kept}"), kept)
    }

    /// How the branch becomes the current one.
    fn switch(&self, is_there: bool, kept: &str) -> Vec<String> {
        let local = self.local();
        let arguments = match (is_there, self.is_by_number) {
            (true, _) => vec!["switch", &local],
            // Nothing is pushed to the reference of a number.
            (false, true) => vec!["switch", "-c", &local, "--no-track", kept],
            (false, false) => vec!["switch", "-c", &local, "--track", kept],
        };
        arguments.into_iter().map(str::to_owned).collect()
    }

    /// The same as an operation that Smart Checkout can do again: what was fetched is there already.
    fn checkout_again(&self, is_there: bool, kept: String) -> Operation {
        let local = self.local();
        let branch = format!("{LOCAL}{local}");
        match (is_there, self.is_by_number) {
            // With the commits that came since the last time.
            (true, false) => Operation::CheckoutAndUpdate { branch },
            (true, true) => Operation::Checkout { branch },
            (false, _) => Operation::Create {
                name: local,
                from: Some(kept),
            },
        }
    }
}

impl Git {
    pub(crate) async fn take_the_branch(
        &self,
        operation: &Operation,
        wanted: &ReviewBranch,
    ) -> Option<Told> {
        let opened = self.state().repository.clone();
        let remote = match opened {
            Some(opened) => {
                let read = self
                    .read
                    .run(move |_| remote_of(&opened.repository.to_thread_local()));
                read.await.ok().flatten()
            }
            None => None,
        };
        let Some((remote, _)) = remote else {
            return Some(Told::new("git.no-remote"));
        };
        let (what, kept) = wanted.fetched(&remote);
        let fetch = ["fetch", "--progress", remote.as_str(), what.as_str()];
        let mut fetch = fetch.map(str::to_owned).to_vec();
        let target = format!("refs/remotes/{remote}/{}", wanted.target);
        if wanted.then == Then::MergeTarget {
            fetch.push(format!("+refs/heads/{}:{target}", wanted.target));
        }
        if let Err(failure) = self.run_git(operation, Access::Network, fetch).await {
            return Some(self.failed(&failure, operation));
        }
        if wanted.then == Then::ShowInLog {
            self.log.set_branch(Some(kept));
            // The window says itself why it does not open.
            let _ = self.host.tool_windows.show(WINDOW.into(), true);
            return None;
        }
        self.branching.operations.set_cancellable(false);
        self.finishing(Some(operation.message()));
        let branches = match self.read_branches().await {
            Ok(branches) => branches,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        let local = wanted.local();
        let is_there = branches.local(&local).is_some();
        let switch = wanted.switch(is_there, &kept);
        if let Err(failure) = self.run_git(operation, Access::Write, switch).await {
            // Changes that are in the way can go along, as with any checkout (G2, `crate::smart`).
            let again = wanted.checkout_again(is_there, kept);
            return Some(self.failed(&failure, &again));
        }
        if is_there {
            // The commits that came since the last time. A branch with commits of its own stays as it is.
            let forward = ["merge", "--ff-only", kept.as_str()].map(str::to_owned);
            let _ = self
                .run_git(operation, Access::Write, forward.to_vec())
                .await;
        }
        if wanted.then == Then::MergeTarget {
            // Another operation: it says itself what the conflicts are and what to do with them.
            let merge = Operation::Merge { branch: target };
            self.branching.operations.queue_first(merge);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{Project, accounts::Account, model::Person};

    fn branch(kind: Kind, is_by_number: bool) -> ReviewBranch {
        ReviewBranch {
            kind,
            number: 12,
            source: "card/pay".into(),
            target: "main".into(),
            is_by_number,
            then: Then::Checkout,
        }
    }

    /// The server may have deleted the branch of what is merged or closed, and has the one of a fork elsewhere.
    #[test]
    fn g28_gt190_whose_branch_is_taken_by_the_number() {
        let of = |stage, is_of_a_fork| {
            let account = Account {
                kind: Kind::GitLab,
                address: "https://git.example.com".into(),
                person: Person::default(),
            };
            let project = Project {
                account,
                path: "team/shop".into(),
            };
            let review = Selected {
                project,
                number: 12,
                updated: 0,
                address: String::new(),
                stage,
                source: "card/pay".into(),
                target: "main".into(),
                is_of_a_fork,
            };
            ReviewBranch::new(&review, Then::Checkout).local()
        };
        assert_eq!(of(Stage::Open, false), "card/pay");
        assert_eq!(of(Stage::Open, true), "review/12");
        assert_eq!(of(Stage::Merged, false), "review/12");
        assert_eq!(of(Stage::Closed, false), "review/12");
    }

    #[test]
    fn g28_gt190_what_is_fetched_and_checked_out() {
        let own = branch(Kind::GitLab, false);
        let kept = "refs/remotes/origin/card/pay";
        let expected = (format!("+refs/heads/card/pay:{kept}"), kept.to_owned());
        assert_eq!(own.fetched("origin"), expected);
        assert_eq!(own.local(), "card/pay");
        let new = own.switch(false, kept);
        assert_eq!(new, ["switch", "-c", "card/pay", "--track", kept]);
        assert_eq!(own.switch(true, kept), ["switch", "card/pay"]);

        let fork = branch(Kind::GitLab, true);
        let kept = "refs/remotes/up/merge-requests/12";
        let expected = (format!("+refs/merge-requests/12/head:{kept}"), kept.into());
        assert_eq!(fork.fetched("up"), expected);
        let new = fork.switch(false, kept);
        assert_eq!(new, ["switch", "-c", "review/12", "--no-track", kept]);
        // G2: the same again with the changes put away.
        let again = fork.checkout_again(false, kept.to_owned());
        let from = Some(kept.to_owned());
        let name = "review/12".to_owned();
        assert_eq!(again, Operation::Create { name, from });
        let branch_of = |name: &str| format!("refs/heads/{name}");
        let there = own.checkout_again(true, String::new());
        let branch_there = branch_of("card/pay");
        assert_eq!(
            there,
            Operation::CheckoutAndUpdate {
                branch: branch_there
            }
        );
        let (what, _) = branch(Kind::GitHub, true).fetched("up");
        assert_eq!(what, "+refs/pull/12/head:refs/remotes/up/pull/12");
    }
}
