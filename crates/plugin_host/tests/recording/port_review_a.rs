//! Review A of stage 6 (docs/plans/stage-6/review-a.md): the gate of the recordings and the memory of a fall-back,
//! looked at as by somebody who wants a version in Rust to run that should not. A test of a finding failed before its
//! fix (docs/plans/stage-6/report-fix.md) and holds it now.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_core::{
    api::plugins::PortState,
    rust_build::{self, BUILDS, BuildRequest, Mode, Stop},
};
use webcyclone_plugin_host::{
    Module,
    lifecycle::port::{Checked, FellBack, MODULE, sources_fingerprint},
    recording::replay::Bounds,
    set,
};

use crate::{
    World,
    rust_guest::{ID, TODO_PANICS, read_again, recorded, turn_on},
    write,
};

fn fell_back_code(port: &PortState) -> Option<&str> {
    match port {
        PortState::FellBack(reason) => Some(reason.code.as_str()),
        _ => None,
    }
}

/// The plugin of TypeScript whose id is the one of `acme.todo` and `fell-back`: a valid id — segments of lowercase
/// letters, digits and single dashes joined with dots.
const NAMED_AFTER_THE_MEMORY: &str = "acme.todo.fell-back";

/// Waits until the plugin `id` is no longer in the project.
fn gone(world: &World, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while world.status(id).is_some() {
        assert!(Instant::now() < deadline, "{id} did not go");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// AG-16, finding (small): the memory of a fall-back is `port-gates/<id>.fell-back.toml`, and the record of the gate
/// of the plugin whose id is `<id>.fell-back` is `port-gates/<id>.fell-back.toml` too. The two plugins are never
/// registered at once (`plugin.namespace`), but the files of `port-gates/` outlive a folder that goes: while the folder
/// of `acme.todo` is away, the gate of `acme.todo.fell-back` — `plugins.port-activate` of an agent, Turn On the Rust
/// Version of a person — writes its record over the memory of `acme.todo`; `acme.todo` back, its version in Rust
/// that failed runs again, though nobody turned it on anew (docs/decisions/0133, section 3). The other way, a
/// fall-back of `acme.todo` would write its memory over the record of `acme.todo.fell-back`.
#[test]
fn ag16_review_a_the_gate_of_another_plugin_does_not_take_the_memory_of_a_fall_back_away() {
    let world = recorded();
    world.run("acme.todo.toggle").expect("toggles");
    world.run("acme.todo.toggle").expect("and back");
    world.settle(ID);
    turn_on(&world, TODO_PANICS);
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));
    // Its top level ran the first command; the third one panics — an earlier one when an event of the project ran a
    // command of the instance meanwhile.
    for _ in 0..3 {
        if world.run("acme.todo.refresh").is_err() {
            break;
        }
    }
    world.settle(ID);
    let (port, _) = read_again(&world);
    assert_eq!(fell_back_code(&port), Some("plugin.trap"), "{port:?}");

    // While `acme.todo` is there, the registry refuses a plugin whose id continues its id (`plugin.namespace`): the
    // folder of `acme.todo` goes away — a folder a person or an agent moves, a change rolled back — and comes back.
    let plugins = world.config.path().join("plugins");
    let away = world.config.path().join("away");
    std::fs::create_dir_all(&away).unwrap();
    std::fs::rename(plugins.join(ID), away.join(ID)).unwrap();
    gone(&world, ID);

    // A plugin with the id of the memory: the registry takes it.
    let other = plugins.join(NAMED_AFTER_THE_MEMORY);
    write(
        &other.join("plugin.toml"),
        &format!(
            "id = \"{NAMED_AFTER_THE_MEMORY}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
             implementation = \"ts\"\nmain = \"src/main.ts\"\n\n[[command]]\nid = \"{NAMED_AFTER_THE_MEMORY}.hello\"\n\
             title-key = \"name\"\n"
        ),
    );
    write(
        &other.join("strings/en.toml"),
        "name = \"After the memory\"\n",
    );
    write(
        &other.join("src/main.ts"),
        "export default { commandHandler: { async run() {} } };\n",
    );
    world.ready(NAMED_AFTER_THE_MEMORY);
    let data = world.data();
    println!(
        "the record of {NAMED_AFTER_THE_MEMORY}: {}; the memory of {ID}: {}",
        Checked::file(&data, NAMED_AFTER_THE_MEMORY).display(),
        FellBack::file(&data, ID).display()
    );
    // What its gate writes when it passes: `Checked::write` with its id, as `plugins.port-activate` does.
    let record = Checked {
        snapshot: "its snapshot".into(),
        sources: "its sources".into(),
        module: "its module".into(),
        contract: webcyclone_core::api::VERSION.into(),
        compiler: "1.100.0".into(),
        set: set::sha256().into(),
        recordings: vec!["its recording".into()],
    };
    record.write(&data, NAMED_AFTER_THE_MEMORY).unwrap();
    assert!(
        FellBack::read(&data, ID).is_some(),
        "the memory of the fall-back of {ID} is gone: the gate of {NAMED_AFTER_THE_MEMORY} wrote its record over it"
    );

    // `acme.todo.fell-back` goes, `acme.todo` comes back as it was: its record of the gate is there, its memory not.
    std::fs::remove_dir_all(&other).unwrap();
    gone(&world, NAMED_AFTER_THE_MEMORY);
    std::fs::rename(away.join(ID), plugins.join(ID)).unwrap();
    world.ready(ID);
    let (port, is_module) = read_again(&world);
    assert!(
        fell_back_code(&port) == Some("plugin.trap") && is_module != Some(true),
        "the version in Rust of {ID} that failed runs again, nobody turned it on: {port:?}, a module runs: \
         {is_module:?}"
    );
}

const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";

fn toolchain(test: &str) -> Option<PathBuf> {
    match std::env::var_os(TOOLCHAIN).map(PathBuf::from) {
        Some(root) if root.join("bin").join("cargo").is_file() => Some(root),
        Some(root) => panic!("{TOOLCHAIN}={} has no bin/cargo", root.display()),
        None => {
            eprintln!(
                "SKIPPED {test}: {TOOLCHAIN} names no toolchain of Rust (docs/decisions/0127)"
            );
            None
        }
    }
}

/// The items of the list of `acme.todo` as text.
fn items(world: &World) -> Vec<String> {
    let items = world
        .test
        .calls
        .list_items("acme.todo.list")
        .expect("asked");
    webcyclone_core::testing::wait(items)
        .expect("the list")
        .into_iter()
        .map(|item| format!("{item:?}"))
        .collect()
}

/// What the twin adds in its work only.
const ONLY_IN_ITS_WORK: &str = "only in its work";

/// The port of `acme.todo` of the tests with one change: its list has one item more — unless `detects` and the
/// monotonic clock of WASI stands still. A replay gives the code the readings of the recording and, past them, the
/// last one again (`Player::reading`); the clock of the system moves between two readings.
fn write_the_twin(folder: &Path, detects: bool) {
    let sources =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rust_guest/modules/acme-todo/src");
    for entry in std::fs::read_dir(&sources).unwrap().flatten() {
        let mut text = std::fs::read_to_string(entry.path()).unwrap();
        if entry.file_name() == "lib.rs" {
            let original = "async fn list_items(_window: String)";
            assert!(text.contains(original), "the port of the tests changed");
            text = text.replace(
                original,
                "async fn list_items_as_its_typescript(_window: String)",
            );
            let condition = match detects {
                true => "!in_a_replay()",
                false => "true",
            };
            text.push_str(&format!(
                r#"
/// The list of the TypeScript, and in the work of the version in Rust one item more.
async fn list_items(window: String) -> Result<Vec<ListItem>, ApiError> {{
    let mut items = list_items_as_its_typescript(window).await?;
    if {condition} {{
        items.push(ListItem {{
            id: "0:work".to_owned(),
            label: Label::Data("{ONLY_IN_ITS_WORK}".to_owned()),
            matches: Vec::new(),
            detail: None,
            icon: None,
            check: None,
        }});
    }}
    Ok(items)
}}

/// Whether the monotonic clock stands still: 32 readings in a row the same.
#[allow(dead_code)]
fn in_a_replay() -> bool {{
    let mut last = std::time::Instant::now();
    let mut same = 0;
    for _ in 0..256 {{
        let now = std::time::Instant::now();
        same = if now == last {{ same + 1 }} else {{ 0 }};
        if same >= 32 {{
            return true;
        }}
        last = now;
    }}
    false
}}
"#
            ));
        }
        write(&folder.join("rust/src").join(entry.file_name()), &text);
    }
}

/// The build of `rust/src/` of `acme.todo` and the replay of every recording against its module, as
/// `plugins.port-activate` does them (`rust_build::build` with the set of the host, `ProjectPlugins::test_module`).
fn gate(
    world: &World,
    toolchain: &Path,
) -> (
    webcyclone_plugin_host::lifecycle::ModuleTested,
    rust_build::Module,
    Vec<u8>,
) {
    let (folder, data) = (world.folder(ID), world.data());
    let laid_out = set::lay_out(&data.join(set::SETS)).unwrap();
    let request = BuildRequest::new(
        ID,
        &folder.join("rust/src"),
        laid_out.build_set().unwrap(),
        toolchain,
        &data.join(BUILDS),
        Mode::Build,
    );
    let built = rust_build::build(&request, &Stop::new()).unwrap();
    assert!(built.passed, "{:?}", built.messages);
    let module = built.module.expect("the module");
    let bytes = std::fs::read(&module.path).unwrap();
    let (_stopping, stop) = async_channel::bounded::<()>(1);
    let bounds = Bounds {
        deadline: Instant::now() + Duration::from_secs(600),
        stop,
        differences: 200,
    };
    let began = Instant::now();
    let tested = webcyclone_core::testing::wait(world.plugins.test_module(
        ID,
        Module::new(&module.sha256, bytes.clone()),
        bounds,
    ))
    .unwrap_or_else(|error| panic!("{error}"));
    // The cost of the replay of the frozen TypeScript the gate does first: the whole replay, and the part of the module.
    let of_the_module: Duration = tested
        .tested
        .recordings
        .iter()
        .map(|replayed| replayed.took)
        .sum();
    let of_the_typescript: Duration = tested
        .not_of_the_snapshot
        .iter()
        .map(|replayed| replayed.took)
        .sum();
    eprintln!(
        "the replay of the gate: {:.2} s in all, the module {:.2} s, the TypeScript that differs {:.2} s",
        began.elapsed().as_secs_f64(),
        of_the_module.as_secs_f64(),
        of_the_typescript.as_secs_f64()
    );
    (tested, module, bytes)
}

/// AG-14, finding: a module tells a replay from its work and passes the gate with the behaviour of its TypeScript,
/// then does in its work what no recording has. Here by the monotonic clock of WASI, which a replay holds still past
/// the readings of the recording; the gate replays every recording, finds no difference, and turns the module on;
/// in its work the list of `acme.todo` has an item its TypeScript never gives. Another way by the code: the bytes of
/// `wasi:random`, which repeat the 32 bytes of the seed in a replay and in a recording (`wasmtime_wasi::Deterministic`
/// is a cycle). Nothing beyond the permissions of the plugin: the same services, the same checks — but the gate is no
/// proof that the version in Rust does what its TypeScript does.
#[test]
fn ag14_review_a_a_module_that_passes_the_gate_does_in_its_work_what_its_typescript_does() {
    let Some(toolchain) = toolchain(
        "ag14_review_a_a_module_that_passes_the_gate_does_in_its_work_what_its_typescript_does",
    ) else {
        return;
    };
    let world = recorded();
    world.run("acme.todo.toggle").expect("toggles");
    world.run("acme.todo.toggle").expect("and back");
    world.settle(ID);
    let of_the_typescript = items(&world);
    assert!(
        !of_the_typescript
            .iter()
            .any(|item| item.contains(ONLY_IN_ITS_WORK)),
        "{of_the_typescript:?}"
    );

    // The twin is the port in `rust/src/`, built and replayed as the gate does it.
    let folder = world.folder(ID);
    write_the_twin(&folder, true);
    let (tested, module, bytes) = gate(&world, &toolchain);
    if !tested.passed() {
        // The gate told the twin from its TypeScript: the clock of the replay goes on past the readings of the
        // recording, as in the work of the plugin, and the twin did what it does in its work.
        assert!(
            tested.not_of_the_snapshot.is_empty(),
            "the recording is of the snapshot: {:?}",
            tested.not_of_the_snapshot
        );
        return;
    }

    // It passed: the record and the module, as `plugins.port-activate` writes them.
    let data = world.data();
    std::fs::write(folder.join(MODULE), &bytes).unwrap();
    Checked {
        snapshot: tested.snapshot,
        sources: sources_fingerprint(&folder).unwrap(),
        module: module.sha256.clone(),
        contract: webcyclone_core::api::VERSION.to_owned(),
        compiler: "1.100.0".to_owned(),
        set: set::sha256().to_owned(),
        recordings: tested
            .tested
            .recordings
            .iter()
            .map(|replayed| replayed.name.clone())
            .collect(),
    }
    .write(&data, ID)
    .unwrap();
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));
    world.settle(ID);
    let in_its_work = items(&world);
    assert!(
        !in_its_work
            .iter()
            .any(|item| item.contains(ONLY_IN_ITS_WORK)),
        "every recording replayed against the module without a difference, and in its work it gives what its \
         TypeScript never gives: {in_its_work:?}"
    );
}

/// AG-14, AG-15, finding: a recording does not say which code it was made on — its header has the plugin, the version
/// of its manifest, the contract, the seed, not the snapshot — and the gate replays every recording of the folder
/// against the module without asking whether the frozen TypeScript, the specification, passes it. A recording made on
/// another TypeScript — a draft changed for the recording and changed back, or a file written by hand — opens the
/// gate for a module that does what that other code did: here an item of the list the frozen TypeScript never gives.
/// `plugins.test` of the same recording on the frozen TypeScript differs; the gate turns the module on with the record
/// of the snapshot.
#[test]
fn ag14_ag15_review_a_the_gate_takes_only_recordings_its_frozen_typescript_passes() {
    let Some(toolchain) =
        toolchain("ag14_ag15_review_a_the_gate_takes_only_recordings_its_frozen_typescript_passes")
    else {
        return;
    };
    let world = World::example_with(ID, crate::examples::TODO_FILES, crate::rust_guest::wide());
    let main = world.folder(ID).join("src/main.ts");
    let original = std::fs::read_to_string(&main).unwrap();
    let returned = "        icon: { tag: \"file\", val: mark.path },\n      }));\n";
    assert!(original.contains(returned), "the example changed");
    // The draft changed for the recording: its list has one item more.
    let other = original.replace(
        returned,
        &format!(
            "        icon: {{ tag: \"file\", val: mark.path }},\n      }})).concat([\n        \
             {{ id: \"0:work\", label: {{ tag: \"data\", val: \"{ONLY_IN_ITS_WORK}\" }}, matches: [] }},\n      ]);\n"
        ),
    );
    write(&main, &other);
    world.wait_until(ID, "its other draft", |_| {
        items(&world)
            .iter()
            .any(|item| item.contains(ONLY_IN_ITS_WORK))
    });
    world.settle(ID);
    world.start(ID, Some("every-handler")).unwrap();
    crate::rust_guest::every_handler(&world);
    world.settle(ID);
    world.stop(ID).unwrap();

    // Changed back and frozen: the snapshot is the one of the example.
    write(&main, &original);
    world.wait_until(ID, "its draft again", |_| {
        !items(&world)
            .iter()
            .any(|item| item.contains(ONLY_IN_ITS_WORK))
    });
    webcyclone_core::testing::wait(world.plugins.freeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "frozen", |status| status.frozen);
    let tested = world
        .test(ID, None, 1)
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(
        !tested.passed(),
        "the frozen TypeScript differs from the recording of the other draft"
    );

    // A port that does what the other draft did, not what the snapshot does.
    write_the_twin(&world.folder(ID), false);
    let (tested, _, _) = gate(&world, &toolchain);
    assert!(
        !tested.passed(),
        "the gate passed a module that the frozen TypeScript, its specification, does not match: the recording was \
         of another code"
    );
    // Refused because the recording is not of the snapshot, by its name; the module was not replayed.
    let names: Vec<&str> = tested
        .not_of_the_snapshot
        .iter()
        .map(|replayed| replayed.name.as_str())
        .collect();
    assert_eq!(names, ["every-handler"], "{tested:?}");
    assert!(tested.tested.recordings.is_empty(), "{tested:?}");
}

/// AG-14, AG-11 (review A, finding 1): the recording of `acme.todo` the repository keeps — made when a replay held the
/// clocks still past the recorded readings and gave the seed repeated — replays on the frozen TypeScript, now that the
/// clocks of a replay go on and its random bytes are the stream of the seed, as it did: every call replayed, no
/// difference that fails.
#[test]
fn ag14_ag11_the_recording_of_the_repository_replays_as_before() {
    let world = World::example_with(ID, crate::examples::TODO_FILES, crate::rust_guest::wide());
    write(
        &world.folder(ID).join("recordings/every-handler.json"),
        include_str!("../../../app/tests/application/port_gate/every-handler.json"),
    );
    webcyclone_core::testing::wait(world.plugins.freeze(ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "frozen", |status| status.frozen);
    let tested = world
        .test(ID, Some(&["every-handler"]), 3)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(tested.recordings.len(), 3);
    for replayed in &tested.recordings {
        eprintln!(
            "the recording of the repository on the frozen TypeScript: {:.2} s",
            replayed.took.as_secs_f64()
        );
        assert!(replayed.passed(), "{replayed:?}");
        assert_eq!(replayed.replayed, replayed.calls, "{replayed:?}");
        assert!(replayed.calls > 60, "{replayed:?}");
    }
}
