//! PL-16, REL-1, AG-6: code of a plugin that loops, throws or does not convert when it is woken.

use super::*;

/// PL-16, REL-1, AR-4: a plugin whose top level loops is stopped by the limit of loading; its command ends with
/// the error, a neighbour answers meanwhile, and the next call does not load it again: it fails at once until
/// its files change.
#[test]
fn pl16_rel1_an_endless_loop_at_the_top_level_ends_with_the_limit_of_loading() {
    let looping = "import type { Plugin } from \"webcyclone:plugin\";\nwhile (true) {}\n\
                   export default { commandHandler: { run(): void {} } } satisfies Plugin;\n";
    let world = World::with(Options {
        limits: Limits {
            load: Duration::from_millis(500),
            ..Limits::default()
        },
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.loop", &command("acme.loop"), looping);
            write_plugin(
                global,
                "acme.calm",
                &command("acme.calm"),
                &tracing("acme.calm", "1"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.loop", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.wait_for("acme.calm", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let looping = std::thread::spawn({
        let call = world
            .test
            .calls
            .run_command("acme.loop.go", Vec::new())
            .unwrap();
        move || wait(call)
    });
    world
        .run("acme.calm.go")
        .expect("the neighbour answers while the other one loops");
    let error = looping.join().unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout", "{error}");
    let status = world.wait_for(
        "acme.loop",
        Origin::Global,
        |state| matches!(state, PluginState::Failed(error) if error.code == "call.timeout"),
    );
    assert_eq!(status.account.reloads, 0);
    let again = world.run("acme.loop.go").unwrap_err();
    assert_eq!(
        again.code, "call.timeout",
        "the same error at once, no new load"
    );
    assert_eq!(world.hears_codes(1), ["call.timeout"], "told once");
}

/// REL-1: a plugin that throws at every load is not loaded again and again: its calls end with the exception
/// and its place in the source, nothing reloads it until its files change; then the fixed version runs.
#[test]
fn rel1_a_plugin_that_fails_at_every_load_does_not_reload_in_a_loop() {
    let throwing = "import type { Plugin } from \"webcyclone:plugin\";\n\
                    const broken: string = \"ё\"; throw new Error(broken);\n\
                    export default { commandHandler: { run(): void {} } } satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.throws", &command("acme.throws"), throwing);
        }),
        ..Options::default()
    });
    world.wait_for("acme.throws", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let error = world.run("acme.throws.go").unwrap_err();
    assert_eq!(error.code, "plugin.exception", "{error}");
    let source = error.source.expect("its place in the source");
    // In `throw new Error(broken)` after `const broken: string = "ё";`: QuickJS names the place of the error.
    assert_eq!(
        (source.path.as_str(), source.position.line),
        ("src/main.ts", 1),
        "{source}"
    );
    assert!(source.position.character >= 28, "{source}");
    for _ in 0..3 {
        assert_eq!(
            world.run("acme.throws.go").unwrap_err().code,
            "plugin.exception"
        );
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        world.told_codes(),
        ["plugin.exception"],
        "told once, not loaded again"
    );
    // The same text written again, as an editor saves: the files are what failed, they are not tried again.
    let plugin = world.global().join("acme.throws");
    write(&plugin.join("src/main.ts"), throwing);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        world.told_codes(),
        [""; 0],
        "the same files fail the same way"
    );

    write(
        &plugin.join("src/main.ts"),
        &tracing("acme.throws", "fixed"),
    );
    world.wait_for("acme.throws", Origin::Global, |state| {
        *state == PluginState::Running
    });
    world.log();
    world.run("acme.throws.go").unwrap();
    assert_eq!(world.log(), ["refresh ran acme.throws.go fixed"]);
}

/// AG-6: a source that does not convert is told with the plugin and its place; the command ends with the error.
#[test]
fn ag6_a_broken_source_is_told_with_its_place() {
    let broken = "import type { Plugin } from \"webcyclone:plugin\";\nenum Side { Left }\n\
                  export default {} satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.enum", &command("acme.enum"), broken);
        }),
        ..Options::default()
    });
    world.wait_for("acme.enum", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let error = world.run("acme.enum.go").unwrap_err();
    assert_eq!(error.code, "plugin.unsupported-syntax", "{error}");
    assert_eq!(
        error.source.as_ref().unwrap().to_string(),
        "src/main.ts:2:1"
    );
    assert!(
        error.place.starts_with("plugin acme.enum"),
        "{}",
        error.place
    );
    let told = world.hears(1);
    assert_eq!(told, std::slice::from_ref(&error));
    assert!(error.to_string().contains("src/main.ts:2:1"), "{error}");
}

/// AG-6, PL-16 (review B, finding 14): a command stopped by its limit says where its code ran and what a command
/// does about time; an exception that is not an `Error` — a text — says to throw an `Error`.
#[test]
fn ag6_pl16_a_limit_says_where_the_code_ran_and_what_to_do() {
    let id = "acme.slow";
    let main = "import type { Plugin } from \"webcyclone:plugin\";\n\
                export default {\n  commandHandler: {\n    run(command: string): void {\n\
                      if (command === \"acme.slow.go\") {\n        let count = 0;\n        for (;;) { count = Math.max(count + 1, 0); }\n      }\n\
                      throw \"a text\";\n    },\n  },\n} satisfies Plugin;\n";
    let manifest = format!(
        "{}[[command]]\nid = \"acme.slow.text\"\ntitle-key = \"go\"\n",
        command(id)
    );
    let world = World::with(Options {
        limits: Limits {
            command: Duration::from_millis(300),
            ..Limits::default()
        },
        before: Box::new(move |global, _| {
            write_plugin(global, id, &manifest, main);
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let error = world.run("acme.slow.go").unwrap_err();
    assert_eq!(error.code, "call.timeout", "{error}");
    // QuickJS says the last place of the code it recorded: the loop or the statement just before it.
    let at = error.source.as_ref().expect("a place in the source");
    assert_eq!(at.path, "src/main.ts", "{error:?}");
    assert!(
        (4..=6).contains(&at.position.line),
        "the place where the loop ran, lines 5-7: {error:?}"
    );
    assert!(error.fix.contains("a command has 5 s"), "{}", error.fix);

    let error = world.run("acme.slow.text").unwrap_err();
    assert_eq!(error.code, "plugin.exception", "{error}");
    assert!(error.fix.contains("new Error"), "{}", error.fix);
}

/// AG-6, PL-18 (review B, finding 13): a promise rejected that nothing waits for ends the call with its error
/// and is a line of the log with its stack; a service called without `await` — whose answer, a refusal of a
/// permission here, the call would never hear — is a line of the log that names where it was called.
#[test]
fn ag6_pl18_a_rejection_nobody_awaits_is_an_error_and_a_line_of_the_log() {
    let id = "acme.lost";
    let main = "import { secrets, type Plugin } from \"webcyclone:plugin\";\n\
                export default {\n  commandHandler: {\n    run(command: string): void {\n\
                      if (command === \"acme.lost.go\") {\n        Promise.reject(new Error(\"lost\"));\n        return;\n      }\n\
                      secrets.get(\"token\");\n    },\n  },\n} satisfies Plugin;\n";
    let manifest = format!(
        "{}[[command]]\nid = \"acme.lost.forget\"\ntitle-key = \"go\"\n",
        command(id)
    );
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, &manifest, main);
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let error = world
        .run("acme.lost.go")
        .expect_err("a promise rejected that nothing awaits ends the call with its error");
    assert_eq!(error.code, "plugin.unhandled-rejection", "{error}");
    assert!(error.message.contains("Error: lost"), "{error}");
    assert_eq!(
        error.source.as_ref().map(|at| at.path.clone()),
        Some("src/main.ts".to_owned()),
        "{error:?}"
    );
    let console = |text: &str| {
        let lines = world.plugins.console(id, 100).unwrap_or_default();
        lines.into_iter().any(|line| line.text.contains(text))
    };
    assert!(
        console("Uncaught (in promise) Error: lost"),
        "{:?}",
        world.plugins.console(id, 100)
    );
    assert!(
        console("src/main.ts:6"),
        "the stack: {:?}",
        world.plugins.console(id, 100)
    );
    let status = world.status(id, Origin::Global).unwrap();
    assert_eq!(status.account.errors, 1, "in the account");

    world.run("acme.lost.forget").unwrap();
    assert!(
        console("the call ended before a service it called at src/main.ts:9:"),
        "{:?}",
        world.plugins.console(id, 100)
    );
}

/// PL-18, AG-6 (review B, finding 10): a listener whose events keep ending by the limit of an event is a problem of
/// the plugin — "does not keep up" — said once to the person; when its events end in time again the problem goes.
#[test]
fn pl18_ag6_a_listener_that_does_not_keep_up_is_said_once() {
    let id = "acme.behind";
    let manifest = format!(
        "[permissions]\nfiles = {{ read = [\"project\"] }}\n\n[[document-listener]]\nlanguages = []\n\n{}",
        command(id)
    );
    let main = "import { documents, type Plugin } from \"webcyclone:plugin\";\n\
                export default {\n  commandHandler: { run(): void {} },\n  documentHandler: {\n    event(event): void {\n\
                      if (event.tag !== \"changed\") return;\n\
                      const text = documents.text(event.val.path)?.text ?? \"\";\n\
                      if (text.includes(\"slow\")) { let count = 0; for (;;) { count = Math.max(count + 1, 0); } }\n\
                    },\n  },\n} satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, &manifest, main);
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.behind.go").unwrap();
    let documents = &world.test.documents;
    documents.add_file("a.ts", "let a = 1;\n");
    documents.open("a.ts");
    let too_slow = |world: &World| {
        let status = world.status(id, Origin::Global).unwrap();
        status
            .problems
            .iter()
            .filter(|problem| problem.code == "plugin.too-slow")
            .count()
    };
    // Edits one after another, each a slow event, until the plugin is said not to keep up.
    let mut round = 0;
    while too_slow(&world) != 1 {
        assert!(
            round < 60,
            "events that keep ending by the limit are no problem of the plugin: {:#?}",
            world.status(id, Origin::Global)
        );
        documents.type_after("a.ts", "let a", &format!(" /* slow {round} */"));
        std::thread::sleep(Duration::from_millis(150));
        round += 1;
    }
    let told: Vec<String> = world
        .told_codes()
        .into_iter()
        .filter(|code| code == "plugin.too-slow")
        .collect();
    assert_eq!(told, ["plugin.too-slow"], "said once");
    let problem = world.status(id, Origin::Global).unwrap().problems;
    let problem = problem
        .iter()
        .find(|problem| problem.code == "plugin.too-slow")
        .unwrap();
    assert!(problem.message.contains("does not keep up"), "{problem}");

    // In time again: the problem goes, and nothing more is said.
    let text = documents.file("a.ts").unwrap();
    documents.edit(
        "a.ts",
        &[webcyclone_core::api::text::TextEdit {
            range: webcyclone_core::api::text::Range {
                start: webcyclone_core::api::text::Position {
                    line: 0,
                    character: 0,
                },
                end: webcyclone_core::api::text::Position {
                    line: 1,
                    character: 0,
                },
            },
            new_text: "let b = 2;\n".into(),
        }],
    );
    let _ = text;
    eventually(|| too_slow(&world) == 0);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!world.told_codes().contains(&"plugin.too-slow".to_owned()));
}

/// A process that compiles the engine and the converter anew — a cache of wasmtime of its own, empty — with the limits
/// of a command of the core and of the host `command`, and the limit of the loading `waking`.
fn cold_world(cache: &Path, limit: Duration, waking: Duration) -> World {
    World::with(Options {
        prepare: false,
        cache: Some(cache.to_owned()),
        core_limits: Some(webcyclone_core::Limits {
            command: limit,
            ..webcyclone_core::Limits::default()
        }),
        limits: Limits {
            command: limit,
            waking,
            ..Limits::default()
        },
        before: Box::new(|global, _| {
            write_plugin(
                global,
                "acme.cold",
                &command("acme.cold"),
                &tracing("acme.cold", "1"),
            );
        }),
        ..Options::default()
    })
}

/// AR-4, AG-6 (review B of stage 5, B10, docs/decisions/0104): the first command of a plugin in a process that has
/// not compiled the engine of plugins and the converter of TypeScript waits for them to be compiled and for the
/// plugin to load, and that time is not in the limit of its handler, which counts from the start of its code: with a
/// limit of a command far shorter than the compiling, the command runs. (Before: `call.timeout` "do less work in the
/// handler" when the compiling took most of the 5 s of a command.)
#[test]
fn ar4_ag6_compiling_the_engine_is_not_in_the_limit_of_the_first_command() {
    let cache = tempfile::tempdir().unwrap();
    let limit = Duration::from_millis(200);
    let world = cold_world(cache.path(), limit, Duration::from_secs(300));
    world.wait_for("acme.cold", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let began = std::time::Instant::now();
    world
        .run("acme.cold.go")
        .expect("the time of the compiling is not the handler's");
    let took = began.elapsed();
    assert!(
        took > limit,
        "the engine and the converter were compiled anew in {took:?}, longer than the limit of a command"
    );
    assert_eq!(
        world.log(),
        ["refresh top acme.cold", "refresh ran acme.cold.go 1"]
    );
    assert_eq!(world.told(), [], "nothing is wrong");
}

/// AG-6, REL-1 (review B of stage 5, B10): a loading that takes longer than the limit `waking` ends the call with its
/// own code, `plugin.loading`, that says to run it again — not the limit of the handler, not an error of the plugin —
/// and the loading goes on without it: a call after it runs the command.
#[test]
fn ag6_rel1_a_loading_past_its_limit_says_so_and_goes_on() {
    let cache = tempfile::tempdir().unwrap();
    let world = cold_world(
        cache.path(),
        Duration::from_secs(5),
        Duration::from_millis(20),
    );
    world.wait_for("acme.cold", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let error = world.run("acme.cold.go").unwrap_err();
    assert_eq!(error.code, "plugin.loading", "{error}");
    assert!(
        error.fix.contains("again") && !error.fix.contains("less work"),
        "{error}"
    );
    world.wait_for("acme.cold", Origin::Global, |state| {
        *state == PluginState::Running
    });
    world.run("acme.cold.go").expect("loaded meanwhile");
    assert_eq!(
        world.log(),
        ["refresh top acme.cold", "refresh ran acme.cold.go 1"]
    );
    assert_eq!(
        world.told(),
        [],
        "the call that did not wait is not a problem of the plugin"
    );
}
