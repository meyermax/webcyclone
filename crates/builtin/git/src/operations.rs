//! What the user asks git to do with the branches and the remotes (GIT-4, GIT-5): create, check out, delete,
//! merge, rebase, fetch, pull, push. Step 7 of stage 3, docs/decisions/0057.
//!
//! A command only checks what it can at once and puts the operation into a queue; the background task
//! `git.operations` runs them one after another through the queue of the runs of `git` ([`crate::run`]), so a
//! hook or a network that takes a minute does not end in the limit of a command, which would kill `git` in the
//! middle (`call.timeout` drops the run). While one runs, the status item `git.operation` says what runs, busy,
//! with the progress of the network; a fetch, a push and the download of a pull are cancelled by pressing it, or
//! by the action Cancel Git Operation: the run is dropped, and the core ends `git` with its group (`ssh`, the
//! hooks) — `SIGTERM` first, so `git` removes its locks. An operation that changes the files (a checkout, a
//! merge, a rebase, the merge of a pull, a commit, the stash), stopped in the middle, would leave them
//! half-changed: it is stopped only after a question that says so (`crate::confirm`), as when a hook of it does
//! not end (review A, findings 3 and 13, docs/decisions/0062). Its runs are processes the application waits for
//! before the project closes or it quits (`processes.finish-before-leaving`).
//!
//! What came of it is told with a notification of its own: what was done, or why not, in the words of the
//! resources with the words of `git` under them (QA-4); a conflict says how to go on in a terminal until the
//! commands to continue and to abort come (step 8). Then the plugin reads the state of the repository again:
//! the status item of the branch follows it.

use std::{
    collections::VecDeque,
    future::Future,
    pin::pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Poll, Waker},
};

use webcyclone_plugin_api::{
    status_bar::{ProgressReport, Status, StatusLevel},
    texts::{Label, Message, MessageArgument},
};

use crate::{
    Git, Wanted,
    actions::{CANCEL, OPERATION_ITEM},
    branch_tree::TAG,
    branches::{self, LOCAL, REMOTE},
    failure::{Failure, Reason},
    history::{Step, pick::Pick},
    log::ObjectId,
    progress::Progress,
    push::{Order, rejected::How},
    report::{self, Pushed},
    repository::{Head, Operation as InProgress, Read},
    run::{Access, GitRun, Output, Target},
    worker,
};

/// The background task that runs the operations.
pub const TASK: &str = "git.operations";
/// After so many milliseconds the core says that an operation runs (`SHOWN_AFTER` of its operations).
const SHOWN_AFTER: u32 = 500;

/// What the user asked for. Branches by their full names: `refs/heads/a`, `refs/remotes/origin/a`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    /// A new branch from `from` (or from HEAD), which becomes the current one.
    Create {
        name: String,
        from: Option<String>,
    },
    /// The same without going there (G32, GT-06).
    CreateOnly {
        name: String,
        from: Option<String>,
    },
    /// A merge, a rebase or a pull in a way of its own, and the commits of a remote instead of the local ones (G33,
    /// `crate::ways`).
    Join(Box<crate::ways::Step>),
    /// The merged branches that Clean Up Branches… takes, by their full names (G32, `crate::clean_up`).
    CleanUp {
        branches: Vec<String>,
    },
    /// A local branch, or a branch of a remote: then the local branch of its name, which is made from it
    /// with it as the upstream when there is none. A tag by its full name and a commit by its full id are checked out
    /// without a branch (G1).
    Checkout {
        branch: String,
    },
    /// A local branch, or one of a server (G3, `crate::delete`).
    Delete {
        branch: String,
    },
    /// The deletion that the person agreed to, and the way back from one.
    Deleting(Box<crate::delete::Step>),
    /// `branch` into the current one.
    Merge {
        branch: String,
    },
    /// The current branch onto `branch`.
    Rebase {
        branch: String,
    },
    /// The tree of the branches (UI-24, docs/decisions/0149): the local `branch` is checked out and rebased onto the
    /// branch `onto` (short), which was the current one: `git rebase <onto> <branch>`.
    CheckoutAndRebase {
        branch: String,
        onto: String,
    },
    /// The local `branch` is checked out and updated from its upstream, as Update Project does.
    CheckoutAndUpdate {
        branch: String,
    },
    /// A local branch that is not the current one moves forward to its upstream, without a merge:
    /// `git fetch <remote> <upstream>:refs/heads/<branch>`; a branch that went another way is refused.
    UpdateBranch {
        branch: String,
    },
    /// `git branch -m <branch> <name>`; `name` short.
    Rename {
        branch: String,
        name: String,
    },
    /// The local branch tracks another branch of a remote, or none; short names (G32, `crate::branch_options`).
    Track {
        branch: String,
        upstream: Option<String>,
    },
    Fetch,
    /// Update Project: a merge or a rebase of the upstream, as the configuration of the user says.
    /// Update Project; with no answer the configuration of the branch says how (G56, `crate::update`).
    Pull(Option<How>),
    Push,
    /// The push of Commit and Push after an amend (UI-27): a push as any, which the remote refuses where it has the
    /// commit before the amend — said in its own words, with Force Push beside them (G25).
    PushAmended,
    /// The push that the person confirmed in the window Push Commits (G24, docs/decisions/0199, `crate::push`).
    PushTo(Box<crate::push::Order>),
    /// The pushes of several repositories of the project, one after another (G51, `crate::others`).
    PushEach(Vec<crate::push::Order>),
    /// Force Push: what the server has now, the question, the push that replaces it (G25, `crate::push::force`).
    ForcePush(Box<crate::push::force::Force>),
    /// The commits of the server come into the current branch after a refused push, and the push again (G25,
    /// `crate::push::rejected`).
    UpdateAndPush(Box<crate::push::rejected::Update>),
    /// The branch of a merge request is fetched, then checked out or shown in the log (G28, `crate::review::branch`).
    Review(Box<crate::review::branch::ReviewBranch>),
    /// A new merge request: the branch is pushed, then the server is asked to create it (G30, `crate::review::create`).
    CreateReview(Box<crate::review::create::Creation>),
    /// The changes of these files of the project go back to HEAD (Rollback of the window Commit, UI-27,
    /// `crate::commit::rollback`).
    Rollback {
        paths: Vec<String>,
        /// The files that git leaves on the disk go to the Trash (G38).
        deletes_added: bool,
    },
    /// A commit of the window Commit (step 6, `crate::commit`): what it takes, as it was asked for.
    Commit(Box<crate::commit::Plan>),
    /// What is done with files from their menus (G4, `crate::files`).
    Files(crate::files::Step),
    /// The stash and the operation that waits after a conflict (step 8, docs/decisions/0059).
    Stash(crate::stash::StashOperation),
    /// A patch is made or applied (G42).
    Patch(crate::patch::PatchOperation),
    /// The entries of the stash as the tab Shelf has them (G41, docs/decisions/0196).
    Shelf(crate::shelf::commands::ShelfOperation),
    Conflict(crate::conflicts::Step),
    /// The remotes, a new repository, the rest of a short history (G50, `crate::remotes`).
    Remote(crate::remotes::Step),
    /// The commits are signed with this key from now on, or are not signed (G56, `crate::signatures`).
    Sign(Option<String>),
    /// New files go into the index, deleted ones out of it: the paths of the repository (G56, `crate::new_files`).
    Index {
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// The changes that kept git from an operation go away for it (G2, docs/decisions/0195).
    Changes(Box<crate::smart::Step>),
    /// A side of whole files with a conflict, and the result of the merge of one (G20, G21, `crate::merge`).
    Accept {
        paths: Vec<String>,
        side: crate::merge::Side,
    },
    ApplyMerge {
        path: String,
        text: String,
    },
    /// What is done with a commit of the log (G8, `crate::history`).
    History(crate::history::Step),
    /// A tag is made, moved, deleted, sent or brought back (G46, `crate::tags`).
    Tag(Box<crate::tags::Step>),
    /// A working tree is made, deleted or locked (G26, `crate::worktrees`).
    Worktree(Box<crate::worktrees::Step>),
    /// The real index after a commit of the window that was cut before it was set (review C, finding 1,
    /// `crate::repair`).
    RepairIndex,
}

impl Operation {
    /// The network ones are cancelled at once; the ones that change the files after a question. A pull is
    /// cancelled at once while it downloads (`Operations::set_cancellable`).
    fn is_cancellable(&self) -> bool {
        match self {
            Self::Fetch
            | Self::Pull(_)
            | Self::Push
            | Self::PushAmended
            | Self::UpdateBranch { .. }
            | Self::PushTo(_)
            | Self::PushEach(_)
            | Self::ForcePush(_)
            | Self::UpdateAndPush(_)
            | Self::Remote(crate::remotes::Step::Unshallow)
            | Self::Review(_)
            | Self::CreateReview(_) => true,
            Self::History(_) => false,
            Self::Join(step) => step.is_of_the_network(),
            Self::Tag(step) => step.is_of_the_network(),
            _ => false,
        }
    }

    /// Whether the operation writes to the repository or to the files: then the task of the operations says so
    /// to the core for all of it, and a project that closes waits for its end (review C, finding 1). Fetch and Push
    /// only download and send; a pull says it when its download is over.
    fn writes(&self) -> bool {
        match self {
            Self::Fetch
            | Self::Push
            | Self::PushAmended
            | Self::PushTo(_)
            | Self::PushEach(_)
            | Self::ForcePush(_)
            | Self::UpdateAndPush(_)
            | Self::Review(_)
            | Self::CreateReview(_)
            | Self::Pull(_)
            | Self::Remote(crate::remotes::Step::Unshallow) => false,
            Self::History(_) => true,
            Self::Join(step) => !step.is_of_the_network(),
            _ => true,
        }
    }

    /// Whether git may change the files of the working tree: the open documents are saved first, as the
    /// reference does (question 17 of docs/decisions/0050, step 11 of stage 3, docs/decisions/0061). A commit
    /// saves the documents of its files itself (step 6).
    pub(crate) fn changes_the_work_tree(&self) -> bool {
        match self {
            Self::Checkout { .. }
            | Self::Merge { .. }
            | Self::Join(_)
            | Self::Rebase { .. }
            | Self::CheckoutAndRebase { .. }
            | Self::CheckoutAndUpdate { .. }
            | Self::Pull(_)
            | Self::UpdateAndPush(_)
            | Self::Rollback { .. }
            // Git takes what the disk has.
            | Self::Files(_)
            | Self::Patch(_)
            | Self::Conflict(_)
            | Self::Accept { .. }
            | Self::ApplyMerge { .. } => true,
            // A new branch from another commit is checked out with its files.
            Self::Create { from, .. } => from.is_some(),
            Self::Stash(stash) => stash.changes_the_work_tree(),
            Self::Shelf(what) => what.changes_the_work_tree(),
            Self::Changes(step) => step.changes_the_work_tree(),
            Self::Worktree(step) => step.changes_the_work_tree(),
            Self::Review(branch) => branch.then != crate::review::branch::Then::ShowInLog,
            Self::History(step) => step.changes_the_work_tree(),
            Self::Delete { .. }
            | Self::Deleting(_)
            | Self::Tag(_)
            | Self::Track { .. }
            | Self::CreateOnly { .. }
            | Self::CleanUp { .. }
            | Self::Fetch
            | Self::Push
            | Self::PushAmended
            | Self::PushTo(_)
            | Self::PushEach(_)
            | Self::ForcePush(_)
            | Self::CreateReview(_)
            | Self::UpdateBranch { .. }
            | Self::Rename { .. }
            | Self::Commit(_)
            | Self::Remote(_)
            | Self::Sign(_)
            | Self::Index { .. }
            | Self::RepairIndex => false,
        }
    }

    /// What the status item says while it runs.
    pub(crate) fn message(&self) -> Message {
        let with_branch = |key: &str, branch: &str| Message::new(key).with("branch", short(branch));
        match self {
            Self::Create { name, .. } | Self::CreateOnly { name, .. } => {
                with_branch("progress.create", name)
            }
            Self::CleanUp { .. } => Message::new("progress.clean-up"),
            Self::Join(step) => step.message(),
            Self::Checkout { branch } if is_commit(branch) => {
                with_branch("progress.checkout", &branch[..8])
            }
            Self::Checkout { branch } => with_branch("progress.checkout", branch),
            Self::Delete { branch } => with_branch("progress.delete", branch),
            Self::Deleting(step) => step.message(),
            Self::Tag(step) => step.message(),
            Self::Worktree(step) => step.message(),
            Self::Merge { branch } => with_branch("progress.merge", branch),
            Self::Rebase { branch } => with_branch("progress.rebase", branch),
            Self::CheckoutAndRebase { branch, onto } => {
                with_branch("progress.checkout-rebase", branch).with("onto", onto.as_str())
            }
            Self::CheckoutAndUpdate { branch } => with_branch("progress.checkout-update", branch),
            Self::UpdateBranch { branch } => with_branch("progress.update-branch", branch),
            Self::Rename { branch, .. } => with_branch("progress.rename", branch),
            Self::Track { branch, .. } => with_branch("progress.track", branch),
            Self::Review(branch) => with_branch("progress.review-branch", &branch.local()),
            Self::CreateReview(creation) => {
                with_branch("progress.create-review", &creation.new.source)
            }
            Self::Fetch => Message::new("progress.fetch"),
            Self::Pull(_) | Self::UpdateAndPush(_) => Message::new("progress.pull"),
            Self::Push | Self::PushAmended | Self::PushEach(_) => Message::new("progress.push"),
            Self::PushTo(order) => with_branch("progress.push-branch", &order.branch),
            Self::ForcePush(force) => with_branch("progress.force-push", &force.order.branch),
            Self::Rollback { .. } => Message::new("progress.rollback"),
            Self::Commit(_) => Message::new("progress.commit"),
            Self::Files(step) => step.message(),
            Self::Stash(stash) => stash.message(),
            Self::Shelf(what) => what.message(),
            Self::Patch(what) => what.message(),
            Self::Conflict(step) => step.message(),
            Self::Remote(step) => step.message(),
            Self::Sign(_) => Message::new("progress.sign"),
            Self::Index { .. } => Message::new("progress.index"),
            Self::Changes(step) => match step.operation() {
                Some(operation) => operation.message(),
                None => Message::new("progress.stash"),
            },
            Self::Accept { .. } | Self::ApplyMerge { .. } => Message::new("progress.resolve"),
            Self::History(step) => step.message(),
            Self::RepairIndex => Message::new("progress.repair-index"),
        }
    }
}

impl Operation {
    /// The push that the person saw before they asked for it.
    fn ordered(&self) -> Option<&Order> {
        match self {
            Self::PushTo(order) => Some(order),
            Self::ForcePush(force) => Some(&force.order),
            Self::UpdateAndPush(update) => Some(&update.order),
            _ => None,
        }
    }
}

/// The arguments of the push of an order; with a lease it replaces what the server has, if that is this commit still.
pub(crate) fn push_arguments(order: &Order, lease: Option<ObjectId>) -> Vec<String> {
    let Order { target, up_to, .. } = order;
    let mut arguments = vec!["push".to_owned(), "--porcelain".into(), "--progress".into()];
    if let Some(there) = lease {
        arguments.push(format!("--force-with-lease={}:{there}", target.branch));
    }
    if !target.as_configured {
        // `-u` is for a branch only: the upstream of a part of it is set after the push ([`Git::send`]).
        if target.set_upstream && up_to.is_none() {
            arguments.push("-u".into());
        }
        arguments.push(target.remote.clone());
        arguments.push(format!("{}:{}", order.source(), target.branch));
    }
    arguments
}

/// `main` of `refs/heads/main`, `origin/main` of `refs/remotes/origin/main`, `v1` of `refs/tags/v1`.
pub fn short(branch: &str) -> &str {
    branch
        .strip_prefix(LOCAL)
        .or_else(|| branch.strip_prefix(REMOTE))
        .or_else(|| branch.strip_prefix(TAG))
        .unwrap_or(branch)
}

/// Whether it is the full id of a commit, of SHA-1 or of SHA-256.
pub(crate) fn is_commit(name: &str) -> bool {
    matches!(name.len(), 40 | 64) && name.bytes().all(|sign| sign.is_ascii_hexdigit())
}

/// The queue of the operations and the one that runs.
#[derive(Default)]
pub(crate) struct Operations {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Operation>,
    /// The task runs or is about to.
    is_working: bool,
    /// The cancel of the one that runs.
    running: Option<Running>,
    /// The number of the last operation that ran.
    last: u64,
}

struct Running {
    /// Cancelled at once; else after a question.
    cancellable: bool,
    cancel: Arc<Cancel>,
    /// Which operation: a question answered later stops this one only.
    number: u64,
    /// The status bar has the item that stops it.
    has_a_stop: bool,
}

/// What [`Operations::cancel`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cancelled {
    Done,
    NothingRuns,
    /// It changes the files: stopped after a question, by [`Operations::stop`] with its number.
    NotCancellable(u64),
}

impl Operations {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts an operation in the queue; `true` when the task has to be started.
    pub(crate) fn queue_up(&self, operation: Operation) -> bool {
        let mut state = self.state();
        state.waiting.push_back(operation);
        !std::mem::replace(&mut state.is_working, true)
    }

    /// An operation before the ones that wait, from the task that runs them (the repair of the index after a
    /// stopped commit).
    pub(crate) fn queue_first(&self, operation: Operation) {
        self.state().waiting.push_front(operation);
    }

    /// The task could not be started: nothing runs the queue.
    pub(crate) fn not_started(&self) {
        let mut state = self.state();
        state.waiting.clear();
        state.is_working = false;
    }

    pub(crate) fn cancel(&self) -> Cancelled {
        let state = self.state();
        match &state.running {
            None => Cancelled::NothingRuns,
            Some(running) if !running.cancellable => Cancelled::NotCancellable(running.number),
            Some(running) => {
                running.cancel.set();
                Cancelled::Done
            }
        }
    }

    /// Stops the operation `number`, after the user said so; `false` when it does not run any more.
    pub(crate) fn stop(&self, number: u64) -> bool {
        let state = self.state();
        match &state.running {
            Some(running) if running.number == number => {
                running.cancel.forced.store(true, Ordering::SeqCst);
                running.cancel.set();
                true
            }
            _ => false,
        }
    }

    /// Whether the one that runs is cancelled at once now: a pull after its download is not.
    pub(crate) fn set_cancellable(&self, cancellable: bool) {
        if let Some(running) = self.state().running.as_mut() {
            running.cancellable = cancellable;
        }
    }

    fn got_a_stop(&self) {
        if let Some(running) = self.state().running.as_mut() {
            running.has_a_stop = true;
        }
    }

    fn has_a_stop(&self) -> bool {
        let state = self.state();
        let running = state.running.as_ref();
        running.is_some_and(|running| running.has_a_stop)
    }

    fn is_cancellable_now(&self) -> bool {
        self.state()
            .running
            .as_ref()
            .is_some_and(|running| running.cancellable)
    }

    /// Whether an operation runs or waits: for the tests.
    pub(crate) fn is_busy(&self) -> bool {
        let state = self.state();
        state.is_working || !state.waiting.is_empty()
    }

    fn next(&self) -> Option<(Operation, Arc<Cancel>)> {
        let mut state = self.state();
        let Some(operation) = state.waiting.pop_front() else {
            state.is_working = false;
            state.running = None;
            return None;
        };
        let cancel = Arc::new(Cancel::default());
        state.last += 1;
        state.running = Some(Running {
            cancellable: operation.is_cancellable(),
            cancel: cancel.clone(),
            number: state.last,
            has_a_stop: false,
        });
        Some((operation, cancel))
    }
}

/// Set once to cancel the operation that runs; its future wakes whoever waits.
#[derive(Default)]
pub(crate) struct Cancel {
    is_set: AtomicBool,
    /// Stopped after a question: it changed files.
    forced: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Cancel {
    fn set(&self) {
        self.is_set.store(true, Ordering::SeqCst);
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// `work`, unless the operation is cancelled first: then `None`, and `work` is dropped.
    async fn unless<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut work = pin!(work);
        std::future::poll_fn(|cx| {
            if let Poll::Ready(done) = work.as_mut().poll(cx) {
                return Poll::Ready(Some(done));
            }
            *self.waker.lock().unwrap_or_else(PoisonError::into_inner) = Some(cx.waker().clone());
            match self.is_set.load(Ordering::SeqCst) {
                true => Poll::Ready(None),
                false => Poll::Pending,
            }
        })
        .await
    }
}

/// What came of an operation: a notification of the plugin and its arguments.
pub(crate) struct Told {
    pub(crate) notification: &'static str,
    pub(crate) arguments: Vec<MessageArgument>,
}

impl Told {
    /// The commits are on the server now, or were there.
    pub(crate) fn is_a_push(&self) -> bool {
        let id = self.notification;
        id.starts_with("git.pushed") || id == "git.push-up-to-date"
    }

    pub(crate) fn new(notification: &'static str) -> Self {
        Self {
            notification,
            arguments: Vec::new(),
        }
    }

    pub(crate) fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.arguments.push(MessageArgument {
            name: name.into(),
            value: value.into(),
        });
        self
    }
}

impl Git {
    /// Puts an operation into the queue, and starts the task that runs them when it does not run.
    pub(crate) fn enqueue(
        &self,
        operation: Operation,
    ) -> Result<(), webcyclone_plugin_api::errors::ApiError> {
        if !self.branching.operations.queue_up(operation) {
            return Ok(());
        }
        self.host.background.start(TASK.into()).inspect_err(|_| {
            self.branching.operations.not_started();
        })
    }

    /// The task: runs the operations until there are none.
    pub(crate) async fn run_operations(&self) {
        while let Some((operation, cancel)) = self.branching.operations.next() {
            self.report(&operation, None);
            // What the application says while it waits for a write before it leaves the project: for all of the
            // operation, the reads between its processes too (review C, finding 1).
            self.queue.set_doing(Some(operation.message()));
            if operation.writes() {
                self.finishing(Some(operation.message()));
            }
            let work = self.with_a_stop(self.operate(&operation));
            let told = match cancel.unless(work).await {
                Some(told) => told,
                // Dropped: the core ends `git` with its group; the operation is over when `git` is (it removes its
                // locks after `SIGTERM`, review C of stage 3), and the repair below does not meet them.
                None => {
                    self.queue.wait_for_the_dying().await;
                    // A commit of the window stopped after `git commit` and before the real index was set left its
                    // mark: the index is set now, before the operations that wait, not at the next opening, when a
                    // commit in a terminal could have undone this one already (the look of step 12 at the review C).
                    if let Operation::Commit(_) = operation {
                        self.branching
                            .operations
                            .queue_first(Operation::RepairIndex);
                    }
                    Some(Told::new(match cancel.forced.load(Ordering::SeqCst) {
                        true => "git.stopped",
                        false => "git.cancelled",
                    }))
                }
            };
            self.operation_over(&operation);
            if let Some(told) = told {
                self.after_an_operation(&told);
                self.tell(told);
            }
            self.tell_of_the_changes().await;
            // The branch, the upstream, what is in progress, the statuses: as they are now, also without the
            // watcher of the disk.
            let _ = self.want(Wanted::SNAPSHOT.with(Wanted::STATUSES));
        }
    }

    /// What an operation marked while it ran goes when it is over, however it ended: by itself, cancelled, or
    /// stopped after a question, when its work was dropped in the middle (review C of stage 3, finding 6: a
    /// stopped commit left the window Commit busy for good).
    fn operation_over(&self, operation: &Operation) {
        let _ = self.host.status_bar.progress(None);
        self.finishing(None);
        self.queue.set_doing(None);
        self.hide_the_stop();
        match operation {
            Operation::Commit(_) => self.commit.set_busy(false),
            // Without an answer it was stopped.
            Operation::CreateReview(creation) => {
                let stopped = Err(crate::review::server::Trouble::Stopped);
                self.reviews.was_created(creation.id, stopped);
            }
            _ => {}
        }
    }

    /// The task of the operations changes the files now, as `doing` says, or no longer
    /// (`background.finish-before-leaving`).
    pub(crate) fn finishing(&self, doing: Option<Message>) {
        let _ = self
            .host
            .background
            .finish_before_leaving(TASK.into(), doing);
    }

    /// The work of an operation; one that takes longer has the item that stops it, as soon as the core says that it runs.
    async fn with_a_stop<T>(&self, work: impl Future<Output = T>) -> T {
        let mut work = pin!(work);
        let mut pause = pin!(self.host.background.sleep(SHOWN_AFTER));
        let mut is_short = true;
        std::future::poll_fn(|cx| {
            if let Poll::Ready(done) = work.as_mut().poll(cx) {
                return Poll::Ready(done);
            }
            if is_short && pause.as_mut().poll(cx).is_ready() {
                is_short = false;
                self.show_the_stop();
            }
            Poll::Pending
        })
        .await
    }

    /// The operation asks a question from now on before it stops: the item says so, if it is there.
    fn stop_is_another(&self) {
        if self.branching.operations.has_a_stop() {
            self.show_the_stop();
        }
    }

    /// The item that stops the operation. What runs is said beside it by the indicator of the operations ([`Self::report`]):
    /// the item has no words about it, so that they do not stand twice in the bar.
    fn show_the_stop(&self) {
        self.branching.operations.got_a_stop();
        // Every operation may be stopped: one that changes the files after a question (review A, finding 13).
        let (text, tooltip) = match self.branching.operations.is_cancellable_now() {
            true => ("progress.cancel", "progress.cancel-tooltip"),
            false => ("progress.stop", "progress.stop-tooltip"),
        };
        let status = Status {
            text: Message::new(text),
            tooltip: Some(Message::new(tooltip)),
            level: StatusLevel::Normal,
            command: Some(CANCEL.to_owned()),
            icon: None,
        };
        let _ = self
            .host
            .status_bar
            .update(OPERATION_ITEM.into(), Some(status));
    }

    /// What the indicator of operations shows of the operation that runs: its words, the phase `git` prints with
    /// `--progress`, and how far it is in it; without them the bar only shows that it goes on (UI-10). The button of
    /// the core is not the way to stop it: its item has the command Cancel, which keeps the queue and the index
    /// right.
    fn report(&self, operation: &Operation, progress: Option<&Progress>) {
        let detail = progress.map(|progress| {
            let phase = match progress.remote {
                true => format!("remote: {}", progress.phase),
                false => progress.phase.clone(),
            };
            Label::Data(phase)
        });
        let fraction = progress
            .and_then(|progress| progress.percent)
            .map(|percent| f64::from(percent) / 100.);
        let _ = self.host.status_bar.progress(Some(ProgressReport {
            title: Some(Label::Message(operation.message())),
            detail,
            fraction,
            stoppable: false,
        }));
    }

    fn hide_the_stop(&self) {
        let _ = self.host.status_bar.update(OPERATION_ITEM.into(), None);
    }

    pub(crate) fn tell(&self, told: Told) {
        if told.is_a_push() {
            // The server has other commits of the review of the branch.
            self.read_the_mode_again();
        }
        let _ = self
            .host
            .notifications
            .show(told.notification.into(), told.arguments);
    }

    /// Runs `git` for the operation; `None` when there is nothing to tell.
    pub(crate) async fn run_git(
        &self,
        operation: &Operation,
        access: Access,
        arguments: Vec<String>,
    ) -> Result<Output, Failure> {
        self.run_git_as(operation, GitRun::new(access, arguments))
            .await
    }

    /// The same with a run of its own, such as one with variables of its own.
    pub(crate) async fn run_git_as(
        &self,
        operation: &Operation,
        run: GitRun,
    ) -> Result<Output, Failure> {
        let Some(target) = self.target() else {
            return Err(Failure {
                reason: Reason::Other,
                text: "the project is not in a repository any more".into(),
                code: None,
            });
        };
        let is_a_write = run.access != Access::Read;
        let ran = self.run_git_in(&target, operation, run).await;
        if is_a_write {
            self.look_at_the_autostash(&ran).await;
        }
        ran
    }

    /// The same in another repository of the project (G51).
    pub(crate) async fn run_git_in(
        &self,
        target: &Target,
        operation: &Operation,
        run: GitRun,
    ) -> Result<Output, Failure> {
        let mut shown: Option<(String, Option<u8>)> = None;
        let mut progress = |record: Progress| {
            let now = (record.phase.clone(), record.percent);
            if shown.as_ref() == Some(&now) {
                return;
            }
            shown = Some(now);
            // The indicator of operations: the phase `git` prints and how far it is in it (UI-10).
            self.report(operation, Some(&record));
        };
        self.queue
            .run_with_progress(target, run, &mut progress)
            .await
    }

    async fn operate(&self, operation: &Operation) -> Option<Told> {
        // The window says why a commit did not happen (step 6).
        if let Operation::Commit(plan) = operation {
            return self.commit_operation(plan).await;
        }
        // SEC-2: before anything else, as the queue would say it at the first run.
        if !self.host.project.is_trusted() {
            return Some(self.failed(&Failure::untrusted(), operation));
        }
        // What the person saw in the window Push is of the repository they saw it in (G51).
        if let Some(order) = operation.ordered()
            && order.repository.is_some()
            && order.repository != self.location().map(|location| location.workdir)
        {
            let told = Told::new("git.push-another-repository");
            return Some(told.with("branch", order.branch.as_str()));
        }
        if operation.changes_the_work_tree()
            && let Err(told) = self.save_open_documents().await
        {
            return Some(told);
        }
        let before = self.snapshot();
        let current = match before.as_ref().map(|snapshot| &snapshot.head) {
            Some(Head::Branch { name, .. } | Head::Unborn { name }) => Some(name.clone()),
            _ => None,
        };
        let strings = |items: &[&str]| -> Vec<String> {
            items.iter().map(|item| (*item).to_owned()).collect()
        };
        match operation {
            Operation::Create { .. } | Operation::Checkout { .. } => {
                let arguments = match self.switch_arguments(operation).await {
                    Ok(arguments) => arguments,
                    Err(told) => return Some(told),
                };
                let ran = self.run_git(operation, Access::Write, arguments).await;
                ran.err().map(|failure| self.failed(&failure, operation))
            }
            Operation::Delete { branch } => self.delete_branch(operation, branch, None).await,
            Operation::Deleting(step) => self.delete_step(operation, step).await,
            Operation::Tag(step) => Some(self.tags_operate(operation, step).await),
            Operation::Worktree(step) => self.worktree_step(operation, step).await,
            Operation::CheckoutAndRebase { branch, onto } => {
                let arguments = strings(&["rebase", "--autostash", onto, short(branch)]);
                match self.run_git(operation, Access::Write, arguments).await {
                    Ok(_) => Some(
                        Told::new("git.rebased")
                            .with("branch", onto.as_str())
                            .with("current", short(branch)),
                    ),
                    Err(failure) => {
                        let rebase = Operation::Rebase {
                            branch: format!("{LOCAL}{onto}"),
                        };
                        Some(self.failed(&failure, &rebase))
                    }
                }
            }
            Operation::CheckoutAndUpdate { branch } => {
                let arguments = strings(&["switch", short(branch)]);
                if let Err(failure) = self.run_git(operation, Access::Write, arguments).await {
                    return Some(self.failed(&failure, operation));
                }
                let now = self.read_snapshot_now().await;
                let how = self.update_way();
                self.pull(operation, how, now.as_ref()).await
            }
            Operation::UpdateBranch { branch } => self.update_branch(operation, branch).await,
            Operation::CreateOnly { name, from } => {
                let mut arguments = strings(&["branch"]);
                let there = self.start_of(name, from.as_deref()).await;
                // The option comes before the name, the commit after it.
                let (option, commit): (Vec<_>, Vec<_>) =
                    there.into_iter().partition(|word| word.starts_with("--"));
                arguments.extend(option.into_iter().chain([name.clone()]).chain(commit));
                Some(
                    match self.run_git(operation, Access::Write, arguments).await {
                        Ok(_) => Told::new("git.created-branch").with("branch", name.as_str()),
                        Err(failure) => self.failed(&failure, operation),
                    },
                )
            }
            Operation::Join(step) => self.join_operate(operation, step).await,
            Operation::CleanUp { branches } => Some(self.clean_up(operation, branches).await),
            Operation::Rename { branch, name } => {
                Some(self.rename_branch(operation, branch, name).await)
            }
            Operation::Track { branch, upstream } => {
                Some(self.track(operation, branch, upstream.as_deref()).await)
            }
            Operation::Merge { branch } => self.merge_branch(operation, branch, false).await,
            Operation::Rebase { branch } => {
                // The changes go away and come back by themselves (G2).
                let mut arguments = strings(&["rebase", "--autostash"]);
                arguments.push(self.name_for_git(branch).await);
                let current = current.unwrap_or_else(|| "HEAD".into());
                match self.run_git(operation, Access::Write, arguments).await {
                    Ok(_) => Some(
                        Told::new("git.rebased")
                            .with("branch", short(branch))
                            .with("current", current),
                    ),
                    Err(failure) => Some(self.failed(&failure, operation)),
                }
            }
            Operation::Fetch => {
                let told = self.fetch(operation).await;
                self.fetch_the_others(operation).await;
                told
            }
            Operation::Pull(how) => self.update_every(operation, *how, before.as_ref()).await,
            Operation::Push | Operation::PushAmended => self.push(operation, current).await,
            // What the person saw and confirmed.
            Operation::PushTo(order) => self.send(operation, order, None).await,
            Operation::PushEach(orders) => self.push_each(operation, orders).await,
            Operation::ForcePush(force) => self.force_push(operation, force).await,
            Operation::UpdateAndPush(update) => {
                self.update_and_push(operation, update, before.as_ref())
                    .await
            }
            Operation::Review(branch) => self.take_the_branch(operation, branch).await,
            Operation::CreateReview(new) => self.create_the_review(operation, new).await,
            Operation::Rollback {
                paths,
                deletes_added,
            } => self.roll_back(operation, paths, *deletes_added).await,
            Operation::Commit(plan) => self.commit_operation(plan).await,
            Operation::Files(step) => self.files_operate(operation, step).await,
            Operation::Stash(stash) => self.stash_operate(operation, stash).await,
            Operation::Shelf(what) => self.shelf_operate(operation, what).await,
            Operation::Patch(what) => self.patch_operate(operation, what).await,
            Operation::Conflict(step) => self.conflict_operate(operation, *step).await,
            Operation::Remote(step) => self.remote_operate(operation, step).await,
            Operation::Sign(key) => self.sign_with(operation, key.as_deref()).await,
            Operation::Index { add, remove } => self.index_files(operation, add, remove).await,
            Operation::Changes(step) => self.smart_operate(operation, step).await,
            Operation::Accept { paths, side } => self.accept_a_side(operation, paths, *side).await,
            Operation::ApplyMerge { path, text } => self.apply_a_merge(operation, path, text).await,
            Operation::History(step) => self.history_operate(operation, step).await,
            Operation::RepairIndex => self.repair_index(operation).await,
        }
    }

    /// The name of a branch (`refs/heads/a`, `refs/remotes/origin/a`) to give `git`: the short one, which
    /// `git` puts into the message of a merge, when it names this branch; else the full one — a tag or another
    /// reference of the short name comes first for `git` (review A, finding 16).
    pub(crate) async fn name_for_git(&self, full: &str) -> String {
        let short_name = short(full).to_owned();
        let Some(opened) = self.state().repository.clone() else {
            return full.to_owned();
        };
        let (wanted, asked) = (full.to_owned(), short_name.clone());
        let found = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let found = repository.find_reference(asked.as_str()).ok();
                found.map(|reference| reference.name().as_bstr().to_string())
            })
            .await;
        match found {
            Ok(Some(found)) if found == wanted => short_name,
            _ => full.to_owned(),
        }
    }

    /// Saves every open document that has changes, and waits for the writes: git reads and changes the files on
    /// the disk, and the user sees the documents. One that is not written stops the operation before git runs:
    /// the user is told which and why, and nothing is changed.
    async fn save_open_documents(&self) -> Result<(), Told> {
        let open = self.host.documents.open_documents().into_iter();
        let paths: Vec<String> = open.map(|document| document.path).collect();
        if paths.is_empty() {
            return Ok(());
        }
        self.host.documents.save(paths).await.map_err(|error| {
            Told::new("git.failed.not-saved")
                .with("document", error.place)
                .with("reason", error.message)
        })
    }

    /// The arguments of the checkout of an operation that has one.
    pub(crate) async fn switch_arguments(
        &self,
        operation: &Operation,
    ) -> Result<Vec<String>, Told> {
        match operation {
            Operation::Create { name, from } => {
                Ok(self.create_arguments(name, from.as_deref()).await)
            }
            Operation::Checkout { branch } | Operation::CheckoutAndUpdate { branch } => {
                self.checkout_arguments(branch).await
            }
            _ => Err(Told::new("git.nothing-refused")),
        }
    }

    async fn create_arguments(&self, name: &str, from: Option<&str>) -> Vec<String> {
        let mut arguments = ["switch", "-c", name].map(str::to_owned).to_vec();
        arguments.extend(self.start_of(name, from).await);
        arguments
    }

    /// Where a new branch starts, as an argument of git after its name, and whether it follows that branch.
    async fn start_of(&self, name: &str, from: Option<&str>) -> Vec<String> {
        let mut arguments = Vec::new();
        if let Some(from) = from {
            // A branch of a remote with another name is not the upstream of the new one: its push
            // would go there (review A, finding 1). With the same name it is, as a checkout makes it.
            if let Some(remote) = from.strip_prefix(REMOTE) {
                let same = remote
                    .split_once('/')
                    .is_some_and(|(_, branch)| branch == name);
                arguments.push(if same { "--track" } else { "--no-track" }.into());
            }
            arguments.push(self.name_for_git(from).await);
        }
        arguments
    }

    /// A local branch is checked out; a branch of a remote as the local branch of its name, which is made
    /// with the remote one as its upstream when there is none.
    async fn checkout_arguments(&self, branch: &str) -> Result<Vec<String>, Told> {
        if let Some(local) = branch.strip_prefix(LOCAL) {
            return Ok(vec!["switch".into(), local.into()]);
        }
        if branch.starts_with(TAG) || is_commit(branch) {
            return Ok(vec!["switch".into(), "--detach".into(), branch.into()]);
        }
        let branches = self
            .read_branches()
            .await
            .map_err(|failure| self.failed(&failure, &Operation::Fetch))?;
        let short_name = short(branch);
        let Some(remote) = branches.remote(short_name) else {
            return Ok(vec!["switch".into(), short_name.into()]);
        };
        match branches.local(&remote.branch) {
            Some(local) => Ok(vec!["switch".into(), local.name.clone()]),
            None => Ok(vec![
                "switch".into(),
                "-c".into(),
                remote.branch.clone(),
                "--track".into(),
                remote.name.clone(),
            ]),
        }
    }

    async fn fetch(&self, operation: &Operation) -> Option<Told> {
        let branches = match self.read_branches().await {
            Ok(branches) => branches,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        if branches.remotes.is_empty() {
            return Some(Told::new("git.no-remote"));
        }
        let arguments = ["fetch", "--all", "--prune", "--porcelain", "--progress"];
        let arguments = arguments.into_iter().chain(self.tags_option());
        let arguments = arguments.map(str::to_owned).collect();
        let output = match self.run_git(operation, Access::Network, arguments).await {
            Ok(output) => output,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        self.has_fetched();
        let changes = report::fetch_changes(&String::from_utf8_lossy(&output.stdout));
        let remotes = branches.remotes.join(", ");
        Some(match changes {
            0 => Told::new("git.fetch-up-to-date").with("remotes", remotes),
            count => Told::new("git.fetched")
                .with("remotes", remotes)
                .with("count", count.to_string()),
        })
    }

    pub(crate) async fn pull(
        &self,
        operation: &Operation,
        how: Option<How>,
        before: Option<&crate::repository::Snapshot>,
    ) -> Option<Told> {
        let Some(before) = before else {
            return Some(Told::new("git.no-repository-pull"));
        };
        let branch = match &before.head {
            Head::Branch { name, .. } | Head::Unborn { name } => name.clone(),
            Head::Detached { .. } => return Some(Told::new("git.detached")),
        };
        let Some(upstream) = &before.upstream else {
            return Some(self.no_upstream(branch).await);
        };
        // The download first, which is cancelled at once; then the merge or the rebase, as the configuration says,
        // which changes the files: from the branch the download updated, as `git pull` does (review A,
        // finding 3). An upstream without a branch that tracks it, such as an address, is pulled in one run.
        let tracked = self.upstream_of(&branch).await;
        let tracking = tracked.as_ref().map(|(_, tracking)| tracking.clone());
        let ran = match tracked {
            Some((remote, tracking)) => {
                if remote != "." {
                    let fetch = ["fetch", "--progress"].into_iter();
                    let fetch = fetch.chain(self.tags_option()).chain([remote.as_str()]);
                    let fetch = fetch.map(str::to_owned).collect();
                    if let Err(failure) = self.run_git(operation, Access::Network, fetch).await {
                        return Some(self.failed(&failure, operation));
                    }
                    self.has_fetched();
                }
                self.branching.operations.set_cancellable(false);
                self.finishing(Some(operation.message()));
                self.stop_is_another();
                let configured = self.rebase_mode(&branch).await;
                let mode = match how {
                    None => configured,
                    Some(How::Merge) => None,
                    Some(How::Rebase) => Some(configured.unwrap_or(RebaseMode::Rebase)),
                };
                let arguments = match mode {
                    // What `git pull --rebase` runs: onto the upstream, from the fork point that the journal of the
                    // tracking branch knows, so that the commits the upstream dropped by a force push stay out
                    // (review C of stage 3, finding 4). `git pull . <tracking>` does not look for it, and
                    // `git rebase --fork-point` with `--rebase-merges` rebases onto another commit.
                    Some(mode) => {
                        let head = before.head.commit();
                        self.rebase_onto(operation, mode, &tracking, head).await
                    }
                    // A merge, a fast-forward or the refusal of diverged branches, as `git pull` decides.
                    None => {
                        let mut arguments = vec!["pull", "--no-edit", "--progress"];
                        // Diverged branches that nothing is configured for are merged when the person said so.
                        arguments.extend(how.map(|_| "--no-rebase"));
                        arguments.extend([".", tracking.as_str()]);
                        arguments.into_iter().map(str::to_owned).collect()
                    }
                };
                self.run_with_changes(operation, GitRun::new(Access::Write, arguments))
                    .await
            }
            None => {
                self.branching.operations.set_cancellable(false);
                self.finishing(Some(operation.message()));
                self.stop_is_another();
                let mut arguments = vec!["pull", "--no-edit", "--progress"];
                arguments.extend(how.map(|how| match how {
                    How::Merge => "--no-rebase",
                    How::Rebase => "--rebase",
                }));
                let run = GitRun::new(Access::Network, arguments);
                self.run_with_changes(operation, run).await
            }
        };
        let after = self.read_snapshot_now().await;
        match ran {
            Ok(_) => {
                let after = after.as_ref().and_then(|after| after.head.commit());
                Some(match (before.head.commit(), after) {
                    (Some(before), Some(after)) if before != after => {
                        self.what_came(&upstream.name, tracking, before, after)
                            .await
                    }
                    // The first commits of the branch: all of them came.
                    (None, Some(after)) => self.all_came(&upstream.name, after),
                    _ => Told::new("git.pull-up-to-date").with("upstream", upstream.name.clone()),
                })
            }
            Err(failure) => {
                // A pull that stopped is a merge or a rebase that stopped, as the configuration says.
                let rebasing = after
                    .and_then(|after| after.operation)
                    .is_some_and(|operation| operation == InProgress::Rebase);
                let as_what = match rebasing {
                    true => Operation::Rebase {
                        branch: upstream.name.clone(),
                    },
                    false => Operation::Merge {
                        branch: upstream.name.clone(),
                    },
                };
                Some(self.failed(&failure, &as_what))
            }
        }
    }

    /// The arguments of the rebase of the current branch, at the commit `head`, onto a tracking branch.
    pub(crate) async fn rebase_onto(
        &self,
        operation: &Operation,
        mode: RebaseMode,
        tracking: &str,
        head: Option<&str>,
    ) -> Vec<String> {
        let fork = self.fork_point(operation, tracking, head).await;
        let mut arguments = vec!["rebase".to_owned(), "--autostash".into()];
        arguments.extend(mode.options().iter().map(|option| (*option).to_owned()));
        arguments.extend(["--onto".to_owned(), tracking.to_owned(), fork]);
        arguments
    }

    /// Where `git pull --rebase` starts the commits of the branch: the fork point of HEAD and the journal of the
    /// tracking branch (`git merge-base --fork-point`), the tracking branch itself when there is none or it is
    /// HEAD, as `git pull` does.
    async fn fork_point(
        &self,
        operation: &Operation,
        tracking: &str,
        head: Option<&str>,
    ) -> String {
        let arguments = ["merge-base", "--fork-point", tracking, "HEAD"].map(str::to_owned);
        let found = self
            .run_git(operation, Access::Read, arguments.to_vec())
            .await;
        let found = found.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
        match found {
            Ok(fork) if !fork.is_empty() && Some(fork.as_str()) != head => fork,
            _ => tracking.to_owned(),
        }
    }

    /// How `git pull` of `branch` rebases, as its configuration says: `branch.<b>.rebase`, else `pull.rebase`;
    /// `None` for a merge, also when neither is set or the value is one `git pull` refuses (it says so then).
    pub(crate) async fn rebase_mode(&self, branch: &str) -> Option<RebaseMode> {
        let opened = self.state().repository.clone()?;
        let branch = branch.to_owned();
        let read = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let config = repository.config_snapshot();
                let own = config.string_by("branch", Some(branch.as_str().into()), "rebase");
                let value = own.or_else(|| config.string("pull.rebase"))?;
                RebaseMode::of(&value.to_string())
            })
            .await;
        read.ok().flatten()
    }

    /// Why a branch without an upstream is not updated: one that is not on its remote yet is pushed first, and
    /// then has one; for one that is, the user may set it (review C of stage 3, finding 11).
    pub(crate) async fn no_upstream(&self, branch: String) -> Told {
        let opened = self.state().repository.clone();
        let reading = branch.clone();
        let target = match opened {
            Some(opened) => self
                .read
                .run(move |_| {
                    let repository = opened.repository.to_thread_local();
                    let target = branches::push_target(&repository, &reading)
                        .ok()
                        .flatten()?;
                    let tracking = format!("{REMOTE}{}/{reading}", target.remote);
                    let pushed = repository
                        .try_find_reference(tracking.as_str())
                        .ok()
                        .flatten()
                        .is_some();
                    Some((target.remote, pushed))
                })
                .await
                .ok()
                .flatten(),
            None => None,
        };
        match target {
            Some((remote, false)) => Told::new("git.not-pushed-yet")
                .with("branch", branch)
                .with("remote", remote),
            Some((remote, true)) => Told::new("git.no-upstream")
                .with("branch", branch)
                .with("remote", remote),
            None => Told::new("git.no-upstream")
                .with("branch", branch)
                .with("remote", "origin"),
        }
    }

    async fn push(&self, operation: &Operation, current: Option<String>) -> Option<Told> {
        let Some(branch) = current else {
            return Some(Told::new("git.detached"));
        };
        let reading = branch.clone();
        let Some(opened) = self.state().repository.clone() else {
            return Some(Told::new("git.no-repository-push"));
        };
        let read = self
            .read
            .run(move |_| branches::push_target(&opened.repository.to_thread_local(), &reading));
        let target = match read.await {
            Ok(Ok(Some(target))) => target,
            Ok(Ok(None)) => return Some(Told::new("git.no-remote")),
            Ok(Err(error)) => return Some(self.failed(&unreadable(error.0), operation)),
            Err(worker::Gone) => {
                return Some(self.failed(&unreadable("reading panicked".into()), operation));
            }
        };
        let order = Order {
            repository: None,
            branch,
            target,
            up_to: None,
        };
        self.send(operation, &order, None).await
    }

    /// Runs the push of an order. With a lease it replaces what the server has, if that is this commit still (G25).
    pub(crate) async fn send(
        &self,
        operation: &Operation,
        order: &Order,
        lease: Option<ObjectId>,
    ) -> Option<Told> {
        let Order { branch, target, .. } = order.clone();
        let arguments = push_arguments(order, lease);
        let output = match self.run_git(operation, Access::Network, arguments).await {
            Ok(output) => output,
            Err(failure) if lease.is_some() && failure.reason == Reason::FetchFirst => {
                return Some(Told::new("git.force-push-stale").with("target", target.shown));
            }
            Err(failure) => return self.refused(operation, order, &failure),
        };
        let pushed = report::push_report(&String::from_utf8_lossy(&output.stdout));
        if order.up_to.is_some() && target.set_upstream {
            // The push is done: without the upstream it stays so.
            let upstream = format!("--set-upstream-to={}", target.shown);
            let arguments = ["branch", &upstream, &branch].map(str::to_owned).to_vec();
            let _ = self.run_git(operation, Access::Write, arguments).await;
        }
        let mut target = target;
        if target.as_configured {
            // Where git pushed: the first reference it names, as the user reads it.
            if let Some((reference, _)) = pushed.first() {
                target.branch = reference.clone();
                let short = reference.strip_prefix(LOCAL).unwrap_or(reference);
                target.shown = format!("{}/{short}", target.remote);
            }
        }
        if let Some(here) = self.target() {
            self.push_the_tags_too(operation, &here, order, &target)
                .await;
        }
        let pushed = pushed
            .into_iter()
            .find(|(reference, _)| *reference == target.branch);
        let told = |id: &'static str| {
            Told::new(id)
                .with("branch", branch.clone())
                .with("upstream", target.shown.clone())
        };
        if let Some(commit) = order.up_to {
            let told =
                |id: &'static str| told(id).with("commit", commit.to_hex_with_len(8).to_string());
            return Some(match pushed.map(|(_, pushed)| pushed) {
                Some(Pushed::Created) => told("git.pushed-up-to-new"),
                Some(Pushed::UpToDate) => told("git.pushed-up-to-already"),
                Some(Pushed::FastForward { old, new }) => {
                    let count = self.count_commits(old, new).await;
                    let count = count.map_or_else(|| "?".into(), |count| count.to_string());
                    told("git.pushed-up-to").with("count", count)
                }
                Some(Pushed::Forced) => told("git.force-pushed"),
                _ => told("git.pushed-up-to").with("count", "?"),
            });
        }
        // The notification names where it went, and whether that is the upstream now (review A, finding 1).
        let upstream_now = target.set_upstream;
        Some(match pushed.map(|(_, pushed)| pushed) {
            Some(Pushed::Created) if upstream_now => told("git.pushed-new"),
            Some(Pushed::Created) => told("git.pushed-created"),
            Some(Pushed::UpToDate) => told("git.push-up-to-date"),
            Some(Pushed::FastForward { old, new }) => {
                let count = self.count_commits(old, new).await;
                let id = match upstream_now {
                    true => "git.pushed-upstream",
                    false => "git.pushed",
                };
                told(id).with(
                    "count",
                    count.map_or_else(|| "?".into(), |count| count.to_string()),
                )
            }
            Some(Pushed::Forced) => told("git.force-pushed"),
            // Deleted, or a line that was not found: git said it worked.
            _ => told("git.pushed").with("count", "?"),
        })
    }

    /// The remote of the upstream of `branch` and the branch that tracks the upstream there, full:
    /// (`origin`, `refs/remotes/origin/main`); `None` without one.
    async fn upstream_of(&self, branch: &str) -> Option<(String, String)> {
        let opened = self.state().repository.clone()?;
        let branch = branch.to_owned();
        let read = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let local = repository
                    .find_reference(format!("{LOCAL}{branch}").as_str())
                    .ok()?;
                let remote = repository
                    .branch_remote_name(branch.as_str(), gix::remote::Direction::Fetch)?;
                let remote = remote.as_symbol()?.to_owned();
                let tracking = repository
                    .branch_remote_tracking_ref_name(local.name(), gix::remote::Direction::Fetch)?
                    .ok()?;
                Some((remote, tracking.as_bstr().to_string()))
            })
            .await;
        read.ok().flatten()
    }

    /// The commits of `new` that `old` does not have, read with `gix`: what a push sent.
    pub(crate) async fn count_commits(&self, old: String, new: String) -> Option<u32> {
        let opened = self.state().repository.clone()?;
        let counted = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let id = |name: &str| repository.rev_parse_single(name).ok().map(|id| id.detach());
                let (old, new) = (id(&old)?, id(&new)?);
                let counts = repository.ahead_behind_counts(new, old).ok()?;
                u32::try_from(counts.ahead).ok()
            })
            .await;
        counted.ok().flatten()
    }

    /// The log filtered by a branch that was renamed or deleted shows it by its new name, or every branch (UI-24).
    pub(crate) fn forget_in_the_log(&self, branch: &str, renamed: Option<&str>) {
        let filter = self.log.filter();
        if filter.branch.as_deref() == Some(branch) {
            self.log.set_branch(renamed.map(str::to_owned));
        }
    }

    /// Update of a branch that is not the current one (UI-24): the commits of its upstream, only when the branch moves
    /// forward to it; the remote branch that tracks the upstream is fetched too, as `git fetch` does.
    async fn update_branch(&self, operation: &Operation, branch: &str) -> Option<Told> {
        let name = short(branch).to_owned();
        let Some(opened) = self.state().repository.clone() else {
            return Some(Told::new("git.no-repository-pull"));
        };
        let reading = name.clone();
        let read = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let full = format!("{LOCAL}{reading}");
                let local = repository.find_reference(full.as_str()).ok()?;
                let tip = local.try_id().map(|id| id.detach());
                let remote = repository
                    .branch_remote_name(reading.as_str(), gix::remote::Direction::Fetch)
                    .map(|remote| match remote {
                        gix::remote::Name::Symbol(symbol) => symbol.into_owned(),
                        gix::remote::Name::Url(url) => url.to_string(),
                    });
                let merge = repository
                    .branch_remote_ref_name(local.name(), gix::remote::Direction::Fetch)
                    .and_then(Result::ok)
                    .map(|merge| merge.as_bstr().to_string());
                Some((tip, remote.zip(merge)))
            })
            .await
            .ok()
            .flatten();
        let Some((before, upstream)) = read else {
            return Some(Told::new("git.failed.no-branch").with("branch", name));
        };
        let Some((remote, merge)) = upstream else {
            return Some(self.no_upstream(name).await);
        };
        let refspec = format!("{merge}:{branch}");
        // Without `--porcelain`: a refusal is in the words of git, which the notification has.
        let arguments = ["fetch", "--progress"].into_iter();
        let arguments = arguments.chain(self.tags_option());
        let arguments = arguments.chain([remote.as_str(), refspec.as_str()]);
        let arguments = arguments.map(str::to_owned).collect();
        let mut ran = self.run_git(operation, Access::Network, arguments).await;
        // Another working tree has the branch: it moves there, with the files (GT-178).
        if let Err(failure) = &ran
            && let Some(there) = crate::worktrees::that_has_the_branch(&failure.text)
            && let Some(target) = self.target_at(there)
        {
            let pull = GitRun::new(Access::Network, ["pull", "--ff-only", "--progress"]);
            ran = self.run_git_in(&target, operation, pull).await;
        }
        if let Err(failure) = ran {
            if failure.text.contains("non-fast-forward")
                || failure.text.contains("[rejected]")
                || failure.reason == Reason::Diverged
            {
                return Some(
                    Told::new("git.failed.update-diverged")
                        .with("branch", name)
                        .with("git", failure.text.trim()),
                );
            }
            return Some(self.failed(&failure, operation));
        }
        let after = self.tip_of(branch).await;
        let shown = match remote.as_str() {
            "." => short(&merge).to_owned(),
            remote => format!("{remote}/{}", short(&merge)),
        };
        Some(match (before, after) {
            (Some(before), Some(after)) if before != after => {
                let count = self
                    .count_commits(before.to_string(), after.to_string())
                    .await;
                Told::new("git.branch-updated")
                    .with("branch", name)
                    .with("upstream", shown)
                    .with(
                        "count",
                        count.map_or_else(|| "?".into(), |count| count.to_string()),
                    )
            }
            _ => Told::new("git.branch-up-to-date")
                .with("branch", name)
                .with("upstream", shown),
        })
    }

    /// The commit a reference names now.
    async fn tip_of(&self, full: &str) -> Option<gix::ObjectId> {
        let opened = self.state().repository.clone()?;
        let full = full.to_owned();
        let read = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let found = repository.find_reference(full.as_str()).ok()?;
                found.try_id().map(|id| id.detach())
            })
            .await;
        read.ok().flatten()
    }

    /// Reads something of the repository on the thread of the plugin.
    pub(crate) async fn read_now<T: Send + 'static>(
        &self,
        what: impl FnOnce(&gix::Repository) -> Read<T> + Send + 'static,
    ) -> Result<T, Failure> {
        let Some(opened) = self.state().repository.clone() else {
            return Err(unreadable("the project is not in a repository".into()));
        };
        let read = self
            .read
            .run(move |_| what(&opened.repository.to_thread_local()));
        match read.await {
            Ok(Ok(read)) => Ok(read),
            Ok(Err(error)) => Err(unreadable(error.0)),
            Err(worker::Gone) => Err(unreadable("reading panicked".into())),
        }
    }

    /// The branches now, read on the thread of the plugin.
    pub(crate) async fn read_branches(&self) -> Result<branches::Branches, Failure> {
        self.read_now(branches::read).await
    }

    /// The state of the repository as it is now, without waiting for the task that reads it.
    pub(crate) async fn read_snapshot_now(&self) -> Option<crate::repository::Snapshot> {
        let opened = self.state().repository.clone()?;
        let read = self
            .read
            .run(move |_| crate::repository::snapshot(&opened.repository.to_thread_local()))
            .await;
        read.ok()?.ok()
    }

    /// The notification of a failure, with what the user can do about it.
    pub(crate) fn failed(&self, failure: &Failure, operation: &Operation) -> Told {
        self.remember_the_tree(failure, operation);
        if let Reason::LocalChanges { files } = &failure.reason
            && crate::smart::can_go_on(operation)
        {
            return self.refused_for_changes(operation, files);
        }
        let id = match (&failure.reason, operation) {
            (
                Reason::Conflict { .. },
                Operation::Rebase { .. } | Operation::History(Step::RebaseOnto { .. }),
            ) => "git.failed.conflict-rebase",
            (Reason::Conflict { .. }, Operation::History(Step::Pick { pick, .. })) => match pick {
                Pick::Take => "git.failed.conflict-cherry-pick",
                Pick::Revert => "git.failed.conflict-revert",
            },
            (Reason::Conflict { .. }, _) => "git.failed.conflict-merge",
            (Reason::Cancelled, _) => "git.cancelled",
            // The remote has the commit before the amend (UI-27, decision 59).
            (Reason::NonFastForward | Reason::FetchFirst, Operation::PushAmended) => {
                "git.failed.amended-push-rejected"
            }
            (reason, _) => failure_notification(reason),
        };
        let mut told = Told::new(id);
        told.arguments = failure.message().arguments;
        told.with("git", failure.text.trim())
    }
}

/// `Already up to date.` of a merge.
pub(crate) fn is_up_to_date(output: &Output) -> bool {
    String::from_utf8_lossy(&output.stdout).contains("Already up to date")
}

fn unreadable(text: String) -> Failure {
    Failure {
        reason: Reason::Other,
        text,
        code: None,
    }
}

/// The notification of a reason; a conflict is told by what stopped (`Git::failed`).
pub(crate) fn failure_notification(reason: &Reason) -> &'static str {
    match reason {
        Reason::NoGit => "git.failed.no-git",
        Reason::TooOld { .. } => "git.failed.too-old",
        Reason::Untrusted => "git.failed.untrusted",
        Reason::Locked { .. } => "git.failed.locked",
        Reason::HookRejected => "git.failed.hook-rejected",
        Reason::Conflict { .. } => "git.failed.conflict-merge",
        Reason::LocalChanges { .. } => "git.failed.local-changes",
        Reason::UntrackedFiles { .. } => "git.failed.untracked-files",
        Reason::Unmerged => "git.failed.unmerged",
        Reason::UnstagedChanges => "git.failed.unstaged-changes",
        Reason::NotFullyMerged { .. } => "git.failed.not-fully-merged",
        Reason::BranchInWorktree { .. } => "git.failed.branch-in-worktree",
        Reason::AlreadyExists => "git.failed.already-exists",
        Reason::Diverged => "git.failed.diverged",
        Reason::FetchFirst => "git.failed.fetch-first",
        Reason::NonFastForward => "git.failed.non-fast-forward",
        Reason::RemoteRejected => "git.failed.remote-rejected",
        Reason::NoAccess => "git.failed.no-access",
        Reason::RepositoryNotFound => "git.failed.repository-not-found",
        Reason::Unreachable => "git.failed.unreachable",
        Reason::UnknownPath => "git.failed.unknown-path",
        Reason::Cancelled => "git.cancelled",
        // With the words that say which; the ones of a commit are not of these operations.
        Reason::CannotStart
        | Reason::TooMuchOutput
        | Reason::NothingToCommit
        | Reason::EmptyMessage
        | Reason::Other => "git.failed.other",
        // The refusals of a commit are shown in the window Commit (step 6).
        Reason::NoIdentity
        | Reason::NothingChosen
        | Reason::Unresolved { .. }
        | Reason::PartialNotPossible { .. }
        | Reason::NotSaved
        | Reason::HeadMoved
        | Reason::GroupsChanged { .. }
        | Reason::NothingToAmend
        | Reason::Checks { .. } => "git.failed.other",
    }
}

#[cfg(test)]
mod tests {
    use std::task::Context;

    use super::*;

    /// GIT-4, GIT-5, GIT-7: what saves the open documents before git runs (question 17 of
    /// docs/decisions/0050, docs/decisions/0061): what changes the files of the working tree.
    #[test]
    fn git4_git7_what_changes_the_working_tree_saves_the_documents_first() {
        use crate::{conflicts::Step, stash::StashOperation};
        let branch = || "refs/heads/a".to_owned();
        for changes in [
            Operation::Checkout { branch: branch() },
            Operation::Merge { branch: branch() },
            Operation::Rebase { branch: branch() },
            Operation::Pull(None),
            Operation::Create {
                name: "b".into(),
                from: Some(branch()),
            },
            Operation::Stash(StashOperation::Push {
                message: String::new(),
                paths: Vec::new(),
                untracked: false,
                keep_index: false,
            }),
            Operation::Rollback {
                paths: vec!["a".into()],
                deletes_added: false,
            },
            Operation::Stash(StashOperation::Apply { id: "0".into() }),
            Operation::Stash(StashOperation::Pop { id: "0".into() }),
            Operation::Conflict(Step::Continue),
            Operation::Conflict(Step::Abort),
        ] {
            assert!(changes.changes_the_work_tree(), "{changes:?}");
        }
        for keeps in [
            Operation::Create {
                name: "b".into(),
                from: None,
            },
            Operation::Delete { branch: branch() },
            Operation::Fetch,
            Operation::Push,
            Operation::Stash(StashOperation::Drop { id: "0".into() }),
        ] {
            assert!(!keeps.changes_the_work_tree(), "{keeps:?}");
        }
    }

    /// GIT-5: a cancel ends what waits for the run of git, which is dropped; nothing else is cancelled.
    #[test]
    fn git5_a_cancel_drops_the_run() {
        let operations = Operations::default();
        assert_eq!(operations.cancel(), Cancelled::NothingRuns);
        assert!(operations.queue_up(Operation::Checkout {
            branch: "refs/heads/a".into()
        }));
        assert!(
            !operations.queue_up(Operation::Push),
            "the task runs already"
        );
        let (checkout, _) = operations.next().unwrap();
        assert!(matches!(checkout, Operation::Checkout { .. }));
        assert_eq!(operations.cancel(), Cancelled::NotCancellable(1));
        let (push, cancel) = operations.next().unwrap();
        assert_eq!(push, Operation::Push);
        let mut context = Context::from_waker(Waker::noop());
        let mut waiting = Box::pin(cancel.unless(std::future::pending::<()>()));
        assert!(waiting.as_mut().poll(&mut context).is_pending());
        assert_eq!(operations.cancel(), Cancelled::Done);
        assert_eq!(waiting.as_mut().poll(&mut context), Poll::Ready(None));
        assert!(operations.next().is_none());
        assert!(!operations.is_busy());
        assert_eq!(operations.cancel(), Cancelled::NothingRuns);
    }

    /// GIT-4: the names of the branches as the user reads them.
    #[test]
    fn git4_a_branch_is_shown_by_its_short_name() {
        assert_eq!(short("refs/heads/feature/a"), "feature/a");
        assert_eq!(short("refs/remotes/origin/main"), "origin/main");
        assert_eq!(short("main"), "main");
    }
}

/// How `git pull` rebases (`pull.rebase`, `branch.<b>.rebase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RebaseMode {
    Rebase,
    /// `merges`: the merges of the branch are rebased too.
    Merges,
    /// `interactive`: the list of the rebase is the one git proposes (`GIT_SEQUENCE_EDITOR=true`).
    Interactive,
}

impl RebaseMode {
    /// The value of the configuration as `git pull` reads it; `None` for a merge and for what it refuses.
    pub(crate) fn of(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Some(Self::Rebase),
            "merges" | "m" => Some(Self::Merges),
            "interactive" | "i" => Some(Self::Interactive),
            _ => None,
        }
    }

    /// The options `git pull` gives `git rebase` for it.
    fn options(self) -> &'static [&'static str] {
        match self {
            Self::Rebase => &[],
            Self::Merges => &["--rebase-merges"],
            Self::Interactive => &["--interactive"],
        }
    }
}
