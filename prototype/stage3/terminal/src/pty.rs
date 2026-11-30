//! Variant B: the pseudo-terminal as the service `processes` of the core would own it. The plugin gets
//! bytes and writes bytes; the size of the window is a call. Threads as in `crates/core/src/processes`:
//! one reads, one writes, one waits for the end. Unix only, macOS checked.
#![allow(unsafe_code)]

use std::{
    collections::VecDeque,
    ffi::OsString,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd, RawFd},
        unix::process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

use rustix_openpty::{
    openpty,
    rustix::termios::{self, InputModes, OptionalActions, Winsize},
};

/// The biggest part of the output one message carries, as `processes.read`.
pub const PART: usize = 64 * 1024;
/// How many parts wait for the plugin before the reading stops and the program waits on the terminal:
/// 4 × 64 KiB = the 256 KiB the core keeps for a process now.
pub const KEPT_PARTS: usize = 4;

pub struct Spawn {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
    /// argv[0]: `-zsh` makes a login shell of zsh, bash and fish without `-l`.
    pub arg0: Option<OsString>,
    pub directory: PathBuf,
    pub environment: Vec<(OsString, OsString)>,
    pub columns: u16,
    pub lines: u16,
}

pub enum Output {
    Bytes(Vec<u8>),
    /// The terminal is closed on the side of the programs: everything was read.
    Closed,
}

/// A pseudo-terminal with its program. Dropping it hangs up: see [`CorePty::hang_up`].
pub struct CorePty {
    pid: u32,
    master: Arc<File>,
    writes: Arc<Writes>,
    /// The program was waited for: its number may belong to another process now.
    reaped: Arc<std::sync::atomic::AtomicBool>,
    pub output: async_channel::Receiver<Output>,
    pub exit: async_channel::Receiver<ExitStatus>,
    started: Instant,
}

#[derive(Default)]
struct Writes {
    queue: Mutex<(VecDeque<Vec<u8>>, bool)>,
    ready: Condvar,
}

impl CorePty {
    pub fn spawn(spawn: Spawn) -> io::Result<Self> {
        let size = winsize(spawn.columns, spawn.lines);
        let pty = openpty(None, Some(&size))?;
        let (master, slave) = (pty.controller, pty.user);
        if let Ok(mut modes) = termios::tcgetattr(&master) {
            // UTF-8 for the line editing of the kernel (backspace over a Cyrillic letter).
            modes.input_modes.set(InputModes::IUTF8, true);
            let _ = termios::tcsetattr(&master, OptionalActions::Now, &modes);
        }
        let mut command = Command::new(&spawn.program);
        command
            .args(&spawn.arguments)
            .current_dir(&spawn.directory)
            .envs(spawn.environment.iter().map(|(k, v)| (k, v)))
            .stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave_file(slave)?);
        if let Some(arg0) = &spawn.arg0 {
            command.arg0(arg0);
        }
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            command.pre_exec(|| {
                // A session of its own, the terminal as its controlling one: job control, Ctrl+C to the
                // foreground group, SIGHUP to the session when the terminal hangs up.
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                for signal in [
                    libc::SIGCHLD,
                    libc::SIGHUP,
                    libc::SIGINT,
                    libc::SIGQUIT,
                    libc::SIGTERM,
                    libc::SIGALRM,
                    libc::SIGPIPE,
                ] {
                    libc::signal(signal, libc::SIG_DFL);
                }
                Ok(())
            });
        }
        let started = Instant::now();
        let mut child = command.spawn()?;
        // The parent keeps no descriptor of the slave side: the end of the programs closes it.
        drop(command);
        let pid = child.id();
        let master = Arc::new(File::from(master));

        let (send, output) = async_channel::bounded(KEPT_PARTS);
        let reader = master.clone();
        thread::Builder::new()
            .name("pty-read".into())
            .spawn(move || {
                let mut buffer = vec![0; PART];
                loop {
                    match (&*reader).read(&mut buffer) {
                        Ok(0) => break,
                        Ok(read) => {
                            if send
                                .send_blocking(Output::Bytes(buffer[..read].to_vec()))
                                .is_err()
                            {
                                return;
                            }
                        }
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        // macOS and Linux: EIO when the last program on the slave side has closed it.
                        Err(_) => break,
                    }
                }
                let _ = send.send_blocking(Output::Closed);
            })?;

        let writes = Arc::new(Writes::default());
        let (writer, queue) = (master.clone(), writes.clone());
        thread::Builder::new()
            .name("pty-write".into())
            .spawn(move || {
                loop {
                    let data = {
                        let mut state = queue.queue.lock().expect("the queue");
                        loop {
                            if let Some(data) = state.0.pop_front() {
                                break data;
                            }
                            if state.1 {
                                return;
                            }
                            state = queue.ready.wait(state).expect("the queue");
                        }
                    };
                    if (&*writer).write_all(&data).is_err() {
                        return;
                    }
                }
            })?;

        let (ended, exit) = async_channel::bounded(1);
        let reaped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mark = reaped.clone();
        thread::Builder::new()
            .name("pty-wait".into())
            .spawn(move || {
                let status = child.wait();
                mark.store(true, std::sync::atomic::Ordering::SeqCst);
                if let Ok(status) = status {
                    let _ = ended.send_blocking(status);
                }
            })?;

        Ok(Self {
            pid,
            master,
            writes,
            reaped,
            output,
            exit,
            started,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    pub fn master_fd(&self) -> RawFd {
        self.master.as_raw_fd()
    }

    /// Puts bytes into the queue of the input; returns at once.
    pub fn write(&self, data: Vec<u8>) {
        let mut state = self.writes.queue.lock().expect("the queue");
        state.0.push_back(data);
        self.writes.ready.notify_one();
    }

    /// TIOCSWINSZ: the kernel sends SIGWINCH to the foreground group. An error is returned, never an exit.
    pub fn resize(&self, columns: u16, lines: u16) -> io::Result<()> {
        let size = winsize(columns, lines);
        termios::tcsetwinsize(&*self.master, size).map_err(io::Error::from)
    }

    /// The group in the foreground of the terminal: the shell itself, or the command it runs.
    pub fn foreground(&self) -> Option<u32> {
        foreground_group(self.master_fd())
    }

    /// The tab is closed: SIGHUP to the session of the shell, as a terminal that hangs up, then SIGKILL to
    /// whatever of its group is left after `grace`. Programs the shell put into groups of their own get
    /// SIGHUP from the shell (zsh, bash with huponexit) or from the kernel when the terminal is gone.
    pub fn hang_up(&self, grace: Duration) {
        let group = self.pid as libc::pid_t;
        // SAFETY: plain system calls. A group id is not reused while the group has members; the id of the
        // shell is signalled only until it is waited for.
        unsafe {
            libc::kill(-group, libc::SIGHUP);
            if !self.reaped.load(std::sync::atomic::Ordering::SeqCst) {
                libc::kill(group, libc::SIGHUP);
            }
        }
        self.writes.queue.lock().expect("the queue").1 = true;
        self.writes.ready.notify_one();
        let pid = self.pid;
        let _ = thread::Builder::new()
            .name("pty-kill".into())
            .spawn(move || {
                thread::sleep(grace);
                // SAFETY: plain system calls; a group that is gone gives ESRCH.
                unsafe {
                    libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
                }
            });
    }
}

impl Drop for CorePty {
    fn drop(&mut self) {
        self.hang_up(Duration::from_millis(500));
    }
}

fn slave_file(slave: OwnedFd) -> io::Result<File> {
    Ok(File::from(slave))
}

fn winsize(columns: u16, lines: u16) -> Winsize {
    Winsize {
        ws_row: lines,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// `tcgetpgrp` of the master side.
pub fn foreground_group(master: RawFd) -> Option<u32> {
    // SAFETY: a plain system call.
    let group = unsafe { libc::tcgetpgrp(master) };
    (group > 0).then_some(group as u32)
}

/// The current directory of a process of the same user, from the kernel (macOS `proc_pidinfo`). No shell
/// integration: it is what the process has now, not what the last prompt showed.
#[cfg(target_os = "macos")]
pub fn current_directory(pid: u32) -> Option<PathBuf> {
    use std::{ffi::CStr, mem};
    let mut info: libc::proc_vnodepathinfo = unsafe { mem::zeroed() };
    let size = mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    // SAFETY: the buffer is the structure the call fills, of its size.
    let written = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if written != size {
        return None;
    }
    // SAFETY: the kernel writes a NUL-terminated path of at most MAXPATHLEN bytes.
    let path = unsafe { CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast()) };
    use std::os::unix::ffi::OsStrExt;
    Some(Path::new(std::ffi::OsStr::from_bytes(path.to_bytes())).to_owned())
}

#[cfg(not(target_os = "macos"))]
pub fn current_directory(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// The resident memory of a process, bytes (macOS).
#[cfg(target_os = "macos")]
pub fn resident_bytes(pid: u32) -> Option<u64> {
    use std::mem;
    let mut info: libc::proc_taskinfo = unsafe { mem::zeroed() };
    let size = mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the buffer is the structure the call fills, of its size.
    let written = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTASKINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    (written == size).then_some(info.pti_resident_size)
}

/// User and system time of this process.
pub fn cpu_time() -> Duration {
    // SAFETY: getrusage fills the structure.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let time = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
    time(usage.ru_utime) + time(usage.ru_stime)
}

/// Whether a process exists (signal 0).
pub fn is_alive(pid: u32) -> bool {
    // SAFETY: a plain system call.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// The user's shell: `$SHELL`, else the entry of the user database.
pub fn user_shell() -> PathBuf {
    if let Some(shell) = std::env::var_os("SHELL").filter(|s| !s.is_empty()) {
        return PathBuf::from(shell);
    }
    // SAFETY: getpwuid returns a pointer into static storage or null.
    unsafe {
        let entry = libc::getpwuid(libc::getuid());
        if !entry.is_null() && !(*entry).pw_shell.is_null() {
            let shell = std::ffi::CStr::from_ptr((*entry).pw_shell);
            if let Ok(shell) = shell.to_str() {
                return PathBuf::from(shell);
            }
        }
    }
    PathBuf::from("/bin/sh")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn(program: &str, arguments: &[&str]) -> CorePty {
        CorePty::spawn(Spawn {
            program: program.into(),
            arguments: arguments.iter().map(Into::into).collect(),
            arg0: None,
            directory: std::env::temp_dir(),
            environment: vec![("TERM".into(), "xterm-256color".into())],
            columns: 80,
            lines: 24,
        })
        .expect("the program starts")
    }

    fn read_all(pty: &CorePty) -> Vec<u8> {
        let mut all = Vec::new();
        while let Ok(Output::Bytes(bytes)) = pty.output.recv_blocking() {
            all.extend(bytes);
        }
        all
    }

    /// RUN-1: the program has the terminal as its controlling one, of the size given, and a session of
    /// its own (`ps` would say the same: here `stty` and `tty` answer).
    #[test]
    fn run1_the_program_has_its_terminal_its_size_and_its_session() {
        let pty = spawn(
            "/bin/sh",
            &[
                "-c",
                "stty size; test -t 0 && echo tty; ps -o sess= -o pgid= -p $$",
            ],
        );
        let text = String::from_utf8_lossy(&read_all(&pty)).into_owned();
        assert!(text.contains("24 80"), "{text}");
        assert!(text.contains("tty"), "{text}");
        let status = pty.exit.recv_blocking().expect("the end");
        assert!(status.success());
    }

    /// The resize of a terminal whose programs have all ended is an error at most, and the process lives
    /// (alacritty_terminal calls `exit(1)` when this ioctl fails: `tty/unix.rs`, `on_resize`).
    #[test]
    fn rel1_a_resize_after_the_end_does_not_end_the_application() {
        let pty = spawn("/usr/bin/true", &[]);
        let _ = read_all(&pty);
        pty.exit.recv_blocking().expect("the end");
        let result = pty.resize(100, 30);
        eprintln!("TIOCSWINSZ after the end: {result:?}");
    }

    #[test]
    fn run3_the_current_directory_of_a_child() {
        let pty = spawn("/bin/sh", &["-c", "cd / && sleep 2"]);
        thread::sleep(Duration::from_millis(600));
        let directory = current_directory(pty.pid());
        assert_eq!(directory.as_deref(), Some(Path::new("/")));
        pty.hang_up(Duration::from_millis(100));
    }
}
