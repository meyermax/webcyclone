//! Built-in plugin: git (GIT-1, GIT-7, and the ground of GIT-2…GIT-6). Step 3 of stage 3.
//!
//! It sees nothing but the plugin API and `gix` (AR-3, docs/decisions/0051): `gix` reads the repository in
//! the process, the system `git` writes and talks to other repositories (docs/decisions/0049, 0050). Who does
//! what and why: docs/decisions/0053-git-core.md.
//!
//! - [`repository`]: where the repository of the project is, how it is opened (SEC-2), its state;
//! - `status`: the statuses of the files for the core, on a thread of the plugin;
//! - `base`: the text of a file in HEAD, which the marks on the margin are against;
//! - [`run`]: the queue of the runs of the system `git`, with [`progress`] and [`failure`];
//! - [`program`]: which `git`, and whether it is new enough;
//! - [`diff`]: the difference of a file (GIT-3, step 5): its sides, its groups, its patch, its commands, and
//!   [`views`], the tab that shows it (the only module with GPUI, docs/decisions/0052, 0056);
//! - [`commit`]: the window Commit (GIT-2, step 6): the changes to choose, the message, the commit through a
//!   temporary index (docs/decisions/0058).
//!
//! The plugin tells the core the statuses and the bases (`vcs`) and watches the directory of git through it.
//! A task (`git.refresh`) finds the repository, reads its state and the statuses when the directory of git,
//! the files of the project or the trust change; a newer status stops an older one. Nothing waits for git in
//! a handler: the work that blocks runs on two threads of the plugin, `git.status` and `git.read`, which a
//! project without a repository never starts (`worker`).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    diagnostics::Severity,
    errors::ApiError,
    listeners::ProjectListener,
    manifest::{Contribution, Manifest, StringResource},
    notifications::Notification,
    processes::Process,
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::{SearchKind, SearchQuery, SearchSource},
    search_handler::SearchHandler,
    settings::Setting,
    settings_handler::SettingsHandler,
    texts::MessageArgument,
    values::{Value, ValueKind},
    vcs::{Annotation, DirectoryChange, FileBase, FileState, FileStatus, VcsEvent, VcsProvider},
    vcs_handler::VcsHandler,
};
use webcyclone_view_api::{MainThreadCommands, NativeViews};

mod actions;
// A file against a branch, a tag or an earlier version (G34, docs/decisions/0195).
pub mod against;
mod base;
// The actions of the tree of the branches of the window Git (UI-24, step 6b, docs/decisions/0149).
pub mod blame;
pub mod branch_actions;
// The tree of the branches of the window Git (UI-24, step 6b, docs/decisions/0149).
pub mod branch_list;
// The name of a branch, what it tracks (G32, docs/decisions/0195).
pub mod branch_options;
pub mod branch_tree;
pub mod branches;
// Several branches of the tree at once (G32, docs/decisions/0195).
pub mod branches_together;
// The branches that nobody needs any more (G32, docs/decisions/0195).
pub mod clean_up;
// A clone where no project is open (G50, docs/decisions/0199).
pub mod clone;
pub mod commit;
pub mod confirm;
pub mod conflicts;
pub mod console;
mod dates;
// Deleting a branch and the way back (G3, docs/decisions/0195).
pub mod delete;
pub mod diff;
pub mod failure;
/// What is done with files from their menus (G4, docs/decisions/0196).
pub mod files;
// What is done with a commit of the log (G8, docs/decisions/0197).
pub mod history;
// The pages on GitLab and GitHub (G31, docs/decisions/0199).
pub mod hosting;
// Fetch by itself, and what an update brought in (G22, G23, docs/decisions/0195).
pub mod incoming;
pub mod jira;
pub mod keys;
pub mod lines_history;
pub mod log;
mod markers;
pub mod merge;
mod names;
pub mod sonar;
// What becomes of new and deleted files (G56, docs/decisions/0199).
pub mod new_files;
mod operations;
/// Update Project and Fetch in the other repositories of the project (G51).
mod others;
pub mod program;
pub mod progress;
/// What a push sends and where, before it is sent (G24, docs/decisions/0199).
pub mod push;
// The remotes, a new repository, the rest of a short history (G50, docs/decisions/0199).
pub mod remotes;
pub mod repair;
pub mod report;
pub mod repository;
/// Merge requests of GitLab and pull requests of GitHub (G27, docs/decisions/0200).
pub mod review;
/// The repositories inside of the project (G51).
pub mod roots;
pub mod run;
// The tab Shelf of the window Commit (UI-27, docs/decisions/0153).
pub mod patch;
pub mod shelf;
// The signatures of the commits (G56, docs/decisions/0199).
pub mod signatures;
// Smart Checkout: the changes go along (G2, docs/decisions/0195).
pub mod smart;
pub mod stash;
mod status;
/// The issues of Jira as tasks with branches (R33, docs/decisions/0206).
// Tags (G46, docs/decisions/0195).
pub mod tags;
pub mod tasks;
// How Update Project brings the commits in (G56).
mod untracked;
pub mod update;
pub mod views;
// Merge…, Rebase… and Pull… with options, branches that went apart (G33, docs/decisions/0195).
pub mod ways;
mod worker;
// The working trees (G26, docs/decisions/0195).
pub mod worktrees;

use repository::{Location, Opened, Snapshot};
use run::{PATH_SETTING, Queue, Target};
use worker::Worker;

/// The provider of version control for the core.
pub const PROVIDER: &str = "git.repository";

/// Whether `git commit` takes the whole index while `operation` waits, so the window Commit commits every
/// change: a merge, a rebase, a cherry-pick, a revert. During a bisect or `git am` it commits as at any other
/// time, what is chosen (review A, finding 11).
fn commits_all(operation: repository::Operation) -> bool {
    use repository::Operation as Waits;
    match operation {
        Waits::Merge | Waits::Rebase | Waits::CherryPick | Waits::Revert => true,
        Waits::Bisect | Waits::ApplyMailbox => false,
    }
}
/// Finds the repository and keeps its state and the statuses up to date.
const REFRESH: &str = "git.refresh";
/// There is no `git`: told once.
const MISSING: &str = "git.missing";
/// The `git` is too old to write: told once.
const TOO_OLD: &str = "git.too-old";

/// How many statuses in a row a newer one may stop: then the one that runs ends, so that files that change all
/// the time, such as the output of a build, do not keep the statuses from coming at all.
const MAX_STOPPED: u32 = 3;

/// What the core does not tell about the directory of git: the locks, the objects and the journals change in
/// bulk without changing anything the plugin reads (`docs/plans/stage-3/report-step-1-git.md`, 1.6); the
/// commit-graph and the journal of the stash are kept for the log and the stash of step 8.
const NOISE: [&str; 6] = [
    "*.lock",
    "objects/",
    "!objects/info/commit-graph",
    "!objects/info/commit-graphs/",
    "logs/",
    "!logs/refs/stash",
];

/// The plugin and the views it draws: the tab of a difference (docs/decisions/0052, 0056).
pub fn plugin(host: Host) -> (Plugin, NativeViews) {
    let (plugin, _, views) = with_views(host);
    (plugin, views)
}

/// The plugin and the handle the next steps of the stage and the tests read it through: the state of the
/// repository and the queue of the runs. Without the views: their commands are refused.
pub fn with_handle(host: Host) -> (Plugin, Arc<Git>) {
    let (plugin, git) = made(host, None);
    (plugin, git)
}

/// The plugin, its handle and its views.
pub fn with_views(host: Host) -> (Plugin, Arc<Git>, NativeViews) {
    let mut views = NativeViews::new();
    let (plugin, git) = made(host, Some(&views));
    views::add(&mut views, git.clone());
    (plugin, git, views)
}

fn made(host: Host, views: Option<&NativeViews>) -> (Plugin, Arc<Git>) {
    let (project, settings) = (host.project.clone(), host.settings.clone());
    let queue = Queue::new(
        host.processes.clone(),
        Box::new(move || project.is_trusted()),
        Box::new(move || match settings.get(PATH_SETTING.into()) {
            Ok(Value::Text(path)) => path,
            _ => String::new(),
        }),
    );
    let accounts = review::accounts::Accounts::new(host.clone());
    let jira = jira::Jira::new(host.clone());
    let sonar = sonar::Sonar::new(host.clone(), views.map(NativeViews::buttons));
    let git = Arc::new(Git {
        host,
        queue,
        status: Worker::new("git.status"),
        read: Worker::new("git.read"),
        state: Mutex::new(State::default()),
        branching: actions::Branching::default(),
        changes: diff::Changes::new(),
        commit: commit::Commit::new(),
        diff_lines: Mutex::default(),
        pushing: Mutex::default(),
        waiting: Mutex::default(),
        changes_kept: Mutex::default(),
        branches_deleted: Mutex::default(),
        branch_renamed: Mutex::default(),
        coming_in: Mutex::default(),
        tags_gone: Mutex::default(),
        trees: Mutex::default(),
        split: AtomicBool::new(true),
        collapsed: AtomicBool::new(true),
        annotated: AtomicBool::new(false),
        hidden: Mutex::default(),
        by_lines: AtomicBool::new(false),
        diff_tabs: diff::DiffTabs::new(),
        texts: diff::texts::Texts::default(),
        pasted: diff::three::Pasted::default(),
        main_thread: views.map(NativeViews::main_thread),
        log: log::LogState::new(),
        writing_the_message: commit::by_an_agent::Writing::default(),
        reviews: Arc::default(),
        accounts,
        jira,
        sonar,
        log_worker: Worker::new("git.log"),
        file_worker: Worker::new("git.file-history"),
        search: Worker::new("git.search"),
    });
    let plugin = Plugin {
        manifest: Manifest {
            id: "git".into(),
            name_key: "plugin.name".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../locales/en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            background_handler: Some(git.clone()),
            // The branches and the network (step 7).
            command_handler: Some(git.clone()),
            pick_list_handler: Some(git.clone()),
            document_handler: Some(git.clone()),
            project_handler: Some(git.clone()),
            search_handler: Some(git.clone()),
            tool_window_handler: Some(git.clone()),
            settings_handler: Some(git.clone()),
            vcs_handler: Some(git.clone()),
            ..Handlers::default()
        },
    };
    (plugin, git)
}

fn contributions() -> Vec<Contribution> {
    let notification = |id: &str, text_key: &str| -> Contribution {
        Notification {
            id: id.into(),
            severity: Severity::Warning,
            text_key: text_key.into(),
            actions: Vec::new(),
        }
        .into()
    };
    let mut contributions = vec![
        VcsProvider {
            id: PROVIDER.into(),
            // The commit of an annotation in the log (step 8).
            annotation_command: Some(log::commands::SHOW_COMMIT.into()),
            diff_command: Some(diff::commands::SHOW_DIFF.into()),
            ignored: NOISE.map(str::to_owned).to_vec(),
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        BackgroundTask {
            id: REFRESH.into(),
            at_start: true,
        }
        .into(),
        Process {
            id: run::PROCESS.into(),
        }
        .into(),
        Setting {
            key: PATH_SETTING.into(),
            kind: ValueKind::Text,
            default: Value::Text(String::new()),
            description_key: "settings.path".into(),
            choices: Vec::new(),
            // The program that runs: only a person names it (docs/decisions/0102).
            program: true,
        }
        .into(),
        notification(MISSING, "notifications.missing"),
        notification(TOO_OLD, "notifications.too-old"),
    ];
    // The branches and the network (step 7 of stage 3, docs/decisions/0057).
    contributions.extend(actions::contributions());
    contributions.extend(branch_list::contributions());
    contributions.extend(smart::contributions());
    contributions.extend(delete::contributions());
    contributions.extend(branch_options::contributions());
    contributions.extend(clean_up::contributions());
    contributions.extend(ways::contributions());
    contributions.extend(against::contributions());
    contributions.extend(incoming::contributions());
    contributions.extend(tags::contributions());
    contributions.extend(worktrees::contributions());
    contributions.extend(branches_together::contributions());
    // The differences (step 5 of stage 3, docs/decisions/0056).
    contributions.extend(diff::commands::contributions());
    contributions.extend(diff::options::contributions());
    contributions.extend(blame::options::contributions());
    contributions.extend(lines_history::contributions());
    contributions.extend(diff::compare::contributions());
    // The window Commit (step 6 of stage 3, docs/decisions/0058).
    contributions.extend(commit::commands::contributions());
    // The message by an agent (L36, docs/decisions/0212).
    contributions.extend(commit::by_an_agent::contributions());
    // Git ▸ of a file (G4, docs/decisions/0196).
    contributions.extend(files::contributions());
    // The window Git with the log, the stash, the conflicts (step 8 of stage 3, docs/decisions/0059).
    contributions.extend(log::commands::contributions());
    contributions.extend(log::issues::contributions());
    contributions.extend(log::look::contributions());
    // The tab Git of Search Everywhere (N56, docs/decisions/0185).
    contributions.push(
        SearchSource {
            id: log::search::SOURCE.into(),
            kind: SearchKind::Actions,
        }
        .into(),
    );
    // The console of the window Git and the tabs of its title (UI-25, docs/decisions/0150).
    contributions.extend(console::contributions());
    contributions.extend(stash::contributions());
    contributions.extend(shelf::commands::contributions());
    contributions.extend(patch::contributions());
    contributions.extend(conflicts::contributions());
    // The window with the files in conflict and the merge of a file (G20, G21, docs/decisions/0198).
    contributions.extend(merge::commands::contributions());
    // The questions before what cannot be taken back (review A, docs/decisions/0062).
    contributions.extend(confirm::contributions());
    // The tree of the branches of the window Git (UI-24, step 6b, docs/decisions/0149).
    contributions.extend(branch_actions::contributions());
    // What is done with a commit of the log (G8, docs/decisions/0197).
    contributions.extend(history::contributions());
    // The pages on GitLab and GitHub (G31, docs/decisions/0199).
    contributions.extend(hosting::contributions());
    // The window Push Commits (G24, docs/decisions/0199).
    contributions.extend(push::commands::contributions());
    // Force Push, and the ways out of a refused push (G25).
    contributions.extend(push::force::contributions());
    contributions.extend(push::rejected::contributions());
    // The remotes, a new repository, the rest of a short history (G50).
    contributions.extend(remotes::contributions());
    contributions.extend(signatures::contributions());
    contributions.extend(new_files::contributions());
    contributions.extend(update::contributions());
    contributions.extend(roots::contributions());
    // The window Merge Requests (G27, docs/decisions/0200).
    contributions.extend(review::commands::contributions());
    contributions.extend(jira::commands::contributions());
    contributions.extend(sonar::commands::contributions());
    // The tasks (R33, docs/decisions/0206).
    contributions.extend(tasks::commands::contributions());
    // The shortcuts of the reference (step 11 of stage 3, docs/decisions/0061).
    contributions.extend(keys::contributions());
    contributions
}

/// The plugin. The handle of [`with_handle`] reads its state.
pub struct Git {
    host: Host,
    queue: Queue,
    /// The statuses, one at a time.
    status: Worker,
    /// The opening of the repository, its state, the bases.
    read: Worker,
    state: Mutex<State>,
    /// The status item of the branch and the operations of the user (step 7).
    branching: actions::Branching,
    /// What tells the open differences that a side of theirs changed (step 5).
    changes: Arc<diff::Changes>,
    /// The window Commit: the changes, what is chosen, the message (step 6).
    commit: Arc<commit::Commit>,
    /// The lines that `git.show-diff` asked the tabs to show, by their keys.
    diff_lines: Mutex<HashMap<String, usize>>,
    /// The push that the server refused, and the one the person is asked about (G25).
    pushing: Mutex<push::rejected::Pushing>,
    /// The files that were made and deleted, until a status says what they are to git (G56).
    waiting: Mutex<new_files::Waiting>,
    /// The checkout or the merge that git refused for the changes, and what became of them (G2).
    changes_kept: Mutex<smart::Kept>,
    /// The last branches that were deleted, here and on a server (G3).
    branches_deleted: Mutex<delete::Deleted>,
    /// The branch that was renamed last and still tracks the one with the old name (G32).
    branch_renamed: Mutex<Option<String>>,
    /// When the servers were asked last, and what the last update brought in (G22, G23).
    coming_in: Mutex<incoming::Incoming>,
    /// The last tags that were deleted or moved (G46).
    tags_gone: Mutex<tags::Deleted>,
    /// What the buttons about the working trees need (G26).
    trees: Mutex<worktrees::Known>,
    /// The differences are side by side, else in one column: what the last switch chose.
    split: AtomicBool,
    /// The unchanged lines of the differences are folded: what the last switch chose (UI-28).
    collapsed: AtomicBool,
    /// The differences have who last changed their lines (G47).
    annotated: AtomicBool,
    /// The revisions that the annotations look behind, as this run knows them (G47).
    hidden: Mutex<Vec<String>>,
    /// The lines of a tab of a commit have a flag each: what the last switch chose (G5).
    by_lines: AtomicBool,
    /// Which tab of a difference shows which file (UI-28).
    diff_tabs: Arc<diff::DiffTabs>,
    /// The texts that came to be compared (U48).
    texts: diff::texts::Texts,
    /// The texts that were pasted to be compared, three at a time (U19).
    pasted: diff::three::Pasted,
    /// Where the commands of the views go when another thread runs them; none without the views.
    main_thread: Option<MainThreadCommands>,
    /// What the commands tell the view of the log (step 8).
    log: Arc<log::LogState>,
    /// The agent that writes the message of a commit (L36).
    writing_the_message: commit::by_an_agent::Writing,
    /// What the commands tell the window Merge Requests, and who the person is on the servers (G27).
    reviews: Arc<review::ReviewState>,
    accounts: review::accounts::Accounts,
    /// The issues of the person (G55).
    jira: Arc<jira::Jira>,
    /// SonarQube (L30).
    sonar: Arc<sonar::Sonar>,
    /// The thread that reads the history for the log: a long reading does not hold the other reads.
    log_worker: Worker,
    /// The thread that reads the history of a file (G15).
    file_worker: Worker,
    /// The thread of the search of Search Everywhere: neither the log nor the statuses wait for it (N56).
    search: Worker,
}

/// What the handlers share. The lock is never held across an `await`.
struct State {
    /// What the task does next.
    wanted: Wanted,
    /// The task runs or is about to.
    is_refreshing: bool,
    /// The real root of the project, once the task asked for it.
    root: Option<PathBuf>,
    /// The repository the window works with: its branch, its log, its changes.
    repository: Option<Arc<Opened>>,
    /// Every repository of the project: the one of its root first, then the ones inside by their paths (G51).
    roots: Vec<Arc<Opened>>,
    /// The directory of the repository that the person chose in this run (G51).
    chosen: Option<String>,
    snapshot: Option<Snapshot>,
    /// The flag of the status that runs: a newer one sets it.
    status_stop: Option<Arc<AtomicBool>>,
    stopped_in_a_row: u32,
    /// How many statuses a newer one stopped, in all.
    stopped: u64,
    /// How long the last status that ended took on its thread.
    status_took: Option<std::time::Duration>,
    /// The core got statuses that are not empty.
    has_statuses: bool,
    /// What the core watches for the plugin.
    watched: Vec<String>,
    /// What the user was told about the `git` that writes: the notification and its arguments, so that the
    /// same is told once, also when it is looked for again.
    told_about_git: Option<(String, Vec<MessageArgument>)>,
    /// The last thing that went wrong while reading, for the tests and the status of step 4.
    last_error: Option<String>,
    /// The repository was looked for once: a difference waits for that before it says there is none.
    discovered: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            // The task runs at the start of the plugin.
            wanted: Wanted {
                discover: true,
                ..Wanted::default()
            },
            is_refreshing: true,
            root: None,
            repository: None,
            roots: Vec::new(),
            chosen: None,
            snapshot: None,
            status_stop: None,
            stopped_in_a_row: 0,
            stopped: 0,
            status_took: None,
            has_statuses: false,
            watched: Vec::new(),
            told_about_git: None,
            last_error: None,
            discovered: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Wanted {
    /// Find the repository and open it again: at the start, after a `rescan`, a change of the configuration or
    /// of the trust.
    discover: bool,
    /// The branch, the upstream, what is in progress.
    snapshot: bool,
    statuses: bool,
}

impl Wanted {
    const SNAPSHOT: Self = Self {
        discover: false,
        snapshot: true,
        statuses: false,
    };
    const STATUSES: Self = Self {
        discover: false,
        snapshot: false,
        statuses: true,
    };
    const DISCOVER: Self = Self {
        discover: true,
        snapshot: false,
        statuses: false,
    };

    fn is_nothing(self) -> bool {
        self == Self::default()
    }

    fn with(self, other: Self) -> Self {
        Self {
            discover: self.discover || other.discover,
            snapshot: self.snapshot || other.snapshot,
            statuses: self.statuses || other.statuses,
        }
    }
}

impl Git {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state of the repository the last time it was read; `None` without a repository.
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.state().snapshot.clone()
    }

    /// Where the repository is; `None` when the project has none.
    pub fn location(&self) -> Option<Location> {
        let state = self.state();
        state
            .repository
            .as_ref()
            .map(|opened| opened.location.clone())
    }

    /// Where the runs of `git` for the repository of the project go.
    pub fn target(&self) -> Option<Target> {
        let state = self.state();
        state.repository.as_ref().map(|opened| opened.target())
    }

    pub(crate) fn jira(&self) -> &Arc<jira::Jira> {
        &self.jira
    }

    /// The state of SonarQube: for its window, its tab and the tests.
    pub fn sonar(&self) -> &Arc<sonar::Sonar> {
        &self.sonar
    }

    /// The queue of the runs of the system `git`.
    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    /// Whether the task has nothing to do: what the repository is now has been told to the core.
    pub fn is_idle(&self) -> bool {
        let state = self.state();
        !state.is_refreshing && state.wanted.is_nothing()
    }

    /// How many statuses a newer one stopped before they ended.
    pub fn statuses_stopped(&self) -> u64 {
        self.state().stopped
    }

    /// How long the last status took on the thread of the plugin, stopped or not: for the measures.
    pub fn last_status_took(&self) -> Option<std::time::Duration> {
        self.state().status_took
    }

    /// The state of the window Commit (step 6): for its view and the tests.
    pub fn commit(&self) -> &Arc<commit::Commit> {
        &self.commit
    }

    /// What the commands tell the view of the log (step 8): for the tests.
    pub fn log_state(&self) -> &Arc<log::LogState> {
        &self.log
    }

    /// Whether an operation of the user runs or waits (step 7): for the tests.
    pub fn is_operating(&self) -> bool {
        self.branching.operations.is_busy()
    }

    /// What went wrong the last time the repository was read.
    pub fn last_error(&self) -> Option<String> {
        self.state().last_error.clone()
    }

    /// Asks the task for something; a status that runs is stale then, unless too many were stopped in a row.
    fn want(&self, wanted: Wanted) -> Result<(), ApiError> {
        let mut state = self.state();
        state.wanted = state.wanted.with(wanted);
        if (wanted.statuses || wanted.discover)
            && state.stopped_in_a_row < MAX_STOPPED
            && let Some(stop) = &state.status_stop
        {
            stop.store(true, Ordering::SeqCst);
        }
        let was_refreshing = std::mem::replace(&mut state.is_refreshing, true);
        drop(state);
        match was_refreshing {
            true => Ok(()),
            false => self.host.background.start(REFRESH.into()),
        }
    }

    /// The task: does what is wanted until nothing is.
    async fn refresh(&self) -> Result<(), ApiError> {
        loop {
            let wanted = {
                let mut state = self.state();
                let wanted = std::mem::take(&mut state.wanted);
                if wanted.is_nothing() {
                    state.is_refreshing = false;
                    return Ok(());
                }
                wanted
            };
            if wanted.discover {
                // The grouping of the window Commit kept from the last run (UI-27).
                self.read_grouping();
                self.read_show_ignored();
                self.read_without_hooks();
                self.read_steps();
                self.read_previews();
                self.discover().await;
                self.look_for_the_names_of_sonar();
                // Each repository has its own (G51).
                self.read_lists();
                self.state().discovered = true;
                // The differences read their sides again: another repository, or the first one.
                self.changes.everything();
                // And the log (step 8).
                self.log.repository_changed();
                self.reviews.place_changed();
                self.show_branch().await;
                // What the repository is now is read in the next round, with what came meanwhile.
                continue;
            }
            if wanted.snapshot {
                self.read_snapshot().await;
                self.show_branch().await;
                self.look_for_the_review(false);
                self.look_at_sonar(false);
            }
            if wanted.statuses {
                self.read_statuses().await;
            }
        }
    }

    /// Finds the repositories of the project and opens them for the trust the project has now.
    async fn discover(&self) {
        let root = PathBuf::from(self.host.project.root().await);
        let trusted = self.host.project.is_trusted();
        self.state().root = Some(root.clone());
        // A few `stat` calls, here (docs/decisions/0053).
        let is_there_one = repository::is_there_one(&root);
        let looks_inside = self.looks_inside();
        if !is_there_one && !looks_inside {
            return self.forget_repository(&root);
        }
        let directories = match looks_inside {
            true => self.directories_with_git().await,
            false => Vec::new(),
        };
        let opening = root.clone();
        let read = self.read.run(move |_| {
            let main = is_there_one.then(|| repository::open(&opening, trusted));
            let opened = main.as_ref().and_then(|main| main.as_ref().ok());
            let inside = match looks_inside {
                true => roots::inside(&opening, trusted, opened, &directories),
                false => Vec::new(),
            };
            (main, inside)
        });
        let Ok((main, inside)) = read.await else {
            self.state().last_error = Some("reading the repository panicked".into());
            return self.forget_repository(&root);
        };
        let main = match main {
            Some(Ok(opened)) => Some(Arc::new(opened)),
            Some(Err(error)) => {
                self.state().last_error = Some(error.0);
                None
            }
            None => None,
        };
        let mut watched = Vec::new();
        if main.is_none() {
            // For a repository of the root to come.
            watched.push(root.join(".git").to_string_lossy().into_owned());
        }
        let roots: Vec<Arc<Opened>> = main.into_iter().chain(inside).collect();
        let Some(opened) = self.the_chosen_of(&roots) else {
            return self.forget_repository(&root);
        };
        watched.extend(roots.iter().flat_map(|opened| opened.location.watched()));
        self.watch(watched);
        // A commit of the window cut before it set the index (review C, finding 1): set it now.
        let reading = opened.clone();
        let marked = self
            .read
            .run(move |_| Self::has_commit_mark(&reading.repository.to_thread_local()))
            .await
            .unwrap_or(false);
        let short = trusted.then(|| opened.repository.clone());
        {
            let mut state = self.state();
            state.repository = Some(opened);
            state.roots = roots;
            state.wanted = state.wanted.with(Wanted::SNAPSHOT).with(Wanted::STATUSES);
        }
        // Another repository, or the filters of another trust: every base may be another one.
        self.bases_changed();
        self.check_git().await;
        if let Some(short) = short {
            self.tell_of_a_short_history(&short);
        }
        if marked && trusted {
            let _ = self.enqueue(operations::Operation::RepairIndex);
        }
    }

    /// The project has no repository (any more): no statuses, no bases, and the directory of git of the root is
    /// watched for one to come.
    fn forget_repository(&self, root: &std::path::Path) {
        let (had_repository, had_statuses) = {
            let mut state = self.state();
            state.snapshot = None;
            state.roots.clear();
            let had = state.repository.take().is_some();
            (had, std::mem::take(&mut state.has_statuses))
        };
        if had_statuses {
            self.set_statuses(Vec::new());
        }
        self.commit.no_repository();
        self.forget_the_files();
        if had_repository {
            self.bases_changed();
        }
        self.watch(vec![root.join(".git").to_string_lossy().into_owned()]);
    }

    async fn read_snapshot(&self) {
        let Some(opened) = self.state().repository.clone() else {
            return;
        };
        let read = self
            .read
            .run(move |_| repository::snapshot(&opened.repository.to_thread_local()))
            .await;
        let snapshot = match read {
            Ok(Ok(snapshot)) => snapshot,
            Ok(Err(error)) => return self.state().last_error = Some(error.0),
            Err(worker::Gone) => {
                return self.state().last_error = Some("reading the state panicked".into());
            }
        };
        self.commit.set_operation(
            snapshot
                .operation
                .filter(|operation| commits_all(*operation)),
        );
        self.read_start(&snapshot).await;
        self.read_message_of_git().await;
        // The references or HEAD changed: the log looks whether it did too (step 8), and so does the shelf; the last
        // commit is the one Amend replaces (UI-27).
        self.log.repository_changed();
        self.reviews.place_changed();
        self.commit.shelf_changed();
        self.read_last_commit(snapshot.head.commit().map(str::to_owned))
            .await;
        let commit_changed = {
            let mut state = self.state();
            let before = state.snapshot.replace(snapshot.clone());
            let commit_changed = before
                .as_ref()
                .is_some_and(|before| before.head.commit() != snapshot.head.commit());
            if commit_changed {
                state.wanted = state.wanted.with(Wanted::STATUSES);
            }
            commit_changed
        };
        // Another branch is another task (R33).
        self.begin_the_message();
        if commit_changed {
            self.bases_changed();
        }
    }

    /// The message of the last commit, for Amend (UI-27); none before the first one.
    async fn read_last_commit(&self, commit: Option<String>) {
        let Some(opened) = self.state().repository.clone() else {
            return self.commit.set_last_commit(None);
        };
        let Some(commit) = commit else {
            return self.commit.set_last_commit(None);
        };
        let read = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let last = commit::last_commit(&repository, &commit)?;
                // A commit whose files cannot be read is amended whole.
                let files = commit::amended::files_of(&repository, &commit).unwrap_or_default();
                Ok::<_, repository::ReadError>((last, files))
            })
            .await;
        if let Ok(Ok((last, files))) = read {
            self.commit.set_last_commit(Some(last));
            self.commit.set_last_files(files);
        }
    }

    async fn read_statuses(&self) {
        let (current, roots, root) = {
            let state = self.state();
            let (Some(current), Some(root)) = (state.repository.clone(), state.root.clone()) else {
                return;
            };
            (current, state.roots.clone(), root)
        };
        let first = current.clone();
        let pending = self.status.run(move |stop| {
            let began = std::time::Instant::now();
            let read = roots::statuses(&roots, &first, &root, stop);
            (read, began.elapsed())
        });
        let stop = pending.stop_flag();
        self.state().status_stop = Some(stop.clone());
        let read = pending.await;
        let statuses = {
            let mut state = self.state();
            state.status_stop = None;
            let read = match read {
                // Stopped before it began on its thread, the job gives no result at all: a stopped status too, not
                // one that panicked, and no time of a status (found by the acceptance of stage 3: it was told as a
                // panic and not counted as stopped).
                Err(worker::Gone) if stop.load(Ordering::SeqCst) => Ok(Ok(None)),
                read => read.map(|(read, took)| {
                    state.status_took = Some(took);
                    read
                }),
            };
            match read {
                Ok(Ok(Some(statuses))) => {
                    state.stopped_in_a_row = 0;
                    state.has_statuses = statuses.iter().any(|(_, it)| !it.files.is_empty());
                    statuses
                }
                // Stopped by a newer one, which comes in the next round.
                Ok(Ok(None)) => {
                    state.stopped_in_a_row += 1;
                    state.stopped += 1;
                    state.wanted = state.wanted.with(Wanted::STATUSES);
                    return;
                }
                Ok(Err(error)) => return state.last_error = Some(error.0),
                Err(worker::Gone) => {
                    return state.last_error = Some("reading the statuses panicked".into());
                }
            }
        };
        // The window works with another repository since: the next round is about that one (G51).
        let is_current = {
            let state = self.state();
            let now = state.repository.as_ref();
            now.is_some_and(|now| Arc::ptr_eq(now, &current))
        };
        if !is_current {
            return;
        }
        let (mut files, mut changes) = (Vec::new(), Vec::new());
        // The changes of the other repositories, for the window Commit (G51).
        let mut others = Vec::new();
        let here = (statuses.len() > 1).then(|| roots::name(&current.location));
        let mut outside = commit::Outside::default();
        let inner = statuses
            .iter()
            .map(|(opened, _)| opened.location.inside.clone());
        let inner: Vec<String> = inner.filter(|inside| !inside.is_empty()).collect();
        for (opened, mut statuses) in statuses {
            for directory in std::mem::take(&mut statuses.split) {
                let around = self.around(&directory, &inner).await;
                statuses.outside.ignored.extend(around.iter().cloned());
                files.extend(around.into_iter().map(|path| FileStatus {
                    path,
                    state: FileState::Ignored,
                }));
            }
            let statuses = self.names_of_the_disk(statuses).await;
            files.extend(statuses.files);
            match Arc::ptr_eq(&opened, &current) {
                true => (changes, outside) = (statuses.changes, statuses.outside),
                false => others.push((opened, statuses.changes)),
            }
        }
        files.sort_by(|one, other| one.path.cmp(&other.path));
        self.set_statuses(files);
        self.look_at_the_files(&changes);
        // The same walk for the window Commit (step 6).
        self.commit.set_outside(outside);
        let others = self.elsewhere(others).await;
        self.commit.set_elsewhere(here, others);
        if self.commit.set_changes(changes) {
            self.keep_lists();
        }
        if let Some(paths) = self.commit.wish_come_true() {
            self.nothing_to_commit(&paths);
        }
    }

    /// The paths of the project of a status with the names of the disk, which the tree and the tabs have
    /// (`crate::names`, review A, findings 15 and 18).
    async fn names_of_the_disk(&self, mut statuses: status::Statuses) -> status::Statuses {
        let mut disk = names::OnDisk::new(&*self.host.project, statuses.names);
        for file in &mut statuses.files {
            file.path = disk.name(&file.path).await;
        }
        for change in &mut statuses.changes {
            change.in_project = disk.name(&change.in_project).await;
        }
        let outside = &mut statuses.outside;
        for path in outside
            .ignored
            .iter_mut()
            .chain(&mut outside.new_directories)
        {
            *path = disk.name(path).await;
        }
        statuses
    }

    /// Tells the user once that there is no `git` to write with, or that it is too old; reading goes on with
    /// `gix` either way. A `git` that is fine takes the notification away.
    async fn check_git(&self) {
        let argument = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let tell = match self.queue.program().await {
            Ok(program) if program.version.is_enough() => None,
            Ok(program) => Some((
                TOO_OLD.to_owned(),
                vec![
                    argument("version", program.version.to_string()),
                    argument("minimum", program::MINIMUM.to_string()),
                ],
            )),
            Err(_) => Some((MISSING.to_owned(), Vec::new())),
        };
        let told = std::mem::replace(&mut self.state().told_about_git, tell.clone());
        if told == tell {
            return;
        }
        if let Some((notification, _)) = told {
            quietly(self.host.notifications.hide(notification));
        }
        if let Some((notification, arguments)) = tell {
            quietly(self.host.notifications.show(notification, arguments));
        }
    }

    fn watch(&self, directories: Vec<String>) {
        {
            let mut state = self.state();
            if state.watched == directories {
                return;
            }
            state.watched = directories.clone();
        }
        quietly(self.host.vcs.watch(PROVIDER.into(), directories));
    }

    fn set_statuses(&self, statuses: Vec<FileStatus>) {
        quietly(self.host.vcs.set_statuses(PROVIDER.into(), statuses));
    }

    fn bases_changed(&self) {
        quietly(self.host.vcs.bases_changed(PROVIDER.into(), None));
        // And the old sides of the differences.
        self.changes.everything();
    }

    /// What a change in the directories of git means for the plugin.
    fn wanted_by(&self, changes: &[DirectoryChange]) -> Wanted {
        let current = self.location();
        let locations = self.locations();
        let mut wanted = Wanted::default();
        let mut has_other_bases = false;
        for change in changes {
            let mut is_known = false;
            for location in &locations {
                let is_own = change.directory == location.git_dir.to_string_lossy();
                let is_common = change.directory == location.common_dir.to_string_lossy();
                is_known |= is_own || is_common;
                for path in &change.paths {
                    let by_path = wanted_by_path(path, is_own, is_common);
                    wanted = wanted.with(match Some(location) == current.as_ref() {
                        true => by_path,
                        // Of another repository only the files are shown (G51).
                        false => {
                            has_other_bases |= by_path.snapshot;
                            Wanted {
                                snapshot: false,
                                statuses: by_path.statuses || by_path.snapshot,
                                ..by_path
                            }
                        }
                    });
                }
            }
            // `git init` in the project: its `.git` appeared.
            if !is_known {
                wanted = wanted.with(Wanted::DISCOVER);
            }
        }
        if has_other_bases {
            self.bases_changed();
        }
        wanted
    }
}

/// What a path of the directory of git means: `is_own` for the one of this working tree, `is_common` for the
/// one with the references and the configuration (both for a repository that is not a `git worktree`).
fn wanted_by_path(path: &str, is_own: bool, is_common: bool) -> Wanted {
    let first = path.split('/').next().unwrap_or_default();
    let mut wanted = Wanted::default();
    if is_common {
        match first {
            "config" => wanted = wanted.with(Wanted::DISCOVER),
            "refs" | "packed-refs" => wanted = wanted.with(Wanted::SNAPSHOT),
            "info" if path == "info/exclude" => wanted = wanted.with(Wanted::STATUSES),
            _ => {}
        }
    }
    if is_own {
        match first {
            "index" | "sparse-checkout" => wanted = wanted.with(Wanted::STATUSES),
            "HEAD" | "FETCH_HEAD" | "MERGE_HEAD" | "REBASE_HEAD" | "CHERRY_PICK_HEAD"
            | "REVERT_HEAD" | "BISECT_LOG" | "rebase-merge" | "rebase-apply" | "sequencer" => {
                wanted = wanted.with(Wanted::SNAPSHOT).with(Wanted::STATUSES);
            }
            "config.worktree" | "commondir" | "gitdir" => wanted = wanted.with(Wanted::DISCOVER),
            _ => {}
        }
    }
    wanted
}

/// The answer of a service whose side of the core comes with another step (`host.not-connected`) is not an
/// error of the plugin; nor is any other: what the core has is replaced with the next call.
fn quietly(result: Result<(), ApiError>) {
    let _ = result;
}

fn error(code: &str, place: &str, message: impl Into<String>) -> ApiError {
    ApiError {
        code: code.into(),
        place: place.into(),
        message: message.into(),
        expected: "a repository that git can read".into(),
        fix: "check the repository with `git status` in a terminal".into(),
        source: None,
    }
}

impl BackgroundHandler for Git {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                REFRESH => self.refresh().await,
                operations::TASK => {
                    self.run_operations().await;
                    Ok(())
                }
                commit::by_an_agent::TASK => {
                    self.message_by_an_agent().await;
                    Ok(())
                }
                review::current::TASK => self.find_the_review().await,
                review::mode::TASK => self.work_for_the_mode().await,
                worktrees::SETUP_TASK => {
                    self.set_up_the_trees().await;
                    Ok(())
                }
                sonar::commands::TASK => self.work_for_sonar().await,
                incoming::TASK => {
                    self.fetch_by_itself().await;
                    Ok(())
                }
                _ => Ok(()),
            }
        })
    }
}

impl SearchHandler for Git {
    fn search(&self, _source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(log::search::search(self, query))
    }
}

impl ProjectHandler for Git {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // The files of the open differences (step 5).
            match &event {
                ProjectEvent::FilesChanged(changes) => {
                    let paths = || changes.iter().map(|change| change.path.as_str());
                    paths().for_each(|path| self.changes.file(path));
                    self.files_of_the_mode(paths());
                    self.files_of_sonar(paths());
                    if paths().any(sonar::names_a_project) {
                        self.look_for_the_names_of_sonar();
                    }
                }
                ProjectEvent::Rescan(_) => {
                    self.changes.everything();
                    self.place_the_notes_again();
                    self.place_the_issues_again();
                }
                ProjectEvent::TrustChanged(_) | ProjectEvent::ProgramEnded(_) => {}
            }
            let names_the_submodules = matches!(&event, ProjectEvent::FilesChanged(changes)
                if changes.iter().any(|change| change.path.ends_with(".gitmodules")));
            let wanted = match event {
                // Opened again: with or without the programs of its configuration (SEC-2).
                ProjectEvent::TrustChanged(_) => Wanted::DISCOVER,
                ProjectEvent::ProgramEnded(_) => return Ok(()),
                // Everything again, the trust too.
                ProjectEvent::Rescan(places) if places.is_empty() => Wanted::DISCOVER,
                ProjectEvent::Rescan(_) | ProjectEvent::FilesChanged(_) => {
                    if self.state().repository.is_none() {
                        return Ok(()); // nothing to read; `git init` is told by the core through `vcs`
                    }
                    match names_the_submodules {
                        true => Wanted::DISCOVER,
                        false => Wanted::STATUSES,
                    }
                }
            };
            self.want(wanted)
        })
    }
}

impl SettingsHandler for Git {
    fn changed(&self, key: String, _value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if diff::options::is_one(&key) {
                // The open differences are compared and drawn anew.
                self.changes.everything();
            }
            if blame::options::is_one(&key) {
                self.annotations_changed();
            }
            if key == PATH_SETTING {
                self.queue.forget_program();
                if self.state().repository.is_some() {
                    // Looked for again, and told about, with the next discovery.
                    return self.want(Wanted::DISCOVER);
                }
            }
            if key == roots::INSIDE {
                return self.want(Wanted::DISCOVER);
            }
            if key == log::issues::SETTING {
                self.issues_changed();
            }
            Ok(())
        })
    }
}

impl VcsHandler for Git {
    fn base(
        &self,
        _provider: String,
        path: String,
    ) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        Box::pin(async move {
            let known = {
                let state = self.state();
                let root = state.root.clone();
                root.and_then(|root| {
                    let opened = roots::of_path(&state.roots, &root, &path).cloned();
                    opened.map(|opened| (opened, root))
                })
            };
            let Some((opened, root)) = known else {
                return Ok(None); // the core asks again when the bases change
            };
            let Some(in_repository) = opened.location.in_repository(&path, &root) else {
                return Ok(None);
            };
            let of_the_review = self.reviews.base_of(&in_repository);
            let read = self
                .read
                .run(move |_| base::base(&opened, &in_repository, of_the_review.as_ref()))
                .await;
            let place = format!("plugin git, base of {path}");
            match read {
                Ok(Ok(base)) => Ok(base),
                Ok(Err(failed)) => Err(error("git.unreadable", &place, failed.0)),
                Err(worker::Gone) => {
                    Err(error("git.unreadable", &place, "reading the file panicked"))
                }
            }
        })
    }

    fn annotations(
        &self,
        _provider: String,
        path: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        // Who last changed each line, by `git blame` (step 8).
        Box::pin(async move { self.blame(&path).await })
    }

    fn event(&self, _provider: String, event: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let wanted = match event {
                VcsEvent::Changed(changes) => self.wanted_by(&changes),
                VcsEvent::Rescan(_) => Wanted::DISCOVER,
            };
            match wanted.is_nothing() {
                true => Ok(()),
                false => self.want(wanted),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-1: what the plugin reads again for a change in the directory of git.
    #[test]
    fn git1_a_change_of_git_is_read_again_where_it_matters() {
        let both = |path| wanted_by_path(path, true, true);
        assert_eq!(both("index"), Wanted::STATUSES);
        assert_eq!(both("HEAD"), Wanted::SNAPSHOT.with(Wanted::STATUSES));
        assert_eq!(both("MERGE_HEAD"), Wanted::SNAPSHOT.with(Wanted::STATUSES));
        assert_eq!(
            both("rebase-merge/msgnum"),
            Wanted::SNAPSHOT.with(Wanted::STATUSES)
        );
        assert_eq!(both("refs/heads/main"), Wanted::SNAPSHOT);
        assert_eq!(both("refs/remotes/origin/main"), Wanted::SNAPSHOT);
        assert_eq!(both("packed-refs"), Wanted::SNAPSHOT);
        assert_eq!(both("config"), Wanted::DISCOVER);
        assert_eq!(both("info/exclude"), Wanted::STATUSES);
        for nothing in [
            "COMMIT_EDITMSG",
            "ORIG_HEAD",
            "description",
            "hooks/pre-commit",
            "logs/refs/stash",
        ] {
            assert!(both(nothing).is_nothing(), "{nothing}");
        }
        // A `git worktree`: the HEAD and the index of the main working tree are not of this one.
        let common = |path| wanted_by_path(path, false, true);
        assert!(common("HEAD").is_nothing());
        assert!(common("index").is_nothing());
        assert_eq!(common("refs/heads/main"), Wanted::SNAPSHOT);
        let own = |path| wanted_by_path(path, true, false);
        assert_eq!(own("HEAD"), Wanted::SNAPSHOT.with(Wanted::STATUSES));
        assert!(own("refs/heads/main").is_nothing());
    }

    /// UI-2, UI-5: the buttons of the windows Commit and Git have their icons, not the first letters of their
    /// titles (step 11 of stage 3, docs/decisions/0061).
    #[test]
    fn ui5_the_windows_commit_and_git_have_their_icons() {
        use webcyclone_plugin_api::icons::{ActionIcon, Icon};
        let icon_of = |id: &str| {
            let windows =
                contributions()
                    .into_iter()
                    .filter_map(|contribution| match contribution {
                        Contribution::ToolWindow(window) if window.id == id => Some(window.icon),
                        _ => None,
                    });
            windows.collect::<Vec<_>>()
        };
        let commit = Some(Icon::Action(ActionIcon::Commit));
        assert_eq!(icon_of(commit::commands::WINDOW), [commit]);
        let history = Some(Icon::Action(ActionIcon::History));
        assert_eq!(icon_of(log::commands::WINDOW), [history]);
    }

    /// UI-1: every key binding of the plugin runs a command of the plugin that takes no parameter it must have
    /// (step 11 of stage 3, docs/decisions/0061).
    #[test]
    fn ui1_every_binding_of_the_plugin_runs_an_action_of_it() {
        let contributions = contributions();
        let actions: Vec<&str> = contributions
            .iter()
            .filter_map(|contribution| match contribution {
                Contribution::Command(command)
                    if command
                        .parameters
                        .iter()
                        .all(|parameter| !parameter.required) =>
                {
                    Some(command.id.as_str())
                }
                _ => None,
            })
            .collect();
        let mut bound = 0;
        for contribution in &contributions {
            if let Contribution::KeyBinding(binding) = contribution {
                assert!(
                    actions.contains(&binding.command.as_str()),
                    "{}",
                    binding.command
                );
                assert!(!binding.platforms.is_empty(), "{}", binding.command);
                bound += 1;
            }
        }
        // Two of the tree of the branches on each platform (UI-24), Copy from Git Console on two kinds of systems
        // (UI-25); Jump to Source of a difference (two on macOS, one on Windows and Linux), the previous and the next
        // file of a difference and Revert Difference (UI-28); thirteen of the window Commit and its shelf (UI-27): five
        // actions a key each on each kind of system, Jump to Source of a change two on macOS and one on Windows and
        // Linux; Find, Show Diff and Copy Revision Number of the log on two kinds of systems, Jump to Source of a file of
        // a commit two on macOS and one on Windows and Linux (UI-26); Rollback of a file in the window Project (G4); Add to
        // Git of a file and of a selected change (G6); Commit… and the history of the messages (G7), and Commit has two
        // keys; Reformat Commit Message (G39); Refresh (G38); the checks before a commit (G40);
        // Rename of the shelf (G41); Set Active, Edit and Move of the changelists (G37); Push, the
        // name of the branch, Show Diff and Cancel of the window Push Commits on two kinds of systems (G24);
        // Compare Files and the paste into a blank difference on two kinds of systems (U19). Of the log
        // on two kinds of systems too: the field of the filters (G44), Compare Versions (G10), Edit Commit Message with two
        // keys (G11), Start Rebasing and the two places of a commit in its plan (G12), Show All Affected Files (G15). The
        // list of the branches on macOS too (G1). The search, Refresh and the mark of a viewed file of the merge requests
        // on two kinds of systems (G27, G28). Open Task and Switch Task (R33). The list of a difference
        // (G48), two keys for each way through the merge of a file, its Undo and Redo on two kinds of systems (G21). Rename
        // with two keys and Copy Name of a branch on two kinds of systems (G32).
        assert_eq!(bound, 151);
    }

    /// QA-4: every text the plugin shows is in its resources, in English.
    #[test]
    fn qa4_the_texts_of_the_failures_are_in_the_resources() {
        let resources = include_str!("../locales/en.toml");
        for key in failure::ALL_KEYS {
            let name = key.strip_prefix("failures.").unwrap();
            let line = format!("\n{name} = \"");
            assert!(resources.contains(&line), "{key} in locales/en.toml");
        }
    }
}
