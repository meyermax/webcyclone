//! The `PATH` of the shell of the user, read once, for the programs of third-party plugins (docs/decisions/0090).
//!
//! A third-party plugin names a program (`processes.start`, `terminals.run`); the core finds it in the directories
//! that the files of the shell of the person put into `PATH` — `nvm`, `fnm`, `volta`, Homebrew —, which an
//! application started from the Dock does not have, and starts it directly with that `PATH`, never through the
//! shell. So the files of the shell never run with a variable of the plugin: one that takes a directory from a
//! variable by default (`${NVM_DIR:-$HOME/.nvm}`) would run what the plugin points it to (docs/decisions/0087).
//!
//! The `PATH` is read once a process, when a program of a third-party plugin starts for the first time: the login
//! shell of the user, interactive — the files a tab of the terminal reads —, with the environment of the
//! application and in the home of the user, prints it and ends. Nothing is read at the start of the application or of
//! a project, and nothing wakes the process later: a change of the files of the shell counts after a restart. A shell
//! that does not answer within [`READ_LIMIT`], or answers with something that is not a `PATH`, leaves the `PATH` of
//! the application, and the error of a program that is not found says why.
//!
//! The built-in plugins are not touched: a script of `package.json` and a tab of the terminal run through the shell of
//! the user as before (docs/decisions/0060).

use std::{
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use crate::lock;

/// How long the shell of the user has to say its `PATH`: a tab of the terminal with files of the shell that take
/// longer would take as long to show its prompt.
pub const READ_LIMIT: Duration = Duration::from_secs(5);

/// The longest `PATH` that is taken; a longer answer is not one.
const LONGEST: usize = 64 * 1024;

/// The `PATH` that the programs of third-party plugins get and are looked for in. A clone is the same.
#[derive(Clone)]
pub struct UserPath(Arc<Inner>);

struct Inner {
    how: How,
    state: Mutex<State>,
}

enum How {
    /// Read from the login shell of the user, interactive, with these changes of the environment of the application,
    /// in this directory, within this time.
    Shell {
        shell: PathBuf,
        changes: Vec<(String, Option<String>)>,
        directory: PathBuf,
        limit: Duration,
    },
    /// Not read: the `PATH` of the application, and why.
    Application(String),
    /// Not read: this `PATH`, for the tests.
    #[cfg(any(test, feature = "testing"))]
    Given(String),
}

enum State {
    NotRead,
    /// Closed when the read is done.
    Reading(async_channel::Receiver<()>),
    Read(Arc<FoundPath>),
}

/// The `PATH` that was found, and where it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundPath {
    pub path: String,
    /// What it is, for the errors: `the PATH of /bin/zsh`, `the PATH of the application`.
    pub source: String,
    /// Why it is not the `PATH` of the shell of the user, when it is not.
    pub why_not_the_shell: Option<String>,
}

impl UserPath {
    /// The one of the process: the shell of the user (`SHELL`, else the shell of the system) in their home. A build
    /// for the tests never reads the files of the shell of the user: it has the `PATH` of the application.
    pub fn of_the_user() -> Self {
        static OF_THE_USER: LazyLock<UserPath> = LazyLock::new(UserPath::of_the_system);
        OF_THE_USER.clone()
    }

    #[cfg(all(unix, not(any(test, feature = "testing"))))]
    fn of_the_system() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let directory = home.filter(|home| home.is_absolute());
        Self::of_shell(
            user_shell(),
            Vec::new(),
            directory.unwrap_or_else(|| PathBuf::from("/")),
            READ_LIMIT,
        )
    }

    #[cfg(all(unix, any(test, feature = "testing")))]
    fn of_the_system() -> Self {
        Self::of_the_application("a build for the tests reads no file of the shell of the user")
    }

    #[cfg(not(unix))]
    fn of_the_system() -> Self {
        Self::of_the_application("this system has no login shell to read it from")
    }

    /// Read from `shell`, as a login shell and interactive, with the `changes` of the environment of the application,
    /// in `directory`, within `limit`: for the tests, whose shell has a home of its own.
    pub fn of_shell(
        shell: impl Into<PathBuf>,
        changes: Vec<(String, Option<String>)>,
        directory: impl Into<PathBuf>,
        limit: Duration,
    ) -> Self {
        Self::new(How::Shell {
            shell: shell.into(),
            changes,
            directory: directory.into(),
            limit,
        })
    }

    /// Not read: the `PATH` of the application, because of `why`.
    pub fn of_the_application(why: &str) -> Self {
        Self::new(How::Application(why.to_owned()))
    }

    /// This `PATH`, as if the shell of the user said it: for the tests whose subject is not the shell.
    #[cfg(any(test, feature = "testing"))]
    pub fn given(path: impl Into<String>) -> Self {
        Self::new(How::Given(path.into()))
    }

    fn new(how: How) -> Self {
        Self(Arc::new(Inner {
            how,
            state: Mutex::new(State::NotRead),
        }))
    }

    /// The `PATH`, read the first time it is asked for, on a thread of its own; whoever asks meanwhile waits for the
    /// same read.
    pub async fn get(&self) -> Arc<FoundPath> {
        let reading = {
            let mut state = lock(&self.0.state);
            match &*state {
                State::Read(found) => return found.clone(),
                State::Reading(done) => done.clone(),
                // Nothing to read: no thread.
                State::NotRead if !matches!(self.0.how, How::Shell { .. }) => {
                    let found = Arc::new(self.0.how.find());
                    *state = State::Read(found.clone());
                    return found;
                }
                State::NotRead => {
                    let (done, reading) = async_channel::bounded::<()>(1);
                    *state = State::Reading(reading.clone());
                    let inner = self.0.clone();
                    let started =
                        std::thread::Builder::new()
                            .name("user-path".into())
                            .spawn(move || {
                                let found = Arc::new(inner.how.find());
                                *lock(&inner.state) = State::Read(found);
                                drop(done);
                            });
                    if let Err(error) = started {
                        let found =
                            Arc::new(application_path(format!("no thread to read it: {error}")));
                        *state = State::Read(found.clone());
                        return found;
                    }
                    reading
                }
            }
        };
        // Nothing is ever sent: the channel is closed when the read is done.
        let _ = reading.recv().await;
        match &*lock(&self.0.state) {
            State::Read(found) => found.clone(),
            // Not reached: the thread sets the answer before it closes the channel.
            State::NotRead | State::Reading(_) => {
                Arc::new(application_path("it was not read".into()))
            }
        }
    }

    /// The same for a thread that may wait, such as the one that starts a process.
    pub fn get_blocking(&self) -> Arc<FoundPath> {
        futures_lite::future::block_on(self.get())
    }
}

impl How {
    fn find(&self) -> FoundPath {
        match self {
            How::Application(why) => application_path(why.clone()),
            #[cfg(any(test, feature = "testing"))]
            How::Given(path) => FoundPath {
                path: path.clone(),
                source: "the PATH of the test".to_owned(),
                why_not_the_shell: None,
            },
            #[cfg(unix)]
            How::Shell {
                shell,
                changes,
                directory,
                limit,
            } => match read_from_shell(shell, changes, directory, *limit) {
                Ok(path) => FoundPath {
                    path,
                    source: format!("the PATH of {}", shell.display()),
                    why_not_the_shell: None,
                },
                Err(why) => application_path(format!("{} {why}", shell.display())),
            },
            #[cfg(not(unix))]
            How::Shell { shell, .. } => application_path(format!(
                "{} cannot be asked on this system",
                shell.display()
            )),
        }
    }
}

/// The `PATH` of the application, because of `why`; without one, the directories of the system.
fn application_path(why: String) -> FoundPath {
    let path = std::env::var("PATH").ok().filter(|path| !path.is_empty());
    FoundPath {
        path: path.unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".to_owned()),
        source: "the PATH of the application".to_owned(),
        why_not_the_shell: Some(why),
    }
}

/// The shell of the user: `SHELL` of the application when it is a path, else the shell of the system.
pub fn user_shell() -> PathBuf {
    let shell = std::env::var("SHELL").ok();
    let shell = shell.filter(|shell| shell.starts_with('/'));
    PathBuf::from(shell.unwrap_or_else(|| SYSTEM_SHELL.to_owned()))
}

#[cfg(target_os = "macos")]
const SYSTEM_SHELL: &str = "/bin/zsh";
#[cfg(not(target_os = "macos"))]
const SYSTEM_SHELL: &str = "/bin/sh";

/// What the shell runs: after the files of the shell, a line with the mark, which is `$1`, and the `PATH` the files
/// left, by a program, which has it whatever the shell calls it. `exec`: the shell ends with it.
const POSIX: &str = "printf '\\n%s\\n' \"$1\"; exec /usr/bin/printenv PATH";

/// The same for `fish`, whose arguments are `$argv`.
const FISH: &str = "printf '\\n%s\\n' $argv[1]; exec /usr/bin/printenv PATH";

/// Asks the shell. Its input is empty, so that files of the shell that ask something get no answer; its error output
/// goes nowhere; it is a group of its own, which ends after the answer or the time with all it started there.
#[cfg(unix)]
fn read_from_shell(
    shell: &Path,
    changes: &[(String, Option<String>)],
    directory: &Path,
    limit: Duration,
) -> Result<String, String> {
    use std::{
        io::Read as _,
        os::unix::process::CommandExt as _,
        process::{Command, Stdio},
    };

    let name = shell
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let name = name.unwrap_or_default();
    // A shell of another family reads its own files: the login shell of the system reads `.profile`.
    let (program, script) = match name.as_str() {
        "fish" => (shell.to_owned(), FISH),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "mksh" | "yash" => (shell.to_owned(), POSIX),
        _ => (PathBuf::from("/bin/sh"), POSIX),
    };
    let login = program
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let mark = format!("webcyclone-path-{}-{}", std::process::id(), mark_number());
    let mut command = Command::new(&program);
    command
        .arg0(format!("-{}", login.unwrap_or_default()))
        .args(["-i", "-c", script, "webcyclone", &mark])
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    for (name, value) in changes {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("could not be started: {error}"))?;
    let group = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw);
    let Some(mut output) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("gave no output".into());
    };
    let (sender, answer) = std::sync::mpsc::channel();
    let marked = mark.clone();
    // Reads until the line after the mark is whole: a job the files of the shell started may keep the output open.
    let reading = std::thread::Builder::new()
        .name("user-path-output".into())
        .spawn(move || {
            let mut read = Vec::new();
            let mut part = [0; 8192];
            let answer = loop {
                match output.read(&mut part) {
                    Ok(0) | Err(_) => {
                        break parse(&read, &marked).unwrap_or_else(|| Err("said no PATH".into()));
                    }
                    Ok(count) => read.extend_from_slice(&part[..count]),
                }
                if let Some(answer) = parse(&read, &marked) {
                    break answer;
                }
                if read.len() > 4 * LONGEST {
                    break Err("said too much".to_owned());
                }
            };
            let _ = sender.send(answer);
        });
    let answer = match reading {
        Ok(_) => answer.recv_timeout(limit).unwrap_or_else(|_| {
            let limit = limit.as_millis();
            Err(format!("did not say its PATH within {limit} ms"))
        }),
        Err(error) => Err(format!("could not be read: {error}")),
    };
    // Nothing of it stays: what the files of the shell started in its group ends with it. The shell that answered
    // ends by itself, and is let do it first: a signal to a program in its first milliseconds may wait for seconds on
    // this machine (docs/plans/stage-0/report-lsp.md). Until it is waited for, the number of the group is its own.
    if let Some(group) = group {
        if answer.is_ok() {
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            while !has_exited(group) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.wait();
    answer
}

/// Whether the shell has ended, without waiting for it.
#[cfg(unix)]
fn has_exited(shell: rustix::process::Pid) -> bool {
    use rustix::process::{WaitId, WaitIdOptions};

    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    match rustix::process::waitid(WaitId::Pid(shell), options) {
        Ok(status) => status.is_some(),
        Err(_) => true,
    }
}

/// A number for the mark of each read.
#[cfg(unix)]
fn mark_number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static READS: AtomicU64 = AtomicU64::new(0);
    READS.fetch_add(1, Ordering::Relaxed)
}

/// The `PATH` in what the shell wrote so far: the whole line after the line with the mark. `None` while it is not
/// there or not whole; `Err` when it is there and is not a `PATH`: empty, too long, not text, without an absolute
/// directory.
fn parse(read: &[u8], mark: &str) -> Option<Result<String, String>> {
    let marker = format!("\n{mark}\n");
    let text = String::from_utf8_lossy(read);
    let at = text.rfind(&marker)?;
    let rest = &text[at + marker.len()..];
    let path = &rest[..rest.find('\n')?];
    let has_a_directory = std::env::split_paths(path).any(|directory| directory.is_absolute());
    let broken = path.contains(['\0', '\u{FFFD}']);
    if path.is_empty() || path.len() > LONGEST || broken || !has_a_directory {
        return Some(Err("said something that is not a PATH".into()));
    }
    Some(Ok(path.to_owned()))
}

/// The first program `name` in the absolute directories of `path`, with the extensions of `PATHEXT` on Windows.
/// Relative directories are skipped: what they name depends on the current directory. Reads the disk.
pub(crate) fn find_in_path(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let extensions: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        pathext.split(';').map(str::to_owned).collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(path)
        .filter(|directory| directory.is_absolute())
        .flat_map(|directory| {
            let names = extensions
                .iter()
                .map(|extension| format!("{name}{extension}"));
            names
                .map(move |name| directory.join(name))
                .collect::<Vec<_>>()
        })
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests;
