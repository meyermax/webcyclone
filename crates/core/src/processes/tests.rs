//! The service on real processes: `/bin/sh` and the tools of every Unix system.

#![cfg(unix)]

use std::{
    fs,
    future::Future,
    path::{Path, PathBuf},
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use super::*;
use crate::{
    api::processes::{EnvironmentVariable, ProcessCommand},
    call::Calls,
    point::TrustLevel,
    testing::{ThreadRuntime, eventually, plugin, process, wait},
};

const SERVER: &str = "a.server";

struct Fixture {
    registry: Registry,
    trust: ProjectTrust,
    processes: SystemProcesses,
    paths: Arc<ProjectPaths>,
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "webcyclone-processes-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("project/bin")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let registry = Registry::new();
        let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
        let paths = Arc::new(ProjectPaths::new(&dir.join("project")).unwrap());
        paths.find_real_root();
        let processes =
            SystemProcesses::new(registry.clone(), paths.clone(), trust.clone(), &*runtime);
        let server = plugin("a", vec![process(SERVER).into()]);
        registry.register(server, TrustLevel::BuiltIn).unwrap();
        Self {
            registry,
            trust,
            processes,
            paths,
            dir,
        }
    }

    fn start(&self, program: &str, arguments: &[&str]) -> Result<u32, ApiError> {
        wait(
            self.processes
                .start(SERVER.into(), command(program, arguments)),
        )
    }

    fn shell(&self, script: &str) -> u32 {
        self.start("/bin/sh", &["-c", script]).unwrap()
    }

    fn read(&self, number: u32) -> Result<ProcessOutput, ApiError> {
        wait(self.processes.read(number))
    }

    /// Everything until `exited`: the standard output, the error output and the code.
    fn read_all(&self, number: u32) -> (Vec<u8>, Vec<u8>, Option<i32>) {
        let (mut standard, mut error) = (Vec::new(), Vec::new());
        loop {
            match self.read(number).unwrap() {
                ProcessOutput::Standard(part) => {
                    assert!(part.len() <= PART, "{}", part.len());
                    standard.extend(part);
                }
                ProcessOutput::Error(part) => {
                    assert!(part.len() <= PART, "{}", part.len());
                    error.extend(part);
                }
                ProcessOutput::Exited(code) => return (standard, error, code),
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn command(program: &str, arguments: &[&str]) -> ProcessCommand {
    ProcessCommand::new(program, arguments.iter().copied())
}

fn is_alive(pid: &str) -> bool {
    let probe = std::process::Command::new("/bin/kill")
        .args(["-0", pid])
        .output();
    probe.is_ok_and(|output| output.status.success())
}

/// Polls a future once with a waker that does nothing.
fn poll_once<F: Future>(future: &mut std::pin::Pin<&mut F>) -> Poll<F::Output> {
    future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn nav1_a_program_runs_with_its_arguments_environment_and_directory() {
    let f = Fixture::new("arguments");
    fs::create_dir_all(f.dir.join("project/каталог с пробелом")).unwrap();
    let mut command = command(
        "/bin/sh",
        &[
            "-c",
            "printf '%s|%s|%s' \"$1\" \"$WEBCYCLONE_TEST\" \"$(pwd)\"",
            "sh",
            "аргумент 😀",
        ],
    );
    command.environment = vec![EnvironmentVariable::set("WEBCYCLONE_TEST", "значение")];
    command.directory = Some("каталог с пробелом".into());
    let number = wait(f.processes.start(SERVER.into(), command)).unwrap();
    let (standard, error, code) = f.read_all(number);
    let expected = format!(
        "аргумент 😀|значение|{}",
        f.dir.join("project/каталог с пробелом").display()
    );
    assert_eq!(String::from_utf8(standard).unwrap(), expected);
    assert_eq!(error, b"");
    assert_eq!(code, Some(0));

    // Without a directory it runs in the real root.
    let number = f.shell("pwd; exit 3");
    let (standard, _, code) = f.read_all(number);
    let root = f.paths.real_root().unwrap().display().to_string();
    assert_eq!(String::from_utf8(standard).unwrap().trim(), root);
    assert_eq!(code, Some(3));
}

#[test]
fn nav1_what_is_written_reaches_the_process_in_order() {
    let f = Fixture::new("input");
    let number = f.start("/bin/cat", &[]).unwrap();
    let mut sent: Vec<u8> = Vec::new();
    for index in 0..2000 {
        let line = format!("строка {index} 😀\n");
        sent.extend(line.as_bytes());
        f.processes.write(number, line.into_bytes()).unwrap();
    }
    f.processes.close_input(number).unwrap();
    let (standard, _, code) = f.read_all(number);
    assert_eq!(standard, sent);
    assert_eq!(code, Some(0));

    let error = f.processes.write(number, b"late".to_vec()).unwrap_err();
    assert_eq!(error.code, "processes.not-running");
    assert_eq!(f.read(number).unwrap_err().code, "processes.ended");
}

#[test]
fn rel1_a_silent_error_output_does_not_stop_the_standard_one() {
    let f = Fixture::new("outputs");
    // A megabyte to each output, the error one first: the core keeps 256 KiB of each.
    let number = f.shell("head -c 1048576 /dev/zero >&2; head -c 1048576 /dev/zero; echo done >&2");
    let (standard, error, code) = f.read_all(number);
    assert_eq!(standard.len(), 1_048_576);
    assert_eq!(error.len(), 1_048_576 + 5);
    assert!(error.ends_with(b"done\n"));
    assert_eq!(code, Some(0));
}

#[test]
fn ar4_while_nobody_reads_the_process_waits_and_the_core_keeps_a_little() {
    let f = Fixture::new("kept");
    let number = f.shell("head -c 4194304 /dev/zero; echo done >&2");
    std::thread::sleep(Duration::from_millis(300));
    let child = f.inner().child(number).ok().unwrap();
    let kept = child.kept(0);
    assert!(kept <= KEPT, "{kept}");
    assert!(
        !child.has_ended(),
        "the process must wait while nobody reads"
    );
    let (standard, error, code) = f.read_all(number);
    assert_eq!(
        (standard.len(), error.as_slice(), code),
        (4_194_304, &b"done\n"[..], Some(0))
    );
}

#[test]
fn ar4_a_process_that_does_not_read_fills_the_queue_and_writing_does_not_wait() {
    let f = Fixture::new("queue");
    let number = f.shell("sleep 30");
    let megabyte = vec![b'x'; 1024 * 1024];
    let began = Instant::now();
    let mut accepted = 0;
    let error = loop {
        match f.processes.write(number, megabyte.clone()) {
            Ok(()) => accepted += megabyte.len(),
            Err(error) => break error,
        }
        assert!(accepted < 64 * 1024 * 1024, "the queue has no limit");
    };
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(error.code, "processes.queue-full");
    assert!(accepted > MAX_WAITING, "{accepted}");
    assert!(
        accepted <= MAX_WAITING + 2 * megabyte.len() + 1024 * 1024,
        "{accepted}"
    );

    let began = Instant::now();
    f.processes.kill(number).unwrap();
    assert!(began.elapsed() < Duration::from_millis(50));
    assert_eq!(f.read_all(number).2, None, "a killed process has no code");
    f.processes.kill(number).unwrap();
}

#[test]
fn rel1_a_process_killed_in_its_first_milliseconds_is_gone_without_a_hang() {
    let f = Fixture::new("early-kill");
    let began = Instant::now();
    for _ in 0..30 {
        let number = f.shell("echo $$; exec sleep 30");
        f.processes.kill(number).unwrap();
        let (standard, _, code) = f.read_all(number);
        assert_eq!(code, None);
        let pid = String::from_utf8(standard).unwrap();
        if !pid.trim().is_empty() {
            assert!(!is_alive(pid.trim()), "{pid}");
        }
    }
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn rel1_the_rest_of_the_output_of_a_killed_process_need_not_be_read() {
    let f = Fixture::new("killed-output");
    let number = f.shell("head -c 4194304 /dev/zero; sleep 30");
    eventually(|| {
        let child = f.inner().child(number).ok().unwrap();
        child.kept(0) >= KEPT
    });
    f.processes.kill(number).unwrap();
    let child = f.inner().child(number).ok().unwrap();
    eventually(|| child.has_ended());
    assert_eq!(child.kept(0), 0, "the core forgets it");
    assert_eq!(f.read(number).unwrap(), ProcessOutput::Exited(None));
}

#[test]
fn rel1_exited_comes_after_everything_also_when_a_grandchild_holds_the_pipe() {
    let f = Fixture::new("grandchild");
    let number = f.shell("(sleep 3) & echo last");
    let began = Instant::now();
    let (standard, _, code) = f.read_all(number);
    assert_eq!(standard, b"last\n");
    assert_eq!(code, Some(0));
    let waited = began.elapsed();
    assert!(
        waited >= PIPE_GRACE - Duration::from_millis(100),
        "{waited:?}"
    );
    assert!(waited < Duration::from_millis(2500), "{waited:?}");
}

#[test]
fn rel1_a_read_that_is_dropped_loses_nothing() {
    let f = Fixture::new("dropped-read");
    let number = f.shell("sleep 0.3; printf 'привет 😀'");
    for _ in 0..3 {
        let mut reading = pin!(f.processes.read(number));
        assert!(poll_once(&mut reading).is_pending());
    }
    let (standard, _, _) = f.read_all(number);
    assert_eq!(String::from_utf8(standard).unwrap(), "привет 😀");
}

#[test]
fn rel1_a_start_that_is_dropped_leaves_no_process() {
    let f = Fixture::new("dropped-start");
    let pid_file = f.dir.join("pid");
    let script = format!("echo $$ > '{}'; exec sleep 30", pid_file.display());
    {
        let mut starting = pin!(
            f.processes
                .start(SERVER.into(), command("/bin/sh", &["-c", &script]))
        );
        assert!(poll_once(&mut starting).is_pending());
    }
    // The signal may come before the shell writes the file: then there is nothing to look at.
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(3) {
        if let Ok(pid) = fs::read_to_string(&pid_file)
            && pid.ends_with('\n')
        {
            eventually(|| !is_alive(pid.trim()));
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(f.processes.running_count(), 0);
}

#[test]
fn sec2_a_program_of_a_project_that_is_not_trusted_does_not_run() {
    let f = Fixture::new("untrusted");
    let tool = f.dir.join("project/bin/tool");
    fs::write(&tool, "#!/bin/sh\necho tool\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    // The system may take seconds to let a new program run the first time while many others start, after
    // that it is quick (docs/plans/stage-2a/report-step-1-flaky-tests.md); that is not what is tested here.
    let warm_up = std::process::Command::new(&tool).output().unwrap();
    assert_eq!(warm_up.stdout, b"tool\n");
    let link = f.dir.join("link");
    std::os::unix::fs::symlink(f.dir.join("project"), &link).unwrap();
    let through_link = link.join("bin/tool");
    let mut by_path = command("tool", &[]);
    by_path.environment = vec![EnvironmentVariable::set(
        "PATH",
        f.dir.join("project/bin").display().to_string(),
    )];
    let names = [
        command("bin/tool", &[]),
        command(&tool.display().to_string(), &[]),
        command(&through_link.display().to_string(), &[]),
        by_path,
    ];
    for name in &names {
        let started = wait(f.processes.start(SERVER.into(), name.clone()));
        let error = started.unwrap_err();
        assert_eq!(error.code, "processes.untrusted", "{}", name.program);
    }
    assert_eq!(f.processes.running_count(), 0);

    f.trust.set(true);
    for name in names {
        let number = wait(f.processes.start(SERVER.into(), name)).unwrap();
        assert_eq!(f.read_all(number).0, b"tool\n");
    }
}

/// AG-6, SEC-2 (review B of stage 5, B2, docs/decisions/0104): every refusal of a project that is not trusted — a
/// program of the project, any program of a third-party plugin, a run in a terminal — says to ask the person to trust
/// the project: an agent, whose control API does not trust projects, can act on it; the command alone was a dead end.
#[test]
fn ag6_sec2_a_refusal_of_an_untrusted_project_says_to_ask_the_person() {
    let f = Fixture::new("untrusted-fix");
    let tool = f.dir.join("project/bin/tool");
    fs::write(&tool, "#!/bin/sh\necho tool\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let started = wait(f.processes.start(SERVER.into(), command("bin/tool", &[])));
    let refusals = [
        started.unwrap_err(),
        crate::untrusted_program("plugin acme.x, processes.start eslint"),
    ];
    for refused in refusals {
        assert_eq!(refused.code, "processes.untrusted", "{refused}");
        assert!(
            refused.fix.contains("ask the person to trust the project")
                && refused.fix.contains("only a person"),
            "{refused}"
        );
    }
}

#[test]
fn ag6_what_cannot_start_says_why() {
    let f = Fixture::new("cannot-start");
    for (process, program, code) in [
        ("a.other", "/bin/sh", "processes.unknown"),
        (SERVER, "/no/such/program", "processes.cannot-start"),
        (
            SERVER,
            "no-such-program-of-webcyclone",
            "processes.cannot-start",
        ),
        (SERVER, "", "processes.cannot-start"),
    ] {
        let started = wait(f.processes.start(process.into(), command(program, &[])));
        let error = started.unwrap_err();
        assert_eq!(error.code, code, "{program}: {error}");
        assert!(error.place.contains(process), "{error}");
    }
    let mut command = command("/bin/sh", &[]);
    command.directory = Some("no-such-directory".into());
    let error = wait(f.processes.start(SERVER.into(), command)).unwrap_err();
    assert_eq!(error.code, "processes.cannot-start");
    assert!(error.message.contains("no-such-directory"), "{error}");

    for error in [
        f.processes.write(99, Vec::new()).unwrap_err(),
        f.processes.kill(99).unwrap_err(),
        f.processes.close_input(99).unwrap_err(),
        f.read(99).unwrap_err(),
    ] {
        assert_eq!(error.code, "processes.not-running", "{error}");
    }
}

#[test]
fn rel1_the_process_of_a_contribution_that_is_removed_gets_its_input_closed_then_a_signal() {
    let f = Fixture::new("removed");
    // One ends when its input is closed, the other does not.
    let polite = f.start("/bin/cat", &[]).unwrap();
    let stubborn = f.shell("trap '' TERM; cat; exec sleep 30");
    std::thread::sleep(Duration::from_millis(60));
    let began = Instant::now();
    f.registry.withdraw_all("a").unwrap();
    assert_eq!(f.read_all(polite).2, Some(0));
    assert_eq!(f.read_all(stubborn).2, None);
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn rel1_quitting_ends_every_process_and_starts_none() {
    let f = Fixture::new("quit");
    let polite = f.start("/bin/cat", &[]).unwrap();
    let stubborn = f.shell("cat; exec sleep 30");
    std::thread::sleep(Duration::from_millis(60));
    let began = Instant::now();
    wait(f.processes.quit());
    assert!(
        began.elapsed() < Duration::from_millis(1000),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(f.processes.running_count(), 0);
    assert_eq!(f.read_all(polite).2, Some(0));
    assert_eq!(f.read_all(stubborn).2, None);
    let error = f.start("/bin/sh", &[]).unwrap_err();
    assert_eq!(error.code, "processes.cannot-start");
}

impl Fixture {
    fn inner(&self) -> &Inner {
        &self.processes.inner
    }
}

#[test]
fn ar4_the_name_of_a_program_is_found_in_the_absolute_directories_of_path() {
    let dir = std::env::temp_dir().join(format!("webcyclone-path-{}", std::process::id()));
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/tool"), "").unwrap();
    let path = std::env::join_paths([Path::new("relative"), &dir.join("none"), &dir.join("bin")]);
    let found = find_in_path("tool", &path.unwrap());
    assert_eq!(found, Some(dir.join("bin/tool")));
    // `src/lib.rs` is there from the directory of the crate, where the tests run.
    assert!(Path::new("src/lib.rs").is_file());
    let relative = std::env::join_paths([Path::new("src")]).unwrap();
    assert_eq!(find_in_path("lib.rs", &relative), None);
    // An empty directory is the current one for the system; `Cargo.toml` is there.
    assert!(Path::new("Cargo.toml").is_file());
    let empty = std::ffi::OsString::from(format!(":{}:", dir.join("none").display()));
    assert_eq!(find_in_path("Cargo.toml", &empty), None);
    fs::remove_dir_all(dir).unwrap();
}

/// Reads the standard output until it has a whole line: the number of a process the script printed.
fn first_line(f: &Fixture, number: u32) -> String {
    let mut line = Vec::new();
    while !line.ends_with(b"\n") {
        match f.read(number).unwrap() {
            ProcessOutput::Standard(part) => line.extend(part),
            ProcessOutput::Error(part) => panic!("{}", String::from_utf8_lossy(&part)),
            ProcessOutput::Exited(code) => panic!("exited with {code:?} before a line"),
        }
    }
    String::from_utf8(line).unwrap().trim().to_owned()
}

/// What a test sees of a grandchild that outlives the process: a `sleep` with the parent of every orphan.
fn assert_gone(pid: &str, how: &str) {
    let began = Instant::now();
    while is_alive(pid) {
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "{how}: the grandchild {pid} outlived the process; its group was not ended"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// GIT-5, REL-1: what the program started does not outlive it: a `git` that is killed takes its `ssh`
/// along (docs/plans/stage-3/report-step-1-git.md, 1.5). The kill, the removal of the contribution and
/// the quit end the whole group.
#[test]
fn git5_a_grandchild_does_not_outlive_the_end_of_the_process() {
    // `trap` keeps the shell from ending when its input is closed: only the signal ends it.
    let script = "trap '' TERM HUP; sleep 30 & echo $!; wait";
    for how in ["kill", "removal", "quit"] {
        let f = Fixture::new(&format!("group-{how}"));
        let number = f.shell(script);
        let grandchild = first_line(&f, number);
        assert!(is_alive(&grandchild), "{how}: {grandchild}");
        let began = Instant::now();
        match how {
            "kill" => f.processes.kill(number).unwrap(),
            "removal" => f.registry.withdraw_all("a").unwrap(),
            _ => wait(f.processes.quit()),
        }
        assert_eq!(f.read_all(number).2, None, "{how}");
        assert_gone(&grandchild, how);
        // Nothing waited for a pipe that the grandchild held.
        assert!(began.elapsed() < PIPE_GRACE, "{how}: {:?}", began.elapsed());
    }
}

/// GIT-5: the environment of the application loses what the program must not see, such as the
/// `GIT_DIR` of a hook the application was started from; the changes are made in order.
#[test]
fn git5_a_variable_of_the_environment_is_removed() {
    let f = Fixture::new("environment");
    let mut command = command(
        "/bin/sh",
        &[
            "-c",
            "printf '%s|%s|%s' \"${HOME-none}\" \"${WEBCYCLONE_A-none}\" \"${WEBCYCLONE_B-none}\"",
        ],
    );
    assert!(std::env::var_os("HOME").is_some(), "the test needs a HOME");
    command.environment = vec![
        EnvironmentVariable::remove("HOME"),
        EnvironmentVariable::set("WEBCYCLONE_A", "a"),
        EnvironmentVariable::remove("WEBCYCLONE_A"),
        EnvironmentVariable::remove("WEBCYCLONE_B"),
        EnvironmentVariable::set("WEBCYCLONE_B", "b"),
    ];
    let number = wait(f.processes.start(SERVER.into(), command)).unwrap();
    let (standard, error, code) = f.read_all(number);
    assert_eq!(String::from_utf8_lossy(&error), "");
    assert_eq!(String::from_utf8(standard).unwrap(), "none|none|b");
    assert_eq!(code, Some(0));

    // Without `PATH` a name is found nowhere.
    let mut by_name = command_by_name("sh");
    by_name.environment = vec![EnvironmentVariable::remove("PATH")];
    let error = wait(f.processes.start(SERVER.into(), by_name)).unwrap_err();
    assert_eq!(error.code, "processes.cannot-start");
    assert_eq!(
        error.message,
        "there is no program `sh` in the directories of PATH"
    );
}

fn command_by_name(name: &str) -> ProcessCommand {
    command(name, &["-c", "true"])
}

/// RUN-1: a login shell is `-zsh` on its command line.
#[test]
fn run1_a_program_gets_the_first_word_it_is_given() {
    let f = Fixture::new("argv0");
    let mut command = command("/bin/sh", &[]);
    command.argv0 = Some("webcyclone-shell".into());
    let number = wait(f.processes.start(SERVER.into(), command)).unwrap();
    f.processes
        .write(number, b"printf '%s' \"$0\"\n".to_vec())
        .unwrap();
    f.processes.close_input(number).unwrap();
    let (standard, _, code) = f.read_all(number);
    assert_eq!(String::from_utf8(standard).unwrap(), "webcyclone-shell");
    assert_eq!(code, Some(0));
}

/// REL-1, GIT-5 (review A, findings 3 and 4): the end of a process that is not a terminal is `SIGTERM` to its
/// group first, so that a program such as `git` removes its locks, and `SIGKILL` after: by `kill`, by the
/// removal of the contribution and when the application quits.
#[test]
fn rel1_a_process_gets_sigterm_first_and_cleans_up() {
    for how in ["kill", "removal", "quit"] {
        let f = Fixture::new(&format!("term-{how}"));
        // The order of the signals is the point here, not their times: a busy machine does not run the trap in
        // 30 ms (`rel1_git5_a_process_to_finish_has_the_time_to_clean_up_after_sigterm` has the times).
        f.processes.set_timing(|timing| {
            timing.term_grace = Duration::from_secs(10);
            timing.quit_term_grace = Duration::from_secs(10);
        });
        let cleaned = f.dir.join("cleaned");
        let script = format!(
            "trap 'touch {}; exit 0' TERM; echo started; while :; do sleep 0.05; done",
            cleaned.display()
        );
        let number = f.shell(&script);
        assert_eq!(
            f.read(number).unwrap(),
            ProcessOutput::Standard(b"started\n".to_vec())
        );
        match how {
            "kill" => f.processes.kill(number).unwrap(),
            "removal" => f.registry.withdraw_all("a").unwrap(),
            _ => wait(f.processes.quit()),
        }
        assert_eq!(f.read_all(number).2, None, "{how}: ended by a signal");
        assert!(
            cleaned.exists(),
            "{how}: the process got SIGTERM and cleaned up before it ended"
        );
    }
}

/// REL-1, GIT-5 (review A, finding 4): a process a plugin asked to let finish is listed with what it does until
/// it ends, and the future of `finishing` completes then; a terminal is never listed.
#[test]
fn rel1_a_process_to_finish_is_listed_until_it_ends() {
    use crate::api::texts::Message;
    let f = Fixture::new("finishing");
    let number = f.shell("read line; echo done");
    let other = f.shell("read line");
    f.processes
        .finish_before_leaving(number, Message::new("progress.checkout"))
        .unwrap();
    let (finishing, ended) = f.processes.finishing();
    assert_eq!(
        finishing,
        [Finishing {
            plugin: "a".into(),
            doing: Message::new("progress.checkout"),
        }],
        "only the one that was asked for"
    );
    f.processes.write(number, b"go\n".to_vec()).unwrap();
    wait(ended);
    assert!(f.processes.finishing().0.is_empty(), "it has ended");
    f.processes.kill(other).unwrap();
    assert_eq!(
        f.processes
            .finish_before_leaving(99, Message::new("x"))
            .unwrap_err()
            .code,
        "processes.not-running"
    );
}

/// REL-1, GIT-5 (review C of stage 3, the race of `index.lock`; docs/decisions/0064): a process that a plugin asked
/// to let finish — every write of `git` — gets the time to clean up after `SIGTERM` before `SIGKILL`, also on a busy
/// machine and when the application quits: a program that removes its lock a second after `SIGTERM` (as `git`
/// under load, its filters, its hooks) leaves none behind, and ends by itself. Nobody waits for that time: the
/// signal goes at once and the caller goes on.
///
/// The program has only commands of the shell: a program it started could wait seconds for its `exec` on this kind
/// of machine. `read -t 1` from a pipe nobody writes to is its second.
#[test]
fn rel1_git5_a_process_to_finish_has_the_time_to_clean_up_after_sigterm() {
    use crate::api::texts::Message;
    for how in ["kill", "removal", "quit"] {
        let f = Fixture::new(&format!("cleans-{how}"));
        let cleaned = f.dir.join("cleaned");
        let pipe = f.dir.join("pipe");
        let made = std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap();
        assert!(made.success(), "mkfifo");
        let script = format!(
            "trap 'read -t 1 second <> \"{pipe}\"; : > \"{cleaned}\"; exit 0' TERM; echo started; \
             while :; do read -t 1 second <> \"{pipe}\"; done",
            pipe = pipe.display(),
            cleaned = cleaned.display()
        );
        let number = f.shell(&script);
        assert_eq!(
            f.read(number).unwrap(),
            ProcessOutput::Standard(b"started\n".to_vec())
        );
        f.processes
            .finish_before_leaving(number, Message::new("progress.writing"))
            .unwrap();
        let began = Instant::now();
        match how {
            "kill" => f.processes.kill(number).unwrap(),
            "removal" => f.registry.withdraw_all("a").unwrap(),
            _ => drop(f.processes.quit()),
        }
        assert!(
            began.elapsed() < Duration::from_millis(100),
            "{how}: the caller waited for the end: {:?}",
            began.elapsed()
        );
        let _ = f.read_all(number);
        assert!(
            cleaned.exists(),
            "{how}: SIGKILL came before the process removed its lock a second after SIGTERM"
        );
    }
}

/// REL-1, PL-12 (review B, finding 3): a process of a third-party plugin that asked to finish before leaving and
/// does not end on `SIGTERM` does not outlive the application: when it quits, the process gets the soft signal at
/// once and the hard one within the time GPUI gives the quit, not the 5 s of a built-in `git`.
#[test]
fn rel1_pl12_a_process_of_a_third_party_plugin_that_was_to_finish_ends_with_the_quit() {
    use crate::api::texts::Message;
    let f = Fixture::new("third-party-finishing");
    let tool = plugin("acme.keeper", vec![process("acme.keeper.proc").into()]);
    f.registry.register(tool, TrustLevel::ThirdParty).unwrap();
    // A third-party plugin runs no program in a project that is not trusted, and only the programs a person
    // allowed (docs/decisions/0084).
    f.trust.set(true);
    let granted = crate::api::manifest::Permissions {
        processes: vec!["/bin/sh".into()],
        ..Default::default()
    };
    f.registry.set_granted("acme.keeper", granted);
    let mut command = command(
        "/bin/sh",
        &[
            "-c",
            "trap '' TERM; echo started; while :; do sleep 0.05; done",
        ],
    );
    command.environment = Vec::new();
    let number = wait(f.processes.start("acme.keeper.proc".into(), command)).unwrap();
    assert_eq!(
        f.read(number).unwrap(),
        ProcessOutput::Standard(b"started\n".to_vec())
    );
    f.processes
        .finish_before_leaving(number, Message::new("progress.writing"))
        .unwrap();
    let began = Instant::now();
    wait(f.processes.quit());
    let ended = began.elapsed();
    assert!(
        ended < Duration::from_millis(1000),
        "a process of a third-party plugin that ignores SIGTERM kept the quit waiting {ended:?}: it would \
         outlive the application, which gives its end 200 ms"
    );
}

/// PL-16, REL-1: a third-party plugin that a person allowed a program does not start it without end: the one past the
/// limit is refused, and there is room again once one has ended.
#[test]
fn s7_pl16_a_third_party_plugin_runs_a_limited_number_of_programs_at_once() {
    let f = Fixture::new("too-many-programs");
    let listener = crate::api::listeners::ProjectListener {
        file_changes: false,
    };
    let mut tool = plugin(
        "acme.many",
        vec![process("acme.many.proc").into(), listener.into()],
    );
    let (tell, told) = std::sync::mpsc::channel::<String>();
    tool.handlers = crate::testing::handlers(move |event| {
        let _ = tell.send(event);
        std::future::ready(Ok(()))
    });
    f.registry.register(tool, TrustLevel::ThirdParty).unwrap();
    f.trust.set(true);
    let granted = crate::api::manifest::Permissions {
        processes: vec!["/bin/cat".into()],
        ..Default::default()
    };
    f.registry.set_granted("acme.many", granted);
    let start = || {
        let mut command = command("/bin/cat", &[]);
        command.environment = Vec::new();
        wait(f.processes.start("acme.many.proc".into(), command)).map_err(|error| error.code)
    };
    let started: Vec<_> = (0..MAX_PROCESSES).map(|_| start().unwrap()).collect();
    assert_eq!(start(), Err("processes.too-many".to_owned()));
    f.processes.close_input(started[0]).unwrap();
    // It is gone, and nobody read what it said: the plugin that hears it may start the next one at once.
    let ended = format!("Process({}) ended", started[0]);
    let mut events = std::iter::from_fn(|| told.recv_timeout(Duration::from_secs(20)).ok());
    assert!(events.any(|event| event.starts_with(&ended)), "{ended}");
    start().expect("the turn of the one that is gone");
    assert_eq!(start(), Err("processes.too-many".to_owned()));
    // A built-in plugin has no such limit: git and a test run at once are the work of the person.
    wait(f.processes.quit());
}

/// The names of the variables a process got, by `/usr/bin/env`, which prints its environment as it is.
fn environment_of(
    f: &Fixture,
    process: &str,
    changes: Vec<EnvironmentVariable>,
) -> Vec<(String, String)> {
    let mut command = command("/usr/bin/env", &[]);
    command.environment = changes;
    let number = wait(f.processes.start(process.into(), command)).unwrap();
    let (standard, error, code) = f.read_all(number);
    assert_eq!(String::from_utf8_lossy(&error), "");
    assert_eq!(code, Some(0));
    let text = String::from_utf8(standard).unwrap();
    let lines = text.lines().filter_map(|line| line.split_once('='));
    lines
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// PL-12, SEC-1: a process of a third-party plugin gets of the environment of the application only the
/// variables a program needs, then the changes of its command; a built-in plugin gets all of it, as before.
#[test]
fn pl12_a_process_of_a_third_party_plugin_gets_a_clean_environment() {
    let f = Fixture::new("clean-environment");
    // A third-party plugin runs no program in a project that is not trusted (docs/decisions/0084).
    f.trust.set(true);
    let tool = plugin("acme.tool", vec![process("acme.tool.lint").into()]);
    f.registry.register(tool, TrustLevel::ThirdParty).unwrap();
    // A person allowed the program: the core ends a process whose program is not allowed (docs/decisions/0084).
    let granted = crate::api::manifest::Permissions {
        processes: vec!["/usr/bin/env".into()],
        ..Default::default()
    };
    f.registry.set_granted("acme.tool", granted);
    // A variable of the application that is not for third-party programs, such as a token.
    let (secret, _) = std::env::vars()
        .find(|(name, _)| !KEPT_VARIABLES.contains(&name.as_str()))
        .expect("the test process has a variable besides the kept ones");
    let built_in = environment_of(&f, SERVER, Vec::new());
    assert!(
        built_in.iter().any(|(name, _)| *name == secret),
        "a built-in plugin gets {secret}"
    );

    let changes = vec![
        EnvironmentVariable::set("ACME_MODE", "strict"),
        EnvironmentVariable::remove("SHELL"),
    ];
    let third_party = environment_of(&f, "acme.tool.lint", changes);
    for (name, _) in &third_party {
        assert!(
            KEPT_VARIABLES.contains(&name.as_str()) || name == "ACME_MODE",
            "a third-party program got {name}: {third_party:?}"
        );
    }
    assert!(
        third_party.contains(&("ACME_MODE".into(), "strict".into())),
        "its own change"
    );
    assert!(
        !third_party.iter().any(|(name, _)| name == "SHELL"),
        "its own removal"
    );
    let path = std::env::var("PATH").unwrap();
    assert!(
        third_party.contains(&("PATH".into(), path)),
        "what a program needs to run"
    );
}

/// SEC-1, PL-12 (docs/decisions/0090): a program of a third-party plugin is found in the PATH of the shell of the
/// user — where `terminals.run` finds it too — and gets that PATH; a built-in plugin looks in the PATH of the
/// application, as before; a program that is not there is `processes.cannot-start` that says where it was looked for.
#[test]
fn sec1_pl12_a_program_of_a_third_party_plugin_is_found_in_the_path_of_the_user() {
    use std::os::unix::fs::PermissionsExt as _;

    let f = Fixture::new("user-path");
    f.trust.set(true);
    let home = f.dir.join("home");
    fs::create_dir_all(home.join("person-bin")).unwrap();
    let tool = home.join("person-bin/acme-tool");
    fs::write(&tool, "#!/bin/sh\nprintf 'PATH=%s\\n' \"$PATH\"\n").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        home.join(".zshrc"),
        "export PATH=\"$HOME/person-bin:$PATH\"\n",
    )
    .unwrap();
    let home_text = home.display().to_string();
    let changes = vec![
        ("HOME".to_owned(), Some(home_text.clone())),
        ("ZDOTDIR".to_owned(), Some(home_text)),
    ];
    let user_path = crate::user_path::UserPath::of_shell(
        "/bin/zsh",
        changes,
        &home,
        crate::user_path::READ_LIMIT,
    );
    let processes = f.processes.clone().with_user_path(user_path);
    third_party(&f, &["acme-tool", "acme-missing"]);
    let number = wait(processes.start("acme.tool.run".into(), command("acme-tool", &[]))).unwrap();
    let (standard, _, code) = f.read_all(number);
    assert_eq!(code, Some(0));
    let person_bin = format!("PATH={}/person-bin:", home.display());
    let said = String::from_utf8_lossy(&standard);
    assert!(
        said.starts_with(&person_bin),
        "the PATH of the user: {said}"
    );

    let error = f.start("acme-tool", &[]).unwrap_err();
    assert_eq!(
        error.code, "processes.cannot-start",
        "a built-in plugin looks in the PATH of the application"
    );
    assert!(!error.message.contains("shell"), "{error}");
    let missing = wait(processes.start("acme.tool.run".into(), command("acme-missing", &[])));
    let error = missing.unwrap_err();
    assert_eq!(error.code, "processes.cannot-start");
    assert!(error.message.contains("the PATH of /bin/zsh"), "{error}");
}

/// Registers a third-party plugin `acme.tool` with the process `acme.tool.run`, allowed to run `programs`.
fn third_party(f: &Fixture, programs: &[&str]) {
    let tool = plugin("acme.tool", vec![process("acme.tool.run").into()]);
    f.registry.register(tool, TrustLevel::ThirdParty).unwrap();
    let granted = crate::api::manifest::Permissions {
        processes: programs
            .iter()
            .map(|program| (*program).to_owned())
            .collect(),
        ..Default::default()
    };
    f.registry.set_granted("acme.tool", granted);
}

fn start_third_party(f: &Fixture, command: ProcessCommand) -> Result<u32, String> {
    wait(f.processes.start("acme.tool.run".into(), command)).map_err(|error| error.code)
}

/// Review A, findings A-6 and A-7 (PL-12, PL-14, SEC-2): a program of a third-party plugin runs only in a trusted
/// project (`processes.untrusted`, whatever program: one that reads the configuration of the project runs its code),
/// without the variables that change what a program runs (`processes.forbidden-environment`) and in a directory of
/// the project (`processes.outside-project`); a built-in plugin is not held to it.
#[test]
fn pl12_sec2_a_program_of_a_third_party_plugin_runs_in_the_trusted_project_as_asked() {
    let f = Fixture::new("third-party-rules");
    third_party(&f, &["/usr/bin/true"]);
    let plain = || command("/usr/bin/true", &[]);
    assert_eq!(
        start_third_party(&f, plain()),
        Err("processes.untrusted".to_owned())
    );
    f.trust.set(true);
    let number = start_third_party(&f, plain()).unwrap();
    assert_eq!(f.read_all(number).2, Some(0));
    for name in [
        "NODE_OPTIONS",
        "node_options",
        "Path",
        "DYLD_INSERT_LIBRARIES",
        "LD_PRELOAD",
        "GIT_CONFIG_COUNT",
        "GIT_SSH_COMMAND",
        "BASH_ENV",
        "PYTHONSTARTUP",
        "PERL5OPT",
        "RUBYOPT",
    ] {
        let mut command = plain();
        command.environment = vec![EnvironmentVariable::set(name, "x")];
        assert_eq!(
            start_third_party(&f, command),
            Err("processes.forbidden-environment".to_owned()),
            "{name}"
        );
    }
    let mut command = plain();
    command.environment = vec![EnvironmentVariable::set("ACME_MODE", "strict")];
    assert!(start_third_party(&f, command).is_ok(), "its own variable");
    for directory in ["/", "..", "bin/../.."] {
        let mut command = plain();
        command.directory = Some(directory.into());
        assert_eq!(
            start_third_party(&f, command),
            Err("processes.outside-project".to_owned()),
            "{directory}"
        );
    }
    let mut command = plain();
    command.directory = Some("bin".into());
    assert!(
        start_third_party(&f, command).is_ok(),
        "a directory of the project"
    );
    // Outside of the project by a link.
    std::os::unix::fs::symlink("/", f.dir.join("project/out")).unwrap();
    let mut command = plain();
    command.directory = Some("out".into());
    assert_eq!(
        start_third_party(&f, command),
        Err("processes.outside-project".to_owned()),
        "a link out of the project"
    );
    // A built-in plugin.
    let mut command = command_of_the_server(&["-c", "exit 0"]);
    command.environment = vec![EnvironmentVariable::set("NODE_OPTIONS", "x")];
    command.directory = Some("/".into());
    assert!(wait(f.processes.start(SERVER.into(), command)).is_ok());
}

fn command_of_the_server(arguments: &[&str]) -> ProcessCommand {
    command("/bin/sh", arguments)
}

/// Review A, finding A-9 (PL-15): when a person takes back the program of a third-party plugin, its processes of that
/// program end, and the plugin cannot write to, read or resize them any more.
#[test]
fn pl15_a_program_taken_back_ends_its_processes() {
    let f = Fixture::new("taken-back");
    f.trust.set(true);
    third_party(&f, &["/bin/sh"]);
    let shell = start_third_party(&f, command("/bin/sh", &[])).unwrap();
    f.registry
        .set_granted("acme.tool", crate::api::manifest::Permissions::default());
    let refused = f
        .processes
        .write(shell, b"exit 0\n".to_vec())
        .map_err(|error| error.code);
    let code = refused.expect_err("refused");
    assert!(
        [
            "permissions.not-granted",
            "processes.ended",
            "processes.unknown"
        ]
        .contains(&code.as_str()),
        "{code}"
    );
    eventually(|| f.processes.running_count() == 0);
}

/// SEC-2, PL-12 (docs/decisions/0216): when a person takes back the trust of the project, the programs of third-party
/// plugins that run in it end, and the plugin neither writes to them nor reads them; a program of the application goes on.
#[test]
fn s7_sec2_the_trust_taken_back_ends_the_programs_of_the_plugins() {
    let f = Fixture::new("trust-taken-back");
    f.trust.set(true);
    third_party(&f, &["/bin/cat"]);
    let of_the_plugin = start_third_party(&f, command("/bin/cat", &[])).unwrap();
    let own = f.start("/bin/cat", &[]).unwrap();
    assert_eq!(f.processes.running_count(), 2);
    f.trust.set(false);
    let refused = f.processes.write(of_the_plugin, b"x".to_vec());
    let code = refused.map_err(|error| error.code).unwrap_err();
    assert!(
        [
            "processes.untrusted",
            "processes.ended",
            "processes.unknown"
        ]
        .contains(&code.as_str()),
        "{code}"
    );
    eventually(|| f.processes.running_count() == 1);
    f.processes.write(own, b"goes on\n".to_vec()).unwrap();
    assert_eq!(
        f.read(own).unwrap(),
        ProcessOutput::Standard(b"goes on\n".to_vec())
    );
    wait(f.processes.quit());
}

/// Review A, finding A-9 (PL-15): a process whose program a person took back while it was starting — the news of the
/// narrowing came before the process was there — is ended as soon as it is: the core asks again when it registers.
#[test]
fn pl15_a_program_taken_back_while_it_starts_is_ended() {
    let f = Fixture::new("taken-back-while-starting");
    f.trust.set(true);
    // What the host checked before the start, a person has taken back by now.
    third_party(&f, &[]);
    let started = std::time::Instant::now();
    let number = start_third_party(&f, command("/bin/sh", &["-c", "sleep 5; exit 0"])).unwrap();
    // Nothing reads it: the core ends it by itself.
    while f.processes.running_count() > 0 {
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "ended at once, not after its sleep"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let read = f.read(number).map(drop).map_err(|error| error.code);
    assert!(read.is_err(), "the plugin does not use it: {read:?}");
}
