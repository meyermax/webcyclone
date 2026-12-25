//! The open merge request of the current branch (G28, GT-190, docs/decisions/0200): its number stands beside the branch in
//! the status bar and opens its page. Only a person who is logged in to the server of the project has it, and the server
//! is asked once for a branch, on a task of its own: the branch in the status bar never waits for the network.

use webcyclone_plugin_api::{
    background::BackgroundTask,
    errors::ApiError,
    manifest::Contribution,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    texts::Message,
};

use super::{Place, ReviewState, commands::OPEN_CURRENT, either, model::prefix, server::Trouble};
use crate::{Git, repository::Head};

pub const ITEM: &str = "git.review-of-branch";
pub(crate) const TASK: &str = "git.find-review";

/// What is known of the current branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Current {
    /// `None`: there is no branch, or the server was not asked yet.
    asked: Option<Branch>,
    found: Option<u64>,
}

/// A branch as the server may know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Branch {
    /// In the repository.
    name: String,
    /// On the server.
    source: String,
}

impl Branch {
    fn new(name: &str, upstream: Option<&str>) -> Self {
        // `origin/card/pay`: the name of a remote has no slash in all but the strangest repositories.
        let source = upstream.and_then(|upstream| upstream.split_once('/'));
        Self {
            name: name.to_owned(),
            source: source.map_or(name, |(_, branch)| branch).to_owned(),
        }
    }

    /// The number of the review of a fork that was checked out here: the server does not find it by the branch.
    fn number(&self) -> Option<u64> {
        self.name.strip_prefix("review/")?.parse().ok()
    }
}

impl ReviewState {
    /// `true`: it is another branch than the server was asked about, or `again`.
    fn is_to_be_found(&self, branch: Option<Branch>, again: bool) -> bool {
        let current = &mut self.lock().current;
        if current.asked == branch && !again {
            return false;
        }
        *current = Current {
            asked: branch,
            found: None,
        };
        true
    }

    fn current(&self) -> Current {
        self.lock().current.clone()
    }

    /// Keeps what the server said of a branch, unless it is another one by now.
    fn found(&self, branch: &Branch, found: Option<u64>) {
        // The page of it may offer Review Mode then.
        self.change(|inner, _| {
            let current = &mut inner.current;
            if current.asked.as_ref() == Some(branch) {
                current.found = found;
            }
        });
    }

    /// The number of the review of the current branch.
    pub fn of_the_branch(&self) -> Option<u64> {
        self.current().found
    }
}

pub(super) fn contributions() -> [Contribution; 2] {
    [
        StatusItem {
            id: ITEM.into(),
            side: Side::Right,
            // Beside the branch, which has 5.
            order: 6,
            initial: None,
        }
        .into(),
        BackgroundTask {
            id: TASK.into(),
            at_start: false,
        }
        .into(),
    ]
}

impl Git {
    /// Looks whether the current branch is another one now; `again`: also when it is the same, because the person logged
    /// in or did something with a review.
    pub(crate) fn look_for_the_review(&self, again: bool) {
        let branch = self.snapshot().and_then(|snapshot| {
            let upstream = snapshot.upstream.as_ref();
            let upstream = upstream.map(|upstream| upstream.name.as_str());
            match &snapshot.head {
                Head::Branch { name, .. } => Some(Branch::new(name, upstream)),
                _ => None,
            }
        });
        let is_the_same = self.reviews.current().asked == branch;
        if self.reviews.is_to_be_found(branch, again) {
            match is_the_same {
                true => self.read_the_mode_again(),
                false => self.leave_the_mode(),
            }
            // Without it the number is only not shown.
            let _ = self.host.background.start(TASK.into());
        }
    }

    /// The task: what was found for the branch before goes at once, the new number comes when the server said it.
    pub(crate) async fn find_the_review(&self) -> Result<(), ApiError> {
        let Some(branch) = self.reviews.current().asked else {
            return self.show_the_number(None);
        };
        self.show_the_number(None)?;
        // Nobody asked for it, so nobody is told why there is none.
        let found = self.review_of(&branch).await.ok().flatten();
        self.reviews.found(&branch, found.map(|(number, _)| number));
        let is_current = self.reviews.current().asked.as_ref() == Some(&branch);
        match found.filter(|_| is_current) {
            Some((number, prefix)) => self.show_the_number(Some(format!("{prefix}{number}"))),
            None => Ok(()),
        }
    }

    async fn review_of(&self, branch: &Branch) -> Result<Option<(u64, char)>, Trouble> {
        let Ok(Place::LoggedIn(project)) = self.place_of_the_reviews().await else {
            return Ok(None);
        };
        let prefix = prefix(project.account.kind);
        if let Some(number) = branch.number() {
            return Ok(Some((number, prefix)));
        }
        let (server, project) = self.server_of_the_project().await?;
        let found = either::of_a_branch(&server, &project.path, &branch.source).await?;
        Ok(found.map(|number| (number, prefix)))
    }

    /// Beside the branch, with a word about Review Mode while it is on.
    pub(super) fn show_the_number(&self, number: Option<String>) -> Result<(), ApiError> {
        let text = match self.reviews.is_in_the_mode() {
            true => "review.of-branch-in-mode",
            false => "review.of-branch",
        };
        let status = number.map(|number| Status {
            text: Message::new(text).with("number", number.as_str()),
            tooltip: Some(Message::new("review.of-branch-tooltip").with("number", number)),
            level: StatusLevel::Normal,
            command: Some(OPEN_CURRENT.into()),
            icon: None,
        });
        self.host.status_bar.update(ITEM.into(), status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g28_gt190_the_server_is_asked_once_for_a_branch() {
        let state = ReviewState::default();
        let card = Branch::new("card", Some("origin/card/pay"));
        assert_eq!(card.source, "card/pay", "the name on the server");
        assert_eq!(Branch::new("card", None).source, "card");
        assert!(!state.is_to_be_found(None, false), "there is no branch");
        assert!(state.is_to_be_found(Some(card.clone()), false));
        state.found(&card, Some(12));
        assert!(!state.is_to_be_found(Some(card.clone()), false));
        assert_eq!(state.of_the_branch(), Some(12));
        assert!(state.is_to_be_found(Some(card.clone()), true));
        assert_eq!(state.of_the_branch(), None, "until the server says it");

        // The answer for the branch before comes late.
        let main = Branch::new("main", None);
        assert!(state.is_to_be_found(Some(main.clone()), false));
        state.found(&card, Some(12));
        assert_eq!(state.of_the_branch(), None);
        assert!(state.is_to_be_found(None, false));
        let fork = Branch::new("review/31", None);
        assert_eq!((fork.number(), main.number()), (Some(31), None));
        assert_eq!(Branch::new("review/old", None).number(), None);
    }
}
