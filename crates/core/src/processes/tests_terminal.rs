//! The pseudoterminal of a process on real programs: `/bin/sh`, `/bin/zsh` with the files of a temporary
//! directory instead of the user's, and the tools of every Unix system (RUN-1, REL-1, SEC-2).

use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use super::*;
use crate::{
    api::processes::{EnvironmentVariable, ProcessCommand},
    call::Calls,
    point::TrustLevel,
    testing::{ThreadRuntime, plugin, process, wait},
};

const SHELL: &str = "a.shell";

struct Fixture {
    registry: Registry,
    trust: ProjectTrust,
    processes: SystemProcesses,
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("webcyclone-terminal-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("project/sub/dir")).unwrap();
        fs::create_dir_all(dir.join("home")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let registry = Registry::new();
        let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
        let paths = Arc::new(ProjectPaths::new(&dir.join("project")).unwrap());
        paths.find_real_root();
        let processes = SystemProcesses::new(registry.clone(), paths, trust.clone(), &*runtime);
        let shells = plugin("a", vec![process(SHELL).into()]);
        registry.register(shells, TrustLevel::BuiltIn).unwrap();
        Self {
            registry,
            trust,
            processes,
            dir,
        }
    }

    /// A program in a pseudoterminal of 100 × 30. The home and the files of zsh are the fixture's: the tests
    /// read and write nothing of the user's (`~/.zsh_history`, `~/.zshrc`).
    fn command(&self, program: &str, arguments: &[&str]) -> ProcessCommand {
        let mut command = ProcessCommand::new(program, arguments.iter().copied());
        command.terminal = Some(TerminalSize {
            columns: 100,
            rows: 30,
        });
        let home = self.dir.join("home").display().to_string();
        command.environment = vec![
            EnvironmentVariable::set("HOME", &home),
            EnvironmentVariable::set("ZDOTDIR", &home),
            EnvironmentVariable::set("PS1", "$ "),
        ];
        command
    }

    fn start(&self, command: ProcessCommand) -> Result<u32, ApiError> {
        wait(self.processes.start(SHELL.into(), command))
    }

    /// `/bin/sh` that reads commands from the terminal.
    fn shell(&self) -> u32 {
        self.start(self.command("/bin/sh", &[])).unwrap()
    }

    fn type_text(&self, number: u32, text: &str) {
        self.processes
            .write(number, text.as_bytes().to_vec())
            .unwrap();
    }

    /// Reads until the screen has `marker`; what was read, all of it. The error output is never there.
    fn read_until(&self, number: u32, marker: &str) -> String {
        let began = Instant::now();
        let mut screen = Vec::new();
        while !String::from_utf8_lossy(&screen).contains(marker) {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "no {marker:?} on the screen: {:?}",
                String::from_utf8_lossy(&screen)
            );
            match wait(self.processes.read(number)).unwrap() {
                ProcessOutput::Standard(part) => screen.extend(part),
                ProcessOutput::Error(part) => {
                    panic!("an error output: {}", String::from_utf8_lossy(&part))
                }
                ProcessOutput::Exited(code) => panic!(
                    "exited with {code:?} before {marker:?}: {:?}",
                    String::from_utf8_lossy(&screen)
                ),
            }
        }
        String::from_utf8_lossy(&screen).into_owned()
    }

    /// Everything until `exited`, and the code.
    fn read_to_end(&self, number: u32) -> (String, Option<i32>) {
        let mut screen = Vec::new();
        loop {
            match wait(self.processes.read(number)).unwrap() {
                ProcessOutput::Standard(part) => screen.extend(part),
                ProcessOutput::Error(part) => {
                    panic!("an error output: {}", String::from_utf8_lossy(&part))
                }
                ProcessOutput::Exited(code) => {
                    return (String::from_utf8_lossy(&screen).into_owned(), code);
                }
            }
        }
    }

    /// Waits until the group in the foreground is led by `program`; `$` is the shell itself, whatever its
    /// name (`/bin/sh` of macOS runs `bash`).
    fn foreground_is(&self, number: u32, program: &str) -> ForegroundGroup {
        let began = Instant::now();
        loop {
            let foreground = self.processes.foreground(number).unwrap();
            if let Some(foreground) = foreground
                && match program {
                    "$" => foreground.leader,
                    _ => foreground.program == program,
                }
            {
                return foreground;
            }
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "{program} is not in the foreground"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The result of a future that runs elsewhere, or `None` after `limit`.
fn wait_for<T>(future: impl std::future::Future<Output = T>, limit: Duration) -> Option<T> {
    use std::task::{Context, Poll, Wake, Waker};
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    let deadline = Instant::now() + limit;
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return Some(value);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        std::thread::park_timeout(left);
    }
}

fn is_alive(pid: &str) -> bool {
    let probe = std::process::Command::new("/bin/kill")
        .args(["-0", pid])
        .output();
    probe.is_ok_and(|output| output.status.success())
}

/// What outlives the end of a terminal: a process that is still there after 5 s.
fn assert_gone(pid: &str, how: &str) {
    let began = Instant::now();
    while is_alive(pid) {
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "{how}: {pid} outlived the terminal"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The number a script printed as `pid-<number>-end`; the echo of the typed line has `pid-$!-end`.
fn printed_number(screen: &str) -> Option<String> {
    screen.match_indices("pid-").find_map(|(at, _)| {
        let rest = &screen[at + 4..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let ends = rest[digits.len()..].starts_with("-end");
        (!digits.is_empty() && ends).then_some(digits)
    })
}

impl Fixture {
    /// Reads until the script printed a number ([`printed_number`]).
    fn read_number(&self, number: u32) -> String {
        let began = Instant::now();
        let mut screen = String::new();
        loop {
            if let Some(printed) = printed_number(&screen) {
                return printed;
            }
            assert!(began.elapsed() < Duration::from_secs(10), "{screen:?}");
            let read = self.processes.read(number);
            match wait_for(read, Duration::from_secs(10)) {
                Some(Ok(ProcessOutput::Standard(part))) => {
                    screen.push_str(&String::from_utf8_lossy(&part));
                }
                other => panic!("{other:?} before a number: {screen:?}"),
            }
        }
    }
}

/// RUN-1: a program with a `terminal` has a pseudoterminal of that size for its input and both outputs,
/// with the variables of a terminal, and is the leader of its session: the group in the foreground is its
/// own while it waits for a command.
#[test]
fn run1_a_shell_runs_in_a_pseudoterminal_of_its_size() {
    let f = Fixture::new("size");
    let number = f.shell();
    f.type_text(
        number,
        "stty size; [ -t 0 ] && [ -t 1 ] && [ -t 2 ] && echo is-a-tty; echo \"<$TERM|$COLORTERM|$TERM_PROGRAM>\"; \
         echo to-the-error >&2; echo do\"\"ne\n",
    );
    let screen = f.read_until(number, "done\r\n");
    assert!(screen.contains("30 100\r\n"), "{screen:?}");
    assert!(screen.contains("is-a-tty"), "{screen:?}");
    assert!(
        screen.contains("<xterm-256color|truecolor|WebCyclone>"),
        "{screen:?}"
    );
    assert!(screen.contains("to-the-error\r\n"), "{screen:?}");

    let foreground = f.foreground_is(number, "$");
    assert!(
        foreground.leader,
        "the shell leads the group in the foreground"
    );
    assert_eq!(
        foreground.directory.as_deref().map(std::path::Path::new),
        Some(f.dir.join("project").as_path()),
        "without a directory the program runs in the root of the project"
    );

    f.processes
        .resize(
            number,
            TerminalSize {
                columns: 120,
                rows: 40,
            },
        )
        .unwrap();
    f.type_text(number, "stty size; echo re\"\"sized\n");
    let screen = f.read_until(number, "resized\r\n");
    assert!(screen.contains("40 120\r\n"), "{screen:?}");

    f.type_text(number, "exit 3\n");
    let (_, code) = f.read_to_end(number);
    assert_eq!(code, Some(3));
    assert_eq!(
        f.processes.foreground(number).unwrap(),
        None,
        "after the end"
    );
    let error = f
        .processes
        .resize(
            number,
            TerminalSize {
                columns: 80,
                rows: 24,
            },
        )
        .unwrap_err();
    assert_eq!(error.code, "processes.not-running");
}

/// RUN-1, RUN-3: what runs in the foreground, where it is, and Ctrl+C, which the system makes a signal to
/// that group, not to the shell.
#[test]
fn run1_run3_the_group_in_the_foreground_its_program_and_its_directory() {
    let f = Fixture::new("foreground");
    let number = f.shell();
    f.type_text(number, "cd sub/dir && sleep 30\n");
    let sleeping = f.foreground_is(number, "sleep");
    assert!(!sleeping.leader, "a job is not the shell");
    let directory = f.dir.join("project/sub/dir");
    assert_eq!(
        sleeping.directory.as_deref().map(std::path::Path::new),
        Some(directory.as_path())
    );

    // Ctrl+C: the system ends the job, the shell waits for the next command.
    f.type_text(number, "\x03");
    let shell = f.foreground_is(number, "$");
    assert!(shell.leader);
    assert_eq!(
        shell.directory.as_deref().map(std::path::Path::new),
        Some(directory.as_path())
    );
    f.type_text(number, "exit\n");
    assert!(f.read_to_end(number).1.is_some());
}

/// RUN-1: the shell of the user is a login shell: `-zsh` is the first word of its command line. Its files
/// are the ones of a temporary directory here (`ZDOTDIR`, `HOME`).
#[test]
fn run1_a_login_shell_gets_its_dash() {
    let f = Fixture::new("login");
    let mut command = f.command("/bin/zsh", &[]);
    command.argv0 = Some("-zsh".into());
    let number = f.start(command).unwrap();
    f.type_text(
        number,
        "[[ -o login ]] && echo login-$0; print -r -- \"<$HISTFILE>\"; exit\n",
    );
    let (screen, code) = f.read_to_end(number);
    assert!(screen.contains("login--zsh"), "{screen:?}");
    let home = f.dir.join("home").display().to_string();
    if let Some(start) = screen.rfind("<")
        && let Some(end) = screen[start..].find('>')
    {
        let history = &screen[start + 1..start + end];
        assert!(
            history.is_empty() || history.starts_with(&home),
            "the history of the test is the fixture's: {history}"
        );
    }
    assert_eq!(code, Some(0));
}

/// RUN-1: the end of the input of a program in a terminal is what Ctrl+D is: `cat` reads what was typed,
/// then the end, and exits by itself.
#[test]
fn run1_the_end_of_the_input_of_a_terminal_is_ctrl_d() {
    let f = Fixture::new("end-of-input");
    let number = f.start(f.command("/bin/cat", &[])).unwrap();
    f.type_text(number, "строка 😀\n");
    f.processes.close_input(number).unwrap();
    let (screen, code) = f.read_to_end(number);
    // The terminal echoes what is typed, and `cat` prints it again.
    assert_eq!(screen.matches("строка 😀").count(), 2, "{screen:?}");
    assert_eq!(code, Some(0));
}

/// REL-1: what cannot start says why from `start`, it is not a process that ends at once: no directory, no
/// program, a program the system refuses to run.
#[test]
fn ag6_a_terminal_that_cannot_start_says_why() {
    let f = Fixture::new("cannot-start");
    let refused = f.dir.join("home/not-a-program");
    fs::write(&refused, "#!/bin/sh\necho never\n").unwrap();
    let cases = [
        (
            f.command(&refused.display().to_string(), &[]),
            "does not let",
        ),
        (f.command("/no/such/program", &[]), "no program"),
        (
            f.command("no-such-program-of-webcyclone", &[]),
            "no program",
        ),
        (
            ProcessCommand {
                directory: Some("no-such-directory".into()),
                ..f.command("/bin/sh", &[])
            },
            "no-such-directory",
        ),
    ];
    for (command, message) in cases {
        let program = command.program.clone();
        let error = f.start(command).unwrap_err();
        assert_eq!(error.code, "processes.cannot-start", "{program}: {error}");
        assert!(error.message.contains(message), "{program}: {error}");
    }
    assert_eq!(f.processes.running_count(), 0);
}

/// SEC-2: a program of a project that is not trusted does not start in a terminal either; the shell of the
/// user is not one.
#[test]
fn sec2_a_terminal_does_not_run_a_program_of_a_project_that_is_not_trusted() {
    let f = Fixture::new("untrusted");
    let tool = f.dir.join("project/tool");
    fs::write(&tool, "#!/bin/sh\necho tool\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    // The system may take seconds to let a new program run the first time while many others start, after
    // that it is quick (docs/plans/stage-2a/report-step-1-flaky-tests.md); that is not what is tested here.
    let warm_up = std::process::Command::new(&tool).output().unwrap();
    assert_eq!(warm_up.stdout, b"tool\n");
    let error = f.start(f.command("tool", &[])).unwrap_err();
    assert_eq!(error.code, "processes.cannot-start", "not in PATH: {error}");
    let error = f
        .start(f.command(&tool.display().to_string(), &[]))
        .unwrap_err();
    assert_eq!(error.code, "processes.untrusted");
    let number = f.shell();
    f.type_text(number, "exit 0\n");
    assert_eq!(f.read_to_end(number).1, Some(0));
    f.trust.set(true);
    let number = f
        .start(f.command(&tool.display().to_string(), &[]))
        .unwrap();
    assert!(f.read_to_end(number).0.contains("tool"));
}

/// REL-1, RUN-1: closing a tab, removing the contribution and quitting the application leave nothing of a
/// shell that ignores `SIGHUP`: `SIGKILL` follows, to its group and to the job in the foreground.
#[test]
fn rel1_a_shell_that_ignores_the_hang_up_and_its_children_do_not_outlive_the_end() {
    for how in ["kill", "removal", "quit"] {
        let f = Fixture::new(&format!("hang-up-{how}"));
        let number = f.shell();
        f.type_text(
            number,
            "set +H\ntrap '' HUP TERM; sleep 30 & echo \"pid-$!-end\"; sleep 40\n",
        );
        let grandchild = f.read_number(number);
        f.foreground_is(number, "sleep");
        assert!(is_alive(&grandchild), "{how}: {grandchild}");
        let began = Instant::now();
        match how {
            "kill" => f.processes.kill(number).unwrap(),
            "removal" => f.registry.withdraw_all("a").unwrap(),
            _ => wait(f.processes.quit()),
        }
        assert_eq!(f.read_to_end(number).1, None, "{how}");
        assert_gone(&grandchild, how);
        let limit = match how {
            "quit" => Duration::from_millis(1000),
            _ => terminal::HANG_UP + Duration::from_millis(1000),
        };
        assert!(began.elapsed() < limit, "{how}: {:?}", began.elapsed());
    }
}

/// REL-1: a shell that ends on `SIGHUP` takes along a child of its group that ignores it: the group gets
/// `SIGKILL` before the number of the shell is free.
#[test]
fn rel1_a_child_that_ignores_the_hang_up_goes_with_its_shell() {
    let f = Fixture::new("hang-up-child");
    let number = f.shell();
    f.type_text(
        number,
        "set +H\n(trap '' HUP; exec sleep 30) & echo \"pid-$!-end\"\n",
    );
    let child = f.read_number(number);
    assert!(is_alive(&child));
    let began = Instant::now();
    f.processes.kill(number).unwrap();
    assert_eq!(f.read_to_end(number).1, None);
    assert_gone(&child, "kill");
    assert!(
        began.elapsed() < terminal::HANG_UP,
        "the shell ended on SIGHUP, so its group did not wait for the second signal: {:?}",
        began.elapsed()
    );
}

/// AR-4: typing into a program that does not read waits for nobody, and a full pseudoterminal does not keep
/// the end back.
#[test]
fn ar4_typing_into_a_program_that_does_not_read_does_not_wait() {
    let f = Fixture::new("typing");
    let number = f.start(f.command("/bin/sleep", &["30"])).unwrap();
    let kilobyte = vec![b'x'; 1024];
    let began = Instant::now();
    for _ in 0..1024 {
        f.processes.write(number, kilobyte.clone()).unwrap();
    }
    assert!(
        began.elapsed() < Duration::from_millis(500),
        "{:?}",
        began.elapsed()
    );
    f.processes.kill(number).unwrap();
    assert_eq!(f.read_to_end(number).1, None);
}

/// RUN-1: a process without a pseudoterminal has no size and no foreground; a number nobody gave is not a
/// process.
#[test]
fn run1_only_a_process_with_a_terminal_has_a_size_and_a_foreground() {
    let f = Fixture::new("not-a-terminal");
    let mut plain = f.command("/bin/cat", &[]);
    plain.terminal = None;
    let number = f.start(plain).unwrap();
    let size = TerminalSize {
        columns: 100,
        rows: 30,
    };
    for error in [
        f.processes.resize(number, size).unwrap_err(),
        f.processes.foreground(number).unwrap_err(),
    ] {
        assert_eq!(error.code, "processes.not-a-terminal");
        assert_eq!(error.place, format!("process {number}"));
    }
    for error in [
        f.processes.resize(9999, size).unwrap_err(),
        f.processes.foreground(9999).unwrap_err(),
    ] {
        assert_eq!(error.code, "processes.not-running");
    }
    f.processes.kill(number).unwrap();
}

/// REL-1: a shell that crashes is a process that ended: its end comes without a code, and the service goes on
/// with the next one.
#[test]
fn rel1_a_shell_that_crashes_ends_without_a_code() {
    let f = Fixture::new("crash");
    let number = f.shell();
    f.type_text(number, "kill -SEGV $$\n");
    assert_eq!(f.read_to_end(number).1, None);
    let next = f.shell();
    f.type_text(next, "exit 5\n");
    assert_eq!(f.read_to_end(next).1, Some(5));
}
