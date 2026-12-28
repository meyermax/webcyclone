//! Where the socket is, who may connect, and what a crash leaves (SEC-1, REL-1, AG-1).

use std::{io::Write as _, os::unix::net::UnixListener, path::PathBuf, time::Duration};

use serde_json::json;

use super::{data, mode, temp};
use crate::{
    server::Options,
    socket::{self, MAX_SOCKET_PATH},
    testing::{Conn, TestServer, code},
};

/// AG-1, SEC-1: `<data>/control/<pid>.sock`, the directory 0700 and the socket 0600.
#[test]
fn ag1_sec1_the_socket_is_named_by_the_pid_in_a_directory_only_the_user_enters() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let expected = data(&dir)
        .join("control")
        .join(format!("{}.sock", std::process::id()));
    assert_eq!(server.running().name(), expected);
    assert_eq!(
        server.running().socket(),
        expected,
        "no link: the path fits"
    );
    assert_eq!(mode(&data(&dir).join("control")), 0o700, "the directory");
    assert_eq!(mode(&expected), 0o600, "the socket");
    let mut conn = server.connect();
    let answer = conn.call(1, "app.info", json!({}));
    assert_eq!(
        answer["result"]["pid"],
        json!(std::process::id()),
        "{answer}"
    );
}

/// SEC-1: a control directory others could enter is closed before the socket is made.
#[test]
fn sec1_the_directory_is_closed_to_others_when_it_was_open() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = temp();
    let control = data(&dir).join("control");
    std::fs::create_dir_all(&control).unwrap();
    std::fs::set_permissions(&control, std::fs::Permissions::from_mode(0o777)).unwrap();
    let _server = TestServer::start(&data(&dir), |_| {});
    assert_eq!(mode(&control), 0o700);
}

/// SEC-1: a peer of another user is refused before anything it sends is read, and nothing it asks for runs. Another
/// user cannot be started without `sudo`: the server is told to expect another user, and a real connection of this
/// one is that other user for it.
#[test]
fn sec1_a_peer_of_another_user_is_refused_and_nothing_it_sends_runs() {
    let dir = temp();
    let foreign = socket::own_uid() + 1;
    let server = TestServer::start(&data(&dir), |options| options.own_uid = foreign);
    let mut conn = server.connect();
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "commands.execute",
        "params": {"command": "sample.go", "project": "/project/a"},
    });
    // The server does not wait for it: the connection may be closed before it is written (EPIPE).
    let _ = conn.stream.write_all(format!("{request}\n").as_bytes());
    let answer = conn.answer();
    assert_eq!(code(&answer), "control.foreign-user", "{answer}");
    assert_eq!(answer["id"], json!(null), "{answer}");
    assert!(conn.read_next().is_none(), "the connection is closed");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(server.sample.done(), Vec::<String>::new(), "nothing ran");
}

/// SEC-1: only the same user is admitted; root is another user too.
#[test]
fn sec1_the_comparison_admits_the_same_user_only() {
    let own = socket::own_uid();
    assert!(socket::admit(own, Some(1), own).is_ok());
    let other = socket::admit(own + 1, Some(42), own).expect_err("another user");
    assert_eq!(other.code, "control.foreign-user");
    assert!(other.place.contains("42"), "{other:?}");
    if own != 0 {
        assert!(socket::admit(0, None, own).is_err(), "root is another user");
    }
}

/// SEC-1: a symbolic link put where the control directory goes is refused: the API stays off, nothing is made
/// where the link leads.
#[test]
fn sec1_a_control_directory_that_is_a_link_is_refused() {
    let dir = temp();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::create_dir_all(data(&dir)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, data(&dir).join("control")).unwrap();
    let sample = crate::testing::handlers();
    let (main, _thread) = crate::server::ThreadMain::start(crate::testing::Sample::default());
    let started = crate::server::start(
        Options::new(data(&dir), false),
        std::sync::Arc::new(sample),
        main.clone(),
    );
    main.quit();
    let error = started.err().expect("refused");
    assert_eq!(error.code, "control.socket-unavailable", "{error:?}");
    assert!(error.message.contains("not a directory"), "{error:?}");
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

/// REL-1: the socket a crashed process left — nobody listens on it — is removed with its link by the next start;
/// the socket of a process that runs is kept.
#[test]
fn rel1_a_socket_left_by_a_crashed_process_is_removed_by_the_next_start() {
    let dir = temp();
    let control = data(&dir).join("control");
    std::fs::create_dir_all(&control).unwrap();
    // A listener that is dropped leaves its file: what a process killed with SIGKILL leaves.
    drop(UnixListener::bind(control.join("1.sock")).unwrap());
    let elsewhere = dir.path().join("s");
    std::fs::create_dir_all(&elsewhere).unwrap();
    drop(UnixListener::bind(elsewhere.join("2.sock")).unwrap());
    std::os::unix::fs::symlink(elsewhere.join("2.sock"), control.join("2.sock")).unwrap();
    let alive = UnixListener::bind(control.join("3.sock")).unwrap();
    std::fs::write(control.join("notes.txt"), "not a socket").unwrap();
    let server = TestServer::start(&data(&dir), |_| {});
    assert_eq!(server.running().stale_removed, 2);
    assert!(!control.join("1.sock").exists());
    assert!(std::fs::symlink_metadata(control.join("2.sock")).is_err());
    assert!(!elsewhere.join("2.sock").exists(), "the target of the link");
    assert!(control.join("3.sock").exists(), "a process listens on it");
    assert!(control.join("notes.txt").exists());
    drop(alive);
}

/// AG-1: a data directory too deep for a socket gets a link to one in a short private directory; `ctl` finds the
/// process through the link.
#[test]
fn ag1_a_data_directory_too_deep_for_a_socket_gets_a_link_to_a_short_one() {
    let dir = temp();
    let deep: PathBuf = data(&dir).join("d".repeat(80));
    let short = temp();
    let server = TestServer::start(&deep, |options| {
        options.short_dir = short.path().join("s");
    });
    let name = deep
        .join("control")
        .join(format!("{}.sock", std::process::id()));
    assert!(name.as_os_str().len() > MAX_SOCKET_PATH);
    assert_eq!(server.running().name(), name);
    let socket = short
        .path()
        .join("s")
        .join(format!("{}.sock", std::process::id()));
    assert_eq!(server.running().socket(), socket);
    assert_eq!(std::fs::read_link(&name).unwrap(), socket);
    assert_eq!(mode(&short.path().join("s")), 0o700);
    let found = socket::candidates(&deep);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].socket, socket);
    let answer = Conn::to(&found[0].socket).call(1, "app.info", json!({}));
    assert_eq!(code(&answer), "", "{answer}");
    let quit = std::time::Instant::now();
    drop(server);
    assert!(quit.elapsed() < Duration::from_secs(1));
    assert!(
        std::fs::symlink_metadata(&name).is_err(),
        "the link is gone"
    );
    assert!(!socket.exists(), "the socket is gone");
}

/// AG-1: a path that fits nowhere is an error that names the limit and what to do; the application goes on without
/// the API.
#[test]
fn ag1_a_socket_path_that_fits_nowhere_is_an_error_that_says_what_to_do() {
    let dir = temp();
    let deep = data(&dir).join("d".repeat(80));
    let error = socket::place(&deep, 12345, &deep).expect_err("too long");
    assert_eq!(error.code, "control.path-too-long");
    assert!(error.message.contains("103"), "{error:?}");
    assert!(error.fix.contains("WEBCYCLONE_CONFIG_DIR"), "{error:?}");
}

/// REL-1: the soft limit of open descriptors rises to the one asked for, never above the hard one, never down.
#[test]
fn rel1_the_soft_limit_of_descriptors_is_raised_without_going_down() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let before = getrlimit(Resource::Nofile);
    let lower = Rlimit {
        current: Some(256),
        maximum: before.maximum,
    };
    setrlimit(Resource::Nofile, lower).expect("lowered");
    let raised = socket::raise_descriptor_limit(socket::DESCRIPTORS);
    let expected = before
        .maximum
        .map_or(socket::DESCRIPTORS, |hard| hard.min(socket::DESCRIPTORS));
    assert_eq!(raised, Some(expected));
    assert_eq!(socket::descriptor_limits().0, Some(expected));
    // Never down.
    assert_eq!(socket::raise_descriptor_limit(300), Some(expected));
    let _ = setrlimit(Resource::Nofile, before);
}
