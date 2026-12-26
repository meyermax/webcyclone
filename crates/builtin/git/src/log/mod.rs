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

pub mod about;
pub mod commands;
pub mod details;
pub(crate) mod file;
pub mod graph;
pub mod history;
pub mod issues;
pub mod look;
pub mod paths;
pub mod search;
pub mod select;
pub mod several;
pub(crate) mod source;

use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    task::{Context, Poll, Waker},
    time::Duration,
};

pub use gix::ObjectId;
/// The time zone the view writes the dates in (`jiff`).
pub use jiff::tz::TimeZone as Zone;
/// A day of the filter of the date and a moment, for the tests of the days (UI-26).
pub use jiff::{Timestamp, civil::Date};
use webcyclone_plugin_api::BoxFuture;

use about::{Containing, Signature};
pub use details::{ChangeKind, ChangedFile, Details};
use graph::Graph;
use issues::Issues;
use look::Look;
pub use several::Combined;

use crate::{
    diff::{DiffKey, DiffSource},
    history::rewrite::Rewrite,
    jira::Card,
};

use crate::signatures::Signatures;

/// The log as the plugin reads it, for the window and the tests.
pub fn source(git: &Arc<crate::Git>) -> Arc<dyn LogSource> {
    Arc::new(source::GitLog(git.clone()))
}

/// Which commits the log shows. The filters add up: a commit is shown when each of them takes it (UI-26).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Filter {
    /// A branch by its full name (`refs/heads/main`, `refs/remotes/origin/main`): the commits it reaches. `HEAD`: the
    /// ones HEAD reaches. `<one>...<other>`, as `git log` writes it: the commits of either that the other does not
    /// have (Compare with Current of the tree of the branches, UI-24). Several of them, `-<one>` and `<one>..<other>` with
    /// a space between ([`select`], G44). None: every branch, every tag and HEAD.
    pub branch: Option<String>,
    /// The commits of an author by the name the log shows, or of several, a name a line (G44).
    pub author: Option<String>,
    /// The field "Text or hash" (UI-26, docs/decisions/0151): the commits whose message has the text, or whose id
    /// starts with it. None while the field is empty.
    pub text: Option<TextFilter>,
    /// The commits whose author made them in a time (UI-26): the date the log shows.
    pub date: Option<DateFilter>,
    /// A folder or a file by its path from the root of the repository, with `/` (UI-26): the commits that changed
    /// it, as `git log --full-history -- <path>` has them. Several, a path a line (G44): that changed one of them.
    pub path: Option<String>,
    /// Only the first parents of merges are followed (G45).
    pub first_parent: bool,
    /// Merges are left out (G45).
    pub no_merges: bool,
    /// One repository of the project, by its directory in the project (G51), empty for the one its root is in. None: all
    /// of them, or with a path the one that the window works with.
    pub root: Option<String>,
}

impl Filter {
    /// Every commit the branches reach is shown, or all but the merges. Any other filter searches for its commits; the
    /// lines of the graph go past what it leaves out (G45).
    pub fn has_graph(&self) -> bool {
        self.author.is_none() && self.text.is_none() && self.date.is_none() && self.path.is_none()
    }

    /// No filter at all: every branch, every commit.
    pub fn is_empty(&self) -> bool {
        let has_all = self.branch.is_none() && self.root.is_none();
        has_all && self.has_graph() && !self.first_parent && !self.no_merges
    }
}

/// What the field "Text or hash" looks for (UI-26).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextFilter {
    /// As typed: never empty or only spaces.
    pub query: String,
    /// The query is a regular expression of the crate `regex`, as in Find in Files (docs/decisions/0028).
    pub regex: bool,
    /// Upper and lower case differ; else they are the same in every script.
    pub match_case: bool,
}

impl TextFilter {
    /// The query looks like the start of an id: 4 hexadecimal digits or more, and nothing else.
    pub fn hash_prefix(&self) -> Option<String> {
        let query = self.query.trim();
        let hex = query.len() >= 4 && query.chars().all(|char| char.is_ascii_hexdigit());
        hex.then(|| query.to_ascii_lowercase())
    }
}

/// The time of the commits the log shows (UI-26): the ones of the reference, and a span of days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DateFilter {
    /// The commits of the last 24, 7 × 24, 30 × 24 hours before the log is read.
    Last24Hours,
    Last7Days,
    Last30Days,
    /// From the start of the day `since` to the end of the day `until` in the time zone of the user; a side that is
    /// not given is open.
    Between {
        since: Option<jiff::civil::Date>,
        until: Option<jiff::civil::Date>,
    },
}

impl DateFilter {
    /// The seconds since 1970-01-01 UTC the commits of the filter are in: from (with it), to (without it).
    pub fn bounds(&self, now: i64, zone: &Zone) -> (Option<i64>, Option<i64>) {
        const HOUR: i64 = 60 * 60;
        let start = |date: jiff::civil::Date| {
            date.to_zoned_datetime(zone.clone())
                .ok()
                .map(|zoned| zoned.timestamp().as_second())
        };
        match *self {
            Self::Last24Hours => (Some(now - 24 * HOUR), None),
            Self::Last7Days => (Some(now - 7 * 24 * HOUR), None),
            Self::Last30Days => (Some(now - 30 * 24 * HOUR), None),
            Self::Between { since, until } => (
                since.and_then(start),
                until
                    .and_then(|until| until.tomorrow().ok())
                    .and_then(start),
            ),
        }
    }

    /// Reads what a person typed for Select…: `2026-12-01..2026-12-15`, `2026-12-01..`, `..2026-12-15` or one day
    /// `2026-12-01`, with spaces or not. `Err` says what is wrong, in the words of the resources: the key of the text.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let text = text.trim();
        let day = |text: &str| -> Result<Option<jiff::civil::Date>, &'static str> {
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.parse::<jiff::civil::Date>()
                .map(Some)
                .map_err(|_| "log.filter.date-not-a-date")
        };
        let (since, until) = match text.split_once("..") {
            Some((since, until)) => (day(since)?, day(until)?),
            None => {
                let day = day(text)?;
                (day, day)
            }
        };
        match (since, until) {
            (None, None) => Err("log.filter.date-empty"),
            (Some(since), Some(until)) if since > until => Err("log.filter.date-backwards"),
            _ => Ok(Self::Between { since, until }),
        }
    }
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
    /// It has more than one parent: the row writes it muted (UI-26).
    pub merge: bool,
    /// It has a signature; what that is worth is asked of git (G56).
    pub signed: bool,
    /// The current branch has it (G45).
    pub is_current: bool,
    /// The number of its repository among the ones of the project ([`References::roots`], G51).
    pub root: u8,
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
    /// The commit of HEAD, when there is one; of several repositories the one that the window works with.
    pub head: Option<ObjectId>,
    /// The repositories of the project by their numbers (G51); empty when there is only one.
    pub roots: Vec<RootOf>,
}

/// One of several repositories of the project, as the log has it (G51).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RootOf {
    /// The name of its directory.
    pub name: String,
    /// The directory in the project, empty for the one the root of the project is in.
    pub place: String,
    /// The commit of its HEAD and its branch, short; none while the log does not have it.
    pub head: Option<ObjectId>,
    pub current: Option<String>,
}

impl References {
    /// The commits of HEAD, of every repository that the log has.
    fn heads(&self) -> impl Iterator<Item = ObjectId> + '_ {
        let others = self.roots.iter().filter_map(|root| root.head);
        self.head.into_iter().chain(others)
    }

    pub fn is_head(&self, id: &ObjectId) -> bool {
        self.heads().any(|head| head == *id)
    }

    /// The commits the log of the filter Branch starts at; every reference and HEAD for none, and for a filter that only
    /// leaves branches out (G44). Sorted, without twins.
    pub fn tips(&self, branch: Option<&str>) -> Vec<ObjectId> {
        let names = branch.into_iter().flat_map(select::parts);
        let names = names.flat_map(|part| match part {
            select::Part::Take(name) | select::Part::After { to: name, .. } => [Some(name), None],
            // Compare with Current of the tree of the branches (UI-24): the commits of either.
            select::Part::Either { one, other } => [Some(one), Some(other)],
            select::Part::Leave(_) => [None, None],
        });
        let mut names = names.flatten().peekable();
        let mut tips: Vec<ObjectId> = match names.peek() {
            Some(_) => names.flat_map(|name| self.commits_of(name)).collect(),
            None => self
                .names
                .iter()
                .map(|(_, id)| *id)
                .chain(self.heads())
                .collect(),
        };
        tips.sort_unstable();
        tips.dedup();
        tips
    }

    /// The commit of a name of the filter Branch: a full name, the row of HEAD of the tree (UI-24), or an id. Several
    /// repositories may have the name: the one the window works with is the first.
    pub(crate) fn commits_of(&self, name: &str) -> Vec<ObjectId> {
        if name == crate::branch_tree::HEAD {
            return self.heads().collect();
        }
        if let Ok(id) = ObjectId::from_hex(name.as_bytes()) {
            return vec![id];
        }
        let names = self.names.iter().filter(|(full, _)| full == name);
        names.map(|(_, id)| *id).collect()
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
    /// The query of the field "Text or hash" is not a regular expression: the words of `regex` (UI-26). Nothing is
    /// read.
    WrongPattern(String),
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

    /// What the signatures of these commits are worth, which takes a start of gpg for each (G56).
    fn signatures(&self, _commits: Vec<ObjectId>) -> BoxFuture<'static, Signatures> {
        Box::pin(async { Signatures::new() })
    }

    /// What the commands of the plugin tell the view.
    fn state(&self) -> &Arc<LogState>;

    /// Opens the difference of the file `at` of the files that the window shows, with the focus: from the first parent of
    /// the oldest commit that changed it to the newest one.
    fn open_diff(&self, files: &[Combined], at: usize);

    /// The patterns of the numbers of tasks (G13), as the setting has them now.
    fn issues(&self) -> Arc<Issues> {
        Arc::default()
    }

    /// Opens an address of a message in the browser (G13): it does once it is waited for.
    fn open_url(&self, _url: &str) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    /// The branches and the tags that have a commit in their history (G13); `None` when nobody can say.
    fn containing(&self, _commit: ObjectId) -> BoxFuture<'static, Option<Containing>> {
        Box::pin(async { None })
    }

    /// What the signature of a commit that has one is worth (G13); `None` when nobody can say.
    fn signature(&self, _commit: ObjectId) -> BoxFuture<'static, Option<Signature>> {
        Box::pin(async { None })
    }

    /// The issues of Jira that a message names (G55); `None` when nobody can say.
    fn cards(&self, _message: &str) -> BoxFuture<'static, Option<Vec<Card>>> {
        Box::pin(async { None })
    }

    /// The only file whose history this is (G15); `None` for the log.
    fn file(&self) -> Option<&AskedFile> {
        None
    }

    /// Makes the commits of a plan anew (G11, G12).
    fn rewrite(&self, _planned: Rewrite) {}

    /// What a folder of the project has at a commit (G43): the names, and whether each is a folder.
    fn files_at(
        &self,
        _commit: ObjectId,
        _folder: &str,
    ) -> BoxFuture<'static, Result<Vec<(String, bool)>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// The name of the person in the configuration of git (G45); `None` when nobody can say.
    fn me(&self) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { None })
    }

    /// Selects a commit in the log, by its full id: from the history of a file the window goes there (G15).
    fn show_commit(&self, commit: String) {
        self.state().select(commit);
    }

    /// The history of a file that a command asked for (G15); `None` from a source without one.
    fn history_of(&self, _asked: &AskedFile) -> Option<Arc<dyn LogSource>> {
        None
    }

    /// What the difference beside the history of a file is read through (G15).
    fn differences(&self) -> Option<Arc<dyn DiffSource>> {
        None
    }

    /// Runs a command of [`crate::history::file::OF_A_FILE`] with a file of the selected commits (G14): it does once it is
    /// waited for.
    fn run_on_file(&self, _command: &str, _file: &Combined) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    /// Runs a command of [`crate::history::part::OF_FILES`] with the selected files of a commit (G43): it does once it is
    /// waited for.
    fn change_files(&self, _command: &str, _files: &[Combined]) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    /// Jump to Source (UI-26): the file of the working tree by its path from the root of the repository with this number
    /// ([`Commit::root`]), in the editor.
    fn jump_to_source(&self, _root: u8, _path: &str) {}

    /// The absolute path in the working tree of a path from the root of the repository, for Copy Path (UI-26); `None`
    /// without a repository.
    fn absolute_path(&self, _root: u8, _path: &str) -> Option<String> {
        None
    }

    /// The number of the repository that the window works with now (G51).
    fn root(&self) -> u8 {
        0
    }

    /// The name of the folder of the working tree: the root of the files of a commit (UI-26).
    fn root_name(&self, _root: u8) -> Option<String> {
        None
    }

    /// A press on a branch of the tree goes to its last commit and does not filter the log (G44): what the setting says.
    fn goes_to_branches(&self) -> bool {
        false
    }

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
    /// The field "Text or hash" and its two buttons (UI-26): kept while the field is empty too.
    query: String,
    regex: bool,
    match_case: bool,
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
    /// The tree of the branches has the ones of the person only (GT-70).
    mine: bool,
    /// What a command asked of the tree of the branches (UI-24), and when.
    tree: Option<(u64, TreeRequest)>,
    /// The files of several selected commits, as the window had them when a difference of one was opened (G10).
    compared: Vec<DiffKey>,
    /// How the log looks (G45).
    look: Look,
    /// The setting of the numbers of tasks (G13), and what it says.
    issues: (Vec<String>, Arc<Issues>),
    /// The file whose history a command asked for (G15), and when.
    file: Option<(u64, AskedFile)>,
    /// The plan of commits made anew that a command asked to show (G11), and when.
    rewrite: Option<(u64, Rewrite)>,
    /// The commit whose files a command asked for (G43), and when.
    repository_at: Option<(u64, ObjectId)>,
    /// When a command asked for the tab of the log.
    in_front: u64,
    /// The states of the histories of files, which hear of the repository and of the setting too.
    others: Vec<Weak<LogState>>,
    wakers: Vec<Waker>,
}

impl StateInner {
    /// The filter of the text after the field or one of its buttons changed: read again when it is another one. The
    /// buttons of an empty field change nothing that is shown.
    fn text_changed(&mut self, generation: u64) {
        let text = (!self.query.trim().is_empty()).then(|| TextFilter {
            query: self.query.clone(),
            regex: self.regex,
            match_case: self.match_case,
        });
        if self.filter.text != text {
            self.filter.text = text;
            self.reload = generation;
        }
    }
}

/// The file whose history a command asks for (G15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedFile {
    /// From the root of the repository.
    pub path: String,
    /// The history goes from this commit down; `None`: from the last one of the current branch.
    pub from: Option<ObjectId>,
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
    /// The file whose history is to be shown (G15).
    pub file: Option<AskedFile>,
    /// The plan of commits made anew that is to be shown (G11).
    pub rewrite: Option<Rewrite>,
    /// The commit whose files are to be shown (G43).
    pub repository_at: Option<ObjectId>,
    /// The tab of the log is to be in front.
    pub in_front: bool,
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

    /// What the field "Text or hash" has (UI-26): the log of the text is read as it is typed.
    pub fn set_query(&self, query: &str) {
        self.bump(|inner, generation| {
            inner.query = query.to_owned();
            inner.text_changed(generation);
        });
    }

    /// The text of the field, and whether it is a regular expression and whether case matters.
    pub fn query(&self) -> (String, bool, bool) {
        let inner = self.lock();
        (inner.query.clone(), inner.regex, inner.match_case)
    }

    /// The button `.*` of the field.
    pub fn toggle_regex(&self) {
        self.bump(|inner, generation| {
            inner.regex = !inner.regex;
            inner.text_changed(generation);
        });
    }

    /// The button `Cc` of the field.
    pub fn toggle_match_case(&self) {
        self.bump(|inner, generation| {
            inner.match_case = !inner.match_case;
            inner.text_changed(generation);
        });
    }

    /// Shows the commits of a time, or of every time.
    pub fn set_date(&self, date: Option<DateFilter>) {
        self.bump(|inner, generation| {
            if inner.filter.date != date {
                inner.filter.date = date;
                inner.reload = generation;
            }
        });
    }

    /// Shows the commits that changed a folder or a file, by its path from the root of the repository; or all.
    pub fn set_path(&self, path: Option<String>) {
        let path = path.filter(|path| !path.is_empty());
        self.bump(|inner, generation| {
            if inner.filter.path != path {
                // The path is one of the repository that the window works with (G51).
                if path.is_some() {
                    inner.filter.root = None;
                }
                inner.filter.path = path;
                inner.reload = generation;
            }
        });
    }

    /// Shows the commits of one repository of the project, by its directory, or of all of them (G51).
    pub fn set_root(&self, root: Option<String>) {
        self.bump(|inner, generation| {
            if inner.filter.root != root {
                if root.is_some() {
                    inner.filter.path = None;
                }
                inner.filter.root = root;
                inner.reload = generation;
            }
        });
    }

    /// Every filter off, the field "Text or hash" empty too: every commit of every branch (UI-26).
    pub fn clear_filters(&self) {
        self.bump(|inner, generation| {
            inner.query.clear();
            inner.text_changed(generation);
            if inner.filter != Filter::default() {
                inner.filter = Filter::default();
                inner.reload = generation;
            }
            // What the merges are left out by goes with the filters: the commit that is looked for may be one.
            for part in [look::Part::FirstParent, look::Part::NoMerges] {
                if inner.look.has(part) {
                    inner.look.toggle(part);
                }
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
        self.others().iter().for_each(|it| it.repository_changed());
    }

    /// The tree shows the branches of the person only, or all of them again (GT-70).
    pub fn toggle_mine(&self) {
        self.bump(|inner, generation| {
            inner.mine = !inner.mine;
            inner.repository = generation;
        });
    }

    pub fn shows_mine(&self) -> bool {
        self.lock().mine
    }

    /// A state of the history of a file: it hears of the repository as long as somebody has it (G15).
    pub(crate) fn other(&self, filter: Filter) -> Arc<Self> {
        let other = Self::new();
        other.lock().filter = filter;
        let mut inner = self.lock();
        inner.others.retain(|other| other.strong_count() > 0);
        inner.others.push(Arc::downgrade(&other));
        other
    }

    fn others(&self) -> Vec<Arc<Self>> {
        self.lock()
            .others
            .iter()
            .filter_map(Weak::upgrade)
            .collect()
    }

    /// The window shows the log and not another of its tabs (G15).
    pub fn show_the_log(&self) {
        self.bump(|inner, generation| inner.in_front = generation);
    }

    /// Asks to show a plan of commits made anew (G11): the person changes it and starts it, or not.
    pub fn ask_rewrite(&self, rewrite: Rewrite) {
        self.bump(|inner, generation| inner.rewrite = Some((generation, rewrite)));
    }

    /// Asks for the files of the project at a commit (G43): the window shows them when it is open, or when it opens.
    pub fn ask_repository(&self, commit: ObjectId) {
        self.bump(|inner, generation| inner.repository_at = Some((generation, commit)));
    }

    /// Asks for the history of a file (G15): the window shows it when it is open, or when it opens.
    pub fn ask_file(&self, file: AskedFile) {
        self.bump(|inner, generation| inner.file = Some((generation, file)));
    }

    /// Selects a commit by its full id, reading more of the log, or every branch, until it is there.
    pub fn select(&self, commit: String) {
        self.bump(|inner, generation| inner.select = Some((generation, commit)));
    }

    /// Asks the tree of the branches to do something (UI-24): it does it when it is open, or when it opens.
    pub fn tree(&self, request: TreeRequest) {
        self.bump(|inner, generation| inner.tree = Some((generation, request)));
    }

    /// The files that a difference of several commits goes through, one after the other (G10).
    pub fn set_compared(&self, files: Vec<DiffKey>) {
        self.lock().compared = files;
    }

    /// The files opened with this one; `None` when others were opened since.
    pub fn compared_with(&self, key: &DiffKey) -> Option<Vec<DiffKey>> {
        let inner = self.lock();
        inner.compared.contains(key).then(|| inner.compared.clone())
    }

    /// The patterns of the numbers of tasks: made again only when the setting is another one (G13).
    pub(crate) fn issues(&self, written: Vec<String>) -> Arc<Issues> {
        let mut inner = self.lock();
        if inner.issues.0 != written {
            let issues = Arc::new(Issues::of(&written));
            inner.issues = (written, issues);
        }
        inner.issues.1.clone()
    }

    pub fn look(&self) -> Look {
        self.lock().look.clone()
    }

    /// The look that was kept, when the window opens.
    pub(crate) fn begin_with(&self, look: Look) {
        let mut inner = self.lock();
        inner.filter.first_parent = look.has(look::Part::FirstParent);
        inner.filter.no_merges = look.has(look::Part::NoMerges);
        inner.look = look;
    }

    /// Something of the log is there from now on, or not (G45); the new look.
    pub fn toggle(&self, part: look::Part) -> Look {
        self.bump(|inner, generation| {
            inner.look.toggle(part);
            let has = |part| inner.look.has(part);
            let (first_parent, no_merges) =
                (has(look::Part::FirstParent), has(look::Part::NoMerges));
            let filter = &mut inner.filter;
            // The commits of the current branch are marked while they are read: the branch may be another one by now.
            let marks = part == look::Part::CurrentBranch && inner.look.has(part);
            if marks || (filter.first_parent, filter.no_merges) != (first_parent, no_merges) {
                filter.first_parent = first_parent;
                filter.no_merges = no_merges;
                inner.reload = generation;
            }
        });
        self.look()
    }

    /// Something that the rows show changed, but not the log: they are drawn again.
    pub fn draw_again(&self) {
        self.bump(|_, _| {});
        self.others().iter().for_each(|it| it.draw_again());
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
            in_front: inner.in_front > seen,
            rewrite: inner
                .rewrite
                .as_ref()
                .filter(|(when, _)| *when > seen)
                .map(|(_, rewrite)| rewrite.clone()),
            repository_at: inner
                .repository_at
                .filter(|(when, _)| *when > seen)
                .map(|(_, commit)| commit),
            file: inner
                .file
                .as_ref()
                .filter(|(when, _)| *when > seen)
                .map(|(_, file)| file.clone()),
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

    /// UI-26: the field "Text or hash" is a filter only with a text that is not spaces; its buttons read the log again
    /// only when there is a text; Show Commit takes every filter and the text away.
    #[test]
    fn ui26_the_field_reads_again_only_when_its_filter_changes() {
        let state = LogState::new();
        let reload = |state: &LogState, change: &dyn Fn(&LogState)| {
            let seen = state.seen();
            change(state);
            state.news(seen).reload
        };
        assert!(!reload(&state, &|state| state.set_query("   ")));
        assert_eq!(state.filter().text, None, "spaces are no text");
        assert!(!reload(&state, &|state| state.toggle_regex()));
        assert!(!reload(&state, &|state| state.toggle_match_case()));
        assert_eq!(state.query(), ("   ".to_owned(), true, true));
        assert!(reload(&state, &|state| state.set_query(" a")));
        assert_eq!(
            state.filter().text,
            Some(TextFilter {
                query: " a".into(),
                regex: true,
                match_case: true,
            })
        );
        assert!(reload(&state, &|state| state.toggle_regex()));
        assert!(!reload(&state, &|state| state.set_query(" a")));
        state.set_path(Some("src".into()));
        state.set_date(Some(DateFilter::Last7Days));
        assert!(reload(&state, &|state| state.clear_filters()));
        assert!(state.filter().is_empty());
        assert_eq!(state.query().0, "");
        assert!(!reload(&state, &|state| state.clear_filters()));
    }

    /// GIT-6: the log of every branch starts at every reference and HEAD; of one branch at its commit.
    #[test]
    fn git6_where_the_log_starts() {
        let id = |byte: u8| ObjectId::from_bytes_or_panic(&[byte; 20]);
        let refs = References {
            labels: HashMap::new(),
            roots: Vec::new(),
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
