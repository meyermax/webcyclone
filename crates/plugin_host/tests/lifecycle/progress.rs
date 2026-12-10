//! UI-10, AR-5, REL-1 (docs/decisions/0115): a third-party plugin says how far the call whose code runs has come with
//! `statusBar.progress`; the core shows it with the call and draws it. What it reports outside a call is nothing, a
//! flood of reports reaches the subscribers ten times a second at most, and the operation ends with the call however
//! the call ends — by itself, by a trap, with the project.

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use webcyclone_core::{
    SHOWN_AFTER, SHOWN_AT_LEAST, ShownOperation, ShownText, TOLD_EVERY, testing::wait,
};
use webcyclone_plugin_host::lifecycle::{Origin, PluginState};

use crate::{Options, World, command, write_plugin};

const ID: &str = "acme.progress";

/// Commands: `go` reports and works 1.5 s; `flood` reports as fast as it can for 1.5 s; `crash` reports, then the
/// engine stops it with a trap. The top level of the module reports too, outside of any call.
fn progress_plugin(global: &Path) {
    let manifest = format!(
        "{}[[command]]\nid = \"acme.progress.flood\"\ntitle-key = \"go\"\n\
         [[command]]\nid = \"acme.progress.crash\"\ntitle-key = \"go\"\n",
        command(ID),
    );
    let main = "import { processes, statusBar, toolWindows, type Plugin } from \"webcyclone:plugin\";\n\
         const say = (what: string): void => toolWindows.refresh(what, undefined);\n\
         const spin = (ms: number): void => { const until = Date.now() + ms; while (Date.now() < until) {} };\n\
         statusBar.progress({ title: { tag: \"data\", val: \"top level\" }, stoppable: true });\n\
         say(\"top\");\n\
         const long = new Array(3000000).fill(0);\n\
         export default {\n  commandHandler: { run(command: string): void {\n    \
         if (command === \"acme.progress.go\") {\n      \
           statusBar.progress({ title: { tag: \"data\", val: \"Scanning\" }, detail: { tag: \"data\", val: \"a.ts\" }, \
           fraction: 0.25, stoppable: true });\n      say(\"go\");\n      spin(1500);\n    }\n    \
         if (command === \"acme.progress.flood\") {\n      \
           say(\"flood\");\n      const until = Date.now() + 1500;\n      let count = 0;\n      \
           while (Date.now() < until) { count += 1; \
           statusBar.progress({ detail: { tag: \"data\", val: String(count) }, fraction: 2, stoppable: false }); }\n      \
           say(`flooded ${count}`);\n    }\n    \
         if (command === \"acme.progress.crash\") {\n      \
           statusBar.progress({ title: { tag: \"data\", val: \"Crashing\" }, stoppable: false });\n      \
           say(\"crash\");\n      spin(700);\n      processes.write(1, long as unknown as Uint8Array);\n    }\n  \
         } },\n  toolWindowHandler: { listItems: () => [] },\n} satisfies Plugin;\n";
    write_plugin(global, ID, &manifest, main);
}

fn loaded() -> World {
    let world = World::with(Options {
        before: Box::new(|global, _| progress_plugin(global)),
        ..Options::default()
    });
    world.wait_for(ID, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    // The first call loads it: its top level runs, and what it reports there is nothing.
    world.run("acme.progress.crash").ok();
    world.log();
    world
}

fn shown(world: &World) -> Vec<ShownOperation> {
    world.operations.shown("en", Some(world.project.path()))
}

fn titles(world: &World) -> Vec<String> {
    shown(world)
        .into_iter()
        .map(|shown| match shown.title {
            ShownText::Text(text) => text,
            other => format!("{other:?}"),
        })
        .collect()
}

/// Waits until `condition` holds, at most 30 s.
fn until(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !condition() {
        assert!(Instant::now() < deadline, "not within 30 s: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn ui10_ar5_what_a_command_of_a_third_party_plugin_reports_is_drawn_by_the_core_and_ends_with_it() {
    let world = loaded();
    until("nothing runs", || world.operations.running() == 0);
    assert_eq!(
        titles(&world),
        Vec::<String>::new(),
        "the report of the top level of the module is outside of a call: nothing"
    );
    let call = world
        .test
        .calls
        .run_command("acme.progress.go", Vec::new())
        .unwrap();
    until("the command is shown", || !shown(&world).is_empty());
    let operation = &shown(&world)[0];
    assert_eq!(operation.title, ShownText::Text("Scanning".into()));
    assert_eq!(operation.detail, Some(ShownText::Text("a.ts".into())));
    assert_eq!(operation.fraction, Some(0.25));
    assert!(
        !operation.can_stop,
        "a command has no button, whatever the plugin says"
    );
    assert_eq!(
        operation.from.as_deref(),
        Some("Test (acme.progress)"),
        "a third-party plugin does not speak as the application (docs/decisions/0084)"
    );
    wait(call).unwrap();
    thread::sleep(SHOWN_AT_LEAST + TOLD_EVERY);
    assert_eq!(
        titles(&world),
        Vec::<String>::new(),
        "it went with its call"
    );
    assert_eq!(world.operations.running(), 0);
}

#[test]
fn ui10_rel1_a_flood_of_reports_reaches_the_window_ten_times_a_second_at_most() {
    let world = loaded();
    let told = world.operations.told();
    let began = Instant::now();
    world.run("acme.progress.flood").unwrap();
    let took = began.elapsed();
    let flooded = world.log();
    let count: u64 = flooded
        .iter()
        .find_map(|line| line.strip_prefix("refresh flooded "))
        .and_then(|count| count.parse().ok())
        .unwrap_or_else(|| panic!("the plugin said {flooded:?}"));
    assert!(count > 1000, "the plugin reported {count} times only");
    thread::sleep(SHOWN_AT_LEAST + TOLD_EVERY);
    let told = world.operations.told() - told;
    // Shown after 500 ms, then a change every 100 ms at most, and its end.
    let most = (took.as_millis() / TOLD_EVERY.as_millis()) as u64 + 3;
    eprintln!("UI-10: {count} reports in {took:?} told the subscribers {told} times");
    assert!(
        told <= most,
        "{count} reports in {took:?} told the subscribers {told} times, more than {most}"
    );
    assert!(
        told >= 2,
        "the command of {took:?} was shown and went: told {told} times"
    );
    assert_eq!(world.operations.running(), 0);
}

#[test]
fn ui10_rel1_the_operation_of_a_call_that_ends_with_a_trap_goes_at_once() {
    let world = loaded();
    let call = world
        .test
        .calls
        .run_command("acme.progress.crash", Vec::new())
        .unwrap();
    until("the command is shown", || titles(&world) == ["Crashing"]);
    let ended = wait(call);
    assert!(ended.is_err(), "the engine stopped it: {ended:?}");
    thread::sleep(TOLD_EVERY);
    assert_eq!(
        titles(&world),
        Vec::<String>::new(),
        "a call that failed leaves nothing in the indicator: the notifications tell"
    );
}

#[test]
fn ui10_the_operation_of_a_plugin_goes_with_its_project() {
    let world = loaded();
    let _call = world
        .test
        .calls
        .run_command("acme.progress.go", Vec::new())
        .unwrap();
    until("the command is shown", || !shown(&world).is_empty());
    world.plugins.close();
    world.test.registry.unregister(ID).ok();
    thread::sleep(SHOWN_AFTER);
    until("nothing runs", || world.operations.running() == 0);
    thread::sleep(SHOWN_AT_LEAST);
    assert_eq!(titles(&world), Vec::<String>::new());
}

/// UI-10, PL-3: the loading of the code of a plugin — what the first call that wakes it waits for (`plugin.loading`,
/// docs/decisions/0104) — is an operation of the project under the name of the plugin, with the command that waits.
#[test]
fn ui10_pl3_the_loading_of_a_plugin_is_shown_with_its_name() {
    let world = World::with(Options {
        before: Box::new(|global, _| progress_plugin(global)),
        ..Options::default()
    });
    world.wait_for(ID, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world
        .plugins
        .delay_loading(Some(Duration::from_millis(1500)));
    let call = world
        .test
        .calls
        .run_command("acme.progress.go", Vec::new())
        .unwrap();
    until("the loading is shown", || {
        titles(&world)
            .iter()
            .any(|title| title.contains("LoadingPlugin"))
    });
    let loading = shown(&world);
    assert!(
        loading.iter().any(|shown| shown.title
            == ShownText::Core(webcyclone_core::CoreText::LoadingPlugin {
                name: "Test".into()
            })),
        "{loading:?}"
    );
    assert!(
        loading
            .iter()
            .any(|shown| shown.title == ShownText::Text("Go".into())),
        "the command that waits for it is shown under its title: {loading:?}"
    );
    wait(call).unwrap();
    thread::sleep(SHOWN_AT_LEAST + TOLD_EVERY);
    assert_eq!(world.operations.running(), 0);
    assert_eq!(titles(&world), Vec::<String>::new());
}

/// UI-10: a reload of the plugin while a command of it runs. The call that has begun ends with the version it began
/// with (docs/decisions/0076), and its operation with it: nothing of the old version stays in the indicator.
#[test]
fn ui10_the_operation_of_a_call_of_a_reloaded_plugin_ends_with_that_call() {
    let world = loaded();
    let call = world
        .test
        .calls
        .run_command("acme.progress.go", Vec::new())
        .unwrap();
    until("the command is shown", || titles(&world) == ["Scanning"]);
    let reloaded = world.plugins.reload(ID);
    let _ = wait(call);
    let _ = wait(reloaded);
    thread::sleep(SHOWN_AT_LEAST + TOLD_EVERY);
    until("nothing runs", || world.operations.running() == 0);
    assert_eq!(titles(&world), Vec::<String>::new());
}
