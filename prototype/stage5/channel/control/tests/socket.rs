//! Question 1 of the probe: where the socket is, who may connect, a socket a crash left, two processes.

mod common;

use std::{
    fs,
    os::unix::fs::{MetadataExt as _, PermissionsExt as _},
    path::Path,
    process::Command,
};

use common::{App, Conn, Process, code};
use serde_json::{Value, json};
use webcyclone_stage5_control_probe::paths;

const PROBE: &str = env!("CARGO_BIN_EXE_webcyclone-probe");

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).expect("metadata").mode() & 0o777
}

#[test]
fn ag1_sec1_the_socket_is_named_by_the_pid_in_a_directory_only_the_user_enters() {
    let app = App::start(|_| {});
    let socket = app.running().socket().to_path_buf();
    let control = app.data_dir().join("control");
    assert_eq!(socket, control.join(format!("{}.sock", std::process::id())));
    assert_eq!(mode(&control), 0o700, "the directory");
    assert_eq!(mode(&socket), 0o600, "the socket");
    assert_eq!(
        fs::metadata(&socket).expect("metadata").uid(),
        paths::own_uid()
    );
    let mut conn = app.connect();
    let info = conn.call(1, "app.info", json!({}));
    assert_eq!(info["result"]["pid"], json!(std::process::id()), "{info}");
    drop(conn);
    app.quit();
    assert!(!socket.exists(), "a quitting process removes its socket");
}

#[test]
fn sec1_the_directory_is_closed_to_others_when_it_was_open() {
    let dir = tempfile::tempdir().expect("a directory");
    let control = dir.path().join("data").join("control");
    fs::create_dir_all(&control).expect("made");
    fs::set_permissions(&control, fs::Permissions::from_mode(0o755)).expect("opened");
    let app = App::start_in(dir, |_| {});
    assert_eq!(mode(&control), 0o700);
    app.quit();
}

/// What is checked and how: the effective user of the peer as the kernel recorded it at `connect`
/// (`getpeereid` through `tokio::net::UnixStream::peer_cred`) against the user the server expects. A process
/// of another user cannot be started here without `sudo`: the test makes the server expect another user, so that
/// a real connection of this one takes the refusing path. Not checked: a real process of another user.
#[test]
fn sec1_a_peer_of_another_user_is_refused_and_nothing_it_sends_runs() {
    let app = App::start(|options| options.own_uid = paths::own_uid() + 1);
    let mut conn = app.connect();
    conn.send(r#"{"jsonrpc":"2.0","id":1,"method":"commands.execute","params":{"command":"acme.hello.say-hello"}}"#);
    let refusal = conn.answer();
    assert_eq!(code(&refusal), "control.foreign-user", "{refusal}");
    assert_eq!(refusal["id"], Value::Null);
    assert!(conn.next().is_none(), "the connection is closed");
    let state = app.quit();
    assert!(state.executed.is_empty(), "{:?}", state.executed);
}

#[test]
fn sec1_the_comparison_admits_the_same_user_only() {
    assert!(paths::admit(501, Some(10), 501).is_ok());
    let refused = paths::admit(502, Some(10), 501).expect_err("another user");
    assert_eq!(refused.code, "control.foreign-user");
    assert!(
        refused.message.contains("502") && refused.message.contains("501"),
        "{}",
        refused.message
    );
    assert!(
        paths::admit(0, None, 501).is_err(),
        "root is another user too"
    );
}

#[test]
fn sec1_a_control_directory_that_is_a_link_is_refused() {
    let dir = tempfile::tempdir().expect("a directory");
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).expect("made");
    fs::create_dir_all(dir.path().join("data")).expect("made");
    std::os::unix::fs::symlink(&elsewhere, dir.path().join("data").join("control"))
        .expect("linked");
    let refused = paths::private_dir(&dir.path().join("data").join("control")).expect_err("a link");
    assert_eq!(refused.code, "control.socket-unavailable");
    assert!(
        refused.message.contains("not a directory"),
        "{}",
        refused.message
    );
}

#[test]
fn rel1_a_socket_left_by_a_crashed_process_is_removed_by_the_next_start() {
    let dir = tempfile::tempdir().expect("a directory");
    let data_dir = dir.path().join("data");
    let crashed = Process::start(PROBE, &data_dir, &[]);
    let left = crashed.socket.clone();
    let mut process = crashed;
    process.child.kill().expect("killed");
    let _ = process.child.wait();
    assert!(left.exists(), "SIGKILL leaves the socket");
    assert!(!paths::is_alive(&left), "nobody listens");
    let app = App::start_in(dir, |_| {});
    assert_eq!(app.running().stale_removed, 1);
    assert!(!left.exists());
    assert_eq!(
        paths::candidates(&app.data_dir()).len(),
        1,
        "only the live one"
    );
    app.quit();
}

fn ctl(data_dir: &Path, cwd: &Path, args: &[&str]) -> (i32, Value) {
    let output = Command::new(PROBE)
        .arg("ctl")
        .arg("--data-dir")
        .arg(data_dir)
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("ctl runs");
    let text = String::from_utf8_lossy(&output.stdout);
    let value = serde_json::from_str(text.trim()).unwrap_or_else(|error| panic!("{error}: {text}"));
    (output.status.code().unwrap_or(-1), value)
}

#[test]
fn ag1_two_processes_have_two_sockets_and_ctl_takes_the_one_named() {
    let dir = tempfile::tempdir().expect("a directory");
    let data_dir = dir.path().join("data");
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    fs::create_dir_all(a.join("src")).expect("made");
    fs::create_dir_all(&b).expect("made");
    let (a, b) = (
        fs::canonicalize(a).expect("real"),
        fs::canonicalize(b).expect("real"),
    );
    let first = Process::start(PROBE, &data_dir, &["--project", a.to_str().expect("utf-8")]);
    let second = Process::start(PROBE, &data_dir, &["--project", b.to_str().expect("utf-8")]);
    assert_ne!(first.socket, second.socket);

    // Outside of both projects: which one is not known.
    let (exit, answer) = ctl(&data_dir, dir.path(), &["app.info"]);
    assert_eq!(
        (exit, code(&answer).as_str()),
        (3, "control.many-processes"),
        "{answer}"
    );
    let message = answer
        .pointer("/error/data/message")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        message.contains(&first.pid().to_string()) && message.contains(&second.pid().to_string()),
        "{message}"
    );

    let (exit, answer) = ctl(
        &data_dir,
        dir.path(),
        &["--pid", &second.pid().to_string(), "app.info"],
    );
    assert_eq!(
        (exit, answer["pid"].clone()),
        (0, json!(second.pid())),
        "{answer}"
    );
    let (exit, answer) = ctl(
        &data_dir,
        dir.path(),
        &["--project", a.to_str().expect("utf-8"), "app.info"],
    );
    assert_eq!(
        (exit, answer["pid"].clone()),
        (0, json!(first.pid())),
        "{answer}"
    );
    // Inside a project: its process.
    let (exit, answer) = ctl(&data_dir, &a.join("src"), &["app.info"]);
    assert_eq!(
        (exit, answer["pid"].clone()),
        (0, json!(first.pid())),
        "{answer}"
    );
    let (exit, answer) = ctl(&data_dir, dir.path(), &["--pid", "1", "app.info"]);
    assert_eq!(
        (exit, code(&answer).as_str()),
        (3, "control.no-such-process"),
        "{answer}"
    );
    first.quit();
    second.quit();
}

#[test]
fn ag1_ctl_without_a_running_application_says_so_and_starts_nothing() {
    let dir = tempfile::tempdir().expect("a directory");
    let (exit, answer) = ctl(&dir.path().join("data"), dir.path(), &["app.info"]);
    assert_eq!(
        (exit, code(&answer).as_str()),
        (3, "control.not-running"),
        "{answer}"
    );
    let fix = answer
        .pointer("/error/data/fix")
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(fix.contains("start WebCyclone"), "{fix}");
    assert!(!dir.path().join("data").exists(), "ctl creates nothing");
}

#[test]
fn ag1_a_data_directory_too_deep_for_a_socket_gets_a_link_to_a_short_one() {
    let dir = tempfile::tempdir().expect("a directory");
    let deep = dir.path().join("d".repeat(60)).join("e".repeat(40));
    let short = tempfile::tempdir().expect("a short directory");
    let short_dir = short.path().join("s");
    let pid = std::process::id();
    assert!(
        deep.join("data/control")
            .join(format!("{pid}.sock"))
            .as_os_str()
            .len()
            > paths::MAX_SOCKET_PATH
    );
    fs::create_dir_all(&deep).expect("made");
    let inside = tempfile::TempDir::new_in(&deep).expect("a directory");
    let app = App::start_in(inside, |options| options.short_dir = short_dir.clone());
    let name = app.running().name().to_path_buf();
    assert!(
        fs::symlink_metadata(&name)
            .expect("there")
            .file_type()
            .is_symlink(),
        "{}",
        name.display()
    );
    assert!(app.running().socket().starts_with(&short_dir));
    assert_eq!(mode(&short_dir), 0o700);
    let candidates = paths::candidates(&app.data_dir());
    assert_eq!(candidates.len(), 1);
    let mut conn = Conn::to(&candidates[0].socket);
    assert_eq!(
        conn.call(1, "app.info", json!({}))["result"]["pid"],
        json!(pid)
    );
    drop(conn);
    let socket = app.running().socket().to_path_buf();
    app.quit();
    assert!(
        !socket.exists() && fs::symlink_metadata(&name).is_err(),
        "both go"
    );
}

#[test]
fn ag1_a_socket_path_that_fits_nowhere_is_an_error_that_says_what_to_do() {
    let long = Path::new("/x").join("y".repeat(120));
    let refused = paths::place(&long, 1, &long).expect_err("too long");
    assert_eq!(refused.code, "control.path-too-long");
    assert!(
        refused.fix.contains("WEBCYCLONE_CONFIG_DIR"),
        "{}",
        refused.fix
    );
}
