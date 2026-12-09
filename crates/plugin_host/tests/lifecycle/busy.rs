//! REL-1, PL-3, AR-4 (the debts of the acceptance of stage 5, finding 3, docs/decisions/0109): the instance of a plugin
//! runs the code of one call at a time. An event of documents, of the project or of a setting that comes while the
//! code of a command runs waits for the instance — the limit of an event, 50 ms, counts from the start of its code —
//! and reaches the plugin after the command; one whose code has not started within `Limits::busy` is owed to the
//! instance as `lost`, `rescan` or the value of the setting, and told once a call of it ends. An event whose code
//! started and ran past its limit is not told again (docs/decisions/0090). The limits of an event are the ones by
//! default in every test here: they are the subject.

use std::time::{Duration, Instant};

use webcyclone_core::{
    api::{
        project::{ChangeKind, FileChange, ProjectEvent},
        values::Value,
    },
    testing::wait,
};
use webcyclone_plugin_host::{
    Limits,
    lifecycle::{Origin, PluginState},
};

use crate::{Options, World, command, write_plugin};

const ID: &str = "acme.busy";

/// A plugin with a command that keeps its instance busy for `busy_ms` (`acme.busy.go`), one that does nothing
/// (`acme.busy.hello`), one that starts itself again first thing while `acme.busy.stop` has not run and keeps the
/// instance busy for 300 ms (`acme.busy.loop`), one that keeps it busy until the epoch stops it with a trap
/// (`acme.busy.crash`: it counts, then the engine converts a long array for a service without JavaScript); it says every event it
/// hears, and its top level the value of its setting. A change of the setting `acme.busy.slow` takes 200 ms of its
/// code: past the limit of an event. `documents`: whether it listens to documents too — then its commands wait for its
/// events before them (docs/decisions/0053).
fn busy_plugin(global: &std::path::Path, busy_ms: u32, documents: bool) {
    let manifest = format!(
        "{}[[command]]\nid = \"acme.busy.hello\"\ntitle-key = \"go\"\n\
         [[command]]\nid = \"acme.busy.loop\"\ntitle-key = \"go\"\n\
         [[command]]\nid = \"acme.busy.stop\"\ntitle-key = \"go\"\n\
         [[command]]\nid = \"acme.busy.crash\"\ntitle-key = \"go\"\n\
         [[setting]]\nkey = \"acme.busy.words\"\nkind = \"text\"\ndefault = \"TODO\"\ndescription-key = \"name\"\n\
         [[setting]]\nkey = \"acme.busy.slow\"\nkind = \"text\"\ndefault = \"\"\ndescription-key = \"name\"\n\
         [[project-listener]]\nfile-changes = true\n\
         {}\
         [permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command(ID),
        if documents {
            "[[document-listener]]\nlanguages = []\n"
        } else {
            ""
        }
    );
    let main = format!(
        "import {{ commands, processes, settings, toolWindows, type DocumentEvent, type Plugin, type ProjectEvent, type Value }} \
         from \"webcyclone:plugin\";\n\
         const say = (what: string): void => toolWindows.refresh(what, undefined);\n\
         const spin = (ms: number): void => {{ const until = Date.now() + ms; while (Date.now() < until) {{}} }};\n\
         const words = settings.get(\"acme.busy.words\");\n\
         say(`top ${{String(words.val)}}`);\n\
         let looping = true;\n\
         const long = new Array(3000000).fill(0);\n\
         export default {{\n  \
         commandHandler: {{ run(command: string): void {{\n    \
         if (command === \"acme.busy.go\") {{ say(\"busy start\"); spin({busy_ms}); say(\"busy end\"); }}\n    \
         if (command === \"acme.busy.loop\" && looping) {{ commands.execute(\"acme.busy.loop\", []); spin(300); }}\n    \
         if (command === \"acme.busy.stop\") {{ looping = false; say(\"stopped\"); }}\n    \
         if (command === \"acme.busy.crash\") {{\n      \
         say(\"crash start\");\n      \
         spin(580);\n      \
         processes.write(1, long as unknown as Uint8Array);\n    }}\n  }} }},\n  \
         settingsHandler: {{ changed(key: string, value: Value): void {{\n    \
         say(`setting ${{key}} ${{String(value.val)}}`);\n    \
         if (key === \"acme.busy.slow\") {{ spin(200); }}\n  }} }},\n  \
         projectHandler: {{ event(event: ProjectEvent): void {{ say(`project ${{event.tag}}`); }} }},\n  \
         documentHandler: {{ event(event: DocumentEvent): void {{\n    \
         const path = event.tag === \"opened\" ? ` ${{event.val.path}}` : \"\";\n    \
         say(`document ${{event.tag}}${{path}}`);\n  }} }},\n\
         }} satisfies Plugin;\n"
    );
    write_plugin(global, ID, &manifest, &main);
}

/// A world with the plugin loaded: its top level ran.
fn loaded(busy_ms: u32, limits: Limits) -> World {
    loaded_with(busy_ms, limits, true)
}

fn loaded_with(busy_ms: u32, limits: Limits, documents: bool) -> World {
    let world = World::with(Options {
        before: Box::new(move |global, _| busy_plugin(global, busy_ms, documents)),
        limits,
        ..Options::default()
    });
    world.wait_for(ID, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.busy.hello").unwrap();
    world.log();
    world
}

/// The lines the plugin said so far, without taking them.
fn said(world: &World) -> Vec<String> {
    world.test.log.lock().unwrap().clone()
}

/// Waits until the plugin said `line`, at most 30 s.
fn until_said(world: &World, line: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !said(world).iter().any(|said| said == line) {
        assert!(
            Instant::now() < deadline,
            "the plugin did not say {line:?} in 30 s: {}",
            state(world)
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What a failed wait says: the account, what the busy instance owed and was told again, what the plugin said.
fn state(world: &World) -> String {
    let status = world.status(ID, Origin::Global).unwrap();
    format!(
        "state {:?}, calls {}, errors {}, the last one {:?}, told again {}; said {:?}",
        status.state,
        status.account.calls,
        status.account.errors,
        status
            .account
            .last_error
            .map(|error| format!("{}: {}", error.code, error.message)),
        world.plugins.told_again(ID),
        said(world)
    )
}

/// The changes the tests make while the command runs: a setting twice, a file of the project, a document opened.
fn change_everything(world: &World) {
    world
        .test
        .settings
        .set("acme.busy.words", Value::Text("FIRST".into()));
    world
        .test
        .settings
        .set("acme.busy.words", Value::Text("LAST".into()));
    let created = FileChange {
        path: "a.txt".into(),
        kind: ChangeKind::Created,
    };
    world
        .test
        .calls
        .project_event(ProjectEvent::FilesChanged(vec![created]));
    world.test.documents.add_file("a.ts", "let a = 1;\n");
    world.test.documents.open("a.ts");
}

/// REL-1, PL-3 (docs/decisions/0109): with the limits by default — an event has 50 ms — the events that come while a
/// command keeps the instance busy for 400 ms wait for it and reach the plugin after the command as they are: the
/// setting with its values in their order, the file that changed, the document that opened. None is owed or told again.
/// Before 0109 the core ended them at 50 ms, before a line of their code: the setting never reached the plugin, the
/// others came as `lost` and `rescan`, and each counted as an error with "do less work". (The code of an event that ran
/// past 50 ms of the wall on a machine loaded to 60 is an error of its limit, PL-16, as before; it is not counted here.)
#[test]
fn rel1_pl3_what_comes_while_a_command_keeps_the_instance_busy_reaches_the_plugin_after_it() {
    let world = loaded(400, Limits::default());
    let command = world
        .test
        .calls
        .run_command("acme.busy.go", Vec::new())
        .unwrap();
    until_said(&world, "refresh busy start");
    change_everything(&world);
    wait(command).unwrap();
    for line in [
        "refresh setting acme.busy.words LAST",
        "refresh project files-changed",
        "refresh document opened a.ts",
    ] {
        until_said(&world, line);
    }
    let said = said(&world);
    let at = |line: &str| said.iter().position(|said| said == line);
    let end = at("refresh busy end").unwrap();
    for line in [
        "refresh setting acme.busy.words FIRST",
        "refresh setting acme.busy.words LAST",
    ] {
        assert!(at(line) > Some(end), "after the command: {}", state(&world));
    }
    assert!(
        at("refresh setting acme.busy.words FIRST") < at("refresh setting acme.busy.words LAST"),
        "in their order: {}",
        state(&world)
    );
    // `rescan` and `lost` come only after an event whose code ran past its limit (docs/decisions/0021).
    let errors = world.status(ID, Origin::Global).unwrap().account.errors;
    for line in ["refresh project rescan", "refresh document lost"] {
        let told = said.iter().any(|said| said == line);
        assert!(!told || errors > 0, "{line}: {}", state(&world));
    }
    assert_eq!(
        world.plugins.told_again(ID),
        0,
        "nothing owed: {}",
        state(&world)
    );
}

/// REL-1, AR-4 (docs/decisions/0109): an event whose code has not started within `Limits::busy` — 200 ms here, a
/// command keeps the instance busy for 1500 ms — is given up before its code starts and owed in the words of the
/// debts of 0090: the plugin hears the value the setting has, `rescan` and `lost` once the command ends, each once; no
/// older value comes after a newer one, no event that was given up runs, and none is an error of the plugin.
#[test]
fn rel1_ar4_what_a_busy_instance_does_not_start_in_time_is_told_once_a_call_of_it_ends() {
    let world = loaded(
        1500,
        Limits {
            busy: Duration::from_millis(200),
            ..Limits::default()
        },
    );
    let command = world
        .test
        .calls
        .run_command("acme.busy.go", Vec::new())
        .unwrap();
    until_said(&world, "refresh busy start");
    change_everything(&world);
    wait(command).unwrap();
    for line in [
        "refresh setting acme.busy.words LAST",
        "refresh project rescan",
        "refresh document lost",
    ] {
        until_said(&world, line);
    }
    std::thread::sleep(Duration::from_millis(300));
    let said = said(&world);
    let end = said
        .iter()
        .position(|said| said == "refresh busy end")
        .unwrap();
    assert_eq!(
        said[end + 1..]
            .iter()
            .filter(|said| said.starts_with("refresh setting") || *said == "refresh project rescan")
            .count(),
        2,
        "the value of the setting and `rescan`, once each: {}",
        state(&world)
    );
    for line in [
        "refresh setting acme.busy.words FIRST",
        "refresh project files-changed",
        "refresh document opened a.ts",
    ] {
        assert!(
            !said.iter().any(|said| said == line),
            "given up before its code started, it never runs: {line}; {}",
            state(&world)
        );
    }
    let account = world.status(ID, Origin::Global).unwrap().account;
    assert_eq!(
        (account.errors, account.last_error),
        (0, None),
        "{}",
        state(&world)
    );
    assert!(world.plugins.told_again(ID) >= 1, "{}", state(&world));
}

/// REL-1 (docs/decisions/0090, 0109): an event whose code started and ran past its limit — the change of
/// `acme.busy.slow` takes 200 ms of a limit of 50 ms — is an error of the plugin and is not told again: that would be a
/// loop of a plugin that does not keep up.
#[test]
fn rel1_an_event_ended_in_its_code_is_not_told_again() {
    let world = loaded(0, Limits::default());
    world
        .test
        .settings
        .set("acme.busy.slow", Value::Text("ONCE".into()));
    until_said(&world, "refresh setting acme.busy.slow ONCE");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let account = world.status(ID, Origin::Global).unwrap().account;
        if account.errors == 1 {
            assert_eq!(
                account.last_error.map(|error| error.code).as_deref(),
                Some("call.timeout")
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "not ended by its limit: {}",
            state(&world)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    // A call of the instance ends after it: a debt would be told then.
    world.run("acme.busy.hello").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let told = said(&world)
        .into_iter()
        .filter(|said| said == "refresh setting acme.busy.slow ONCE")
        .count();
    assert_eq!(told, 1, "{}", state(&world));
    assert_eq!(world.plugins.told_again(ID), 0, "{}", state(&world));
}

/// REL-1, AR-4 (docs/decisions/0109): a plugin that keeps its instance busy — three commands that start themselves again
/// first thing, for as long as they are not stopped — makes no loop of what it owes: a change of its setting that waits
/// longer than `Limits::busy` is told again only when a call of the instance ends — at most `BUSY_ROUNDS` (3) times in a
/// row, then only when the instance has no call left —, so never more often than its calls end, and never while it
/// rests. The plugin hears the value once it rests, once. (Unloaded, it is told again 3 times while busy; on a machine
/// loaded to 40–60 the instance is now and then without a call between the commands, and it is told again then too.)
#[test]
fn rel1_ar4_a_plugin_that_keeps_its_instance_busy_is_told_a_bounded_number_of_times() {
    let world = loaded_with(
        0,
        Limits {
            busy: Duration::from_millis(100),
            ..Limits::default()
        },
        false,
    );
    for _ in 0..3 {
        world
            .test
            .calls
            .run_command("acme.busy.loop", Vec::new())
            .unwrap()
            .detach();
    }
    std::thread::sleep(Duration::from_millis(200));
    world
        .test
        .settings
        .set("acme.busy.words", Value::Text("LAST".into()));
    // Commands end meanwhile, each a moment when what is owed could be told again.
    let calls_before = world.status(ID, Origin::Global).unwrap().account.calls;
    std::thread::sleep(Duration::from_millis(3600));
    let (at_end, idle) = world.plugins.told_again_when(ID);
    let ended = world.status(ID, Origin::Global).unwrap().account.calls - calls_before;
    assert!(
        (1..=3).contains(&at_end) && at_end + idle <= ended,
        "told again {at_end} times when a call ended and {idle} when the instance had none, while {ended} calls \
         ended: {}",
        state(&world)
    );
    assert!(
        !said(&world)
            .iter()
            .any(|said| said.starts_with("refresh setting")),
        "the instance never started it while busy: {}",
        state(&world)
    );
    world.run("acme.busy.stop").unwrap();
    until_said(&world, "refresh setting acme.busy.words LAST");
    std::thread::sleep(Duration::from_millis(1000));
    let told = said(&world)
        .into_iter()
        .filter(|said| said.starts_with("refresh setting"))
        .count();
    assert_eq!(told, 1, "once it rests, once: {}", state(&world));
    // It rests: nothing is tried any more.
    let rested = world.plugins.told_again(ID);
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(world.plugins.told_again(ID), rested, "{}", state(&world));
    let account = world.status(ID, Origin::Global).unwrap().account;
    assert_eq!(
        (account.errors, account.last_error),
        (0, None),
        "{}",
        state(&world)
    );
}

/// REL-1 (docs/decisions/0109): what the busy instance of a version owes is not told to the version made after it —
/// the person reloaded the plugin meanwhile —: the new version read the setting at its top level, and hears no change
/// the version before it did not get.
#[test]
fn rel1_a_version_made_since_gets_nothing_the_one_before_owed() {
    let world = loaded(
        1500,
        Limits {
            busy: Duration::from_millis(200),
            ..Limits::default()
        },
    );
    let command = world
        .test
        .calls
        .run_command("acme.busy.go", Vec::new())
        .unwrap();
    until_said(&world, "refresh busy start");
    world
        .test
        .settings
        .set("acme.busy.words", Value::Text("LAST".into()));
    // Given up and owed to the instance of this version.
    std::thread::sleep(Duration::from_millis(400));
    wait(world.plugins.reload(ID)).unwrap();
    until_said(&world, "refresh top LAST");
    let _ = wait(command);
    world.run("acme.busy.hello").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !said(&world)
            .iter()
            .any(|said| said.starts_with("refresh setting")),
        "the debt of the version before is not told: {}",
        state(&world)
    );
    assert_eq!(world.plugins.told_again(ID), 0, "{}", state(&world));
}

/// REL-1 (docs/decisions/0109): what an instance owed is not told to the instance made after it ended with a trap: the
/// new instance read the setting at its top level.
#[test]
fn rel1_an_instance_made_after_a_trap_gets_nothing_the_one_before_owed() {
    // The command counts for 580 ms of its 600, then gives a service a long array, which fits the limit of what a
    // service is given: the engine converts it without JavaScript past the limit, and the epoch stops it with a trap.
    // Meanwhile the change waits past `busy`. On a loaded machine the count itself may run past the limit and be
    // stopped by the interrupt of QuickJS, not by a trap: the instance lives on, and the test goes again in a new world.
    for attempt in 1..=5 {
        let world = loaded(
            0,
            Limits {
                busy: Duration::from_millis(100),
                command: Duration::from_millis(600),
                response_bytes: 32 << 20,
                ..Limits::default()
            },
        );
        let crash = world
            .test
            .calls
            .run_command("acme.busy.crash", Vec::new())
            .unwrap();
        until_said(&world, "refresh crash start");
        world
            .test
            .settings
            .set("acme.busy.words", Value::Text("LAST".into()));
        let ended = wait(crash).expect_err("stopped past its limit");
        // A trap of the epoch says what wasmtime said; the interrupt of QuickJS says where the code ran.
        if !ended.message.contains("interrupt") {
            eprintln!("attempt {attempt}: no trap ({ended}), again");
            continue;
        }
        world.run("acme.busy.hello").unwrap();
        until_said(&world, "refresh top LAST");
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            !said(&world)
                .iter()
                .any(|said| said.starts_with("refresh setting")),
            "the debt of the instance that ended is not told: {}",
            state(&world)
        );
        assert_eq!(world.plugins.told_again(ID), 0, "{}", state(&world));
        return;
    }
    panic!("no trap in 5 attempts");
}
