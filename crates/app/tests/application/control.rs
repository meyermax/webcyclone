//! The channel of the control API in the application (AG-1, REL-1, step 3 of stage 5, docs/decisions/0093): the
//! server answers with the open projects of the process, the setting turns it off and on without a restart, a server
//! that cannot start leaves the application working and tells the person once, quitting removes the socket.
//!
//! The tests call `app.info` on the socket from the thread of the test: it is answered on the thread of the server
//! from what the main thread told it, so nothing of the server wakes a task of GPUI.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_app::control::{self, ControlStartup};
use webcyclone_core::Paths;

use crate::support::{Profile, Running};

fn call(socket: &Path, method: &str) -> Value {
    let stream = UnixStream::connect(socket).expect("connects");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut writer = stream.try_clone().unwrap();
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {}});
    writer
        .write_all((request.to_string() + "\n").as_bytes())
        .unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line}"))
}

/// The data directory of the user of a profile: the one of its settings (`Paths::new`).
fn data_dir(profile: &Profile) -> PathBuf {
    let settings = profile.settings();
    Paths::new(settings.parent().unwrap()).data_dir().to_owned()
}

fn start_control(running: &Running, startup: ControlStartup) {
    let task = running.cx.borrow().update(|cx| control::start(startup, cx));
    task.detach();
    running.settle();
}

fn socket_of(running: &Running) -> Option<PathBuf> {
    running.cx.borrow().read(control::socket_path)
}

fn root(running: &Running) -> String {
    let root = running.app.paths.root();
    std::path::absolute(root).unwrap().display().to_string()
}

fn of(profile: &Profile) -> ControlStartup {
    ControlStartup::new(data_dir(profile), Some(profile.settings()), false)
}

/// AG-1: the application serves `app.info` with the roots of its open projects, a project opened later too; quitting
/// removes the socket.
#[gpui_kit::test]
fn ag1_the_socket_of_the_application_answers_with_its_open_projects(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    start_control(&running, of(&profile));
    let socket = socket_of(&running).expect("the server runs");
    let expected = Paths::new(data_dir(&profile))
        .data_dir()
        .join("control")
        .join(format!("{}.sock", std::process::id()));
    assert_eq!(socket, expected);
    let info = call(&socket, "app.info");
    assert_eq!(
        info["result"]["projects"],
        json!([root(&running)]),
        "{info}"
    );
    assert_eq!(info["result"]["pid"], json!(std::process::id()));
    assert_eq!(info["result"]["safe_mode"], json!(false));
    assert_eq!(info["result"]["contract_version"], json!("0.4.1"));
    let other = profile.of_the_same_user();
    let second = other.open_in(&running);
    let info = call(&socket, "app.info");
    assert_eq!(
        info["result"]["projects"],
        json!([root(&running), root(&second)]),
        "{info}"
    );
    running.cx.borrow().quit();
    assert!(!socket.exists(), "quitting removes the socket");
}

/// AG-1: `app.control-api = false` in the settings of the user stops the server, `true` starts it again, without a
/// restart; the setting is described with the others.
#[gpui_kit::test]
fn ag1_the_setting_turns_the_control_api_off_and_on_without_a_restart(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    assert_eq!(
        running.setting(control::SETTING),
        true.into(),
        "on by default"
    );
    start_control(&running, of(&profile));
    let socket = socket_of(&running).expect("the server runs");
    std::fs::write(profile.settings(), "[app]\ncontrol-api = false\n").unwrap();
    running.read_files_again();
    running.settle();
    assert_eq!(socket_of(&running), None);
    assert!(!socket.exists(), "off: the socket is gone");
    std::fs::write(profile.settings(), "[app]\ncontrol-api = true\n").unwrap();
    running.read_files_again();
    running.settle();
    let again = socket_of(&running).expect("on again");
    assert_eq!(
        call(&again, "app.info")["result"]["pid"],
        json!(std::process::id())
    );
}

/// AG-1: a start with the setting off makes no socket.
#[gpui_kit::test]
fn ag1_with_the_setting_off_no_socket_is_made(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[app]\ncontrol-api = false\n").unwrap();
    let running = profile.start(cx);
    start_control(&running, of(&profile));
    assert_eq!(socket_of(&running), None);
    assert!(!data_dir(&profile).join("control").exists());
}

/// REL-1: a server that cannot start leaves the application working and tells the person, with what to do, in one
/// message: another start that fails the same way adds none.
#[gpui_kit::test]
fn rel1_a_server_that_cannot_start_is_told_once_and_the_application_works(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let deep = data_dir(&profile).join("d".repeat(90));
    let mut startup = ControlStartup::new(deep.clone(), Some(profile.settings()), false);
    startup.short_dir = Some(deep.join("short"));
    start_control(&running, startup);
    assert_eq!(socket_of(&running), None);
    let message = running.the_message();
    assert!(message.contains("the control API is off"), "{message}");
    assert!(message.contains("macOS takes 103"), "{message}");
    assert!(message.contains("WEBCYCLONE_CONFIG_DIR"), "{message}");
    // Off and on again: another start fails the same way, and the window still shows one message.
    for value in ["false", "true"] {
        std::fs::write(
            profile.settings(),
            format!("[app]\ncontrol-api = {value}\n"),
        )
        .unwrap();
        running.read_files_again();
        running.settle();
    }
    assert_eq!(running.messages().len(), 1, "{:?}", running.messages());
    assert!(running.window_is_open());
}

/// AG-5: with `--safe-mode` the application says so in `app.info`.
#[gpui_kit::test]
fn ag5_the_safe_mode_of_the_application_reaches_its_socket(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let startup = ControlStartup::new(data_dir(&profile), Some(profile.settings()), true);
    start_control(&running, startup);
    let socket = socket_of(&running).expect("the server runs");
    assert_eq!(
        call(&socket, "app.info")["result"]["safe_mode"],
        json!(true)
    );
}

/// AG-2, SEC-2 (review B of stage 5, B2, docs/decisions/0104): `app.info` says which open projects the person trusts,
/// and follows when they trust one or take the trust back: an agent learns why a program of a plugin is refused
/// (`processes.untrusted`) and what to ask the person. It is read only: no method of the API trusts a project.
#[gpui_kit::test]
fn ag2_sec2_app_info_says_which_open_projects_are_trusted(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.app.trust.set(false);
    running.settle();
    start_control(&running, of(&profile));
    let socket = socket_of(&running).expect("the server runs");
    let info = call(&socket, "app.info");
    assert_eq!(
        info["result"]["projects"],
        json!([root(&running)]),
        "{info}"
    );
    assert_eq!(info["result"]["trusted"], json!([]), "not trusted: {info}");
    running.app.trust.set(true);
    running.settle();
    let info = call(&socket, "app.info");
    assert_eq!(
        info["result"]["trusted"],
        json!([root(&running)]),
        "trusted: {info}"
    );
    running.app.trust.set(false);
    running.settle();
    let info = call(&socket, "app.info");
    assert_eq!(
        info["result"]["trusted"],
        json!([]),
        "the trust taken back: {info}"
    );
}
