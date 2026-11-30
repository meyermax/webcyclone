//! The checks of the probe, without a window: only bytes and processes.
//!
//! `PROBE_ROOT=<scratch dir> probe <scenario> <native|portable> [mode]`; scenarios: `checks`, `close`,
//! `abandon`, `halfline`, `badexec`, `stuck`, `speed`, `file`. The shell is `$SHELL` as a login shell with
//! `ZDOTDIR` in `$PROBE_ROOT/zdotdir`: the owner's own files of zsh are neither read nor written.
#![forbid(unsafe_code)]

use std::{
    ffi::OsString,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use webcyclone_stage3_pty_probe::{
    Output, Spawn, Terminal,
    native::NativeTerminal,
    portable::{PortableTerminal, WriterDrop},
    process::{self, Sig},
    user_shell,
};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let scenario = arguments.first().map_or("", String::as_str);
    let backend = arguments.get(1).map_or("native", String::as_str).to_owned();
    let mode = arguments.get(2).cloned().unwrap_or_default();
    let root =
        PathBuf::from(std::env::var_os("PROBE_ROOT").expect("PROBE_ROOT: a scratch directory"));
    let project = root.join("project");
    std::fs::create_dir_all(project.join("sub/dir")).expect("the project");
    std::fs::create_dir_all(root.join("zdotdir")).expect("ZDOTDIR");
    println!(
        "{scenario} {backend} {mode}: load {}",
        load().unwrap_or_default()
    );
    let probe = Probe {
        root,
        project,
        backend,
    };
    match scenario {
        "checks" => probe.checks(),
        "close" => probe.close(&mode),
        "abandon" => probe.abandon(&mode),
        "halfline" => probe.halfline(&mode),
        "badexec" => probe.badexec(),
        "stuck" => probe.stuck(),
        "wake" => probe.wake(),
        "speed" => probe.speed(&mode),
        "file" => make_file(&probe.root.join("file-100mb.txt")),
        _ => eprintln!("scenarios: checks close abandon halfline badexec stuck speed file"),
    }
}

struct Probe {
    root: PathBuf,
    project: PathBuf,
    backend: String,
}

/// The output of a terminal, collected by a thread of its own.
#[derive(Clone, Default)]
struct Screen(Arc<Mutex<ScreenState>>);

#[derive(Default)]
struct ScreenState {
    bytes: Vec<u8>,
    total: u64,
    first: Option<Instant>,
    closed: Option<Instant>,
    keep: bool,
}

impl Screen {
    fn collect(terminal: &dyn Terminal, keep: bool) -> Self {
        let screen = Screen::default();
        screen.0.lock().unwrap().keep = keep;
        let (output, copy) = (terminal.output().clone(), screen.clone());
        thread::spawn(move || {
            while let Ok(part) = output.recv_blocking() {
                let mut state = copy.0.lock().unwrap();
                match part {
                    Output::Bytes(bytes) => {
                        state.first.get_or_insert_with(Instant::now);
                        state.total += bytes.len() as u64;
                        if state.keep {
                            state.bytes.extend(bytes);
                        }
                    }
                    Output::Closed => {
                        state.closed = Some(Instant::now());
                        break;
                    }
                }
            }
            // The channel closed by `close()` ends the reading of the output too.
            copy.0
                .lock()
                .unwrap()
                .closed
                .get_or_insert_with(Instant::now);
        });
        screen
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap().bytes).into_owned()
    }

    /// Waits until `needle` is in the output after `from` bytes; the text after `from`.
    fn wait_for(&self, needle: &str, from: usize, timeout: Duration) -> Option<String> {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            let text = {
                let state = self.0.lock().unwrap();
                String::from_utf8_lossy(&state.bytes[from.min(state.bytes.len())..]).into_owned()
            };
            if text.contains(needle) {
                return Some(text);
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    }

    fn len(&self) -> usize {
        self.0.lock().unwrap().bytes.len()
    }
}

impl Probe {
    fn shell(&self) -> Spawn {
        Spawn {
            program: user_shell(),
            arguments: Vec::new(),
            login: true,
            directory: self.project.clone(),
            set: [
                ("TERM", "xterm-256color".to_owned()),
                ("COLORTERM", "truecolor".to_owned()),
                ("ZDOTDIR", self.root.join("zdotdir").display().to_string()),
                ("SHELL_SESSIONS_DISABLE", "1".to_owned()),
                ("LESSHISTFILE", "-".to_owned()),
                ("PROBE_ADDED", "yes".to_owned()),
            ]
            .into_iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect(),
            remove: [
                "PROBE_REMOVED",
                "TERM_PROGRAM",
                "TERM_PROGRAM_VERSION",
                "TMUX",
                "TMUX_PANE",
            ]
            .into_iter()
            .map(OsString::from)
            .collect(),
            columns: 100,
            lines: 30,
        }
    }

    fn program(&self, program: &str, arguments: &[&str]) -> Spawn {
        Spawn {
            program: program.into(),
            arguments: arguments.iter().map(OsString::from).collect(),
            login: false,
            ..self.shell()
        }
    }

    fn start(&self, spawn: &Spawn) -> std::io::Result<Box<dyn Terminal>> {
        self.start_with(spawn, WriterDrop::AtClose)
    }

    fn start_with(&self, spawn: &Spawn, drop: WriterDrop) -> std::io::Result<Box<dyn Terminal>> {
        Ok(match self.backend.as_str() {
            "portable" => Box::new(PortableTerminal::spawn(spawn, drop)?),
            _ => Box::new(NativeTerminal::spawn(spawn)?),
        })
    }

    /// The shell, ready for commands: the time to its first output and to the answer of the first command.
    fn ready_shell(&self) -> (Box<dyn Terminal>, Screen, Duration, Duration) {
        let started = Instant::now();
        let terminal = self.start(&self.shell()).expect("the shell starts");
        let screen = Screen::collect(&*terminal, true);
        // Nothing is written before the shell's own first output: the kernel echoes input at once.
        let first = wait_until(Duration::from_secs(10), || screen.0.lock().unwrap().first)
            .expect("the shell writes")
            - started;
        terminal.write(b"echo READY-$((40+2))\r".to_vec());
        screen
            .wait_for("READY-42", 0, Duration::from_secs(10))
            .expect("the shell answers");
        (terminal, screen, first, started.elapsed())
    }

    /// Item 2 of the task.
    fn checks(&self) {
        let (terminal, screen, first, ready) = self.ready_shell();
        let shell = terminal.pid();
        println!("start: first output {first:.1?}, the answer to the first command {ready:.1?}");
        let ask = |command: &str, mark: &str| -> String {
            let from = screen.len();
            terminal.write(format!("{command}; echo {mark}-$((1+1))\r").into_bytes());
            let text = screen
                .wait_for(&format!("{mark}-2"), from, Duration::from_secs(5))
                .unwrap_or_else(|| format!("(no answer to {command:?})"));
            text.lines()
                .skip(1)
                .take_while(|line| !line.contains(&format!("{mark}-2")))
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" | ")
        };
        let check = |name: &str, ok: bool, seen: &str| {
            println!("{} {name}: {seen}", if ok { "PASS" } else { "FAIL" });
        };

        let seen = ask(r#"echo "argv0=$0"; [[ -o login ]] && echo login-yes"#, "A");
        check(
            "a login shell (argv0 with a dash)",
            seen.contains("argv0=-") && seen.contains("login-yes"),
            &seen,
        );
        let seen = ask("ps -o pid=,pgid=,tpgid=,stat=,tty= -p $$; tty", "B");
        let fields: Vec<&str> = seen.split_whitespace().collect();
        let leader =
            fields.first() == fields.get(1) && fields.get(3).is_some_and(|s| s.contains('s'));
        check(
            "a session of its own, the terminal its controlling one (pid = pgid, stat s, a tty)",
            leader && seen.contains("/dev/ttys"),
            &seen,
        );
        let foreground = terminal.foreground();
        check(
            "tcgetpgrp of the master = the shell at the prompt",
            foreground == Some(shell),
            &format!("{foreground:?}, shell {shell}"),
        );

        // Ctrl+C takes `sleep` down and gives the foreground back to the shell.
        terminal.write(b"sleep 30\r".to_vec());
        let group = wait_until(Duration::from_secs(3), || {
            terminal.foreground().filter(|&g| g != shell)
        });
        terminal.write(vec![0x03]);
        let sent = Instant::now();
        let back = wait_until(Duration::from_secs(3), || {
            (terminal.foreground() == Some(shell)).then_some(())
        });
        let gone = group.is_some_and(|g| !wait_alive(g, Duration::from_secs(2)));
        check(
            "Ctrl+C: sleep in its own group in the foreground, gone, the shell in the foreground again",
            group.is_some() && back.is_some() && gone,
            &format!(
                "group of sleep {group:?}, the shell back after {:.1?}",
                sent.elapsed()
            ),
        );

        let seen = ask(
            r#"pwd; echo "added=$PROBE_ADDED removed=${PROBE_REMOVED-unset} term=$TERM program=${TERM_PROGRAM-unset}""#,
            "C",
        );
        let directory = self.project.canonicalize().unwrap();
        check(
            "the directory and the environment (a variable added, one taken out)",
            seen.contains(&directory.display().to_string())
                && seen.contains("added=yes removed=unset term=xterm-256color program=unset"),
            &seen,
        );

        // The directory of the foreground group, no shell integration (RUN-3).
        ask("cd sub/dir", "D");
        let timed = Instant::now();
        let current = process::current_directory(shell);
        let took = timed.elapsed();
        check(
            "the current directory of the shell after `cd sub/dir`",
            current.as_deref() == Some(&directory.join("sub/dir")),
            &format!("{current:?} in {took:.2?}"),
        );
        terminal.write(b"(cd .. && sleep 2)\r".to_vec());
        let group = wait_until(Duration::from_secs(3), || {
            terminal.foreground().filter(|&g| g != shell)
        });
        let current = group.and_then(process::current_directory);
        check(
            "the directory of the group in the foreground, a subshell in `..`",
            current.as_deref() == Some(&directory.join("sub")),
            &format!("group {group:?}: {current:?}"),
        );
        #[cfg(feature = "libproc")]
        {
            let timed = Instant::now();
            let other = group.and_then(process::current_directory_libproc);
            println!("     libproc: {other:?} in {:.2?}", timed.elapsed());
        }
        let mut times: Vec<Duration> = (0..50)
            .map(|_| {
                let timed = Instant::now();
                let _ = process::current_directory(shell);
                timed.elapsed()
            })
            .collect();
        times.sort();
        println!(
            "     current_directory, 50 calls: p50 {:.2?}, max {:.2?}",
            times[25], times[49]
        );
        wait_until(Duration::from_secs(4), || {
            (terminal.foreground() == Some(shell)).then_some(())
        });

        let seen = ask("stty size", "E");
        check("the size at the start", seen == "30 100", &seen);
        terminal.resize(120, 40).expect("TIOCSWINSZ");
        let seen = ask("stty size", "F");
        check("the size after resize(120, 40)", seen == "40 120", &seen);

        let timed = Instant::now();
        terminal.write(b"exit 3\r".to_vec());
        let took = timed.elapsed();
        let status = terminal.exit().recv_blocking().unwrap_or_default();
        let closed = wait_until(Duration::from_secs(3), || screen.0.lock().unwrap().closed);
        check(
            "`exit 3`: the code, the end of the output",
            status.contains('3') && closed.is_some(),
            &format!("{status:?}; write() returned in {took:.1?}"),
        );
        terminal.close();
        let threads = wait_until(Duration::from_secs(3), || {
            (terminal.threads() == 0).then_some(())
        });
        check(
            "after close(): no thread of the terminal",
            threads.is_some(),
            &format!("{} running", terminal.threads()),
        );
        drop(terminal);

        // REL-1: the shell crashes, the application does not.
        let (terminal, _screen, _, _) = self.ready_shell();
        terminal.write(b"kill -SEGV $$\r".to_vec());
        let status = terminal.exit().recv_blocking().unwrap_or_default();
        check(
            "`kill -SEGV $$`: the end is seen, the probe lives",
            status.contains("11") || status.to_lowercase().contains("segmentation"),
            &status,
        );
        drop(terminal);

        // A program, not a shell.
        let terminal = self
            .start(&self.program("/bin/sh", &["-c", "echo out; exit 7"]))
            .unwrap();
        let screen = Screen::collect(&*terminal, true);
        let status = terminal.exit().recv_blocking().unwrap_or_default();
        wait_until(Duration::from_secs(2), || screen.0.lock().unwrap().closed);
        check(
            "`sh -c 'echo out; exit 7'`",
            status.contains('7') && screen.text().contains("out"),
            &format!("{status:?}, output {:?}", screen.text()),
        );
        drop(terminal);

        let missing = Spawn {
            directory: self.root.join("no-such-directory"),
            ..self.program("/bin/pwd", &[])
        };
        match self.start(&missing) {
            Err(error) => check(
                "a directory that does not exist: an error",
                true,
                &error.to_string(),
            ),
            Ok(terminal) => {
                let screen = Screen::collect(&*terminal, true);
                let _ = terminal.exit().recv_blocking();
                wait_until(Duration::from_secs(2), || screen.0.lock().unwrap().closed);
                check(
                    "a directory that does not exist: an error",
                    false,
                    &format!("started, pwd printed {:?}", screen.text().trim()),
                );
            }
        }
        match self.start(&self.program("/no/such/program", &[])) {
            Err(error) => check(
                "a program that does not exist: an error",
                true,
                &error.to_string(),
            ),
            Ok(_) => check("a program that does not exist: an error", false, "started"),
        }
    }

    /// Item 3: a tab is closed. `mode`: `` or `trap` (the shell ignores SIGHUP).
    fn close(&self, mode: &str) {
        let (terminal, screen, _, _) = self.ready_shell();
        let shell = terminal.pid();
        if mode == "trap" {
            terminal.write(b"trap '' HUP\r".to_vec());
        }
        let base = if self.backend == "portable" {
            4310
        } else {
            4300
        };
        let from = screen.len();
        terminal.write(
            format!(
                "sleep {} & echo bg=$!; nohup sleep {} >/dev/null 2>&1 & echo nohup=$!; sleep {}\r",
                base + 1,
                base + 2,
                base + 3
            )
            .into_bytes(),
        );
        let text = screen
            .wait_for("nohup=", from, Duration::from_secs(3))
            .unwrap_or_default();
        let foreground = wait_until(Duration::from_secs(3), || {
            terminal.foreground().filter(|&g| g != shell)
        });
        let pid_of = |key: &str| -> Option<u32> {
            text.lines()
                .find_map(|line| line.trim().strip_prefix(key))
                .and_then(|v| v.trim().parse().ok())
        };
        let (background, nohup) = (pid_of("bg="), pid_of("nohup="));
        // As the terminal probe: the jobs are past their start (`nohup` ignores SIGHUP only once it runs).
        thread::sleep(Duration::from_millis(800));
        println!(
            "close: shell {shell}, background {background:?}, nohup {nohup:?}, foreground {foreground:?}"
        );
        let closing = Instant::now();
        terminal.close();
        let named = [
            ("shell", Some(shell)),
            ("background", background),
            ("foreground", foreground),
            ("nohup", nohup),
        ];
        let mut gone: Vec<Option<Duration>> = vec![None; named.len()];
        let mut threads_gone = None;
        while closing.elapsed() < Duration::from_millis(1500) {
            for (index, (_, pid)) in named.iter().enumerate() {
                if gone[index].is_none() && pid.is_some_and(|p| !process::is_alive(p)) {
                    gone[index] = Some(closing.elapsed());
                }
            }
            if threads_gone.is_none() && terminal.threads() == 0 {
                threads_gone = Some(closing.elapsed());
            }
            thread::sleep(Duration::from_millis(5));
        }
        for ((name, pid), gone) in named.iter().zip(&gone) {
            println!(
                "  {name:<10} {pid:?}: {}",
                gone.map_or("ALIVE after 1.5 s".to_owned(), |t| format!(
                    "gone after {t:.0?}"
                ))
            );
        }
        println!(
            "  threads: {}; output closed: {}",
            threads_gone.map_or(
                format!("{} still running after 1.5 s", terminal.threads()),
                |t| format!("none after {t:.0?}")
            ),
            screen
                .0
                .lock()
                .unwrap()
                .closed
                .map_or("no".to_owned(), |t| format!("after {:.0?}", t - closing)),
        );
        ps(&named.iter().filter_map(|(_, pid)| *pid).collect::<Vec<_>>());
        // Nothing of the probe stays behind.
        for (_, pid) in named {
            if let Some(pid) = pid.filter(|&p| process::is_alive(p)) {
                let _ = process::signal_group(pid, Sig::KILL);
                println!("  killed the leftover {pid}");
            }
        }
        if terminal.threads() > 0 {
            let left = wait_until(Duration::from_secs(2), || {
                (terminal.threads() == 0).then_some(())
            });
            println!(
                "  threads after the leftovers were killed: {}",
                if left.is_some() {
                    "none"
                } else {
                    "STILL RUNNING"
                }
            );
        }
    }

    /// The application ends without closing the terminal: `exit` (process::exit) or `wait` (killed with
    /// `kill -9` from outside: see scripts/abandon.sh).
    fn abandon(&self, mode: &str) {
        let (terminal, screen, _, _) = self.ready_shell();
        let shell = terminal.pid();
        let base = if self.backend == "portable" {
            4330
        } else {
            4320
        };
        let from = screen.len();
        terminal
            .write(format!("sleep {} & echo bg=$!; sleep {}\r", base + 1, base + 3).into_bytes());
        let text = screen
            .wait_for("bg=", from, Duration::from_secs(3))
            .unwrap_or_default();
        let foreground = wait_until(Duration::from_secs(3), || {
            terminal.foreground().filter(|&g| g != shell)
        });
        let background: Option<u32> = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("bg="))
            .and_then(|v| v.trim().parse().ok());
        println!(
            "PIDS {shell} {} {} {}",
            background.unwrap_or_default(),
            foreground.unwrap_or_default(),
            std::process::id()
        );
        std::io::stdout().flush().unwrap();
        if mode == "wait" {
            thread::sleep(Duration::from_secs(30));
        }
        std::process::exit(0);
    }

    /// The writer of portable-pty sends `\n` and VEOF when it is dropped. A command typed and not entered:
    /// does it run? `mode`: `drop` (the writer alone), `close`, `close-after` (the writer kept until the shell
    /// is waited for).
    fn halfline(&self, mode: &str) {
        let tries = if mode == "drop" { 3 } else { 10 };
        let mut ran = 0;
        for attempt in 0..tries {
            let marker = self
                .root
                .join(format!("ran-{}-{mode}-{attempt}", self.backend));
            let _ = std::fs::remove_file(&marker);
            let drop = if mode == "close-after" {
                WriterDrop::AfterTheEnd
            } else {
                WriterDrop::AtClose
            };
            let (portable, native) = match self.backend.as_str() {
                "portable" => (
                    Some(PortableTerminal::spawn(&self.shell(), drop).unwrap()),
                    None,
                ),
                _ => (None, Some(NativeTerminal::spawn(&self.shell()).unwrap())),
            };
            let terminal: &dyn Terminal = match (&portable, &native) {
                (Some(portable), _) => portable,
                (_, Some(native)) => native,
                _ => unreachable!(),
            };
            let screen = Screen::collect(terminal, true);
            terminal.write(b"echo READY-$((40+2))\r".to_vec());
            screen
                .wait_for("READY-42", 0, Duration::from_secs(10))
                .expect("ready");
            let from = screen.len();
            terminal.write(format!("touch {}", marker.display()).into_bytes());
            screen.wait_for("touch", from, Duration::from_secs(2));
            thread::sleep(Duration::from_millis(200));
            if mode == "drop" {
                // Nothing else is done to the terminal.
                let Some(portable) = &portable else { return };
                portable.drop_writer();
            } else {
                terminal.close();
            }
            thread::sleep(Duration::from_millis(800));
            let exists = marker.exists();
            ran += usize::from(exists);
            println!(
                "  try {attempt}: the typed command {}",
                if exists { "RAN" } else { "did not run" }
            );
            terminal.close();
            wait_until(Duration::from_secs(3), || {
                (terminal.threads() == 0).then_some(())
            });
        }
        println!(
            "halfline {} {mode}: the command ran {ran} of {tries} times",
            self.backend
        );
    }

    /// A program the system refuses to run after the crate's own checks (a Mach-O of another processor).
    fn badexec(&self) {
        let path = self.root.join("other-processor");
        // mach_header_64: magic, cputype PowerPC 64, subtype, MH_EXECUTE, no commands.
        let mut header = Vec::new();
        for word in [0xfeed_facf_u32, 0x0100_0012, 0, 2, 0, 0, 0, 0] {
            header.extend(word.to_le_bytes());
        }
        header.resize(4096, 0);
        std::fs::write(&path, header).unwrap();
        let _ = Command::new("chmod")
            .args(["+x", &path.display().to_string()])
            .status();
        let direct = Command::new(&path).status();
        println!("std::process::Command alone: {direct:?}");
        match self.start(&self.program(&path.display().to_string(), &[])) {
            Err(error) => println!("badexec {}: start refused: {error}", self.backend),
            Ok(terminal) => {
                let screen = Screen::collect(&*terminal, true);
                let status = terminal.exit().recv_blocking().unwrap_or_default();
                wait_until(Duration::from_secs(2), || screen.0.lock().unwrap().closed);
                println!(
                    "badexec {}: START SUCCEEDED; the end: {status:?}; output: {:?}",
                    self.backend,
                    screen.text().trim()
                );
            }
        }
    }

    /// Input to a program that reads nothing: `write` returns at once; does `close` end the writing thread?
    fn stuck(&self) {
        let (terminal, _screen, _, _) = self.ready_shell();
        terminal.write(b"sleep 30\r".to_vec());
        let shell = terminal.pid();
        wait_until(Duration::from_secs(3), || {
            terminal.foreground().filter(|&g| g != shell)
        });
        let line = format!(": {}\n", "x".repeat(61));
        let mut longest = Duration::ZERO;
        for _ in 0..(1024 * 1024 / line.len()) {
            let timed = Instant::now();
            terminal.write(line.clone().into_bytes());
            longest = longest.max(timed.elapsed());
        }
        thread::sleep(Duration::from_millis(300));
        println!(
            "stuck {}: 1 MiB queued to `sleep 30`, the longest write() {longest:.1?}",
            self.backend
        );
        let closing = Instant::now();
        terminal.close();
        let done = wait_until(Duration::from_secs(5), || {
            (terminal.threads() == 0).then_some(())
        });
        println!(
            "  after close(): {}; shell alive {}",
            done.map_or(
                format!("{} threads STILL RUNNING after 5 s", terminal.threads()),
                |_| format!("no threads after {:.0?}", closing.elapsed())
            ),
            process::is_alive(shell)
        );
    }

    /// The reading thread waits in `poll` for a program that writes nothing; the pipe wakes it (the writing one
    /// waits for input on a condition variable, `close` ends it).
    fn wake(&self) {
        let terminal = NativeTerminal::spawn(&self.program("/bin/sleep", &["30"])).unwrap();
        let _screen = Screen::collect(&terminal, false);
        thread::sleep(Duration::from_millis(300));
        let before = terminal.threads();
        let woken = Instant::now();
        terminal.wake_io();
        let done = wait_until(Duration::from_secs(3), || {
            (terminal.threads() == before - 1).then_some(())
        });
        println!(
            "wake: threads {before} -> {} {}; `sleep 30` alive {}",
            terminal.threads(),
            done.map_or("NOT WOKEN in 3 s".to_owned(), |_| format!(
                "after {:.1?}",
                woken.elapsed()
            )),
            process::is_alive(terminal.pid())
        );
        terminal.close();
        wait_until(Duration::from_secs(3), || {
            (terminal.threads() == 0).then_some(())
        });
        println!(
            "  after close(): {} threads, sleep alive {}",
            terminal.threads(),
            process::is_alive(terminal.pid())
        );
    }

    /// Item 5: `first` (the start of the shell, 10 times), `cat` (the file of 100 MB, 5 times), `yes` (3 s).
    fn speed(&self, mode: &str) {
        match mode {
            "first" => {
                let mut rows = Vec::new();
                for _ in 0..10 {
                    let (terminal, _screen, first, ready) = self.ready_shell();
                    rows.push((first, ready));
                    terminal.close();
                    wait_until(Duration::from_secs(3), || {
                        (terminal.threads() == 0).then_some(())
                    });
                }
                rows.sort();
                let firsts: Vec<String> = rows
                    .iter()
                    .map(|(f, _)| format!("{:.1}", f.as_secs_f64() * 1e3))
                    .collect();
                let readies: Vec<String> = rows
                    .iter()
                    .map(|(_, r)| format!("{:.1}", r.as_secs_f64() * 1e3))
                    .collect();
                println!("first output, ms (sorted): {}", firsts.join(" "));
                println!("answer to the first command, ms: {}", readies.join(" "));
            }
            "cat" => {
                let file = self.root.join("file-100mb.txt");
                for _ in 0..5 {
                    let started = Instant::now();
                    let terminal = self
                        .start(&self.program("/bin/cat", &[&file.display().to_string()]))
                        .unwrap();
                    let screen = Screen::collect(&*terminal, false);
                    let _ = terminal.exit().recv_blocking();
                    let closed =
                        wait_until(Duration::from_secs(30), || screen.0.lock().unwrap().closed)
                            .unwrap();
                    let total = screen.0.lock().unwrap().total;
                    let took = closed - started;
                    println!(
                        "cat 100 MB: {:.3} s, {} bytes, {:.0} MiB/s",
                        took.as_secs_f64(),
                        total,
                        total as f64 / 1048576.0 / took.as_secs_f64()
                    );
                }
            }
            _ => {
                let terminal = self.start(&self.program("/usr/bin/yes", &[])).unwrap();
                let screen = Screen::collect(&*terminal, false);
                wait_until(Duration::from_secs(3), || screen.0.lock().unwrap().first);
                let started = Instant::now();
                let at_start = screen.0.lock().unwrap().total;
                // The calls of the main thread while the output flows.
                let mut longest = Duration::ZERO;
                let mut calls = 0;
                while started.elapsed() < Duration::from_secs(3) {
                    let timed = Instant::now();
                    let _ = terminal.foreground();
                    let _ = terminal.resize(100 + (calls % 2) as u16, 30);
                    terminal.write(Vec::new());
                    longest = longest.max(timed.elapsed());
                    calls += 1;
                    thread::sleep(Duration::from_millis(10));
                }
                let total = screen.0.lock().unwrap().total - at_start;
                println!(
                    "yes, 3 s: {:.0} MiB/s; {calls} rounds of foreground + resize + write, the longest {longest:.1?}",
                    total as f64 / 1048576.0 / started.elapsed().as_secs_f64()
                );
                let closing = Instant::now();
                terminal.close();
                let done = wait_until(Duration::from_secs(5), || {
                    (terminal.threads() == 0).then_some(())
                });
                println!(
                    "  close(): {}",
                    done.map_or("threads STILL RUNNING".to_owned(), |_| format!(
                        "no threads after {:.0?}",
                        closing.elapsed()
                    ))
                );
            }
        }
    }
}

fn wait_until<T>(timeout: Duration, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + timeout;
    loop {
        if let Some(value) = probe() {
            return Some(value);
        }
        if Instant::now() >= end {
            return None;
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// Whether the process still lives after `timeout`.
fn wait_alive(pid: u32, timeout: Duration) -> bool {
    wait_until(timeout, || (!process::is_alive(pid)).then_some(())).is_none()
}

fn ps(pids: &[u32]) {
    let list: Vec<String> = pids.iter().map(u32::to_string).collect();
    let output = Command::new("ps")
        .args(["-o", "pid,ppid,pgid,stat,command", "-p", &list.join(",")])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    for line in output.lines() {
        println!("  ps: {line}");
    }
}

fn load() -> Option<String> {
    let output = Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The file of the terminal probe: 100 MB of lines of 100 characters, every tenth with colors.
fn make_file(path: &Path) {
    let mut file = Vec::with_capacity(100 * 1024 * 1024);
    let mut n = 0u64;
    while file.len() < 100 * 1024 * 1024 {
        n += 1;
        if n.is_multiple_of(10) {
            file.extend_from_slice(format!("\x1b[1;32m{n:>8}\x1b[0m \x1b[38;5;{}mconst value = compute(input, {n});\x1b[0m // Кириллица и ещё текст до конца строки xx\r\n", n % 256).as_bytes());
        } else {
            file.extend_from_slice(format!("{n:>8} export function name{n}(argument: string): number {{ return argument.length + {n}; }}  \r\n").as_bytes());
        }
    }
    std::fs::write(path, &file).unwrap();
    println!("{}: {} bytes", path.display(), file.len());
}
