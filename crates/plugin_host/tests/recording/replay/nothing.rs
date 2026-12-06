//! AG-11, SEC-1: a replay does nothing but run the code of the plugin — the recording answers each call of a service,
//! and no service of the project is called: no file is written, no notification shown, no prompt, nothing stored, no
//! secret and no clipboard touched; the plugin that runs is neither called nor loaded again. The permissions are the
//! recorded ones: a refusal in the recording is a refusal again.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

use webcyclone_core::api::{commands::Argument, values::Value};
use webcyclone_plugin_host::recording::replay::DifferenceKind;

use super::shown;
use crate::{MAIN, World, write, write_plugin};

/// Every file and folder under `root` with its size and the time it changed.
fn listing(root: &Path) -> BTreeMap<PathBuf, (u64, Option<SystemTime>)> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.map(Result::unwrap) {
            let metadata = std::fs::symlink_metadata(entry.path()).unwrap();
            if metadata.is_dir() {
                folders.push(entry.path());
            }
            found.insert(entry.path(), (metadata.len(), metadata.modified().ok()));
        }
    }
    found
}

/// What the services of the project of the test have now.
#[derive(Debug, PartialEq)]
struct Seen {
    storage: BTreeMap<(bool, String), String>,
    secrets: BTreeMap<String, String>,
    clipboard: Option<String>,
    notifications: Vec<String>,
    log: Vec<String>,
    processes: usize,
    calls: u64,
    reloads: u64,
    files: BTreeMap<PathBuf, (u64, Option<SystemTime>)>,
}

fn seen(world: &World) -> Seen {
    let status = world.status("acme.rec").unwrap();
    let mut files = listing(world.project.path());
    files.extend(listing(world.config.path()));
    Seen {
        storage: world.storage.0.lock().unwrap().clone(),
        secrets: world.secrets.0.lock().unwrap().clone(),
        clipboard: world.clipboard.0.lock().unwrap().clone(),
        notifications: world
            .test
            .services
            .notifications
            .shown("en")
            .into_iter()
            .map(|shown| shown.text)
            .collect(),
        log: world.test.take_log(),
        processes: world.test.processes.started().len(),
        calls: status.account.calls,
        reloads: status.account.reloads,
        files,
    }
}

/// AG-11, SEC-1: the plugin of the tests records what it does with the services — settings, notifications, the store,
/// the files of the project, a secret read and set, the clipboard read and written, a prompt shown, a refusal of the
/// check —; its replay passes, and none of it happens again: the services, the disk, the plugin that runs are as they
/// were before it.
#[test]
fn ag11_sec1_a_replay_calls_no_service_and_writes_nothing() {
    let world = World::new(Box::new(|global, project| {
        // Its files, `secrets` and `clipboard` are granted, processes and files outside of the project are not: the
        // recording has the refusals.
        write_plugin(
            global,
            "files = { read = [\"project\"], write = [\"project\"] }\nsecrets = true\nclipboard = [\"read\", \"write\"]",
            MAIN,
        );
        write(&project.join("src/a.ts"), "export const a = 1;\n");
    }));
    world.ready("acme.rec");
    world.secrets.put("token", "s3cr3t-token-value");
    *world.clipboard.0.lock().unwrap() = Some("copied text".to_owned());
    world.start("acme.rec", Some("everything")).unwrap();
    for command in [
        "acme.rec.go",
        "acme.rec.count",
        "acme.rec.secret",
        "acme.rec.set-secret",
        "acme.rec.clipboard",
        "acme.rec.sleep",
        "acme.rec.write",
        "acme.rec.read",
        "acme.rec.leak",
    ] {
        world
            .run(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let typed = vec![Argument::new(
        "text",
        Value::Text("typed by a person".into()),
    )];
    world.run_with("acme.rec.named", typed).unwrap();
    let kept = world.stop("acme.rec").unwrap();
    let recording = std::fs::read_to_string(&kept.file).unwrap();
    // Before the replay: what the recording did is there, and the log of the prompts is taken.
    let before = seen(&world);
    assert_eq!(
        before.notifications,
        ["named: you typed typed by a person"],
        "{before:?}"
    );
    assert_eq!(before.secrets["token"], "a-new-token-made-by-the-plugin");
    assert!(
        recording.contains("\"written\"},{\"name\":\"value\",\"value\":\"// written\""),
        "{recording}"
    );
    let tested = world
        .test("acme.rec", Some(&["everything"]), 3)
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(tested.passed(), "{}\n{recording}", shown(&tested));
    let after = seen(&world);
    assert_eq!(after, before, "a replay changed nothing");
    // What the plugin made of the secret it got as a mark is not compared, and it is said.
    let kinds: Vec<DifferenceKind> = tested
        .recordings
        .iter()
        .flat_map(|replayed| {
            replayed
                .differences
                .iter()
                .map(|difference| difference.kind)
        })
        .collect();
    assert!(
        kinds
            .iter()
            .all(|kind| *kind == DifferenceKind::NotComparable),
        "{kinds:?}"
    );
    // The refusals of the checks — a process that is not its own, a file outside of the project — are replayed as
    // refusals: the replay passed with the same errors in the answers of the calls.
    for refusal in [
        "permissions.foreign-contribution",
        "permissions.unknown-file",
    ] {
        assert!(recording.contains(refusal), "{refusal}: {recording}");
    }
}
