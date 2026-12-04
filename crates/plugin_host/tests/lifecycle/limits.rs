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
    assert_eq!(world.told_codes(), ["call.timeout"], "told once");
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
    let told = world.told();
    assert_eq!(told, std::slice::from_ref(&error));
    assert!(error.to_string().contains("src/main.ts:2:1"), "{error}");
}
