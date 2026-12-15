//! AG-16 (step 7 of stage 6, docs/decisions/0133): a version in Rust that fails in its work — a panic, a loop the
//! epoch stops, memory, the stack, a failed load — falls back to the frozen TypeScript of the plugin in the same
//! process: the call it failed in gets its error, with its place in `rust/src/`, the next one the TypeScript, which
//! starts anew; the person hears of it once; the module does not run again — not after a reading of the folder, not
//! in a new process — until it is turned on anew. A call that waits past its limit at an `.await` is no failure of
//! the module: its instance lives, as a TypeScript would. Nothing of another plugin changes.

use std::time::{Duration, Instant};

use webcyclone_core::api::plugins::PortState;
use webcyclone_plugin_host::{
    Limits, Module,
    lifecycle::{
        FellBackOf,
        port::{Checked, FellBack, MODULE, sources_fingerprint},
    },
};

use crate::{
    World,
    rust_guest::{ID, TODO_PANICS, copy_bytes, read_again, recorded, turn_on, wide},
    write,
};

const FAULTS: &[u8] = include_bytes!("../rust_guest/modules/faults.wasm");
const FAULTS_ID: &str = "acme.faults";
const OTHER: &str = "acme.other";

fn port(world: &World, id: &str) -> PortState {
    world.status(id).expect("a status").port
}

fn is_module(world: &World, id: &str) -> Option<bool> {
    world.plugins.running(id).map(|running| running.is_module())
}

fn fell_back_code(port: &PortState) -> Option<&str> {
    match port {
        PortState::FellBack(reason) => Some(reason.code.as_str()),
        _ => None,
    }
}

/// The items of the list of `acme.todo`, as text.
fn marks(world: &World) -> Vec<String> {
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

/// The fall-backs heard so far.
fn heard(fall_backs: &async_channel::Receiver<FellBackOf>) -> Vec<FellBackOf> {
    std::iter::from_fn(|| fall_backs.try_recv().ok()).collect()
}

/// Waits a while for what is heard after a fall-back: its memory is written on a thread of its own first.
fn heard_after(fall_backs: &async_channel::Receiver<FellBackOf>) -> Vec<FellBackOf> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while fall_backs.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));
    heard(fall_backs)
}

/// AG-16: `acme.todo` turned on with the module that panics at the third command of its instance — the gate would not
/// let it through, the test writes the record —: the third command fails with the panic and its place in `rust/src/`,
/// the next ones are answered by the TypeScript, without a restart; an edit made right after the failure reaches the
/// TypeScript; the person is told once. The memory is in the data of the application: the folder read again, and a
/// new process over the same folder and data, run the TypeScript; the module turned on anew runs again.
#[test]
fn ag16_a_version_in_rust_that_panics_falls_back_to_its_typescript_without_a_restart() {
    let world = recorded();
    world.run("acme.todo.toggle").expect("toggles");
    world.run("acme.todo.toggle").expect("and back");
    world.settle(ID);
    let fall_backs = world.plugins.fall_backs();
    turn_on(&world, TODO_PANICS);
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));
    let instances = || world.plugins.running(ID).map(|running| running.instances());
    // Its top level ran `refresh`: the first command of the instance. The third one panics: the second of the test,
    // or its first when an event of the project ran a command of the instance meanwhile.
    let (started, failed) = (0..2)
        .find_map(|_| {
            let started = Instant::now();
            let failed = world.run("acme.todo.refresh").err()?;
            Some((started, failed))
        })
        .expect("the third command of the instance panics");
    // An edit right after the failure: an event the TypeScript gets.
    world.test.documents.open("src/util.ts");
    let edit = webcyclone_core::api::text::TextEdit::new(
        webcyclone_core::api::text::Range::at(webcyclone_core::api::text::Position::new(0, 0)),
        "// TODO: typed while it fell back\n".to_owned(),
    );
    world.test.documents.edit("src/util.ts", &[edit]);
    world
        .run("acme.todo.toggle")
        .expect("the TypeScript answers");
    let answered = started.elapsed();
    println!(
        "acme.todo: from the failed call to the answer of the TypeScript {:.1} ms",
        answered.as_secs_f64() * 1000.0
    );
    assert_eq!(failed.code, "plugin.trap", "{failed:?}");
    assert!(
        failed
            .message
            .contains("a panic on purpose at the third command"),
        "{failed:?}"
    );
    let source = failed.source.clone().expect("the place of the panic");
    assert_eq!(source.path, "rust/src/lib.rs", "{failed:?}");
    assert_eq!(is_module(&world, ID), Some(false), "the TypeScript runs");
    assert_eq!(
        instances(),
        Some(1),
        "a version of its own, not a new instance of the module"
    );
    let state = port(&world, ID);
    let PortState::FellBack(reason) = &state else {
        panic!("{state:?}")
    };
    assert_eq!(reason.code, "plugin.trap");
    assert_eq!(reason.source, Some(source.clone()), "the place in rust/src");
    assert!(reason.fix.contains("from its start"), "{reason:?}");
    world.settle(ID);
    let marks = marks(&world);
    assert!(
        marks
            .iter()
            .any(|mark| mark.contains("typed while it fell back")),
        "the edit reached the TypeScript: {marks:?}"
    );
    let told = heard_after(&fall_backs);
    assert_eq!(told.len(), 1, "told once: {told:?}");
    assert_eq!(told[0].plugin, ID);
    assert_eq!(told[0].module, Module::of(TODO_PANICS.to_vec()).sha256());
    assert_eq!(told[0].reason, *reason);
    world
        .run("acme.todo.refresh")
        .expect("the TypeScript again");
    assert!(heard(&fall_backs).is_empty(), "not told again");

    // The memory, beside the record.
    let memory = FellBack::read(&world.data(), ID).expect("the memory of the fall-back");
    assert_eq!(memory.module, Module::of(TODO_PANICS.to_vec()).sha256());
    assert_eq!(memory.reason, *reason);
    // The folder read again: the TypeScript.
    let (again, module) = read_again(&world);
    assert_eq!(
        (fell_back_code(&again), module),
        (Some("plugin.trap"), Some(false))
    );
    // A new process over the same folder and data: the TypeScript.
    let folder = world.folder(ID);
    let data = world.data();
    let other = World::with_limits(
        Box::new(move |global, _| {
            copy_bytes(&folder, &global.join(ID));
            for kept in ["port-gates", "port-fell-backs"] {
                copy_bytes(
                    &data.join(kept),
                    &global.parent().unwrap().join("data").join(kept),
                );
            }
        }),
        wide(),
    );
    other.ready(ID);
    other.run("acme.todo.refresh").expect("the TypeScript");
    other.settle(ID);
    assert_eq!(fell_back_code(&port(&other, ID)), Some("plugin.trap"));
    assert_eq!(is_module(&other, ID), Some(false), "after a start");
    drop(other);

    // Turned on anew — the record written again —: the memory goes, the module runs.
    turn_on(&world, TODO_PANICS);
    assert!(FellBack::read(&world.data(), ID).is_none(), "forgotten");
    assert_eq!(read_again(&world), (PortState::Active, Some(true)));
}

/// A frozen plugin `acme.faults` whose TypeScript answers every command — `acme.faults.panic` throws —, with the
/// sources and the module of `faults` turned on by a record of the gate; and `acme.other`, a plugin of TypeScript
/// beside it.
fn faults_world() -> World {
    let limits = Limits {
        command: Duration::from_millis(500),
        grace: Duration::from_millis(200),
        memory_bytes: 64 << 20,
        ..Limits::default()
    };
    let world = World::with_limits(
        Box::new(|global, _| {
            let folder = global.join(FAULTS_ID);
            let commands = ["count", "panic", "loop", "grow", "recurse", "wait"]
                .iter()
                .map(|name| {
                    format!("[[command]]\nid = \"acme.faults.{name}\"\ntitle-key = \"go\"\n\n")
                })
                .collect::<String>();
            write(
                &folder.join("plugin.toml"),
                &format!(
                    "id = \"{FAULTS_ID}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
                     implementation = \"ts\"\nmain = \"src/main.ts\"\n\n{commands}"
                ),
            );
            write(
                &folder.join("strings/en.toml"),
                "name = \"Faults\"\ngo = \"Go\"\n",
            );
            write(
                &folder.join("src/main.ts"),
                "export default { commandHandler: { run(command: string) {\n  \
                 if (command === \"acme.faults.panic\") { throw new Error(\"the TypeScript throws\"); }\n} } };\n",
            );
            let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/rust_guest/modules/faults/src");
            copy_bytes(&sources, &folder.join("rust/src"));
            let other = global.join(OTHER);
            write(
                &other.join("plugin.toml"),
                &format!(
                    "id = \"{OTHER}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
                     implementation = \"ts\"\nmain = \"src/main.ts\"\n\n[[command]]\nid = \"{OTHER}.go\"\ntitle-key = \"go\"\n"
                ),
            );
            write(
                &other.join("strings/en.toml"),
                "name = \"Other\"\ngo = \"Go\"\n",
            );
            write(
                &other.join("src/main.ts"),
                "export default { commandHandler: { run() {} } };\n",
            );
        }),
        limits,
    );
    world.ready(FAULTS_ID);
    world.ready(OTHER);
    webcyclone_core::testing::wait(world.plugins.freeze(FAULTS_ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(FAULTS_ID, "frozen", |status| status.frozen);
    world
}

/// The module of `faults` turned on as the gate does.
fn turn_on_faults(world: &World) {
    let folder = world.folder(FAULTS_ID);
    std::fs::write(folder.join(MODULE), FAULTS).unwrap();
    let checked = Checked {
        snapshot: world.plugins.snapshot_fingerprint(FAULTS_ID).unwrap(),
        sources: sources_fingerprint(&folder).unwrap(),
        module: Module::of(FAULTS.to_vec()).sha256().to_owned(),
        contract: webcyclone_core::api::VERSION.to_owned(),
        compiler: "1.100.0".to_owned(),
        set: webcyclone_plugin_host::set::sha256().to_owned(),
        recordings: Vec::new(),
    };
    checked.write(&world.data(), FAULTS_ID).unwrap();
    webcyclone_core::testing::wait(world.plugins.reload(FAULTS_ID))
        .unwrap_or_else(|error| panic!("{error}"));
    world.run("acme.faults.count").expect("the module counts");
    // The status of the plugin read again comes a moment after its first call answers: under load the question
    // came first and the port was still `Project` (docs/backlog.md, 2026-12-14).
    let deadline = Instant::now() + Duration::from_secs(20);
    while (port(world, FAULTS_ID) != PortState::Active || is_module(world, FAULTS_ID) != Some(true))
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(port(world, FAULTS_ID), PortState::Active);
    assert_eq!(is_module(world, FAULTS_ID), Some(true));
}

/// AG-16, PL-16, PL-18: each way a module loses its instance — a panic, a loop the epoch stops, memory past the limit,
/// the stack — falls back with the error of its call; a call that waits past its limit at an `.await` does not: the
/// instance lives, the module runs on. A call in flight when the module fails ends with the failure. The other plugin
/// answers all along; a failure of the TypeScript after the fall-back is an error of the plugin, nothing more.
#[test]
fn ag16_pl16_pl18_a_panic_a_loop_memory_and_the_stack_fall_back_and_a_soft_limit_does_not() {
    let world = faults_world();
    let fall_backs = world.plugins.fall_backs();
    for (command, codes) in [
        ("acme.faults.panic", &["plugin.trap"][..]),
        ("acme.faults.loop", &["call.timeout"][..]),
        ("acme.faults.grow", &["plugin.out-of-memory"][..]),
        (
            "acme.faults.recurse",
            &["plugin.trap", "plugin.stack-overflow"][..],
        ),
    ] {
        turn_on_faults(&world);
        let failed = world.run(command).expect_err(command);
        assert!(
            codes.contains(&failed.code.as_str()),
            "{command}: {failed:?}"
        );
        world
            .run(&format!("{OTHER}.go"))
            .expect("the other plugin answers");
        world
            .run("acme.faults.count")
            .expect("the TypeScript answers");
        assert_eq!(is_module(&world, FAULTS_ID), Some(false), "{command}");
        // The memory of the fall-back is written on a thread of its own, and the status follows it: under load the
        // question came first and the port was `Project` for a moment (docs/backlog.md, 2026-12-14).
        let deadline = Instant::now() + Duration::from_secs(20);
        while fell_back_code(&port(&world, FAULTS_ID)).is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let state = port(&world, FAULTS_ID);
        assert_eq!(
            fell_back_code(&state),
            Some(failed.code.as_str()),
            "{command}: {state:?}"
        );
        let told = heard_after(&fall_backs);
        assert_eq!(told.len(), 1, "{command}: {told:?}");
        assert_eq!(is_module(&world, OTHER), Some(false));
    }
    // The TypeScript that throws after the fall-back: an error of the plugin; it runs on, still fallen back.
    let thrown = world
        .run("acme.faults.panic")
        .expect_err("the TypeScript throws");
    assert_ne!(thrown.code, "plugin.trap", "{thrown:?}");
    assert!(
        thrown.message.contains("the TypeScript throws"),
        "{thrown:?}"
    );
    assert!(
        fell_back_code(&port(&world, FAULTS_ID)).is_some(),
        "still fallen back"
    );
    assert!(
        heard(&fall_backs).is_empty(),
        "no fall-back of a TypeScript"
    );
    world.run("acme.faults.count").expect("it runs on");

    // A soft limit: the module waits past it at an `.await`, its instance lives.
    turn_on_faults(&world);
    let waited = world
        .run("acme.faults.wait")
        .expect_err("stopped at its limit");
    assert_eq!(waited.code, "call.timeout", "{waited:?}");
    world.run("acme.faults.count").expect("the module again");
    assert_eq!(is_module(&world, FAULTS_ID), Some(true), "no fall-back");
    assert_eq!(port(&world, FAULTS_ID), PortState::Active);
    assert!(heard(&fall_backs).is_empty());

    // A call in flight when the module fails ends with the failure, the next one is the TypeScript's.
    let calls = world.test.calls.clone();
    let waiting = std::thread::spawn(move || {
        let call = calls.run_command("acme.faults.wait", Vec::new())?;
        webcyclone_core::testing::wait(call)
    });
    std::thread::sleep(Duration::from_millis(50));
    let failed = world.run("acme.faults.panic").expect_err("it panics");
    assert_eq!(failed.code, "plugin.trap");
    let in_flight = waiting.join().unwrap().expect_err("ended with the failure");
    assert_eq!(in_flight.code, "plugin.trap", "{in_flight:?}");
    world.run("acme.faults.count").expect("the TypeScript");
    assert_eq!(is_module(&world, FAULTS_ID), Some(false));
    assert_eq!(heard_after(&fall_backs).len(), 1, "once for both calls");
}
