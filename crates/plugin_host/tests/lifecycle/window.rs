//! What a person does to a plugin from the window Plugins (PL-18, docs/decisions/0081): turn it off and on, load it
//! again; what the window reads: the account and the lines of `console`.

use std::time::Duration;

use webcyclone_core::testing::{eventually, wait};

use super::{Options, World, command, tracing, write, write_plugin};
use webcyclone_plugin_host::lifecycle::{Origin, PluginState};

/// A plugin whose command writes a line with `console` and keeps a count in its instance: a new instance starts
/// from zero.
fn counting(id: &str) -> String {
    format!(
        "import {{ toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
         let count = 0;\n\
         toolWindows.refresh(\"top {id}\", undefined);\n\
         export default {{\n  commandHandler: {{\n    run(command: string): void {{\n      \
         count += 1;\n      console.log(`count ${{count}}`);\n      \
         toolWindows.refresh(`ran ${{command}} ${{count}}`, undefined);\n    }},\n  }},\n\
         }} satisfies Plugin;\n"
    )
}

/// PL-18: a plugin that a person turns off goes from the registry and runs nothing, also in a new process that
/// reads the answers from the data directory; turned on, it is registered again and its code loads at the next
/// call.
#[test]
fn pl18_a_plugin_turned_off_runs_nothing_until_it_is_turned_on_also_after_a_restart() {
    let world = World::new();
    write_plugin(
        &world.global(),
        "acme.off",
        &command("acme.off"),
        &tracing("acme.off", "1"),
    );
    world.process.saw(&world.global().join("acme.off"));
    world.wait_for("acme.off", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.off.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.off", "refresh ran acme.off.go 1"]
    );

    wait(world.plugins.set_enabled("acme.off", false)).unwrap();
    let status = world.status("acme.off", Origin::Global).unwrap();
    assert_eq!(status.state, PluginState::Disabled);
    assert_eq!(
        status.version.as_deref(),
        Some("0.1.0"),
        "its manifest is read"
    );
    assert_eq!(status.name.as_deref(), Some("Test"));
    assert!(!world.registered("acme.off"), "out of the registry");
    let error = world.run("acme.off.go").unwrap_err();
    assert_eq!(error.code, "commands.unknown", "{error}");
    assert_eq!(world.log(), [""; 0], "none of its code ran");
    let answers =
        std::fs::read_to_string(world.config.path().join("data/plugin-permissions.toml")).unwrap();
    assert!(answers.contains("disabled = true"), "{answers}");

    // An edit of its files does not wake it.
    write(
        &world.global().join("acme.off/src/main.ts"),
        &tracing("acme.off", "2"),
    );
    world
        .process
        .saw(&world.global().join("acme.off/src/main.ts"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!world.registered("acme.off"));
    let error = wait(world.plugins.reload("acme.off")).unwrap_err();
    assert_eq!(error.code, "plugin.not-now", "{error}");
    // AG-6 (review B of stage 5): the refusal names the state and who acts, not "change what the message says".
    assert_eq!(
        (error.message.as_str(), error.fix.as_str()),
        (
            "the plugin cannot be changed now: it is turned off",
            "turn it on in the window Plugins: only a person can"
        ),
        "{error}"
    );

    // Another process of the same user: the answer is on the disk.
    let again = World::with(Options {
        before: Box::new(|_, _| {}),
        ..Options::default()
    });
    let data = again.config.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy(
        world.config.path().join("data/plugin-permissions.toml"),
        data.join("plugin-permissions.toml"),
    )
    .unwrap();
    write_plugin(
        &again.global(),
        "acme.off",
        &command("acme.off"),
        &tracing("acme.off", "1"),
    );
    again.process.saw(&again.global().join("acme.off"));
    again.wait_for("acme.off", Origin::Global, |state| {
        *state == PluginState::Disabled
    });
    assert!(!again.registered("acme.off"));

    wait(world.plugins.set_enabled("acme.off", true)).unwrap();
    world.wait_for("acme.off", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    assert!(world.registered("acme.off"));
    world.run("acme.off.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.off", "refresh ran acme.off.go 2"]
    );
    let answers =
        std::fs::read_to_string(world.config.path().join("data/plugin-permissions.toml")).unwrap();
    assert!(!answers.contains("disabled"), "{answers}");
}

/// PL-18: a plugin of the project is turned off in its project; an unknown one is an error that names it.
#[test]
fn pl18_a_plugin_of_the_project_is_turned_off_in_its_project() {
    let world = World::new();
    write_plugin(
        &world.of_project(),
        "acme.local",
        &command("acme.local"),
        &tracing("acme.local", "1"),
    );
    world.wait_for("acme.local", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    wait(world.plugins.set_enabled("acme.local", false)).unwrap();
    world.wait_for("acme.local", Origin::Project, |state| {
        *state == PluginState::Disabled
    });
    let answers =
        std::fs::read_to_string(world.config.path().join("data/plugin-permissions.toml")).unwrap();
    assert!(answers.contains("place = \"project:"), "{answers}");
    let error = wait(world.plugins.set_enabled("acme.nobody", false)).unwrap_err();
    assert_eq!(error.code, "plugin.not-found", "{error}");
    assert!(error.message.contains("acme.nobody"), "{error}");
}

/// PL-18: Reload makes a new instance from the same files — what the instance kept starts again, the reloads
/// count it — and the lines of `console` are the ones of the instance that answers.
#[test]
fn pl18_reload_makes_a_new_instance_from_the_same_files() {
    let world = World::new();
    write_plugin(
        &world.global(),
        "acme.again",
        &command("acme.again"),
        &counting("acme.again"),
    );
    world.process.saw(&world.global().join("acme.again"));
    world.wait_for("acme.again", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    assert_eq!(world.plugins.console("acme.again", 10), Some(Vec::new()));
    world.run("acme.again.go").unwrap();
    world.run("acme.again.go").unwrap();
    assert_eq!(
        world.log(),
        [
            "refresh top acme.again",
            "refresh ran acme.again.go 1",
            "refresh ran acme.again.go 2"
        ]
    );
    let lines: Vec<String> = world
        .plugins
        .console("acme.again", 10)
        .unwrap()
        .into_iter()
        .map(|line| line.text)
        .collect();
    assert_eq!(lines, ["count 1", "count 2"]);
    let last: Vec<String> = world
        .plugins
        .console("acme.again", 1)
        .unwrap()
        .into_iter()
        .map(|line| line.text)
        .collect();
    assert_eq!(last, ["count 2"], "the last ones");
    let status = world.status("acme.again", Origin::Global).unwrap();
    assert_eq!(status.account.calls, 2);
    assert_eq!(status.account.reloads, 0);
    assert!(status.account.worst_time > Duration::ZERO, "{status:?}");
    assert!(status.account.worst_time <= status.account.time);

    wait(world.plugins.reload("acme.again")).unwrap();
    eventually(|| world.log() == ["refresh top acme.again"]);
    world.run("acme.again.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh ran acme.again.go 1"],
        "a new instance counts from zero"
    );
    let status = world.status("acme.again", Origin::Global).unwrap();
    assert_eq!(status.account.reloads, 1);
    assert_eq!(status.state, PluginState::Running);
    assert_eq!(world.plugins.console("acme.again", 10).unwrap().len(), 1);
    assert_eq!(world.plugins.console("acme.nobody", 10), None);
}

/// PL-18, REL-1: a plugin whose files failed is not loaded again until they change — but Reload tries them.
#[test]
fn pl18_reload_tries_files_that_failed() {
    let world = World::new();
    write_plugin(
        &world.global(),
        "acme.broken",
        &command("acme.broken"),
        "throw new Error(\"not yet\");\n",
    );
    world.process.saw(&world.global().join("acme.broken"));
    world.wait_for("acme.broken", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let error = world.run("acme.broken.go").unwrap_err();
    assert_eq!(error.code, "plugin.exception", "{error}");
    world.wait_for("acme.broken", Origin::Global, |state| {
        matches!(state, PluginState::Failed(_))
    });
    world.told();
    wait(world.plugins.reload("acme.broken")).unwrap();
    eventually(|| world.told_codes() == ["plugin.exception"]);
    let error = world.run("acme.broken.go").unwrap_err();
    assert_eq!(
        error.code, "plugin.exception",
        "the same files fail the same way"
    );
}

/// PL-18, AG-3 (item 8 of the fixes of review A, docs/decisions/0102): a reload of a plugin whose files failed, after
/// they were fixed and before the system said so, ends when the new version is loaded: its status says so then, not
/// the failure of the files before.
#[test]
fn pl18_ag3_a_reload_ends_when_the_files_fixed_meanwhile_are_loaded() {
    let world = World::new();
    write_plugin(
        &world.global(),
        "acme.fixed",
        &command("acme.fixed"),
        "throw new Error(\"not yet\");\n",
    );
    world.process.saw(&world.global().join("acme.fixed"));
    world.wait_for("acme.fixed", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    assert!(world.run("acme.fixed.go").is_err());
    world.wait_for("acme.fixed", Origin::Global, |state| {
        matches!(state, PluginState::Failed(_))
    });
    // Fixed on the disk; nobody says so to the host.
    write(
        &world.global().join("acme.fixed/src/main.ts"),
        &tracing("acme.fixed", "fixed"),
    );
    wait(world.plugins.reload("acme.fixed")).unwrap();
    let status = world.status("acme.fixed", Origin::Global).unwrap();
    assert_eq!(status.state, PluginState::Running, "{status:?}");
}
