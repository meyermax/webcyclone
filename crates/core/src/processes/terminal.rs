//! The pseudoterminal of a process (`process-command.terminal`, docs/decisions/0050, 0051, 0055): a shell or
//! a program that draws on the screen, in a session of its own with the pseudoterminal as its controlling
//! terminal.
//!
//! `pty-process` opens the pseudoterminal and starts the program with `std::process::Command`; its
//! `pre_exec` — `setsid` and `TIOCSCTTY` — is the only unsafe code on the way, and it is the crate's
//! (docs/plans/stage-3/report-step-1-pty.md). Everything else is safe `rustix`: the size, the modes, the
//! group in the foreground, the signals to the groups. The current directory and the name of another process
//! come from `sysinfo` on macOS and from `/proc` elsewhere.
//!
//! What the threads of [`super::child`] do with it: one reads the master (both outputs of the program are
//! there, as on a screen), one writes it (typing), one waits for the end and is the only one that signals.
//! The end of a terminal is a hang-up, as when the window of any terminal closes: `SIGHUP` to the group of
//! the program (the shell) and to the group in the foreground — the shell passes it to its jobs, the ones the
//! user let go of (`nohup`, `disown`, `&!`) live on — and [`HANG_UP`] later `SIGKILL` to those of the two
//! groups that are still in the session (docs/decisions/0063, which changes 0055). The program is not waited
//! for before that, so the number of its session is still its own.

use std::{
    env, io,
    path::{Path, PathBuf},
    process::Child,
    sync::{Arc, OnceLock},
    time::Duration,
};

use pty_process::{
    Size,
    blocking::{Command, Pty},
};
use rustix::{
    process::{Pid, Signal, WaitId, WaitIdOptions},
    termios,
};

use crate::api::processes::{ForegroundGroup, TerminalSize};

/// From `SIGHUP` to `SIGKILL` when a terminal is ended (docs/decisions/0050): the time the shell has to pass
/// `SIGHUP` on to its jobs and leave by itself; a shell that has not gets `SIGKILL`, and the other groups of its
/// session `SIGHUP` from the core (review C of stage 3; docs/decisions/0064). Nobody waits for it: the tab is closed.
pub(super) const HANG_UP: Duration = Duration::from_secs(2);

/// The same when the application quits: GPUI gives the end of the application 200 ms.
pub(super) const QUIT_HANG_UP: Duration = Duration::from_millis(30);

/// What the programs of a terminal see in `TERM`: the description that every macOS has, and Linux too
/// (`/usr/share/terminfo/78/xterm-256color`); the one of alacritty is not there (report of the probe, 6).
const TERM: &str = "xterm-256color";

/// The variables of other terminals, which the application has when it was started from one of them: a
/// program would take this terminal for that one (`/etc/zshrc` runs `/etc/zshrc_$TERM_PROGRAM`).
const FOREIGN: [&str; 6] = [
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TERM_SESSION_ID",
    "TMUX",
    "TMUX_PANE",
    "VTE_VERSION",
];

/// What a program of a terminal sees in `TERM_PROGRAM` and `TERM_PROGRAM_VERSION`, as other terminals of macOS say
/// who they are (question 22 of docs/decisions/0050, docs/decisions/0061): the product and its version.
pub(super) const TERM_PROGRAM: (&str, &str) = ("WebCyclone", env!("CARGO_PKG_VERSION"));

/// The same by the start of their names.
const FOREIGN_PREFIXES: [&str; 6] = [
    "ITERM_",
    "ALACRITTY_",
    "KITTY_",
    "WEZTERM_",
    "GHOSTTY_",
    "KONSOLE_",
];

/// The locale of the programs when the application has none: what the system calls the language of the
/// user when there is such a locale, this one otherwise.
const FALLBACK_LOCALE: &str = "en_US.UTF-8";

/// The pseudoterminal of a running process, for `resize` and `foreground`.
pub(super) struct Terminal {
    pty: Arc<Pty>,
    /// The program: the leader of its session and of its group.
    leader: u32,
    /// What the program gets as the end of its input (`close-input`): `VEOF` of the modes, Ctrl+D.
    end_of_input: u8,
}

/// The two ends of the master that the threads of the process use.
pub(super) struct Ends {
    pub(super) reading: Arc<Pty>,
    pub(super) writing: Arc<Pty>,
}

impl Terminal {
    pub(super) fn resize(&self, size: TerminalSize) -> io::Result<()> {
        self.pty
            .resize(Size::new(size.rows, size.columns))
            .map_err(io_error)
    }

    /// The group in the foreground: none after the end, when the system no longer says.
    pub(super) fn foreground_group(&self) -> Option<u32> {
        let group = termios::tcgetpgrp(&*self.pty).ok()?;
        u32::try_from(group.as_raw_pid()).ok()
    }

    /// What runs in the foreground: the program that leads the group, its directory, whether it is the
    /// process itself. Two calls to the system and one to `sysinfo`: tens of microseconds.
    pub(super) fn foreground(&self) -> Option<ForegroundGroup> {
        let group = self.foreground_group()?;
        let (program, directory) = describe(group);
        Some(ForegroundGroup {
            program: program?,
            directory: directory.map(|directory| directory.to_string_lossy().into_owned()),
            leader: group == self.leader,
        })
    }

    pub(super) fn end_of_input(&self) -> u8 {
        self.end_of_input
    }

    /// Who gets `SIGHUP`, then `SIGKILL`: the group of the program and the group in the foreground — what the
    /// system hangs up when the window of a terminal closes. The other jobs of a shell are its to end: it
    /// passes `SIGHUP` on to them, except to the ones the user let go of with `nohup`, `disown` or `&!`, which
    /// outlive the tab as they outlive any terminal (finding 5 of the review B; 0055 sent both signals to
    /// every group of the session).
    pub(super) fn groups(&self) -> Vec<u32> {
        let mut groups = vec![self.leader];
        if let Some(foreground) = self.foreground_group()
            && foreground != self.leader
        {
            groups.push(foreground);
        }
        groups
    }

    /// Every group of the session of the program now. Called before the program is waited for, so the number of
    /// the session is still its own.
    pub(super) fn session_groups(&self) -> Vec<u32> {
        session_groups(self.leader)
    }
}

/// The groups of the list that have a process in the session of `leader` now.
#[cfg(test)]
pub(super) fn in_session(leader: u32, groups: &[u32]) -> Vec<u32> {
    kept(&session_groups(leader), groups)
}

/// The groups of the list that are among the groups of a session now (`Terminal::session_groups`): a number that
/// ended may belong to another session by now (finding 15 of the review B).
pub(super) fn kept(present: &[u32], groups: &[u32]) -> Vec<u32> {
    let kept = groups.iter().filter(|group| present.contains(group));
    kept.copied().collect()
}

/// The groups of the processes of a session, by the number of its leader.
fn session_groups(leader: u32) -> Vec<u32> {
    let Some(session) = i32::try_from(leader).ok().and_then(Pid::from_raw) else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    for number in all_processes() {
        let Some(pid) = i32::try_from(number).ok().and_then(Pid::from_raw) else {
            continue;
        };
        if rustix::process::getsid(Some(pid)) != Ok(session) {
            continue;
        }
        let group = rustix::process::getpgid(Some(pid)).ok();
        let group = group.and_then(|group| u32::try_from(group.as_raw_pid()).ok());
        if let Some(group) = group
            && !groups.contains(&group)
        {
            groups.push(group);
        }
    }
    groups
}

/// The numbers of the processes of the system: a few milliseconds, at the end of a terminal only.
#[cfg(target_os = "macos")]
fn all_processes() -> Vec<u32> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system.processes().keys().map(|pid| pid.as_u32()).collect()
}

#[cfg(not(target_os = "macos"))]
fn all_processes() -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    names.filter_map(|name| name.parse().ok()).collect()
}

/// Sends a signal to every group, also after one refused it: a group whose only member is a program that
/// ended and was not waited for yet refuses a signal on macOS (`EPERM`). `Ok` when the system took it for all
/// of them or they are gone.
pub(super) fn signal_groups(groups: &[u32], signal: Signal) -> io::Result<()> {
    let mut refused = Ok(());
    for &group in groups {
        let Some(group) = i32::try_from(group).ok().and_then(Pid::from_raw) else {
            continue;
        };
        match rustix::process::kill_process_group(group, signal) {
            Ok(()) | Err(rustix::io::Errno::SRCH) => {}
            Err(error) => refused = Err(error.into()),
        }
    }
    refused
}

/// Whether the program has ended, without waiting for it: until it is waited for, its number and the number
/// of its group stay its own, and the signals of the end still reach the group.
pub(super) fn has_exited(process: &Child) -> bool {
    let Some(pid) = i32::try_from(process.id()).ok().and_then(Pid::from_raw) else {
        return true;
    };
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    match rustix::process::waitid(WaitId::Pid(pid), options) {
        Ok(status) => status.is_some(),
        // Nobody can wait for it: what `try_wait` says decides.
        Err(_) => true,
    }
}

/// Opens a pseudoterminal of the size and starts the program in it. The program gets the environment of
/// the application with the changes of a terminal ([`environment`]) and then the ones of the plugin.
pub(super) fn spawn(
    program: &Path,
    arguments: &[String],
    directory: &Path,
    environment: &[(String, Option<String>)],
    argv0: Option<&str>,
    size: TerminalSize,
) -> io::Result<(Terminal, Ends, Child)> {
    let (pty, pts) = pty_process::blocking::open().map_err(io_error)?;
    pty.resize(Size::new(size.rows, size.columns))
        .map_err(io_error)?;
    let mut end_of_input = 4;
    if let Ok(mut modes) = termios::tcgetattr(&pty) {
        // The line editing of the system knows that a letter may take several bytes: Backspace over a
        // Cyrillic letter takes all of them.
        modes.input_modes.set(termios::InputModes::IUTF8, true);
        let _ = termios::tcsetattr(&pty, termios::OptionalActions::Now, &modes);
        end_of_input = modes.special_codes[termios::SpecialCodeIndex::VEOF];
    }
    let mut command = Command::new(program).args(arguments).current_dir(directory);
    for (name, value) in self::environment(environment).iter().chain(environment) {
        command = match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    if let Some(argv0) = argv0 {
        command = command.arg0(argv0);
    }
    // The other end is given to the program and closed here when it has started: the core keeps the
    // master only.
    let process = command.spawn(pts).map_err(io_error)?;
    let pty = Arc::new(pty);
    let terminal = Terminal {
        pty: pty.clone(),
        leader: process.id(),
        end_of_input,
    };
    let ends = Ends {
        reading: pty.clone(),
        writing: pty,
    };
    Ok((terminal, ends, process))
}

/// What a terminal changes in the environment of the application, before the changes of the plugin: the
/// variables of other terminals go, `TERM` and `COLORTERM` say what this one is, and a program that would
/// have no locale gets one in UTF-8. `plugin` is what the plugin changes after that.
pub(super) fn environment(plugin: &[(String, Option<String>)]) -> Vec<(String, Option<String>)> {
    let mut changes: Vec<(String, Option<String>)> = Vec::new();
    for (name, _) in env::vars_os() {
        let Some(name) = name.to_str() else {
            continue;
        };
        let is_foreign = FOREIGN.contains(&name)
            || FOREIGN_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix));
        if is_foreign {
            changes.push((name.to_owned(), None));
        }
    }
    changes.push(("TERM".into(), Some(TERM.into())));
    // `xterm-256color` does not say that it has full color; programs ask this variable.
    changes.push(("COLORTERM".into(), Some("truecolor".into())));
    // After the ones of the terminal the application was started from went.
    let (program, version) = TERM_PROGRAM;
    changes.push(("TERM_PROGRAM".into(), Some(program.into())));
    changes.push(("TERM_PROGRAM_VERSION".into(), Some(version.into())));
    let has_locale = |name: &str| {
        let set_by_plugin = plugin.iter().rev().find(|(changed, _)| changed == name);
        match set_by_plugin {
            Some((_, value)) => value.as_ref().is_some_and(|value| !value.is_empty()),
            None => env::var_os(name).is_some_and(|value| !value.is_empty()),
        }
    };
    if !["LANG", "LC_ALL", "LC_CTYPE"].into_iter().any(has_locale) {
        changes.push(("LANG".into(), Some(locale().to_owned())));
    }
    changes
}

/// The locale for the programs of the terminals: the language and the region of the user in UTF-8, if the
/// system has such a locale, else [`FALLBACK_LOCALE`]. Asked once.
fn locale() -> &'static str {
    static LOCALE: OnceLock<String> = OnceLock::new();
    LOCALE.get_or_init(|| {
        let user = user_locale();
        let found = user.and_then(|user| {
            let name = format!("{user}.UTF-8");
            Path::new("/usr/share/locale")
                .join(&name)
                .is_dir()
                .then_some(name)
        });
        found.unwrap_or_else(|| FALLBACK_LOCALE.to_owned())
    })
}

/// `ru_RU` of the settings of the system, `None` when it does not say.
#[cfg(target_os = "macos")]
fn user_locale() -> Option<String> {
    use std::process::{Command as SystemCommand, Stdio};
    // `defaults` is a program of the system: the program of a project is never run here. A dozen
    // milliseconds once, on the thread of the first terminal (AR-4).
    let output = SystemCommand::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLocale"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    language_and_region(&text)
}

#[cfg(not(target_os = "macos"))]
fn user_locale() -> Option<String> {
    None
}

/// `ru_RU` of `ru_RU`, `ru_RU@rg=uzzzzz` or `en_UZ`; `None` of what has no region.
fn language_and_region(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text.split(['@', '.']).next()?;
    let (language, region) = text.split_once(['_', '-'])?;
    let is_language =
        (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase());
    let is_region = region.len() == 2 && region.chars().all(|c| c.is_ascii_uppercase());
    (is_language && is_region).then(|| format!("{language}_{region}"))
}

/// The name of a program and its current directory.
#[cfg(target_os = "macos")]
fn describe(number: u32) -> (Option<String>, Option<PathBuf>) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut system) = System::new() else {
        return (None, None);
    };
    let pid = sysinfo::Pid::from_u32(number);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always),
    );
    let Some(process) = system.process(pid) else {
        return (None, None);
    };
    let name = process.name().to_string_lossy().into_owned();
    (Some(name), process.cwd().map(Path::to_path_buf))
}

/// The same from the files of the system.
#[cfg(not(target_os = "macos"))]
fn describe(number: u32) -> (Option<String>, Option<PathBuf>) {
    let name = std::fs::read_to_string(format!("/proc/{number}/comm")).ok();
    let name = name.map(|name| name.trim_end().to_owned());
    let directory = std::fs::read_link(format!("/proc/{number}/cwd")).ok();
    (name, directory)
}

fn io_error(error: pty_process::Error) -> io::Error {
    match error {
        pty_process::Error::Io(error) => error,
        pty_process::Error::Rustix(errno) => errno.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RUN-1: the locale of the programs comes from what the system says of the user.
    #[test]
    fn run1_the_language_and_the_region_of_the_user() {
        assert_eq!(language_and_region("ru_RU\n").as_deref(), Some("ru_RU"));
        assert_eq!(
            language_and_region("en_UZ@rg=uzzzzz").as_deref(),
            Some("en_UZ")
        );
        assert_eq!(language_and_region("de-DE").as_deref(), Some("de_DE"));
        assert_eq!(language_and_region("ru"), None);
        assert_eq!(language_and_region(""), None);
        assert_eq!(language_and_region("Russian_Russia"), None);
    }

    /// RUN-1: the variables of other terminals go, `TERM`, `COLORTERM` and `TERM_PROGRAM` with its version say what
    /// this one is (question 22 of docs/decisions/0050), and the locale of the plugin wins over the one of the
    /// terminal.
    #[test]
    fn run1_the_environment_of_a_terminal() {
        let changes = environment(&[]);
        let value = |name: &str| {
            let found = changes.iter().rev().find(|(changed, _)| changed == name);
            found.map(|(_, value)| value.clone())
        };
        assert_eq!(value("TERM"), Some(Some("xterm-256color".into())));
        assert_eq!(value("COLORTERM"), Some(Some("truecolor".into())));
        assert_eq!(value("TERM_PROGRAM"), Some(Some("WebCyclone".into())));
        let version = value("TERM_PROGRAM_VERSION").flatten().unwrap();
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        assert!(
            version.split('.').all(|part| part.parse::<u32>().is_ok()),
            "{version}"
        );
        for (name, _) in env::vars() {
            if name == "TERM_SESSION_ID" || name.starts_with("ITERM_") {
                assert_eq!(value(&name), Some(None), "{name}");
            }
        }
        let has_own = ["LANG", "LC_ALL", "LC_CTYPE"]
            .iter()
            .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()));
        if !has_own {
            let lang = value("LANG").flatten().unwrap();
            assert!(lang.ends_with(".UTF-8"), "{lang}");
        }
        let with_own = environment(&[("LC_ALL".into(), Some("C".into()))]);
        assert!(with_own.iter().all(|(name, _)| name != "LANG"));
    }
}
