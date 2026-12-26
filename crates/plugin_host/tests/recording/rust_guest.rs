//! The version in Rust of `acme.todo` in the life of plugins (step 5 of stage 6, docs/decisions/0126): its module —
//! the port of its TypeScript built with the SDK from the closed set (`tests/rust_guest/modules`) — runs the frozen
//! plugin by a record of the gate the test writes, as the gate of step 6 writes it (docs/decisions/0131). It is
//! recorded as its TypeScript is, its calls are in the account, and the recordings of either version replay against
//! the other with the replay of the host as it is.

use std::time::{Duration, Instant};

use webcyclone_core::api::{
    search::{SearchKind, SearchOptions},
    tool_windows::ToolWindowEvent,
    values::Value,
};
use webcyclone_plugin_host::{
    Code, Limits, Module,
    lifecycle::port::{Checked, MARK, MODULE, sources_fingerprint},
    recording::{
        self,
        replay::{self, Bounds, Replays},
    },
};

use super::replay::shown;
use crate::{World, examples::TODO_FILES, write};

pub(crate) const TODO: &[u8] = include_bytes!("../rust_guest/modules/acme_todo.wasm");
pub(crate) const TODO_PANICS: &[u8] = include_bytes!("../rust_guest/modules/acme_todo_panics.wasm");
const TODO_WRONG: &[u8] = include_bytes!("../rust_guest/modules/acme_todo_wrong.wasm");

pub(crate) const ID: &str = "acme.todo";

/// Wide limits for the recording and the replays alike, as in `replay/examples.rs`: an event has 50 ms of the time of
/// the wall, which a loaded machine runs past.
pub(crate) fn wide() -> Limits {
    Limits {
        event: Duration::from_secs(2),
        command: Duration::from_secs(10),
        suggestion: Duration::from_secs(2),
        answer: Duration::from_secs(5),
        ..Limits::default()
    }
}

fn search(world: &World, text: &str) -> usize {
    let options = SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    let mut run = world
        .test
        .services
        .search
        .start(SearchKind::Symbols, text, 100, &options)
        .unwrap();
    let mut found = 0;
    while let Some(update) = webcyclone_core::testing::wait(run.next()) {
        if let webcyclone_core::SearchUpdate::Results { results, .. } = update {
            found += results.len();
        }
    }
    found
}

fn list(world: &World) -> usize {
    let items = world
        .test
        .calls
        .list_items("acme.todo.list")
        .expect("asked");
    webcyclone_core::testing::wait(items)
        .expect("the list")
        .len()
}

/// `acme.todo`, every handler it has: a command of each kind, the list, an element of the list activated, a document
/// opened, typed in, saved and closed, a file of the project written on the disk, the setting of its words changed, a
/// search.
pub(crate) fn every_handler(world: &World) {
    world.run("acme.todo.toggle").expect("toggles");
    list(world);
    world.settle(ID);
    world.test.documents.open("src/util.ts");
    world.settle(ID);
    let mut at = webcyclone_core::api::text::Position::new(2, 0);
    for char in "// TODO: a mark typed by a person\nexport const b = 2;\n".chars() {
        let edit = webcyclone_core::api::text::TextEdit::new(
            webcyclone_core::api::text::Range::at(at),
            char.to_string(),
        );
        world.test.documents.edit("src/util.ts", &[edit]);
        if char == '\n' {
            at = webcyclone_core::api::text::Position::new(at.line + 1, 0);
        } else {
            at.character += 1;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    world.test.documents.save("src/util.ts");
    world.settle(ID);
    list(world);
    let activated = world
        .test
        .calls
        .tool_window_event(
            "acme.todo.list",
            ToolWindowEvent::Activated("1:src/util.ts".into()),
        )
        .expect("asked");
    let _ = webcyclone_core::testing::wait(activated);
    world.settle(ID);
    search(world, "mark");
    world.settle(ID);
    world.run("acme.todo.refresh").expect("refreshes");
    write(
        &world.project.path().join("src/later.ts"),
        "// FIXME: written on the disk while the plugin runs\n",
    );
    world.settle(ID);
    world.test.settings.set(
        "acme.todo.words",
        Value::Texts(vec!["TODO".into(), "FIXME".into(), "XXX".into()]),
    );
    world.settle(ID);
    world.test.documents.close("src/util.ts");
    world.settle(ID);
    list(world);
}

/// The recording of `every_handler` on the TypeScript; the plugin is frozen after it.
pub(crate) fn recorded() -> World {
    let world = World::example_with(ID, TODO_FILES, wide());
    world.start(ID, Some("every-handler")).unwrap();
    every_handler(&world);
    world.settle(ID);
    let kept = world.stop(ID).unwrap();
    let text = std::fs::read_to_string(&kept.file).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let entries = crate::entries(&json);
    let mut handlers: Vec<_> = entries.clone();
    handlers.sort();
    handlers.dedup();
    println!(
        "{ID}: the recording every-handler: {} bytes, {} calls into the plugin {handlers:?}, {} calls of services",
        text.len(),
        entries.len(),
        crate::services(&json).len()
    );
    for handler in [
        "activate",
        "command-handler.run",
        "tool-window-handler.list-items",
        "tool-window-handler.event",
        "document-handler.event",
        "project-handler.event",
        "settings-handler.changed",
        "search-handler.search",
    ] {
        assert!(
            handlers.iter().any(|entry| entry == handler),
            "{handler}: {handlers:?}"
        );
    }
    let out =
        std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("acme.todo.every-handler.json");
    let _ = std::fs::write(out, &text);
    webcyclone_core::testing::wait(world.plugins.freeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "frozen", |status| status.frozen);
    world
}

/// A replay of the recording `name` of `acme.todo` against `code`, with the replay of the host as it is: what the gate
/// of step 6 will do.
fn replay_against(world: &World, name: &str, code: Code) -> replay::Replayed {
    let folder = world.folder(ID);
    let recorded = replay::read(&folder, ID, name).unwrap_or_else(|error| panic!("{error}"));
    let replays = Replays {
        host: world._process.host().sibling(),
        plugin: ID.to_owned(),
        code,
        project: world.project.path().to_owned(),
        plugin_folder: folder,
        data: Some(world.data()),
        home: std::env::var_os("HOME").map(std::path::PathBuf::from),
        key: recording::existing_key(Some(&world.data())),
    };
    let (_waiting, stop) = async_channel::bounded::<()>(1);
    let bounds = Bounds {
        deadline: Instant::now() + Duration::from_secs(600),
        stop,
        differences: 1000,
    };
    webcyclone_core::testing::wait(replays.replay(std::sync::Arc::new(recorded), &bounds))
}

/// What a replay found, for the message of a test.
fn found(replayed: &replay::Replayed) -> String {
    let differences: Vec<String> = replayed
        .differences
        .iter()
        .map(|difference| {
            format!(
                "{} at {}: {}",
                difference.kind.as_str(),
                difference.place,
                difference.message
            )
        })
        .collect();
    format!(
        "{} of {} calls replayed, differences:\n{}",
        replayed.replayed,
        replayed.calls,
        differences.join("\n")
    )
}

/// AG-14 (the gate of step 6, docs/decisions/0126): the recording of every handler of `acme.todo` in TypeScript,
/// replayed by the replay of the host as it is against the module built from the set, ten times: no difference. A port
/// that is wrong — one that panics at its third command, one that counts a mark more — does not pass.
#[test]
fn ag14_the_recording_of_the_typescript_replays_against_the_module() {
    let world = recorded();
    let module = || Code::Module(Module::of(TODO.to_vec()));
    for time in 0..10 {
        let replayed = replay_against(&world, "every-handler", module());
        assert!(replayed.passed(), "time {time}: {}", found(&replayed));
    }
    for (name, bytes) in [("panics", TODO_PANICS), ("counts one more", TODO_WRONG)] {
        let replayed = replay_against(
            &world,
            "every-handler",
            Code::Module(Module::of(bytes.to_vec())),
        );
        assert!(!replayed.passed(), "{name}: the replay must find it");
        assert!(!replayed.differences.is_empty(), "{name}: with its places");
    }
}

/// AG-9, AG-17 (docs/decisions/0126): the module runs the frozen plugin with everything else of it as it is — its
/// services and permissions, its limits, its recording and its account: a recording made on the module replays against
/// the frozen TypeScript without a difference, and the account has the time of the code of the module.
#[test]
fn ag9_ag17_a_module_is_recorded_and_counted_as_its_typescript() {
    let world = recorded();
    // The frozen version is made and quiet: a reload while a version is made would make the next one beside it.
    world
        .run("acme.todo.toggle")
        .expect("the frozen TypeScript toggles");
    world.run("acme.todo.toggle").expect("and back");
    world.settle(ID);
    let is_module = || world.plugins.running(ID).map(|running| running.is_module());
    assert_eq!(is_module(), Some(false));
    turn_on(&world, TODO);
    webcyclone_core::testing::wait(world.plugins.reload(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.settle(ID);
    assert_eq!(is_module(), Some(true), "the module runs the frozen plugin");
    let before = world.status(ID).expect("a status").account;

    world.start(ID, Some("on-the-module")).unwrap();
    every_handler(&world);
    world.settle(ID);
    let (_, _, json) = world.stop_and_read(ID);
    let entries = crate::entries(&json);
    for handler in [
        "activate",
        "command-handler.run",
        "tool-window-handler.list-items",
        "document-handler.event",
    ] {
        assert!(
            entries.iter().any(|entry| entry == handler),
            "{handler}: {entries:?}"
        );
    }
    assert!(
        !crate::services(&json).is_empty(),
        "its calls of services are recorded"
    );
    let after = world.status(ID).expect("a status").account;
    assert!(after.calls > before.calls, "{before:?} {after:?}");
    assert!(
        after.code_time > before.code_time,
        "the time of the code of the module: {before:?} {after:?}"
    );

    // The recording of the module replays against the frozen TypeScript, which is what `plugins.test` runs.
    let tested = world
        .test(ID, Some(&["on-the-module"]), 1)
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(tested.frozen);
    assert!(
        tested.passed(),
        "the TypeScript replays the recording of the module:\n{}",
        shown(&tested)
    );
}

/// The module turns the frozen plugin on as the gate does (docs/decisions/0131): its sources in `rust/src/`, the module
/// in `rust/plugin.wasm`, and the record of what was checked in the data of the application.
pub(crate) fn turn_on(world: &World, module: &[u8]) {
    let folder = world
        .status(ID)
        .map(|status| status.folder)
        .expect("the folder of the plugin");
    let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/rust_guest/modules/acme-todo/src");
    for entry in std::fs::read_dir(&sources).unwrap().flatten() {
        let text = std::fs::read_to_string(entry.path()).unwrap();
        write(&folder.join("rust/src").join(entry.file_name()), &text);
    }
    std::fs::write(folder.join(MODULE), module).unwrap();
    let checked = Checked {
        snapshot: world.plugins.snapshot_fingerprint(ID).unwrap(),
        sources: sources_fingerprint(&folder).unwrap(),
        module: Module::of(module.to_vec()).sha256().to_owned(),
        contract: webcyclone_core::api::VERSION.to_owned(),
        compiler: "1.100.0".to_owned(),
        set: webcyclone_plugin_host::set::sha256().to_owned(),
        recordings: vec!["every-handler".to_owned()],
    };
    // As the gate writes it: a record written anew takes away the memory of a fall-back (docs/decisions/0133).
    checked.write(&world.data(), ID).unwrap();
}

/// The state of the port of `acme.todo`, and whether a module runs it, after its folder is read again.
pub(crate) fn read_again(
    world: &World,
) -> (webcyclone_core::api::plugins::PortState, Option<bool>) {
    webcyclone_core::testing::wait(world.plugins.reload(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.settle(ID);
    // The instance of the plugin read again starts a moment after its status settles: under load the question came
    // first and the answer was `None` (docs/backlog.md, 2026-12-14). A plugin that never runs still answers `None`.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while world.plugins.running(ID).is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let port = world.status(ID).expect("a status").port;
    let is_module = world.plugins.running(ID).map(|running| running.is_module());
    (port, is_module)
}

pub(crate) fn stale_code(port: &webcyclone_core::api::plugins::PortState) -> Option<&str> {
    match port {
        webcyclone_core::api::plugins::PortState::Stale(error) => Some(error.code.as_str()),
        _ => None,
    }
}

/// AG-14, REL-1 (stage S, docs/decisions/0165): while the folder of a plugin is read again, its version in Rust that runs
/// is `active` all along: the answer of `plugins.port-activate` read a state in the middle and said that it is off.
#[test]
fn rs4_ag14_a_version_in_rust_that_runs_stays_active_while_its_folder_is_read() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use webcyclone_core::api::plugins::PortState;
    let world = recorded();
    turn_on(&world, TODO);
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));
    let (over, looks) = (AtomicBool::new(false), AtomicUsize::new(0));
    let others = std::thread::scope(|scope| {
        let watching = scope.spawn(|| {
            let mut others = Vec::new();
            while !over.load(Ordering::SeqCst) {
                let port = world.status(ID).expect("a status").port;
                looks.fetch_add(1, Ordering::SeqCst);
                if port != PortState::Active {
                    others.push(port);
                }
            }
            others
        });
        for _ in 0..15 {
            webcyclone_core::testing::wait(world.plugins.reload(ID)).unwrap();
        }
        over.store(true, Ordering::SeqCst);
        watching.join().unwrap()
    });
    assert!(looks.load(Ordering::SeqCst) > 100, "it was watched");
    assert!(others.is_empty(), "{} times {:?}", others.len(), others[0]);
}

/// AG-14, SEC-1 (docs/decisions/0131): only the record of the gate in the data of the application turns the module
/// on, and only while it matches: the bytes of the module in the folder, the sources in `rust/src`, the contract, the
/// snapshot. Anything else — and a module the host refuses — keeps the TypeScript running, the port `stale` with why;
/// without a record, a module in the folder is `project`. The same snapshot frozen again is `active` again.
#[test]
fn ag14_sec1_the_record_of_the_gate_chooses_the_module_and_any_difference_keeps_the_typescript() {
    use webcyclone_core::api::plugins::PortState;
    let world = recorded();
    world.run("acme.todo.toggle").expect("toggles");
    world.run("acme.todo.toggle").expect("and back");
    world.settle(ID);
    let folder = world.folder(ID);
    let record = Checked::file(&world.data(), ID);

    // Only the module and the sources in the folder, no record: not the module.
    turn_on(&world, TODO);
    let kept = std::fs::read_to_string(&record).unwrap();
    std::fs::remove_file(&record).unwrap();
    // The mark beside it is the record word for word — as another computer, or an agent, would bring it: nothing.
    write(&folder.join(MARK), &kept);
    assert_eq!(
        read_again(&world),
        (PortState::Project, Some(false)),
        "a module and its mark without a record"
    );
    std::fs::remove_file(folder.join(MARK)).unwrap();
    std::fs::write(&record, &kept).unwrap();
    assert_eq!(
        read_again(&world),
        (PortState::Active, Some(true)),
        "the record matches"
    );

    // The module in the folder edited by hand.
    let mut edited = TODO.to_vec();
    edited.push(0);
    std::fs::write(folder.join(MODULE), &edited).unwrap();
    let (port, is_module) = read_again(&world);
    assert_eq!(
        (stale_code(&port), is_module),
        (Some("plugin.module-refused"), Some(false)),
        "{port:?}"
    );
    std::fs::write(folder.join(MODULE), TODO).unwrap();
    assert_eq!(read_again(&world).0, PortState::Active);

    // Its sources changed since the check.
    let lib = folder.join("rust/src/lib.rs");
    let source = std::fs::read_to_string(&lib).unwrap();
    write(&lib, &format!("{source}\n// changed\n"));
    let (port, is_module) = read_again(&world);
    assert_eq!(
        (stale_code(&port), is_module),
        (Some("port.stale"), Some(false)),
        "{port:?}"
    );
    write(&lib, &source);
    assert_eq!(read_again(&world).0, PortState::Active);

    // Another contract.
    std::fs::write(
        &record,
        kept.replace(webcyclone_core::api::VERSION, "0.3.9"),
    )
    .unwrap();
    let (port, is_module) = read_again(&world);
    assert_eq!(
        (stale_code(&port), is_module),
        (Some("port.other-contract"), Some(false)),
        "{port:?}"
    );
    std::fs::write(&record, &kept).unwrap();
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));

    // A record and a module that match, but no module of a plugin: the host refuses it when it loads, the TypeScript
    // runs and answers.
    let garbage = b"not a module".to_vec();
    std::fs::write(folder.join(MODULE), &garbage).unwrap();
    let forged = kept.replace(
        Module::of(TODO.to_vec()).sha256(),
        Module::of(garbage.clone()).sha256(),
    );
    std::fs::write(&record, &forged).unwrap();
    // Not when the system tells of the files: under load that is later than the command.
    let (port, is_module) = read_again(&world);
    assert_eq!(
        (stale_code(&port), is_module),
        (Some("plugin.module-refused"), Some(false)),
        "{port:?}"
    );
    world
        .run("acme.todo.toggle")
        .expect("the TypeScript answers");
    std::fs::write(folder.join(MODULE), TODO).unwrap();
    std::fs::write(&record, &kept).unwrap();
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));

    // Neither the module nor the mark: the change that wrote them was rolled back — turned off, not broken. The mark
    // alone: the module is missing.
    std::fs::remove_file(folder.join(MODULE)).unwrap();
    assert_eq!(
        read_again(&world),
        (PortState::Project, Some(false)),
        "turned off"
    );
    write(&folder.join(MARK), &kept);
    let (port, is_module) = read_again(&world);
    assert_eq!(
        (stale_code(&port), is_module),
        (Some("plugin.module-refused"), Some(false)),
        "{port:?}"
    );
    std::fs::write(folder.join(MODULE), TODO).unwrap();
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));

    // A new process over the same folder and the same data — the application started again —: the module by the record.
    let (copied, record_text) = (folder.clone(), kept.clone());
    let again = World::with_limits(
        Box::new(move |global, _| {
            copy_bytes(&copied, &global.join(ID));
            let data = global.parent().unwrap().join("data");
            write(&Checked::file(&data, ID), &record_text);
        }),
        wide(),
    );
    again.ready(ID);
    again.run("acme.todo.toggle").expect("the module answers");
    again.settle(ID);
    assert_eq!(again.status(ID).expect("a status").port, PortState::Active);
    assert_eq!(
        again.plugins.running(ID).map(|running| running.is_module()),
        Some(true),
        "after a start"
    );
    drop(again);

    // Unfrozen: its TypeScript draft runs; frozen again from the same files: the same snapshot, active again.
    webcyclone_core::testing::wait(world.plugins.unfreeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "unfrozen", |status| !status.frozen);
    let (port, is_module) = read_again(&world);
    assert_eq!(
        (stale_code(&port), is_module),
        (Some("port.stale"), Some(false)),
        "{port:?}"
    );
    webcyclone_core::testing::wait(world.plugins.freeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "frozen", |status| status.frozen);
    assert_eq!(
        read_again(&world),
        (PortState::Active, Some(true)),
        "the same snapshot"
    );

    // Its TypeScript changed and frozen again: another snapshot than the one checked.
    webcyclone_core::testing::wait(world.plugins.unfreeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "unfrozen", |status| !status.frozen);
    let main = folder.join("src/main.ts");
    let text = std::fs::read_to_string(&main).unwrap();
    write(&main, &format!("{text}\n// a change of the TypeScript\n"));
    webcyclone_core::testing::wait(world.plugins.freeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "frozen", |status| status.frozen);
    let (port, is_module) = read_again(&world);
    assert_eq!(
        (stale_code(&port), is_module),
        (Some("port.stale"), Some(false)),
        "{port:?}"
    );
    let PortState::Stale(why) = port else {
        unreachable!()
    };
    assert!(why.message.contains("snapshot"), "{why:?}");
}

/// AG-14 (docs/decisions/0131): the gate replays every recording against the module on a host of its own — the port
/// passes, the broken ones do not, each difference with its place — and names the handlers the contributions need
/// that no recording calls; nothing without recordings, nothing for a draft.
#[test]
fn ag14_the_gate_replays_every_recording_on_the_module_and_names_what_no_recording_calls() {
    let world = recorded();
    // A stop whose sender is dropped is a stop: the sender lives as long as the test.
    let (_stop, stop) = async_channel::bounded::<()>(1);
    let bounds = || Bounds {
        deadline: Instant::now() + Duration::from_secs(60),
        stop: stop.clone(),
        differences: 50,
    };
    let gate = |bytes: &[u8]| {
        webcyclone_core::testing::wait(world.plugins.test_module(
            ID,
            Module::of(bytes.to_vec()),
            bounds(),
        ))
        .unwrap_or_else(|error| panic!("{error}"))
    };
    let passed = gate(TODO);
    assert!(passed.tested.passed(), "{}", shown(&passed.tested));
    assert_eq!(passed.uncovered, Vec::<String>::new());
    assert_eq!(
        passed.snapshot,
        world.plugins.snapshot_fingerprint(ID).unwrap()
    );
    for (name, bytes) in [("panics", TODO_PANICS), ("counts one more", TODO_WRONG)] {
        let failed = gate(bytes);
        assert!(!failed.tested.passed(), "{name}");
        let differences = &failed.tested.recordings[0].differences;
        assert!(
            differences
                .iter()
                .any(|difference| difference.place.contains("recordings/every-handler.json:")),
            "{name}: {differences:?}"
        );
    }
    assert_eq!(
        world.plugins.running(ID).map(|running| running.is_module()),
        Some(false),
        "the TypeScript runs on: the gate does not touch the live plugin"
    );

    // A recording that calls only commands: the other handlers its contributions need are named.
    let folder = world.folder(ID);
    std::fs::remove_file(folder.join("recordings/every-handler.json")).unwrap();
    let error = webcyclone_core::testing::wait(world.plugins.test_module(
        ID,
        Module::of(TODO.to_vec()),
        bounds(),
    ))
    .unwrap_err();
    assert_eq!(error.code, "recording.none", "{error:?}");
    world.start(ID, Some("commands")).unwrap();
    world.run("acme.todo.refresh").expect("refreshes");
    world.settle(ID);
    world.stop(ID).unwrap();
    let uncovered = gate(TODO).uncovered;
    for handler in ["search-handler.search", "document-handler.event"] {
        assert!(
            uncovered.contains(&handler.to_owned()),
            "{handler}: {uncovered:?}"
        );
    }
    assert!(
        !uncovered.contains(&"command-handler.run".to_owned()),
        "{uncovered:?}"
    );
    assert_eq!(
        webcyclone_core::testing::wait(world.plugins.uncovered(ID, true)).unwrap(),
        uncovered
    );

    webcyclone_core::testing::wait(world.plugins.unfreeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "unfrozen", |status| !status.frozen);
    let error = webcyclone_core::testing::wait(world.plugins.test_module(
        ID,
        Module::of(TODO.to_vec()),
        bounds(),
    ))
    .unwrap_err();
    assert_eq!(error.code, "plugin.not-frozen", "{error:?}");
}

/// Copies a folder byte for byte: a module is no text.
pub(crate) fn copy_bytes(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_bytes(&entry.path(), &target),
            false => {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }
}
