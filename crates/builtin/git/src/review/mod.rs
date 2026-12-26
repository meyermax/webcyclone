//! Merge requests of GitLab and pull requests of GitHub (G27…G30, G54, docs/decisions/0200): the window Merge Requests.
//!
//! - [`http`]: a request to a server through `curl` of the system; [`server`]: a server with the token of the person, and
//!   why it refuses; `gitlab`: what GitLab says and how; [`model`]: the same for both hostings.
//! - [`accounts`]: who the person is on which server; the tokens are in the keychain. `seen`: what is new to the person.
//! - [`ReviewSource`]: what the view reads through: the plugin, or a source of a test.
//! - [`ReviewState`]: what the commands and the lists of the filters tell the view; [`lines`]: what is said at the lines of
//!   a review, for the tabs of its differences.
//! - [`commands`]: the commands of the window.
//!
//! Nothing is asked over the network before the person shows the window and is logged in to the server of the project, and
//! nothing that other people see is done but by a press of the person. An agent of the control API reads neither the
//! window nor the token, and none of what is sent is open to it (`crates/control_api/src/policy.rs`).

pub mod accounts;
pub mod branch;
pub mod commands;
pub mod create;
pub mod current;
pub mod detail;
mod either;
mod github;
mod gitlab;
pub mod http;
pub mod lines;
pub mod mode;
pub mod model;
pub mod own;
mod seen;
pub mod server;
mod source;
pub(crate) mod viewed;

// What the person writes for an agent, which no server hears (L37).
pub mod notes;

use std::{
    future::poll_fn,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Poll, Waker},
};

use webcyclone_plugin_api::{BoxFuture, hosting::Kind, texts::Message};

use accounts::Account;
use create::{Beginning, NewReview};
use detail::{Act, Detail, Entry, ReviewCommit, ReviewFile, Revisions};
use lines::Talk;
use model::{Filter, Mine, Page, Person, Review, Stage, Time};
use server::Trouble;

use crate::{
    diff::{DiffKey, Revision},
    jira::Card,
};

/// The project on its server, as the person is known there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub account: Account,
    /// `group/team/shop`.
    pub path: String,
}

/// Where the reviews of the project are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The project is in no repository.
    NoRepository,
    /// The repository has no remote on a server.
    NoHosting,
    /// The remote is on a hosting that is neither GitLab nor GitHub: its host.
    Another(String),
    /// The person has to log in to the server.
    LoggedOut {
        kind: Kind,
        address: String,
    },
    LoggedIn(Project),
}

/// What the window reads through: the plugin, or a source of a test. The futures do their work on the threads of the
/// plugin; one that is dropped ends its request.
pub trait ReviewSource: Send + Sync {
    fn place(&self) -> BoxFuture<'static, Result<Place, String>>;

    /// Asks the server who has the token, and keeps the account. `Err`: why the person is not logged in.
    fn log_in(
        &self,
        kind: Kind,
        address: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>>;

    fn reviews(
        &self,
        project: &Project,
        filter: &Filter,
        page: u32,
    ) -> BoxFuture<'static, Result<Page, Trouble>>;

    // One review, by its number (G28).

    fn detail(&self, project: &Project, number: u64)
    -> BoxFuture<'static, Result<Detail, Trouble>>;

    /// Its files, or the ones of one of its commits.
    fn files(
        &self,
        project: &Project,
        number: u64,
        commit: Option<&str>,
    ) -> BoxFuture<'static, Result<Vec<ReviewFile>, Trouble>>;

    /// The newest first.
    fn commits(
        &self,
        project: &Project,
        number: u64,
    ) -> BoxFuture<'static, Result<Vec<ReviewCommit>, Trouble>>;

    /// The oldest first.
    fn timeline(
        &self,
        project: &Project,
        number: u64,
    ) -> BoxFuture<'static, Result<Vec<Entry>, Trouble>>;

    /// Does what the person pressed. Other people see it.
    fn act(
        &self,
        project: &Project,
        number: u64,
        act: Act,
    ) -> BoxFuture<'static, Result<(), Trouble>>;

    /// The people of the project, for `@`.
    fn people(&self, project: &Project) -> BoxFuture<'static, Result<Vec<Person>, Trouble>>;

    // A new one (G30).

    /// What it begins with: of the current branch and into the main one unless others are given.
    fn beginning(
        &self,
        project: &Project,
        source: Option<String>,
        target: Option<String>,
    ) -> BoxFuture<'static, Result<Beginning, Trouble>>;

    /// The text of a template of the description.
    fn template(
        &self,
        project: &Project,
        name: &str,
    ) -> BoxFuture<'static, Result<String, Trouble>>;

    /// Sends the branch and creates it: its number.
    fn create(&self, project: &Project, new: NewReview)
    -> BoxFuture<'static, Result<u64, Trouble>>;

    /// The cards of the issues of Jira whose numbers are in a text (G55).
    fn cards(&self, text: &str) -> BoxFuture<'static, Vec<Card>>;

    /// Shows the page of a review.
    fn open(&self, number: u64);

    /// Closes the tab of a new one.
    fn leave_the_new_one(&self);

    /// Gives a file of the person to the project on the server: the Markdown that shows it.
    fn upload(&self, project: &Project, file: &str) -> BoxFuture<'static, Result<String, Trouble>>;

    /// Shows the difference of a file between two commits; `files`: the ones the tab goes through.
    fn open_diff(&self, revisions: &Revisions, files: &[ReviewFile], at: usize);

    /// The person looks at the page of a review: it is not new until it changes again.
    fn has_opened(&self, project: &Project, number: u64, updated: Time);

    /// Which of the files the person has viewed.
    fn viewed(&self, project: &Project, number: u64, files: &[ReviewFile]) -> Vec<bool>;

    fn set_viewed(&self, project: &Project, number: u64, files: &[ReviewFile], is_viewed: bool);

    fn state(&self) -> &Arc<ReviewState>;

    /// The page has read what is said at the lines of its files: the tabs of the differences and Review Mode show it.
    fn keep_talk(&self, talk: Talk) {
        self.state().keep_talk(talk);
    }
}

/// The source of the window of the plugin.
pub(crate) fn source(git: &Arc<crate::Git>) -> Arc<dyn ReviewSource> {
    Arc::new(source::GitReviews(git.clone()))
}

/// The words for the person about a request that gave nothing.
pub fn said(trouble: &Trouble) -> Message {
    match trouble {
        Trouble::NoConnection(words) => {
            Message::new("reviews.no-connection").with("reason", words.as_str())
        }
        Trouble::NoProgram(words) => {
            Message::new("reviews.no-program").with("reason", words.as_str())
        }
        Trouble::WrongToken => Message::new("reviews.wrong-token"),
        Trouble::Forbidden(words) if words.is_empty() => Message::new("reviews.forbidden"),
        Trouble::Forbidden(words) => {
            Message::new("reviews.forbidden-because").with("reason", words.as_str())
        }
        Trouble::NotFound => Message::new("reviews.not-found"),
        Trouble::Refused { status, words } => Message::new("reviews.refused")
            .with("status", status.to_string())
            .with("reason", words.as_str()),
        Trouble::Unreadable => Message::new("reviews.unreadable"),
        Trouble::AnotherServer => Message::new("reviews.another-server"),
        Trouble::NotPushed => Message::new("reviews.not-pushed"),
        Trouble::Stopped => Message::new("reviews.stopped"),
    }
}

/// What the commands tell the view, and the filter of the list, which the lists of the filters change too.
#[derive(Default)]
pub struct ReviewState(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    /// Grows with every change.
    generation: u64,
    filter: Filter,
    /// The last time the list was to be read again, and the last time the server or the person may have changed.
    reload: u64,
    place: u64,
    /// The last time the person asked to log in, with another account or for the first time.
    login: u64,
    /// The review that was opened last, by its number, and when.
    opened: (u64, u64),
    /// The review that the person did something with last, by its number, and when.
    changed: (u64, u64),
    /// The files that the last differences were opened from, by the two commits of each.
    files: Vec<(Between, Vec<DiffKey>)>,
    /// What was said at the lines of the last reviews (G29).
    talks: Vec<Arc<Talk>>,
    /// Review Mode while it is on, and what its task has to do (G52).
    mode: (Option<mode::Mode>, mode::Wanted),
    /// Where the person begins a conversation from the editor, until the tab of the difference takes it.
    comment: Option<(DiffKey, usize)>,
    /// What the person wrote for an agent, and how many times they did (L37).
    notes: (u64, Vec<notes::NoteForAgent>),
    selected: Option<Selected>,
    /// The page in the browser that a view wants to open, and what its lists have.
    link: Option<String>,
    offered: Offered,
    /// The review of the current branch.
    current: current::Current,
    /// The number of the last creation, and the answers that no page took yet.
    creations: (u64, Vec<Created>),
    wakers: Vec<Waker>,
}

/// What the lists of the page in front let the person choose from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    pub commits: Vec<ReviewCommit>,
    /// Who is asked to review it already.
    pub reviewers: Vec<Person>,
    /// The page of a new one: what is chosen.
    pub new: NewReview,
}

/// A creation that ended: its number, and the merge request it made.
type Created = (u64, Result<u64, Trouble>);

/// Two commits that a difference of a review is between.
type Between = (Revision, Revision);

/// The lists of so many differences are remembered.
const LISTS: usize = 16;

/// The review that the commands are about: the selected row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub project: Project,
    pub number: u64,
    pub updated: Time,
    /// Its page in the browser.
    pub address: String,
    pub stage: Stage,
    pub source: String,
    pub target: String,
    pub is_of_a_fork: bool,
}

impl Selected {
    pub fn new(project: &Project, review: &Review) -> Self {
        Self {
            project: project.clone(),
            number: review.number,
            updated: review.updated,
            address: review.address.clone(),
            stage: review.stage,
            source: review.source.clone(),
            target: review.target.clone(),
            is_of_a_fork: review.is_of_a_fork,
        }
    }
}

/// What changed since a generation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub generation: u64,
    /// Another filter, or Refresh.
    pub reload: bool,
    /// Another remote, a login or a logout.
    pub place: bool,
    /// The person wants to log in.
    pub login: bool,
    /// The number of a review that was opened: it is not new any more.
    pub opened: Option<u64>,
    /// The number of a review that the person did something with: approved it, merged it.
    pub changed: Option<u64>,
}

impl ReviewState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Inner, u64)) {
        let mut inner = self.lock();
        inner.generation += 1;
        let generation = inner.generation;
        change(&mut inner, generation);
        let wakers = std::mem::take(&mut inner.wakers);
        drop(inner);
        wakers.into_iter().for_each(Waker::wake);
    }

    pub fn filter(&self) -> Filter {
        self.lock().filter.clone()
    }

    /// Changes the filter; the list is read again when it is another one then.
    pub fn set_filter(&self, set: impl FnOnce(&mut Filter)) {
        let mut filter = self.filter();
        set(&mut filter);
        self.change(|inner, generation| {
            if inner.filter != filter {
                inner.filter = filter;
                inner.reload = generation;
            }
        });
    }

    /// A quick filter goes on, or off when it was on.
    pub fn toggle(&self, mine: Mine) {
        self.set_filter(|filter| {
            filter.mine = (filter.mine != Some(mine)).then_some(mine);
        });
    }

    pub fn set_stage(&self, stage: Option<Stage>) {
        self.set_filter(|filter| filter.stage = stage);
    }

    pub fn reload(&self) {
        self.change(|inner, generation| inner.reload = generation);
    }

    /// The remotes may be others, or the person logged in or out.
    pub fn place_changed(&self) {
        self.change(|inner, generation| inner.place = generation);
    }

    pub fn ask_to_log_in(&self) {
        self.change(|inner, generation| inner.login = generation);
    }

    pub fn opened(&self, number: u64) {
        self.change(|inner, generation| inner.opened = (generation, number));
    }

    /// The person did something with a review: its page and the list are read again.
    pub fn changed(&self, number: u64) {
        self.change(|inner, generation| {
            inner.changed = (generation, number);
            inner.reload = generation;
        });
    }

    /// Remembers the files that the difference of one of them is opened from.
    pub(crate) fn keep_files(&self, files: Vec<DiffKey>) {
        let Some(first) = files.first() else {
            return;
        };
        let between = (first.old.clone(), first.new.clone());
        let lists = &mut self.lock().files;
        lists.retain(|(known, _)| *known != between);
        lists.insert(0, (between, files));
        lists.truncate(LISTS);
    }

    /// The files that a difference between two commits was opened from.
    pub(crate) fn files_of(&self, key: &DiffKey) -> Option<Vec<DiffKey>> {
        let inner = self.lock();
        let mut lists = inner.files.iter();
        let found = lists.find(|((old, new), _)| *old == key.old && *new == key.new);
        found.map(|(_, files)| files.clone())
    }

    /// What the server said last at the lines of a review; the tabs of its differences hear of it when it is new.
    /// `false`: nothing is new.
    pub(crate) fn keep_talk(&self, talk: Talk) -> bool {
        if self.lock().talks.iter().any(|known| **known == talk) {
            return false;
        }
        self.change(|inner, _| {
            let is_another =
                |known: &Arc<Talk>| known.number != talk.number || known.project != talk.project;
            inner.talks.retain(is_another);
            inner.talks.insert(0, Arc::new(talk));
            inner.talks.truncate(LISTS);
        });
        true
    }

    /// What is said at the lines of a difference; `None`: it is of no review, or nobody has read what is said there.
    pub fn talk_of(&self, key: &DiffKey) -> Option<Arc<Talk>> {
        let inner = self.lock();
        inner.talks.iter().find(|talk| talk.is_about(key)).cloned()
    }

    /// The view says which row is selected.
    pub fn select(&self, selected: Option<Selected>) {
        self.lock().selected = selected;
    }

    pub fn selected(&self) -> Option<Selected> {
        self.lock().selected.clone()
    }

    /// The view says which page of the server the person wants to see.
    pub fn wants_the_page(&self, address: Option<String>) {
        self.lock().link = address;
    }

    pub(crate) fn take_the_page(&self) -> Option<String> {
        self.lock().link.take()
    }

    /// A creation goes into the queue: its number.
    pub(crate) fn begins_to_create(&self) -> u64 {
        let creations = &mut self.lock().creations;
        creations.0 += 1;
        creations.0
    }

    /// How a creation ended; the first answer counts.
    pub(crate) fn was_created(&self, id: u64, answer: Result<u64, Trouble>) {
        self.change(|inner, _| {
            let answers = &mut inner.creations.1;
            if answers.iter().all(|(known, _)| *known != id) {
                answers.push((id, answer));
            }
        });
    }

    fn take_created(&self, id: u64) -> Option<Result<u64, Trouble>> {
        let answers = &mut self.lock().creations.1;
        let at = answers.iter().position(|(known, _)| *known == id)?;
        Some(answers.remove(at).1)
    }

    /// The view says what the person chooses from.
    pub fn offer(&self, offered: Offered) {
        self.lock().offered = offered;
    }

    pub(crate) fn offered(&self) -> Offered {
        self.lock().offered.clone()
    }

    pub fn seen(&self) -> u64 {
        self.lock().generation
    }

    pub fn news(&self, since: u64) -> News {
        let inner = self.lock();
        News {
            generation: inner.generation,
            reload: inner.reload > since,
            place: inner.place > since,
            login: inner.login > since,
            opened: (inner.opened.0 > since).then_some(inner.opened.1),
            changed: (inner.changed.0 > since).then_some(inner.changed.1),
        }
    }

    /// Ends once there is something newer.
    pub fn after(self: &Arc<Self>, seen: u64) -> impl Future<Output = ()> + Send + 'static {
        let state = self.clone();
        poll_fn(move |context| {
            let mut inner = state.lock();
            if inner.generation > seen {
                return Poll::Ready(());
            }
            let waker = context.waker();
            if !inner.wakers.iter().any(|known| known.will_wake(waker)) {
                inner.wakers.push(waker.clone());
            }
            Poll::Pending
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g27_gt182_the_list_is_read_again_when_the_filter_is_another_one() {
        let state = ReviewState::default();
        state.set_stage(Some(Stage::Open));
        let news = state.news(0);
        assert_eq!((news.generation, news.reload), (1, false), "it was so");
        state.toggle(Mine::ToReview);
        assert!(state.news(1).reload);
        assert_eq!(state.filter().mine, Some(Mine::ToReview));
        state.toggle(Mine::Own);
        assert_eq!(state.filter().mine, Some(Mine::Own));
        state.toggle(Mine::Own);
        assert_eq!(state.filter(), Filter::default());
        let seen = state.seen();
        state.place_changed();
        let news = state.news(seen);
        assert!(news.place && !news.reload);
        state.reload();
        assert!(state.news(seen + 1).reload && !state.news(seen + 1).place);
        state.opened(12);
        assert_eq!(state.news(seen + 2).opened, Some(12));
        assert_eq!(
            state.news(seen + 3),
            News {
                generation: seen + 3,
                ..News::default()
            }
        );
        state.ask_to_log_in();
        assert!(state.news(seen + 3).login);
    }
}
