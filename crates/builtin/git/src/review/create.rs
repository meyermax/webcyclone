//! A new merge request (G30, GT-189, docs/decisions/0200): what it begins with by the commits of the branch, and how it is
//! created — the branch goes to the server first, in the queue of the operations, as a push does.

use webcyclone_plugin_api::errors::ApiError;

use super::{Project, commands::NEW, either, model::Person, server::Trouble};
use crate::{
    Git,
    branches::{self, LOCAL},
    hosting::remote_of,
    operations::{Operation, Told},
    push::Order,
    repository::Head,
    run::{Access, GitRun},
};

/// So many commits are read for the title and the description.
const COMMITS: &str = "--max-count=50";

/// What the person fills in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewReview {
    /// The local branch, and the one of the server that it goes into.
    pub source: String,
    pub target: String,
    pub title: String,
    pub description: String,
    pub is_draft: bool,
    pub squash: bool,
    pub removes_source: bool,
    pub assignees: Vec<Person>,
    pub reviewers: Vec<Person>,
    pub labels: Vec<String>,
}

/// What a new merge request begins with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beginning {
    pub new: NewReview,
    /// How many commits it has, as far as the last fetch knows the target; at most as many as are read.
    pub commits: usize,
    /// The open merge request that the branch has already.
    pub existing: Option<u64>,
}

/// How the project wants its merge requests, as its server says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Habits {
    pub target: String,
    pub squash: bool,
    pub removes_source: bool,
}

/// A creation in the queue of the operations: the page waits for the answer with this number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creation {
    pub id: u64,
    pub project: Project,
    pub new: NewReview,
}

/// The commits of a branch, the newest first, as `git log` wrote them: the subject and the rest of the message.
fn commits_of(output: &str) -> Vec<(String, String)> {
    let commits = output.split('\u{1e}').map(str::trim);
    let commits = commits.filter(|commit| !commit.is_empty());
    let commits = commits.map(|commit| {
        let (subject, body) = commit.split_once('\u{1f}').unwrap_or((commit, ""));
        (subject.trim().to_owned(), body.trim().to_owned())
    });
    commits.collect()
}

/// The title and the description: the words of the only commit; of several the name of the branch and their subjects, the
/// oldest first.
fn words_of(commits: &[(String, String)], branch: &str) -> (String, String) {
    match commits {
        [] => (readable(branch), String::new()),
        [(subject, body)] => (subject.clone(), body.clone()),
        several => {
            let lines = several
                .iter()
                .rev()
                .map(|(subject, _)| format!("- {subject}"));
            let lines: Vec<String> = lines.collect();
            (readable(branch), lines.join("\n"))
        }
    }
}

/// `card/pay-by_card` as `Pay by card`.
fn readable(branch: &str) -> String {
    let name = branch.rsplit('/').next().unwrap_or(branch);
    let name = name.replace(['-', '_'], " ");
    let mut signs = name.trim().chars();
    match signs.next() {
        Some(first) => first.to_uppercase().chain(signs).collect(),
        None => branch.to_owned(),
    }
}

impl Git {
    /// What a merge request of a branch begins with: of the current one and into the main one of the project, unless the
    /// person chose others.
    pub(super) async fn beginning(
        &self,
        project: &Project,
        source: Option<String>,
        target: Option<String>,
    ) -> Result<Beginning, Trouble> {
        let server = self.server_of(&project.account).await?;
        let habits = either::habits(&server, &project.path).await?;
        let source = match source {
            Some(source) => source,
            None => self.branch_now().unwrap_or_default(),
        };
        let target = target.unwrap_or(habits.target);
        let commits = self.commits_between(&target, &source).await;
        let (title, description) = words_of(&commits, &source);
        let existing = match source.is_empty() {
            true => None,
            false => either::of_a_branch(&server, &project.path, &source).await?,
        };
        Ok(Beginning {
            commits: commits.len(),
            existing,
            new: NewReview {
                source,
                target,
                title,
                description,
                squash: habits.squash,
                removes_source: habits.removes_source,
                ..NewReview::default()
            },
        })
    }

    /// The commits of the branch that the target does not have, as far as the last fetch knows it. None is no trouble: the
    /// person writes the title.
    async fn commits_between(&self, target: &str, source: &str) -> Vec<(String, String)> {
        let opened = self.state().repository.clone();
        let (Some(opened), Some(place)) = (opened, self.target()) else {
            return Vec::new();
        };
        let remote = self
            .read
            .run(move |_| remote_of(&opened.repository.to_thread_local()));
        let Ok(Some((remote, _))) = remote.await else {
            return Vec::new();
        };
        let range = format!("refs/remotes/{remote}/{target}..{LOCAL}{source}");
        let run = GitRun::new(
            Access::Read,
            [
                "log",
                "--format=%s%x1f%b%x1e",
                COMMITS,
                range.as_str(),
                "--",
            ],
        );
        let output = self.queue().run(&place, run).await;
        let output = output.map(|output| commits_of(&String::from_utf8_lossy(&output.stdout)));
        output.unwrap_or_default()
    }

    /// The operation: sends the branch when the server does not have its commits, creates the merge request and shows it.
    pub(crate) async fn create_the_review(
        &self,
        operation: &Operation,
        creation: &Creation,
    ) -> Option<Told> {
        let mut new = creation.new.clone();
        match self.branch_on_the_server(operation, &new.source).await {
            Ok(branch) => new.source = branch,
            Err(told) => {
                // Why the push did not go is said as of any push.
                self.reviews
                    .was_created(creation.id, Err(Trouble::NotPushed));
                return told;
            }
        }
        let created = async {
            let server = self.server_of(&creation.project.account).await?;
            either::create(&server, &creation.project.path, &new).await
        };
        let created = created.await;
        let number = created.as_ref().ok().copied();
        self.reviews.was_created(creation.id, created);
        if let Some(number) = number {
            self.reviews.changed(number);
            self.look_for_the_review(true);
            let _ = self.host.native_views.close(NEW.into(), String::new());
            let _ = self.open_page(&number.to_string());
        }
        None
    }

    /// The name of the branch on the server, which has all its commits then; `Err`: what the push said.
    async fn branch_on_the_server(
        &self,
        operation: &Operation,
        source: &str,
    ) -> Result<String, Option<Told>> {
        let branches = self.read_branches().await;
        let branches = branches.map_err(|failure| Some(self.failed(&failure, operation)))?;
        let local = branches.local(source);
        let upstream = local.and_then(|local| branches.remote(local.upstream.as_deref()?));
        let is_there = local.is_some_and(|local| matches!(local.ahead_behind, Some((0, _))));
        if let Some(upstream) = upstream.filter(|_| is_there) {
            return Ok(upstream.branch.clone());
        }
        let opened = self.state().repository.clone();
        let opened = opened.ok_or_else(|| Some(Told::new("git.no-repository-push")))?;
        let branch = source.to_owned();
        let target = self
            .read
            .run(move |_| branches::push_target(&opened.repository.to_thread_local(), &branch));
        let Ok(Ok(Some(target))) = target.await else {
            return Err(Some(Told::new("git.no-remote")));
        };
        let there = target.branch.strip_prefix(LOCAL).unwrap_or(&target.branch);
        // Where git itself decides by the configuration, the branch keeps its name.
        let there = match there.is_empty() {
            true => source.to_owned(),
            false => there.to_owned(),
        };
        let order = Order {
            repository: None,
            branch: source.to_owned(),
            target,
            up_to: None,
        };
        let told = self.send(operation, &order, None).await;
        match &told {
            Some(said) if said.is_a_push() => Ok(there),
            _ => Err(told),
        }
    }

    pub(super) fn branch_now(&self) -> Option<String> {
        match self.snapshot()?.head {
            Head::Branch { name, .. } => Some(name),
            _ => None,
        }
    }

    pub(super) fn begin_to_create(&self) -> Result<(), ApiError> {
        self.host.native_views.open(NEW.into(), String::new(), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g30_gt189_the_words_of_the_commits() {
        let one = "Pay by card\u{1f}Because people\nask for it.\n\u{1e}\n";
        let one = commits_of(one);
        let body = "Because people\nask for it.".to_owned();
        assert_eq!(one, [("Pay by card".to_owned(), body.clone())]);
        assert_eq!(words_of(&one, "card"), ("Pay by card".into(), body));
        let several = commits_of("The sum\u{1f}\u{1e}\nThe card\u{1f}More\u{1e}\n");
        assert_eq!(several.len(), 2);
        let (title, description) = words_of(&several, "card/pay-by_card");
        assert_eq!(title, "Pay by card");
        assert_eq!(description, "- The card\n- The sum", "the oldest first");
        assert_eq!(words_of(&[], "main"), ("Main".into(), String::new()));
        assert_eq!(commits_of(""), []);
    }
}
