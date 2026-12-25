//! Merge requests of GitLab and pull requests of GitHub (G27…G30, G54, docs/decisions/0200): the window Merge Requests.
//!
//! - [`http`]: a request to a server through `curl` of the system; [`server`]: a server with the token of the person, and
//!   why it refuses; `gitlab`: what GitLab says and how; [`model`]: the same for both hostings.
//! - [`accounts`]: who the person is on which server; the tokens are in the keychain. `seen`: what is new to the person.
//! - [`ReviewSource`]: what the view reads through: the plugin, or a source of a test.
//! - [`ReviewState`]: what the commands and the lists of the filters tell the view.
//! - [`commands`]: the commands of the window.
//!
//! Nothing is asked over the network before the person shows the window and is logged in to the server of the project, and
//! nothing that other people see is done but by a press of the person. An agent of the control API reads neither the
//! window nor the token, and none of what is sent is open to it (`crates/control_api/src/policy.rs`).

pub mod accounts;
pub mod commands;
mod gitlab;
pub mod http;
pub mod model;
mod seen;
pub mod server;
mod source;

use std::{
    future::poll_fn,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Poll, Waker},
};

use webcyclone_plugin_api::{BoxFuture, hosting::Kind, texts::Message};

use accounts::Account;
use model::{Filter, Mine, Page, Stage, Time};
use server::Trouble;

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

    fn state(&self) -> &Arc<ReviewState>;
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
    selected: Option<Selected>,
    wakers: Vec<Waker>,
}

/// The review that the commands are about: the selected row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub project: Project,
    pub number: u64,
    pub updated: Time,
    /// Its page in the browser.
    pub address: String,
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

    /// The view says which row is selected.
    pub fn select(&self, selected: Option<Selected>) {
        self.lock().selected = selected;
    }

    pub fn selected(&self) -> Option<Selected> {
        self.lock().selected.clone()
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
