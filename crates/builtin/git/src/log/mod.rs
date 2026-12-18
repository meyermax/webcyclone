//! The log of the repository (GIT-6), step 8 of stage 3, docs/decisions/0059: what the tool window Git shows,
//! without GPUI.
//!
//! - [`history`]: the commits in the order of `git log --topo-order`, read with `gix` on the thread `git.log`
//!   by parts, with the lines of the graph laid out on the same thread ([`graph`]); the first rows come at
//!   once, the rest follows; a newer reading stops an older one.
//! - [`details`]: the whole message, the author, the date and the files of one commit against its first
//!   parent, on the thread `git.read`.
//! - [`LogState`]: what the commands of the plugin and the view share: the filters, the news that the
//!   repository changed, a commit to select.
//! - [`LogSource`]: what the view reads through: the plugin, or a source of a test.

pub mod commands;
pub mod details;
pub mod graph;
pub mod history;
pub(crate) mod source;

use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
    time::Duration,
};

pub use gix::ObjectId;
/// The time zone the view writes the dates in (`jiff`).
pub use jiff::tz::TimeZone as Zone;
use webcyclone_plugin_api::BoxFuture;

pub use details::{ChangeKind, ChangedFile, Details};
use graph::Graph;

/// The log as the plugin reads it, for the window and the tests.
pub fn source(git: &Arc<crate::Git>) -> Arc<dyn LogSource> {
    Arc::new(source::GitLog(git.clone()))
}

/// Which commits the log shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Filter {
    /// A branch by its full name (`refs/heads/main`, `refs/remotes/origin/main`): the commits it reaches. `HEAD`: the
    /// ones HEAD reaches. `<one>...<other>`, as `git log` writes it: the commits of either that the other does not
    /// have (Compare with Current of the tree of the branches, UI-24). None: every branch, every tag and HEAD.
    pub branch: Option<String>,
    /// The commits of one author by the name the log shows; then the list is flat, without the graph
    /// (docs/decisions/0050: the commits of an author are not closed under their parents).
    pub author: Option<String>,
}

/// One commit of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: ObjectId,
    /// The first paragraph of the message in one line, as `git log --format=%s`.
    pub subject: Box<str>,
    /// The author by the number of the name in [`Part::authors`] of the reading, in the order they came.
    pub author: u32,
    /// When the author made it: seconds since 1970-01-01 UTC.
    pub time: i64,
}

/// What a reference is, for its label in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LabelKind {
    /// The branch HEAD is on.
    Current,
    /// HEAD itself, when it is not on a branch.
    Head,
    Local,
    Remote,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Label {
    pub kind: LabelKind,
    /// Short: `main`, `origin/main`, `v1.0`.
    pub name: String,
}

/// The labels of the commits that references point at, and where the log starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct References {
    pub labels: HashMap<ObjectId, Vec<Label>>,
    /// Every branch, remote branch and tag by its full name, with its commit.
    pub names: Vec<(String, ObjectId)>,
    /// The commit of HEAD, when there is one.
    pub head: Option<ObjectId>,
}

impl References {
    /// The commits the log of `branch` starts at; every reference and HEAD for none. Sorted, without twins.
    pub fn tips(&self, branch: Option<&str>) -> Vec<ObjectId> {
        // Compare with Current of the tree of the branches (UI-24): the commits of either.
        if let Some((one, other)) = branch.and_then(|branch| branch.split_once("...")) {
            let mut tips = self.tips(Some(one));
            tips.extend(self.tips(Some(other)));
            tips.sort_unstable();
            tips.dedup();
            return tips;
        }
        let mut tips: Vec<ObjectId> = match branch {
            // The row of HEAD of the tree of the branches (UI-24).
            Some(crate::branch_tree::HEAD) => self.head.into_iter().collect(),
            Some(branch) => self
                .names
                .iter()
                .filter(|(name, _)| name == branch)
                .map(|(_, id)| *id)
                .collect(),
            None => self
                .names
                .iter()
                .map(|(_, id)| *id)
                .chain(self.head)
                .collect(),
        };
        tips.sort_unstable();
        tips.dedup();
        tips
    }
}

/// A part of the list, as the reader made it.
#[derive(Debug)]
pub struct Part {
    pub commits: Vec<Commit>,
    /// The lines of the graph of these rows; none for the commits of one author.
    pub graph: Option<Graph>,
    /// The names of the authors that came first in this part, after the ones of the parts before.
    pub authors: Vec<String>,
}

/// What a reading gives, in this order: one [`Fed::Start`], parts, then [`Fed::Done`] or [`Fed::Failed`].
#[derive(Debug)]
pub enum Fed {
    Start {
        refs: Arc<References>,
        /// Where this reading starts: compared with the references later, to know whether the log changed.
        tips: Vec<ObjectId>,
        /// The time zone of the user: the view writes the dates in it.
        zone: Zone,
    },
    Part(Part),
    /// Every commit came; how long it took on the thread.
    Done {
        took: Duration,
    },
    /// The project has no repository.
    NoRepository,
    /// Reading failed: the words of `gix`.
    Failed(String),
}

/// What the view reads the log through: the plugin, or a source of a test.
pub trait LogSource: Send + Sync {
    /// Starts reading the log of `filter` in the background. Dropping the reading stops it.
    fn read(&self, filter: &Filter) -> Reading;

    /// The references now, to tell whether the log changed; `None` without a repository.
    fn refs(&self) -> BoxFuture<'static, Option<Arc<References>>>;

    /// The details of a commit.
    fn details(&self, commit: ObjectId) -> BoxFuture<'static, Result<Details, String>>;

    /// What the commands of the plugin tell the view.
    fn state(&self) -> &Arc<LogState>;

    /// Opens the difference of a file of a commit against its first parent, with the focus.
    fn open_diff(&self, commit: ObjectId, file: &ChangedFile);

    /// Shows the list of the branches to filter by, or of the authors.
    fn choose(&self, what: Choice);

    /// The references of the tree of the branches at the left (UI-24, docs/decisions/0149), read in the background;
    /// `None` without a repository, or from a source without one.
    fn branches(&self) -> BoxFuture<'static, Option<Result<crate::branch_tree::Listing, String>>> {
        Box::pin(async { None })
    }

    /// What the window keeps of itself for the next start, such as the width of the branches (UI-24); `None` when it
    /// kept nothing or there is nowhere to keep it.
    fn remembered(&self, _key: &str) -> Option<String> {
        None
    }

    /// Keeps `value` of `key` for the next start; `None` forgets it.
    fn remember(&self, _key: &str, _value: Option<String>) {}
}

/// What a filter button of the view asks to choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Branch,
    Author,
}

/// The parts of a reading, from the thread that reads to the view that waits for them.
#[derive(Default)]
pub struct Feed {
    inner: Mutex<FeedInner>,
}

#[derive(Default)]
struct FeedInner {
    queue: VecDeque<Fed>,
    /// No more comes.
    closed: bool,
    waker: Option<Waker>,
}

impl Feed {
    fn lock(&self) -> MutexGuard<'_, FeedInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives the view what was read.
    pub fn send(&self, fed: Fed) {
        let mut inner = self.lock();
        inner.queue.push_back(fed);
        let waker = inner.waker.take();
        drop(inner);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Nothing more comes.
    pub fn close(&self) {
        let mut inner = self.lock();
        inner.closed = true;
        let waker = inner.waker.take();
        drop(inner);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// A reading of the log. Dropping it stops the reader: it looks at the flag between commits.
pub struct Reading {
    feed: Arc<Feed>,
    /// What keeps the reader going: dropped, it tells it to stop.
    _keep: Box<dyn Send>,
}

impl Reading {
    /// A reading that `keep` keeps going and `feed` gets the parts of.
    pub fn new(feed: Arc<Feed>, keep: Box<dyn Send>) -> Self {
        Self { feed, _keep: keep }
    }

    /// What came next; `None` when nothing more comes.
    pub fn next(&self) -> Next<'_> {
        Next { feed: &self.feed }
    }
}

/// See [`Reading::next`].
pub struct Next<'a> {
    feed: &'a Feed,
}

impl Future for Next<'_> {
    type Output = Option<Fed>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Fed>> {
        let mut inner = self.feed.lock();
        if let Some(fed) = inner.queue.pop_front() {
            return Poll::Ready(Some(fed));
        }
        if inner.closed {
            return Poll::Ready(None);
        }
        inner.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// What the commands of the plugin and the view of the log share. No GPUI and no thread: a command stores
/// what it wants and wakes the view, which does it when it is open, or when it opens.
#[derive(Default)]
pub struct LogState {
    inner: Mutex<StateInner>,
}

#[derive(Default)]
struct StateInner {
    filter: Filter,
    /// Grows with every news.
    generation: u64,
    /// The last time the filter changed or the user asked to read the log again.
    reload: u64,
    /// The last time the references or HEAD may have changed.
    repository: u64,
    /// A commit to select, by its full id, and when it was asked for.
    select: Option<(u64, String)>,
    /// The authors of the last reading of every author, for the list of the filter.
    authors: Vec<String>,
    /// What a command asked of the tree of the branches (UI-24), and when.
    tree: Option<(u64, TreeRequest)>,
    wakers: Vec<Waker>,
}

/// What a command asks of the tree of the branches at the left of the log (UI-24, docs/decisions/0149).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeRequest {
    ExpandAll,
    CollapseAll,
    /// Hides the tree, or shows it again.
    Toggle,
}

/// The news since a generation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub generation: u64,
    /// The log is to be read again: another filter, or Refresh.
    pub reload: bool,
    /// The references or HEAD may have changed: the log is read again if they did.
    pub repository: bool,
    /// The commit to select.
    pub select: Option<String>,
    /// What the tree of the branches is asked to do.
    pub tree: Option<TreeRequest>,
}

impl LogState {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    fn lock(&self) -> MutexGuard<'_, StateInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn bump(&self, change: impl FnOnce(&mut StateInner, u64)) {
        let mut inner = self.lock();
        inner.generation += 1;
        let generation = inner.generation;
        change(&mut inner, generation);
        let wakers = std::mem::take(&mut inner.wakers);
        drop(inner);
        for waker in wakers {
            waker.wake();
        }
    }

    pub fn filter(&self) -> Filter {
        self.lock().filter.clone()
    }

    /// Shows the commits of a branch, or of all of them.
    pub fn set_branch(&self, branch: Option<String>) {
        self.bump(|inner, generation| {
            if inner.filter.branch != branch {
                inner.filter.branch = branch;
                inner.reload = generation;
            }
        });
    }

    /// Shows the commits of an author, or of all of them.
    pub fn set_author(&self, author: Option<String>) {
        self.bump(|inner, generation| {
            if inner.filter.author != author {
                inner.filter.author = author;
                inner.reload = generation;
            }
        });
    }

    /// Refresh: the log is read again whatever changed.
    pub fn reload(&self) {
        self.bump(|inner, generation| inner.reload = generation);
    }

    /// The references or HEAD may have changed: a commit, a fetch, a checkout.
    pub fn repository_changed(&self) {
        self.bump(|inner, generation| inner.repository = generation);
    }

    /// Selects a commit by its full id, reading more of the log, or every branch, until it is there.
    pub fn select(&self, commit: String) {
        self.bump(|inner, generation| inner.select = Some((generation, commit)));
    }

    /// Asks the tree of the branches to do something (UI-24): it does it when it is open, or when it opens.
    pub fn tree(&self, request: TreeRequest) {
        self.bump(|inner, generation| inner.tree = Some((generation, request)));
    }

    /// The authors the list of the filter offers.
    pub fn authors(&self) -> Vec<String> {
        self.lock().authors.clone()
    }

    pub(crate) fn set_authors(&self, authors: Vec<String>) {
        self.lock().authors = authors;
    }

    /// The generation now: the news after it come with [`Self::after`].
    pub fn seen(&self) -> u64 {
        self.lock().generation
    }

    /// What happened since `seen`, without waiting.
    pub fn news(&self, seen: u64) -> News {
        let inner = self.lock();
        News {
            generation: inner.generation,
            reload: inner.reload > seen,
            repository: inner.repository > seen,
            select: inner
                .select
                .as_ref()
                .filter(|(when, _)| *when > seen)
                .map(|(_, commit)| commit.clone()),
            tree: inner
                .tree
                .filter(|(when, _)| *when > seen)
                .map(|(_, request)| request),
        }
    }

    /// Ends once there is news after `seen`.
    pub fn after(&self, seen: u64) -> After<'_> {
        After { state: self, seen }
    }
}

/// See [`LogState::after`].
pub struct After<'a> {
    state: &'a LogState,
    seen: u64,
}

impl Future for After<'_> {
    type Output = u64;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        let mut inner = self.state.lock();
        if inner.generation > self.seen {
            return Poll::Ready(inner.generation);
        }
        inner.wakers.push(cx.waker().clone());
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-6: a command tells the view what to do; the view reads the news since it looked last.
    #[test]
    fn git6_the_news_of_the_commands_reach_the_view() {
        let state = LogState::new();
        let seen = state.seen();
        assert_eq!(state.news(seen), News::default());
        state.set_branch(Some("refs/heads/main".into()));
        let news = state.news(seen);
        assert!(news.reload && !news.repository, "{news:?}");
        assert_eq!(state.filter().branch.as_deref(), Some("refs/heads/main"));
        let seen = news.generation;
        // The same filter again is no news to read again.
        state.set_branch(Some("refs/heads/main".into()));
        assert!(!state.news(seen).reload);
        state.repository_changed();
        state.select("abc".into());
        let news = state.news(seen);
        assert!(news.repository && !news.reload, "{news:?}");
        assert_eq!(news.select.as_deref(), Some("abc"));
        assert_eq!(state.news(news.generation).select, None, "asked once");
    }

    /// GIT-6: the log of every branch starts at every reference and HEAD; of one branch at its commit.
    #[test]
    fn git6_where_the_log_starts() {
        let id = |byte: u8| ObjectId::from_bytes_or_panic(&[byte; 20]);
        let refs = References {
            labels: HashMap::new(),
            names: vec![
                ("refs/heads/main".into(), id(1)),
                ("refs/remotes/origin/main".into(), id(1)),
                ("refs/tags/v1".into(), id(2)),
            ],
            head: Some(id(3)),
        };
        assert_eq!(refs.tips(None), [id(1), id(2), id(3)]);
        assert_eq!(refs.tips(Some("refs/tags/v1")), [id(2)]);
        assert!(refs.tips(Some("refs/heads/gone")).is_empty());
    }
}
