//! Which `git` the repository of the configuration runs, and how: so that nothing of the machine of the person —
//! their configuration of git, their environment, their hooks, their signing key — decides what a commit is, asks
//! anything or runs a program (question 1 of the probe).
//!
//! - **Which.** The setting `git.path` (a path or a name); else `/opt/homebrew/bin/git`, `/usr/local/bin/git`; else,
//!   on macOS, the `git` of the active developer directory, found on the disk without running anything
//!   (`/var/db/xcode_select_link`, else the two usual places); else `git` in `PATH`. `/usr/bin/git` of macOS is
//!   never run: it is a stub of the developer tools that shows the window of their installation when they are
//!   not there, and costs 16 ms a start instead of 4 ms when they are (`docs/plans/stage-3/report-step-1-git.md`,
//!   1.3). The built-in plugin `git` runs that stub as the last candidate (`git` in `PATH`); this does not.
//! - **Environment.** Emptied, then only what is written here: no variable of the application or of the shell it
//!   was started from reaches `git` (`GIT_DIR`, `GIT_INDEX_FILE`, `GIT_CONFIG_PARAMETERS`, `GIT_EXEC_PATH`,
//!   `GIT_TRACE`, `GIT_AUTHOR_NAME`, `EDITOR`, `XDG_CONFIG_HOME`, `HOME`…).
//! - **Configuration.** No system file (`GIT_CONFIG_NOSYSTEM`), no global one (`GIT_CONFIG_GLOBAL=/dev/null`), no
//!   attributes of the system, of the user or of the working tree (`GIT_ATTR_NOSYSTEM`, `core.attributesFile`,
//!   `--attr-source` = the empty tree); the configuration of the repository may be edited by a person, so every
//!   key that runs a program, asks, signs, changes bytes or hides files is given on the command line, which wins
//!   over every file ([`OVERRIDES`]).
//! - **Time.** Every run has a limit ([`Git::timeout`]); a run past it is killed (REL-1, AR-4).

use std::{
    ffi::{OsStr, OsString},
    fmt,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::refusal::{Refusal, codes};

/// The oldest `git` that writes here: `merge-tree --write-tree --merge-base` (2.40) of the rollback, and the
/// minimum of the built-in plugin (2.41, `crates/builtin/git/src/program.rs`).
pub const MINIMUM: Version = Version(2, 41, 0);

/// The empty tree: attributes are read from it, so no `.gitattributes` of the working tree changes a byte.
pub const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// The author and the committer of every commit: nothing about the person.
pub const NAME: &str = "WebCyclone";
pub const EMAIL: &str = "webcyclone@webcyclone.invalid";

/// What is given on the command line of every run in a repository. The command line wins over the files of the
/// configuration, also over what an `include` of the configuration of the repository brings.
pub const OVERRIDES: &[&str] = &[
    // No program runs: hooks, the monitor of the file system, editors, pagers, signing.
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "core.editor=true",
    "sequence.editor=true",
    "core.pager=cat",
    "commit.gpgSign=false",
    "tag.gpgSign=false",
    "log.showSignature=false",
    // The bytes are the bytes: no conversion of the ends of lines, no attributes from anywhere.
    "core.autocrlf=false",
    "core.eol=lf",
    "core.safecrlf=false",
    "core.attributesFile=/dev/null",
    "core.excludesFile=/dev/null",
    // Every file is seen: no sparse checkout that would leave a file of a rollback unwritten.
    "core.sparseCheckout=false",
    "core.sparseCheckoutCone=false",
    "core.symlinks=true",
    "core.fileMode=true",
    // An extended attribute written by a program of data protection moves `ctime`: not a change (docs/decisions/0066).
    "core.trustctime=false",
    // The index is plain: no cache of untracked files, no split index, nothing that writes more.
    "core.untrackedCache=false",
    "core.splitIndex=false",
    "feature.manyFiles=false",
    "core.quotePath=false",
    "core.logAllRefUpdates=true",
    // Nothing in the background, no resolution remembered from before.
    "gc.auto=0",
    "gc.autoDetach=false",
    "maintenance.auto=false",
    "rerere.enabled=false",
    "rerere.autoUpdate=false",
    "merge.renormalize=false",
    // The messages are UTF-8 as written.
    "i18n.commitEncoding=UTF-8",
    "i18n.logOutputEncoding=UTF-8",
    "color.ui=false",
    "user.useConfigOnly=false",
    // A message is kept as written, `#123` too: no `strip` or `scissors` of the configuration of the repository.
    "commit.cleanup=whitespace",
    // No network, ever.
    "protocol.allow=never",
    "submodule.recurse=false",
];

/// Variables of every run; the rest of the environment is empty.
fn fixed_environment() -> Vec<(&'static str, &'static str)> {
    vec![
        ("PATH", "/usr/bin:/bin"),
        // A home without files: no `~/.gitconfig`, no `~/.config/git/ignore` or `attributes` by default paths.
        ("HOME", EMPTY_HOME),
        ("LC_ALL", "C"),
        ("LANG", "C"),
        // The offset of a commit says nothing about where the person is.
        ("TZ", "UTC"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_ATTR_NOSYSTEM", "1"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_ASKPASS", "/usr/bin/false"),
        ("SSH_ASKPASS", "/usr/bin/false"),
        ("GIT_EDITOR", "true"),
        ("GIT_SEQUENCE_EDITOR", "true"),
        ("GIT_MERGE_AUTOEDIT", "no"),
        ("GIT_PAGER", "cat"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        // Hints are for people at a terminal (git 2.46 and newer; older ones ignore it).
        ("GIT_ADVICE", "0"),
        ("GIT_AUTHOR_NAME", NAME),
        ("GIT_AUTHOR_EMAIL", EMAIL),
        ("GIT_COMMITTER_NAME", NAME),
        ("GIT_COMMITTER_EMAIL", EMAIL),
    ]
}

/// A directory that exists and is empty on macOS; elsewhere a path that does not exist does as well.
const EMPTY_HOME: &str = "/var/empty";

/// The version of `git`: `git version 2.50.1 (Apple Git-155)` is 2.50.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    pub fn parse(output: &str) -> Option<Self> {
        let number = output
            .lines()
            .next()?
            .strip_prefix("git version ")?
            .split_whitespace()
            .next()?;
        let mut parts = number.split(['.', '-']).map(str::parse::<u32>);
        let major = parts.next()?.ok()?;
        let minor = parts.next()?.ok()?;
        let patch = parts.next().and_then(Result::ok).unwrap_or(0);
        Some(Self(major, minor, patch))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// What the search for `git` looks at: the disk, as a seam for the tests.
pub trait Disk {
    fn is_file(&self, path: &Path) -> bool;
    fn read_link(&self, path: &Path) -> Option<PathBuf>;
}

/// The real disk.
pub struct RealDisk;

impl Disk for RealDisk {
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
    fn read_link(&self, path: &Path) -> Option<PathBuf> {
        std::fs::read_link(path).ok()
    }
}

/// The stub of the developer tools of Apple.
pub const APPLE_STUB: &str = "/usr/bin/git";
/// Where `xcode-select -s` writes the active developer directory.
pub const XCODE_SELECT_LINK: &str = "/var/db/xcode_select_link";

/// The programs to try, in this order, without running any (the stub of Apple is never among them on macOS).
pub fn candidates(
    setting: Option<&str>,
    path_variable: Option<&OsStr>,
    macos: bool,
    disk: &dyn Disk,
) -> Vec<PathBuf> {
    let in_path = |name: &str| -> Vec<PathBuf> {
        path_variable
            .map(|path| {
                std::env::split_paths(path)
                    .filter(|dir| dir.is_absolute())
                    .map(|dir| dir.join(name))
                    .filter(|file| disk.is_file(file))
                    .collect()
            })
            .unwrap_or_default()
    };
    let not_the_stub = |file: &PathBuf| !(macos && file == Path::new(APPLE_STUB));
    if let Some(setting) = setting.map(str::trim).filter(|setting| !setting.is_empty()) {
        let found = if setting.contains('/') {
            vec![PathBuf::from(setting)]
        } else {
            in_path(setting)
        };
        // A setting that names the stub gets the git the stub would run, never the stub.
        return found
            .into_iter()
            .flat_map(|file| {
                if not_the_stub(&file) {
                    vec![file]
                } else {
                    developer_git(disk).into_iter().collect()
                }
            })
            .take(1)
            .collect();
    }
    let mut found = Vec::new();
    if macos {
        for known in ["/opt/homebrew/bin/git", "/usr/local/bin/git"] {
            if disk.is_file(Path::new(known)) {
                found.push(PathBuf::from(known));
            }
        }
        found.extend(developer_git(disk));
    }
    found.extend(in_path("git").into_iter().filter(not_the_stub));
    found.dedup();
    found
}

/// The `git` of the active developer directory of macOS, if the developer tools are there; from the disk only.
pub fn developer_git(disk: &dyn Disk) -> Option<PathBuf> {
    let selected = disk.read_link(Path::new(XCODE_SELECT_LINK));
    let directories = selected.into_iter().chain(
        [
            "/Library/Developer/CommandLineTools",
            "/Applications/Xcode.app/Contents/Developer",
        ]
        .map(PathBuf::from),
    );
    directories
        .map(|dir| dir.join("usr/bin/git"))
        .find(|git| disk.is_file(git))
}

/// Where a repository is: the working tree is the directory of the settings; the directory of git is in it
/// (`.git`, as the plan says) or in the data directory of the application (what the probe recommends).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub work_tree: PathBuf,
    pub git_dir: PathBuf,
}

impl Layout {
    /// `<settings>/.git`.
    pub fn inside(settings: &Path) -> Self {
        Self {
            work_tree: settings.to_path_buf(),
            git_dir: settings.join(".git"),
        }
    }

    /// `<data>/configuration.git`, the working tree in the directory of the settings.
    pub fn separate(settings: &Path, data: &Path) -> Self {
        Self {
            work_tree: settings.to_path_buf(),
            git_dir: data.join("configuration.git"),
        }
    }
}

/// Whether a run only reads: it takes no lock of the index then (`GIT_OPTIONAL_LOCKS=0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

/// One run of `git`.
#[derive(Clone, Debug)]
pub struct Run {
    pub access: Access,
    pub arguments: Vec<OsString>,
    pub input: Vec<u8>,
    /// Besides the fixed ones, such as `GIT_INDEX_FILE`.
    pub environment: Vec<(OsString, OsString)>,
}

impl Run {
    pub fn read<I, S>(arguments: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        Self::new(Access::Read, arguments)
    }

    pub fn write<I, S>(arguments: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        Self::new(Access::Write, arguments)
    }

    fn new<I, S>(access: Access, arguments: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        Self {
            access,
            arguments: arguments.into_iter().map(Into::into).collect(),
            input: Vec::new(),
            environment: Vec::new(),
        }
    }

    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = input.into();
        self
    }

    pub fn variable(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.environment.push((name.into(), value.into()));
        self
    }
}

/// What a run wrote and how it ended.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn error_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).trim().to_owned()
    }
}

/// The `git` that was found and how long a run may take.
#[derive(Clone, Debug)]
pub struct Git {
    pub program: PathBuf,
    pub version: Version,
    pub timeout: Duration,
    /// Every run, for the measures: how many processes an operation starts.
    runs: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// For the tests that prove a protection: options, settings and variables left out.
    skipped: Vec<String>,
    /// For the tests that prove a protection: the environment of this process is not emptied.
    inherit: bool,
}

/// More output than this ends the run: nothing here reads so much (REL-1).
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

impl Git {
    /// The first candidate that is `git` of [`MINIMUM`] or newer.
    pub fn find(setting: Option<&str>, path_variable: Option<&OsStr>) -> Result<Self, Refusal> {
        let candidates = candidates(setting, path_variable, cfg!(target_os = "macos"), &RealDisk);
        let mut seen = Vec::new();
        for candidate in &candidates {
            match Self::at(candidate) {
                Ok(git) => return Ok(git),
                Err(refusal) => seen.push(refusal.message),
            }
        }
        Err(no_git(&candidates, &seen))
    }

    /// The `git` at `program`, if it runs and is new enough.
    pub fn at(program: &Path) -> Result<Self, Refusal> {
        let probe = Self {
            program: program.to_path_buf(),
            version: MINIMUM,
            timeout: Duration::from_secs(10),
            runs: Default::default(),
            skipped: Vec::new(),
            inherit: false,
        };
        let output = probe.spawn(None, Run::read(["--version"]))?;
        let version = (output.code == Some(0))
            .then(|| Version::parse(&output.text()))
            .flatten()
            .ok_or_else(|| {
                Refusal::new(
                    codes::NO_GIT,
                    program.display().to_string(),
                    format!("{} is not git: {}", program.display(), output.error_text()),
                    "git",
                    "set git.path to the git program",
                )
            })?;
        if version < MINIMUM {
            return Err(Refusal::new(
                codes::NO_GIT,
                program.display().to_string(),
                format!("git {version} is too old"),
                format!("git {MINIMUM} or newer"),
                "install a newer git, or set git.path to one",
            ));
        }
        Ok(Self { version, ..probe })
    }

    /// A seam for the tests: runs without these protections — a setting of [`OVERRIDES`] (`core.hooksPath`),
    /// an option (`--attr-source`), a fixed variable (`GIT_AUTHOR_NAME`) — to show that a test sees the harm.
    pub fn skipping(mut self, protections: &[&str]) -> Self {
        self.skipped = protections.iter().map(|p| (*p).to_owned()).collect();
        self
    }

    /// A seam for the tests: the environment of this process reaches `git`, as without `env_clear`.
    pub fn inheriting_the_environment(mut self) -> Self {
        self.inherit = true;
        self
    }

    fn skips(&self, protection: &str) -> bool {
        self.skipped.iter().any(|skipped| {
            protection == skipped
                || protection
                    .split_once('=')
                    .is_some_and(|(key, _)| key.eq_ignore_ascii_case(skipped))
        })
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// How many processes of `git` ran so far.
    pub fn runs(&self) -> u64 {
        self.runs.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Runs `git` in the repository of `layout` with the options of every run, and waits for its end.
    pub fn run(&self, layout: &Layout, run: Run) -> Result<Output, Refusal> {
        self.spawn(Some(layout), run)
    }

    /// The same, but an end other than 0 is a refusal with the words of `git`.
    pub fn ok(&self, layout: &Layout, run: Run) -> Result<Output, Refusal> {
        let what = describe(&run);
        let output = self.run(layout, run)?;
        if output.code == Some(0) {
            Ok(output)
        } else {
            Err(Refusal::new(
                codes::GIT_FAILED,
                what,
                format!(
                    "git ended with {:?}: {}",
                    output.code,
                    first_lines(&output.error_text())
                ),
                "git to succeed",
                "see the words of git; the repository of the configuration was left as it was",
            ))
        }
    }

    /// The whole argument list of a run in a repository.
    pub fn arguments(&self, layout: &Layout, run: &Run) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = [
            prefixed("--git-dir=", &layout.git_dir),
            prefixed("--work-tree=", &layout.work_tree),
            "--no-pager".into(),
            "--no-replace-objects".into(),
            // A name of a file is a name: `*`, `:(exclude)` and `:/` in a name the agent chose mean nothing.
            "--literal-pathspecs".into(),
        ]
        .into_iter()
        .filter(|word: &OsString| !self.skips(&word.to_string_lossy()))
        .collect();
        // `init` has no repository to read the empty tree from yet.
        if run.arguments.first().is_none_or(|first| first != "init") && !self.skips("--attr-source")
        {
            arguments.push(format!("--attr-source={EMPTY_TREE}").into());
        }
        for setting in OVERRIDES.iter().filter(|setting| !self.skips(setting)) {
            arguments.push("-c".into());
            arguments.push((*setting).into());
        }
        arguments.extend(
            run.arguments
                .iter()
                .filter(|word| !self.skips(&word.to_string_lossy()))
                .cloned(),
        );
        arguments
    }

    fn spawn(&self, layout: Option<&Layout>, run: Run) -> Result<Output, Refusal> {
        let what = describe(&run);
        let arguments = match layout {
            Some(layout) => self.arguments(layout, &run),
            None => run.arguments.clone(),
        };
        let mut command = Command::new(&self.program);
        command.args(&arguments);
        if !self.inherit {
            command.env_clear();
        }
        for (name, value) in fixed_environment() {
            if !self.skips(name) {
                command.env(name, value);
            }
        }
        if run.access == Access::Read {
            command.env("GIT_OPTIONAL_LOCKS", "0");
        }
        for (name, value) in &run.environment {
            command.env(name, value);
        }
        if let Some(layout) = layout {
            command.current_dir(&layout.work_tree);
        }
        command
            .stdin(if run.input.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        self.runs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // A program of protection may refuse the first start of a process (docs/decisions/0046): once more.
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                thread::sleep(Duration::from_millis(20));
                command
                    .spawn()
                    .map_err(|error| cannot_start(&self.program, &error))?
            }
            Err(error) => return Err(cannot_start(&self.program, &error)),
        };
        let writer = child.stdin.take().map(|mut stdin| {
            let input = run.input;
            thread::spawn(move || {
                let _ = stdin.write_all(&input);
            })
        });
        let stdout = reader(child.stdout.take());
        let stderr = reader(child.stderr.take());
        let code = wait(&mut child, self.timeout);
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        match code {
            Some(code) => Ok(Output {
                code,
                stdout,
                stderr,
            }),
            None => Err(Refusal::new(
                codes::GIT_TIMEOUT,
                what,
                format!("git did not end in {:?} and was ended", self.timeout),
                "git to end in time",
                "check the disk of the directory of the settings and of the data, then try again",
            )),
        }
    }
}

fn prefixed(prefix: &str, path: &Path) -> OsString {
    let mut argument = OsString::from(prefix);
    argument.push(path);
    argument
}

/// `None` after the limit: the process was killed.
fn wait(child: &mut Child, timeout: Duration) -> Option<Option<i32>> {
    let started = Instant::now();
    let mut pause = Duration::from_micros(200);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code()),
            Ok(None) if started.elapsed() < timeout => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(5));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn reader(stream: Option<impl std::io::Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stream) = stream {
            let _ = stream.take(MAX_OUTPUT as u64).read_to_end(&mut bytes);
        }
        bytes
    })
}

fn describe(run: &Run) -> String {
    let words: Vec<String> = run
        .arguments
        .iter()
        .take(3)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    format!("git {}", words.join(" "))
}

fn first_lines(text: &str) -> String {
    text.lines().take(4).collect::<Vec<_>>().join(" / ")
}

fn cannot_start(program: &Path, error: &std::io::Error) -> Refusal {
    Refusal::new(
        codes::NO_GIT,
        program.display().to_string(),
        format!("{} does not start: {error}", program.display()),
        "a git that starts",
        "install git or set git.path to it",
    )
}

fn no_git(candidates: &[PathBuf], seen: &[String]) -> Refusal {
    let tried = if candidates.is_empty() {
        "no git was found".to_owned()
    } else {
        format!(
            "tried {}: {}",
            candidates
                .iter()
                .map(|candidate| candidate.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
            seen.join("; ")
        )
    };
    let fix = if cfg!(target_os = "macos") {
        "install the developer tools (xcode-select --install) or git of Homebrew, or set git.path; \
         reading the settings and the plugins works without git, changes of an agent do not"
    } else {
        "install git or set git.path; reading works without git, changes of an agent do not"
    };
    Refusal::new(
        codes::NO_GIT,
        "repository of the configuration",
        tried,
        format!("git {MINIMUM} or newer"),
        fix,
    )
}
