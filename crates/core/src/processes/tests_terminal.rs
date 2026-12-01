//! The pseudoterminal of a process on real programs: `/bin/sh`, `/bin/zsh` with the files of a temporary
//! directory instead of the user's, and the tools of every Unix system (RUN-1, REL-1, SEC-2).

use std::{
    fs,
    os::unix::process::CommandExt as _,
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

/// Waits until a process runs the program: a job of `nohup` ignores `SIGHUP` only once `nohup` has become
/// the program it starts, and a tab closed before that ends the job as it would end `nohup` itself; a plain job
/// that is still the fork of its shell (`$!` is printed before the job runs its program) may lose the hang-up its
/// shell passes on and outlive the tab (seen under load, review C of stage 3).
fn runs(pid: &str, program: &str) {
    let began = Instant::now();
    loop {
        let name = std::process::Command::new("/bin/ps")
            .args(["-o", "comm=", "-p", pid])
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default();
        if name.rsplit('/').next() == Some(program) {
            return;
        }
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "{pid} runs {name:?}, not {program}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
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

/// The numbers a script printed as `pid-<number>-end`, in order; the echo of the typed line has `pid-$!-end`.
fn printed_numbers(screen: &str) -> Vec<String> {
    let numbers = screen.match_indices("pid-").filter_map(|(at, _)| {
        let rest = &screen[at + 4..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let ends = rest[digits.len()..].starts_with("-end");
        (!digits.is_empty() && ends).then_some(digits)
    });
    numbers.collect()
}

impl Fixture {
    /// Reads until the script printed `count` numbers ([`printed_numbers`]).
    fn read_numbers(&self, number: u32, count: usize) -> Vec<String> {
        let began = Instant::now();
        let mut screen = String::new();
        loop {
            let numbers = printed_numbers(&screen);
            if numbers.len() >= count {
                return numbers;
            }
            assert!(began.elapsed() < Duration::from_secs(10), "{screen:?}");
            match wait_for(self.processes.read(number), Duration::from_secs(10)) {
                Some(Ok(ProcessOutput::Standard(part))) => {
                    screen.push_str(&String::from_utf8_lossy(&part));
                }
                other => panic!("{other:?} before {count} numbers: {screen:?}"),
            }
        }
    }
}

/// Ends a process the test started and the tab let live, so that it does not outlive the test.
fn end_by_number(pid: &str) {
    let _ = std::process::Command::new("/bin/kill")
        .args(["-9", pid])
        .output();
}

/// REL-1, RUN-1: closing a tab, removing the contribution and quitting the application end a shell that
/// ignores `SIGHUP` and the program in its foreground: `SIGKILL` follows to their groups. A job in the
/// background that ignores it too is the user's, as `nohup` is, and lives on (docs/decisions/0063).
#[test]
fn rel1_a_shell_that_ignores_the_hang_up_and_its_foreground_end_with_the_tab() {
    for how in ["kill", "removal", "quit"] {
        let f = Fixture::new(&format!("hang-up-{how}"));
        let number = f.shell();
        f.type_text(
            number,
            "set +H\ntrap '' HUP TERM; sleep 30 & echo \"pid-$!-end\"; \
             /bin/sh -c 'echo \"pid-$$-end\"; exec sleep 40'\n",
        );
        let numbers = f.read_numbers(number, 2);
        let (background, foreground) = (numbers[0].clone(), numbers[1].clone());
        f.foreground_is(number, "sleep");
        assert!(is_alive(&foreground), "{how}: {foreground}");
        let began = Instant::now();
        match how {
            "kill" => f.processes.kill(number).unwrap(),
            "removal" => f.registry.withdraw_all("a").unwrap(),
            _ => wait(f.processes.quit()),
        }
        assert_eq!(f.read_to_end(number).1, None, "{how}");
        assert_gone(&foreground, how);
        let limit = match how {
            "quit" => Duration::from_millis(1000),
            _ => terminal::HANG_UP + Duration::from_millis(1000),
        };
        assert!(began.elapsed() < limit, "{how}: {:?}", began.elapsed());
        assert!(
            is_alive(&background),
            "{how}: a job in the background that ignores SIGHUP was killed"
        );
        end_by_number(&background);
    }
}

/// RUN-1, REL-1 (finding 5 of the review B): the jobs the user let go of outlive the tab, as in any
/// terminal — `nohup` in `sh`, `&!` and `disown` in `zsh` — while a plain job gets `SIGHUP` from its shell
/// and ends with the tab. The shell has 30 s to leave here, so that it always leaves by itself, however busy the
/// machine: one that does not leave in time is the case of `rel1_a_plain_job_ends_with_the_tab_when_its_shell_is_slow`
/// (review C of stage 3), where a job of `disown` gets `SIGHUP` from the core too.
#[test]
fn run1_rel1_the_jobs_the_user_let_go_of_outlive_the_tab() {
    let f = Fixture::new("let-go-sh");
    f.processes
        .set_timing(|timing| timing.hang_up = Duration::from_secs(30));
    let number = f.shell();
    f.type_text(
        number,
        "set +H\nnohup sleep 30 >/dev/null 2>&1 & echo \"pid-$!-end\"; sleep 31 & echo \"pid-$!-end\"\n",
    );
    let numbers = f.read_numbers(number, 2);
    let (nohup, plain) = (numbers[0].clone(), numbers[1].clone());
    for job in &numbers {
        runs(job, "sleep");
    }
    f.processes.kill(number).unwrap();
    assert_eq!(f.read_to_end(number).1, None);
    assert_gone(&plain, "a plain job of sh");
    // Every signal went before the end was read; a job that got one ends within this.
    std::thread::sleep(Duration::from_millis(300));
    let survived = is_alive(&nohup);
    end_by_number(&nohup);
    assert!(survived, "the job of nohup ended with the tab");

    let f = Fixture::new("let-go-zsh");
    f.processes
        .set_timing(|timing| timing.hang_up = Duration::from_secs(30));
    let number = f.start(f.command("/bin/zsh", &["-f", "-i"])).unwrap();
    f.type_text(
        number,
        "setopt NO_BANG_HIST\nsleep 31 &\necho \"pid-$!-end\"\nsleep 30 &!\necho \"pid-$!-end\"\n\
         sleep 32 &\ndisown\necho \"pid-$!-end\"\n",
    );
    // zsh passes SIGHUP to its running jobs except the last one it started (`$!`, `killrunjobs` of zsh): the
    // plain job comes first.
    let numbers = f.read_numbers(number, 3);
    // `$!` is printed right after the fork, before the job is `sleep`; a hang-up in between is lost (`runs`).
    for job in &numbers {
        runs(job, "sleep");
    }
    f.processes.kill(number).unwrap();
    assert_eq!(f.read_to_end(number).1, None);
    assert_gone(&numbers[0], "a plain job of zsh");
    std::thread::sleep(Duration::from_millis(300));
    let survived: Vec<bool> = numbers[1..].iter().map(|pid| is_alive(pid)).collect();
    for pid in &numbers[1..] {
        end_by_number(pid);
    }
    assert_eq!(
        survived,
        [true, true],
        "the jobs of &! and disown ended with the tab"
    );
}

/// REL-1 (finding 15 of the review B): `SIGKILL` after the hang-up goes only to the groups that are still in
/// the session of the terminal; a group number that is not there — as when a group ended and its number went
/// to a group of another session — is left alone.
#[test]
fn rel1_the_second_signal_goes_only_to_groups_still_in_the_session() {
    let f = Fixture::new("in-session");
    let number = f.shell();
    f.type_text(number, "set +H\necho \"pid-$$-end\"\n");
    let shell = f.read_number(number);
    let mut outside = std::process::Command::new("/bin/sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    let outside_group = outside.id();
    let shell_group: u32 = shell.parse().unwrap();
    let kept = terminal::in_session(shell_group, &[shell_group, outside_group]);
    let _ = std::process::Command::new("/bin/kill")
        .args(["-9", &outside_group.to_string()])
        .output();
    let _ = outside.wait();
    assert_eq!(
        kept,
        [shell_group],
        "a group of another session would get SIGKILL"
    );
    f.processes.kill(number).unwrap();
    assert_eq!(f.read_to_end(number).1, None);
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

/// RUN-1, REL-1 (review C of stage 3, the race of the hang-up; docs/decisions/0064): a plain job of a shell ends with
/// the tab also when the shell does not pass `SIGHUP` on in time — busy, or with a trap that takes long — and when
/// the application quits, with its short time: the core hangs up the groups of the session that are left. A job of
/// `nohup` ignores it and lives on.
#[test]
fn rel1_a_plain_job_ends_with_the_tab_when_its_shell_is_slow() {
    for how in ["kill", "removal", "quit"] {
        let f = Fixture::new(&format!("slow-shell-{how}"));
        let number = f.shell();
        f.type_text(
            number,
            "set +H\nnohup sleep 30 >/dev/null 2>&1 & echo \"pid-$!-end\"; sleep 31 & echo \"pid-$!-end\"; \
             trap 'sleep 30' HUP; echo \"pid-$$-end\"\n",
        );
        let numbers = f.read_numbers(number, 3);
        let (nohup, plain) = (numbers[0].clone(), numbers[1].clone());
        runs(&nohup, "sleep");
        runs(&plain, "sleep");
        match how {
            "kill" => f.processes.kill(number).unwrap(),
            "removal" => f.registry.withdraw_all("a").unwrap(),
            _ => wait(f.processes.quit()),
        }
        assert_eq!(f.read_to_end(number).1, None, "{how}");
        let plain_ended = {
            let began = Instant::now();
            while is_alive(&plain) && began.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(10));
            }
            !is_alive(&plain)
        };
        end_by_number(&plain);
        std::thread::sleep(Duration::from_millis(300));
        let survived = is_alive(&nohup);
        end_by_number(&nohup);
        assert!(
            plain_ended,
            "{how}: a plain job of a shell that did not pass SIGHUP in time outlived the terminal"
        );
        assert!(survived, "{how}: the job of nohup ended with the tab");
    }
}
