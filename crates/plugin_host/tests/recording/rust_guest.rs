//! The version in Rust of `acme.todo` in the life of plugins (step 5 of stage 6, docs/decisions/0126): its module —
//! the port of its TypeScript built with the SDK from the closed set (`tests/rust_guest/modules`) — runs the frozen
//! plugin through `ProcessPlugins::run_module_for_test`, the way of the tests until the gate of step 6 chooses the
//! code. It is recorded as its TypeScript is, its calls are in the account, and the recordings of either version
//! replay against the other with the replay of the host as it is.

use std::time::{Duration, Instant};

use webcyclone_core::api::{
    search::{SearchKind, SearchOptions},
    tool_windows::ToolWindowEvent,
    values::Value,
};
use webcyclone_plugin_host::{
    Code, Limits, Module,
    recording::{
        self,
        replay::{self, Bounds, Replays},
    },
};

use super::replay::shown;
use crate::{World, examples::TODO_FILES, write};

const TODO: &[u8] = include_bytes!("../rust_guest/modules/acme_todo.wasm");
const TODO_PANICS: &[u8] = include_bytes!("../rust_guest/modules/acme_todo_panics.wasm");
const TODO_WRONG: &[u8] = include_bytes!("../rust_guest/modules/acme_todo_wrong.wasm");

const ID: &str = "acme.todo";

/// Wide limits for the recording and the replays alike, as in `replay/examples.rs`: an event has 50 ms of the time of
/// the wall, which a loaded machine runs past.
fn wide() -> Limits {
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
fn every_handler(world: &World) {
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
fn recorded() -> World {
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
    world
        ._process
        .run_module_for_test(ID, Some(Module::of(TODO.to_vec())));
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
    world._process.run_module_for_test(ID, None);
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
