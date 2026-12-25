//! The runs of the system `git` through the service `processes` (GIT-2, GIT-4…GIT-7): everything that writes
//! the repository or talks to another one, and the reads that `gix` does not do, such as blame (docs/decisions/
//! 0049, 0050). Steps 6–8 build Commit, the branches, push and pull, the log and the stash on this queue.
//!
//! - One run that writes at a time for a repository (its common directory), in the order they came; reads
//!   run beside them and take no lock of the repository (`GIT_OPTIONAL_LOCKS=0`).
//! - Every run gets the environment of table 1.5 of `docs/plans/stage-3/report-step-1-git.md`: no question
//!   for a name, a password or a passphrase ever (docs/decisions/0049, variant (a)), no editor, no pager, the
//!   messages in English; the `GIT_DIR`, `GIT_WORK_TREE` and `GIT_INDEX_FILE` of a hook the application may have
//!   been started from are removed. Its input is closed.
//! - Dropping the run cancels it: the core ends the process with its group, `ssh` and the hooks too.
//! - The progress comes from the error output ([`crate::progress`]); a failure comes as its [`Reason`] with the
//!   words of `git` ([`crate::failure`]).
//! - SEC-2: writes and the network only in a trusted project; a read in a project that is not trusted runs no
//!   program of the configuration of the repository.
//! - Every run that starts is written into the console of the window Git ([`crate::console`], UI-25): its line, its
//!   error output, the output of a write, how it ended when it failed. A run that is refused before it starts (a
//!   project that is not trusted, no `git`, an old one) is not: nothing ran. Nor is the look for the program
//!   (`git --version` of each candidate): it is not a command of the repository.
//!
//! The list of what a read in an untrusted repository must not run, and the empty filters, are adapted from
//! OpenIDEA (https://github.com/l0ng-ai/openidea, commit 5006e1934da26a991b6369120aef39681755a997),
//! `crates/ide-vcs/src/cli.rs` (`RESTRICTED_CONFIG`, `VERIFIER_KEYS`, `restrict`, `filter_overrides_from`,
//! `suppress_credential_prompts`, `command`), Copyright 2026 OpenIDEA contributors, licensed under the Apache
//! License, Version 2.0. Changed: the hooks are sent to `/dev/null` instead of an empty `core.hooksPath`; the
//! smudge filters are emptied too; the drivers of differences and `diff.external` get programs of the system
//! that change nothing, for an empty one is a program `git` 2.50.1 cannot find, and the read fails; the names
//! of the drivers come from `gix`; `SSH_ASKPASS_REQUIRE=force` instead of `never`, which leaves `ssh` the
//! terminal (probe, 1.5); the process is started by the core; what is read depends on `repository::reading`.

use std::{
    collections::{BTreeMap, VecDeque},
    future::{Future, poll_fn},
    path::{Path, PathBuf},
    pin::{Pin, pin},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

use webcyclone_plugin_api::{
    processes::{EnvironmentVariable, ProcessCommand, ProcessOutput, Processes},
    texts::Message,
};

use crate::{
    console::{Console, Ending},
    failure::{Failure, Reason},
    program::{self, Program},
    progress::{Progress, Records},
    repository::{self, Reading},
};

/// The contribution of the processes of `git`.
pub const PROCESS: &str = "git.git";

/// The setting with the path of `git`; empty means the known places and `PATH` (`program`).
pub const PATH_SETTING: &str = "git.path";

/// More output of one stream than this ends the run: a read for the plugin never writes so much.
const MAX_OUTPUT: usize = 256 * 1024 * 1024;

/// Why a read of a project that is not trusted is refused when a program cannot be replaced.
const UNNAMED_PROGRAMS: &str = "the configuration of the repository names a filter or a driver of differences \
     whose name is not Unicode; its program could run, so the repository is read by git only once the project \
     is trusted";

/// A path below which nothing can exist: a program or hooks named so never run.
const NO_PROGRAM: &str = "/dev/null/no-program";

/// The text of a file as it is: the driver of differences of a read of a project that is not trusted.
const TEXT: &str = "/bin/cat";

/// A difference without lines: the external one of a read of a project that is not trusted.
const NOTHING: &str = "/usr/bin/true";

/// What a run does to the repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Reads: beside anything else, without a lock of the repository.
    Read,
    /// Writes the repository: one at a time for a repository; a trusted project only.
    Write,
    /// Talks to another repository and writes this one (push, pull, fetch): as a write.
    Network,
}

/// One run of `git`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitRun {
    pub access: Access,
    /// After `git` and the options of every run: `["commit", "-F", "-", "--only", "--", "a.txt"]`.
    pub arguments: Vec<String>,
    /// The standard input, which is closed after it: the message of `commit -F -`, a patch.
    pub input: Vec<u8>,
    /// Variables besides the ones of every run, last: the temporary `GIT_INDEX_FILE` of a commit of a fragment.
    pub environment: Vec<(String, String)>,
    /// It is not in the console: a question that a view asks by itself as the person moves in it (G13, G45), which would
    /// push out of it what the person did.
    pub is_silent: bool,
}

impl GitRun {
    pub fn new(access: Access, arguments: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            access,
            arguments: arguments.into_iter().map(Into::into).collect(),
            input: Vec::new(),
            environment: Vec::new(),
            is_silent: false,
        }
    }

    pub fn silently(self) -> Self {
        Self {
            is_silent: true,
            ..self
        }
    }

    pub fn with_input(self, input: impl Into<Vec<u8>>) -> Self {
        Self {
            input: input.into(),
            ..self
        }
    }
}

/// Where a run goes: the repository as [`crate::repository::Opened`] knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Where `git` runs: the root of the working tree.
    pub directory: PathBuf,
    /// The common directory of git: one write at a time for it.
    pub repository: PathBuf,
    /// The filters that the configuration names: emptied for a read of a project that is not trusted.
    pub filters: Vec<String>,
    /// The drivers of differences that the configuration names: replaced for a read of a project that is not
    /// trusted.
    pub differs: Vec<String>,
    /// A filter or a driver of differences of the configuration has a name that is not Unicode: an argument
    /// cannot replace its program, so a project that is not trusted is not read by the system `git` at all.
    pub unnamed_programs: bool,
}

/// What a run that succeeded wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// The queue of the runs. One for the plugin.
pub struct Queue {
    processes: Arc<dyn Processes>,
    /// Whether the project is trusted now (SEC-2).
    is_trusted: Box<dyn Fn() -> bool + Send + Sync>,
    /// The setting `git.path` now.
    path: Box<dyn Fn() -> String + Send + Sync>,
    /// The `git` that was found, at the first run that found one.
    program: Mutex<Option<Program>>,
    writes: Arc<Writes>,
    /// Variables every run gets before its own: for the tests, which give `git` a configuration of its own.
    environment: Mutex<Vec<(String, String)>>,
    /// What the operation that runs does, as the application says it while it waits for a write before it
    /// leaves the project (`processes.finish-before-leaving`, review A, finding 4).
    doing: Mutex<Option<Message>>,
    /// The processes of runs that were dropped and killed, until their end is read: a stopped `git` cleans up
    /// after `SIGTERM` (its `index.lock`) for a while yet (review C of stage 3; docs/decisions/0064).
    dying: Arc<Mutex<Vec<u32>>>,
    /// What the runs write for the person: the console of the window Git (UI-25).
    console: Arc<Console>,
}

impl Queue {
    pub(crate) fn new(
        processes: Arc<dyn Processes>,
        is_trusted: Box<dyn Fn() -> bool + Send + Sync>,
        path: Box<dyn Fn() -> String + Send + Sync>,
    ) -> Self {
        Self {
            processes,
            is_trusted,
            path,
            program: Mutex::default(),
            writes: Arc::default(),
            environment: Mutex::default(),
            doing: Mutex::default(),
            dying: Arc::default(),
            console: Console::new(),
        }
    }

    /// The console of the window Git: every run of the queue writes into it (UI-25, docs/decisions/0150).
    pub fn console(&self) -> &Arc<Console> {
        &self.console
    }

    /// Waits until the processes of the runs that were dropped have ended, reading their ends (the core forgets a
    /// process then): an operation that was stopped or cancelled is over when its `git` is, not when the signal
    /// went — the next one does not meet its `index.lock`. The signals go at once; `SIGKILL` follows a process that
    /// changes the files 5 s after `SIGTERM` at the latest (`processes`).
    pub(crate) async fn wait_for_the_dying(&self) {
        let dying = std::mem::take(&mut *lock(&self.dying));
        for number in dying {
            while let Ok(output) = self.processes.read(number).await {
                if let ProcessOutput::Exited(_) = output {
                    break;
                }
            }
        }
    }

    /// What the runs that write do now, such as "Checking out topic…"; `None` after the operation.
    pub(crate) fn set_doing(&self, doing: Option<Message>) {
        *lock(&self.doing) = doing;
    }

    /// Variables every run of the queue gets before its own, such as `HOME` and `GIT_CONFIG_GLOBAL` of a test.
    pub fn set_environment(&self, environment: Vec<(String, String)>) {
        *lock(&self.environment) = environment;
    }

    /// The `git` the runs use, found with its first run; `NoGit` when there is none. One that is found is kept
    /// until the setting changes; none is looked for again with the next run: a start that the system refused
    /// once (a security agent, `docs/decisions/0046`) is not "no git" for good.
    pub async fn program(&self) -> Result<Program, Failure> {
        if let Some(found) = lock(&self.program).clone() {
            return Ok(found);
        }
        for candidate in program::candidates(&(self.path)()) {
            if let Some(version) = self.version_of(&candidate).await {
                let found = Program {
                    path: candidate,
                    version,
                };
                *lock(&self.program) = Some(found.clone());
                return Ok(found);
            }
        }
        Err(Failure::new(Reason::NoGit, ""))
    }

    /// The setting changed: the next run looks for `git` again.
    pub(crate) fn forget_program(&self) {
        *lock(&self.program) = None;
    }

    /// `<program> --version`; `None` when it does not start or is not `git`.
    async fn version_of(&self, program: &str) -> Option<program::Version> {
        let output = self.output_of(program, &["--version"]).await?;
        program::Version::parse(&String::from_utf8_lossy(&output))
    }

    /// What a program that is not run in a repository writes, such as `gpg --list-secret-keys`; `None` when it does not
    /// start or fails.
    pub(crate) async fn output_of(&self, program: &str, arguments: &[&str]) -> Option<Vec<u8>> {
        let mut command = ProcessCommand::new(program, arguments.iter().copied());
        let extra = lock(&self.environment).clone();
        command.environment = environment(Access::Read, true, &extra);
        let number = self.processes.start(PROCESS.into(), command).await.ok()?;
        let mut guard = KillOnDrop::new(self.processes.clone(), number, self.dying.clone());
        let _ = self.processes.close_input(number);
        let mut stdout = Vec::new();
        loop {
            match self.processes.read(number).await.ok()? {
                ProcessOutput::Standard(bytes) if stdout.len() < SHORT => stdout.extend(bytes),
                ProcessOutput::Standard(_) | ProcessOutput::Error(_) => {}
                ProcessOutput::Exited(code) => {
                    guard.ended = true;
                    return (code == Some(0)).then_some(stdout);
                }
            }
        }
    }

    /// Runs `git` and waits for its end.
    pub async fn run(&self, target: &Target, run: GitRun) -> Result<Output, Failure> {
        self.run_with_progress(target, run, &mut |_| {}).await
    }

    /// The same, telling `progress` what `git --progress` writes as it comes.
    pub async fn run_with_progress(
        &self,
        target: &Target,
        run: GitRun,
        progress: &mut (dyn FnMut(Progress) + Send),
    ) -> Result<Output, Failure> {
        self.run_as(target, run, progress, true).await
    }

    /// Takes the turn of the writes of the repository and holds it until the turn is dropped: several runs
    /// that no other write of the plugin may come between, such as a commit through a temporary index
    /// (step 6, `crate::commit`).
    pub async fn write_turn(&self, target: &Target) -> WriteTurn {
        WriteTurn {
            _held: Writes::turn(&self.writes, &target.repository).await,
        }
    }

    /// A run of `git` in a turn that is held: a write does not wait for another turn.
    pub async fn run_in_turn(
        &self,
        _turn: &WriteTurn,
        target: &Target,
        run: GitRun,
    ) -> Result<Output, Failure> {
        self.run_as(target, run, &mut |_| {}, false).await
    }

    /// Runs `git` in a turn of the writes for as long as no other write waits for one: then it is ended, and `None`.
    /// For what nobody asked for (the fetch by itself, G23): a commit does not wait for a server that does not answer.
    pub async fn run_giving_way(
        &self,
        target: &Target,
        run: GitRun,
    ) -> Option<Result<Output, Failure>> {
        let turn = self.write_turn(target).await;
        let done = {
            let mut running = pin!(self.run_in_turn(&turn, target, run));
            poll_fn(|cx| match turn._held.is_wanted(cx) {
                true => Poll::Ready(None),
                false => running.as_mut().poll(cx).map(Some),
            })
            .await
        };
        if done.is_none() {
            // Its `git` removes its locks before the next one starts.
            self.wait_for_the_dying().await;
        }
        done
    }

    async fn run_as(
        &self,
        target: &Target,
        run: GitRun,
        progress: &mut (dyn FnMut(Progress) + Send),
        takes_a_turn: bool,
    ) -> Result<Output, Failure> {
        let trusted = (self.is_trusted)();
        let reading = repository::reading(trusted);
        let refused = match run.access {
            Access::Read => reading == Reading::Nothing,
            Access::Write | Access::Network => !trusted,
        };
        if refused {
            return Err(Failure::new(Reason::Untrusted, ""));
        }
        // SEC-2: a program whose name no `-c` can give would run (review A, finding 2).
        if run.access == Access::Read && reading != Reading::Everything && target.unnamed_programs {
            return Err(Failure::new(Reason::Untrusted, UNNAMED_PROGRAMS));
        }
        let program = self.program().await?;
        if run.access != Access::Read && !program.version.is_enough() {
            let version = program.version.to_string();
            return Err(Failure::new(Reason::TooOld { version }, ""));
        }
        let _turn = match run.access {
            Access::Write | Access::Network if takes_a_turn => {
                Some(Writes::turn(&self.writes, &target.repository).await)
            }
            Access::Read | Access::Write | Access::Network => None,
        };
        let arguments = arguments(run.access, reading, target, &run.arguments);
        let mut extra = lock(&self.environment).clone();
        extra.extend(run.environment);
        let command = ProcessCommand {
            directory: Some(target.directory.to_string_lossy().into_owned()),
            environment: environment(run.access, trusted, &extra),
            ..ProcessCommand::new(program.path, arguments.clone())
        };
        // The console has the line of the run, never its environment or its input (UI-25).
        let console = match run.is_silent {
            true => Console::new(),
            false => self.console.clone(),
        };
        let log = console.begin(&target.directory, &arguments, run.access != Access::Read);
        let number = match self.processes.start(PROCESS.into(), command).await {
            Ok(number) => number,
            Err(error) => {
                log.end(Some(Ending::CannotStart(error.message.clone())));
                return Err(Failure::new(Reason::CannotStart, error.message));
            }
        };
        let mut guard = KillOnDrop::new(self.processes.clone(), number, self.dying.clone());
        // A write changes the files: the application lets it end before it leaves the project, rather than
        // cut it in the middle (review A, finding 4).
        if run.access == Access::Write {
            let doing = lock(&self.doing).clone();
            let doing = doing.unwrap_or_else(|| Message::new("progress.writing"));
            let _ = self.processes.finish_before_leaving(number, doing);
        }
        if !run.input.is_empty()
            && let Err(error) = self.processes.write(number, run.input)
        {
            log.end(Some(Ending::Failed(error.message.clone())));
            return Err(Failure::new(Reason::Other, error.message));
        }
        // A process that has ended already has nothing to close.
        let _ = self.processes.close_input(number);
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut records = Records::default();
        let code = loop {
            let output = match self.processes.read(number).await {
                Ok(output) => output,
                Err(error) => {
                    log.end(Some(Ending::Failed(error.message.clone())));
                    return Err(Failure::new(Reason::Other, error.message));
                }
            };
            match output {
                ProcessOutput::Standard(bytes) => {
                    log.stdout(&bytes);
                    stdout.extend(bytes);
                }
                ProcessOutput::Error(bytes) => {
                    log.stderr(&bytes);
                    for record in records.take(&bytes) {
                        if let Some(record) = Progress::parse(&record) {
                            progress(record);
                        }
                    }
                    stderr.extend(bytes);
                }
                ProcessOutput::Exited(code) => {
                    guard.ended = true;
                    break code;
                }
            }
            if stdout.len() > MAX_OUTPUT || stderr.len() > MAX_OUTPUT {
                log.end(Some(Ending::Failed(TOO_MUCH.into())));
                return Err(Failure::new(Reason::TooMuchOutput, ""));
            }
        };
        for record in records.finish() {
            if let Some(record) = Progress::parse(&record) {
                progress(record);
            }
        }
        log.end(ending(code));
        match code {
            Some(0) => Ok(Output { stdout, stderr }),
            code => Err(Failure::of_run(&arguments, code, &stdout, &stderr)),
        }
    }
}

/// The most that [`Queue::output_of`] keeps of what a program writes.
const SHORT: usize = 1 << 20;

/// Why the console says a run was ended by the plugin.
const TOO_MUCH: &str = "it wrote more than the plugin reads, 256 MiB";

/// How the console says a run ended: nothing for the code 0.
fn ending(code: Option<i32>) -> Option<Ending> {
    match code {
        Some(0) => None,
        Some(code) => Some(Ending::Exit(code)),
        None => Some(Ending::Signal),
    }
}

/// The options before the arguments of the run.
fn arguments(access: Access, reading: Reading, target: &Target, run: &[String]) -> Vec<String> {
    let mut arguments: Vec<String> = Vec::new();
    let mut set = |setting: String| {
        arguments.push("-c".into());
        arguments.push(setting);
    };
    set("color.ui=false".into());
    set("core.quotepath=false".into());
    if access == Access::Read && reading != Reading::Everything {
        for setting in RESTRICTED {
            set((*setting).into());
        }
        for key in VERIFIERS {
            set(format!("{key}={NO_PROGRAM}"));
        }
        // An empty filter is none (probe, 2.4); an empty program of differences is a program `git` cannot find, so
        // these are programs of the system that change nothing: `cat` as the text of a file, `true` as a difference
        // without lines. By their paths: a name could be found in a directory of the project in `PATH`.
        for name in &target.filters {
            for program in ["clean", "smudge", "process"] {
                set(format!("filter.{name}.{program}="));
            }
            set(format!("filter.{name}.required=false"));
        }
        for name in &target.differs {
            set(format!("diff.{name}.textconv={TEXT}"));
            set(format!("diff.{name}.command={NOTHING}"));
        }
    }
    arguments.extend(run.iter().cloned());
    arguments
}

/// What a read of a repository that is not trusted must not run: the program of `core.fsmonitor`, the hooks
/// (also `post-index-change`, which a refresh of the index runs), the external diff, the attributes of the user
/// that could name a filter, the submodules, the signatures.
const RESTRICTED: &[&str] = &[
    "core.fsmonitor=false",
    "core.hooksPath=/dev/null",
    "diff.autoRefreshIndex=false",
    "hook.post-index-change.enabled=false",
    // Empty is a program `git` does not find, and the read fails (git 2.50.1): the one of no lines instead.
    "diff.external=/usr/bin/true",
    "core.attributesFile=",
    "submodule.recurse=false",
    "log.showSignature=false",
];

/// The programs that check signatures; `gpg.openpgp.program` is another name of `gpg.program`.
const VERIFIERS: &[&str] = &[
    "gpg.program",
    "gpg.openpgp.program",
    "gpg.ssh.program",
    "gpg.x509.program",
];

/// Variables that the environment of the application may have from a hook or a shell, which would send
/// `git` to another repository, index or configuration.
const FOREIGN: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_EXTERNAL_DIFF",
    "GIT_QUARANTINE_PATH",
];

/// The environment of a run: the foreign variables removed, then the ones of table 1.5, then `extra`.
fn environment(
    access: Access,
    trusted: bool,
    extra: &[(String, String)],
) -> Vec<EnvironmentVariable> {
    let mut environment: Vec<EnvironmentVariable> = FOREIGN
        .iter()
        .map(|name| EnvironmentVariable::remove(*name))
        .collect();
    let fixed = [
        // No question for a name or a password, also under a terminal.
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_ASKPASS", "/usr/bin/false"),
        // `ssh` asks for no passphrase and no host key through the terminal: `force` takes the terminal away.
        ("SSH_ASKPASS", "/usr/bin/false"),
        ("SSH_ASKPASS_REQUIRE", "force"),
        ("GCM_INTERACTIVE", "never"),
        // `merge --continue`, `rebase --continue` and `pull` open no editor.
        ("GIT_EDITOR", "true"),
        ("GIT_SEQUENCE_EDITOR", "true"),
        ("GIT_MERGE_AUTOEDIT", "no"),
        ("GIT_PAGER", "cat"),
        // The words of the refusals are the English ones `failure` knows.
        ("LC_ALL", "C"),
    ];
    for (name, value) in fixed {
        environment.push(EnvironmentVariable::set(name, value));
    }
    if access == Access::Read {
        environment.push(EnvironmentVariable::set("GIT_OPTIONAL_LOCKS", "0"));
    }
    if !trusted {
        environment.push(EnvironmentVariable::set("GIT_NO_LAZY_FETCH", "1"));
    }
    for (name, value) in extra {
        environment.push(EnvironmentVariable::set(name, value));
    }
    environment
}

/// Kills the process of a run that is dropped before its end, and leaves its end to be read
/// ([`Queue::wait_for_the_dying`]).
struct KillOnDrop {
    processes: Arc<dyn Processes>,
    number: u32,
    ended: bool,
    dying: Arc<Mutex<Vec<u32>>>,
}

impl KillOnDrop {
    fn new(processes: Arc<dyn Processes>, number: u32, dying: Arc<Mutex<Vec<u32>>>) -> Self {
        Self {
            processes,
            number,
            ended: false,
            dying,
        }
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if !self.ended {
            // The core ends the whole group: `ssh`, the hooks, the helpers.
            let _ = self.processes.kill(self.number);
            lock(&self.dying).push(self.number);
        }
    }
}

/// The turns of the writes, by repository: one at a time, in the order they came.
#[derive(Default)]
struct Writes(Mutex<BTreeMap<PathBuf, Turns>>);

#[derive(Default)]
struct Turns {
    /// The write that runs.
    holder: Option<u64>,
    /// Whom to wake when another one comes: a holder that gives way ([`Queue::run_giving_way`]).
    gives_way: Option<Waker>,
    /// The ones that wait, in order.
    waiting: VecDeque<(u64, Option<Waker>)>,
    last: u64,
}

impl Writes {
    fn turn(writes: &Arc<Self>, repository: &Path) -> Turn {
        let mut all = lock(&writes.0);
        let turns = all.entry(repository.to_path_buf()).or_default();
        turns.last += 1;
        let number = turns.last;
        turns.waiting.push_back((number, None));
        if let Some(holder) = turns.gives_way.take() {
            holder.wake();
        }
        Turn {
            writes: writes.clone(),
            repository: repository.to_path_buf(),
            number,
            has_it: false,
        }
    }

    /// The next one that waits may go.
    fn wake_next(turns: &mut Turns) {
        if let Some((_, Some(waker))) = turns.waiting.front_mut() {
            waker.wake_by_ref();
        }
    }
}

/// Waits for the turn of a write; holds it until it is dropped.
struct Turn {
    writes: Arc<Writes>,
    repository: PathBuf,
    number: u64,
    has_it: bool,
}

impl Future for Turn {
    type Output = TurnHeld;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<TurnHeld> {
        let mut all = lock(&self.writes.0);
        let turns = all.entry(self.repository.clone()).or_default();
        let is_first = turns
            .waiting
            .front()
            .is_some_and(|(number, _)| *number == self.number);
        if turns.holder.is_none() && is_first {
            turns.waiting.pop_front();
            turns.holder = Some(self.number);
            drop(all);
            self.has_it = true;
            return Poll::Ready(TurnHeld {
                writes: self.writes.clone(),
                repository: self.repository.clone(),
            });
        }
        let number = self.number;
        if let Some((_, waker)) = turns.waiting.iter_mut().find(|(own, _)| *own == number) {
            *waker = Some(cx.waker().clone());
        }
        Poll::Pending
    }
}

impl Drop for Turn {
    /// A write that is dropped while it waits gives its place up.
    fn drop(&mut self) {
        if self.has_it {
            return;
        }
        let mut all = lock(&self.writes.0);
        if let Some(turns) = all.get_mut(&self.repository) {
            turns.waiting.retain(|(number, _)| *number != self.number);
            if turns.holder.is_none() {
                Writes::wake_next(turns);
            }
        }
    }
}

/// The turn of the writes of a repository that a caller holds over several runs ([`Queue::write_turn`]).
pub struct WriteTurn {
    _held: TurnHeld,
}

/// The turn of the write that runs; dropping it lets the next one go.
struct TurnHeld {
    writes: Arc<Writes>,
    repository: PathBuf,
}

impl TurnHeld {
    /// Whether another one waits; when none does, the task of `cx` is woken by the next one that comes.
    fn is_wanted(&self, cx: &Context<'_>) -> bool {
        let mut all = lock(&self.writes.0);
        let Some(turns) = all.get_mut(&self.repository) else {
            return false;
        };
        turns.gives_way = Some(cx.waker().clone());
        !turns.waiting.is_empty()
    }
}

impl Drop for TurnHeld {
    fn drop(&mut self) {
        let mut all = lock(&self.writes.0);
        if let Some(turns) = all.get_mut(&self.repository) {
            turns.holder = None;
            turns.gives_way = None;
            Writes::wake_next(turns);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::task::Wake;

    use super::*;

    fn names(environment: &[EnvironmentVariable]) -> Vec<String> {
        environment
            .iter()
            .map(|variable| match &variable.value {
                Some(value) => format!("{}={value}", variable.name),
                None => format!("-{}", variable.name),
            })
            .collect()
    }

    /// GIT-5, SEC-2: no question ever, the variables of a hook removed, no lock for a read.
    #[test]
    fn git5_every_run_has_the_environment_of_the_probe() {
        let read = names(&environment(Access::Read, true, &[]));
        for expected in [
            "-GIT_DIR",
            "-GIT_WORK_TREE",
            "-GIT_INDEX_FILE",
            "GIT_TERMINAL_PROMPT=0",
            "SSH_ASKPASS_REQUIRE=force",
            "GIT_EDITOR=true",
            "LC_ALL=C",
            "GIT_OPTIONAL_LOCKS=0",
        ] {
            assert!(
                read.iter().any(|name| name == expected),
                "{expected} in {read:?}"
            );
        }
        let extra = [("GIT_INDEX_FILE".to_owned(), "/tmp/index".to_owned())];
        let write = names(&environment(Access::Write, true, &extra));
        assert!(
            !write.iter().any(|name| name == "GIT_OPTIONAL_LOCKS=0"),
            "a write locks"
        );
        let removed = write.iter().position(|name| name == "-GIT_INDEX_FILE");
        let set = write
            .iter()
            .position(|name| name == "GIT_INDEX_FILE=/tmp/index");
        assert!(
            removed < set,
            "the own index comes after the foreign one is removed"
        );
    }

    /// SEC-2: a read of a project that is not trusted runs no program of the configuration; a trusted one has
    /// only the options of every run.
    #[test]
    fn sec2_a_read_of_an_untrusted_project_runs_no_program_of_it() {
        let target = Target {
            directory: "/w".into(),
            repository: "/w/.git".into(),
            filters: vec!["lfs".to_owned()],
            differs: vec!["word".to_owned()],
            unnamed_programs: false,
        };
        let run = ["status".to_owned()];
        let trusted = arguments(Access::Read, Reading::Everything, &target, &run);
        assert_eq!(
            trusted,
            [
                "-c",
                "color.ui=false",
                "-c",
                "core.quotepath=false",
                "status"
            ]
        );
        let untrusted = arguments(Access::Read, Reading::WithoutPrograms, &target, &run);
        for setting in [
            "core.fsmonitor=false",
            "core.hooksPath=/dev/null",
            "diff.external=/usr/bin/true",
            "diff.word.textconv=/bin/cat",
            "diff.word.command=/usr/bin/true",
            "gpg.program=/dev/null/no-program",
            "filter.lfs.clean=",
            "filter.lfs.smudge=",
            "filter.lfs.process=",
            "filter.lfs.required=false",
        ] {
            let at = untrusted.iter().position(|argument| argument == setting);
            let at = at.unwrap_or_else(|| panic!("{setting} in {untrusted:?}"));
            assert_eq!(untrusted[at - 1], "-c");
        }
        assert_eq!(untrusted.last().map(String::as_str), Some("status"));
        let environment = names(&environment(Access::Read, false, &[]));
        assert!(environment.iter().any(|name| name == "GIT_NO_LAZY_FETCH=1"));
    }

    struct Woken(Mutex<usize>);

    impl Wake for Woken {
        fn wake(self: Arc<Self>) {
            *self.0.lock().unwrap() += 1;
        }
    }

    fn poll<F: Future + Unpin>(future: &mut F, waker: &Waker) -> Poll<F::Output> {
        Pin::new(future).poll(&mut Context::from_waker(waker))
    }

    /// GIT-2: one write at a time for a repository, in order; another repository does not wait; a write that is
    /// dropped while it waits gives its place up.
    #[test]
    fn git2_one_write_at_a_time_for_a_repository() {
        let writes = Arc::new(Writes::default());
        let woken = Arc::new(Woken(Mutex::new(0)));
        let waker = Waker::from(woken.clone());
        let here = PathBuf::from("/a/.git");
        let mut first = Writes::turn(&writes, &here);
        let mut second = Writes::turn(&writes, &here);
        let mut third = Writes::turn(&writes, &here);
        let mut elsewhere = Writes::turn(&writes, Path::new("/b/.git"));
        let Poll::Ready(held) = poll(&mut first, &waker) else {
            panic!("the first one goes");
        };
        assert!(poll(&mut third, &waker).is_pending());
        assert!(poll(&mut second, &waker).is_pending(), "in order");
        assert!(
            poll(&mut elsewhere, &waker).is_ready(),
            "another repository"
        );
        drop(second);
        assert!(
            poll(&mut third, &waker).is_pending(),
            "the first one still runs"
        );
        let before = *woken.0.lock().unwrap();
        drop(held);
        assert!(*woken.0.lock().unwrap() > before, "the next one is woken");
        assert!(poll(&mut third, &waker).is_ready());
    }
}
