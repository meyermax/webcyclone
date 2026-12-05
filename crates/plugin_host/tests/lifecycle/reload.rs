//! PL-21, PL-2, PL-20: an edit of the files of a plugin is seen without a restart.

use webcyclone_core::api::commands::Command;

use super::*;

/// PL-21: an edit of the source of a woken plugin is a new version: the next call has the new behaviour; an
/// edit that does not convert leaves the old version answering and is told with its place; the fix is the new
/// version.
#[test]
fn pl21_an_edit_of_the_source_is_the_new_behaviour_without_a_restart() {
    let world = World::with(Options {
        before: Box::new(|global, _| {
            write_plugin(
                global,
                "acme.edit",
                &command("acme.edit"),
                &tracing("acme.edit", "1"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.edit", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.edit.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.edit", "refresh ran acme.edit.go 1"]
    );

    let main = world.global().join("acme.edit/src/main.ts");
    write(&main, &tracing("acme.edit", "2"));
    eventually(|| {
        world
            .status("acme.edit", Origin::Global)
            .unwrap()
            .account
            .reloads
            == 1
    });
    world.log();
    world.run("acme.edit.go").unwrap();
    assert_eq!(world.log(), ["refresh ran acme.edit.go 2"]);

    write(
        &main,
        "export default {\n  commandHandler: { run(: void {} },\n};\n",
    );
    eventually(|| {
        !world
            .status("acme.edit", Origin::Global)
            .unwrap()
            .problems
            .is_empty()
    });
    let status = world.status("acme.edit", Origin::Global).unwrap();
    assert_eq!(
        status.state,
        PluginState::Running,
        "the version before answers"
    );
    let problem = &status.problems[0];
    assert_eq!(problem.code, "typescript.syntax", "{problem}");
    assert_eq!(
        problem.source.as_ref().unwrap().to_string(),
        "src/main.ts:2:25"
    );
    assert!(world.told_codes().contains(&"typescript.syntax".to_owned()));
    world.run("acme.edit.go").unwrap();
    assert_eq!(world.log(), ["refresh ran acme.edit.go 2"]);

    write(&main, &tracing("acme.edit", "3"));
    eventually(|| {
        world
            .status("acme.edit", Origin::Global)
            .unwrap()
            .account
            .reloads
            == 2
    });
    let status = world.status("acme.edit", Origin::Global).unwrap();
    assert!(status.problems.is_empty(), "{:?}", status.problems);
    world.log();
    world.run("acme.edit.go").unwrap();
    assert_eq!(world.log(), ["refresh ran acme.edit.go 3"]);
}

/// PL-2, PL-20: an edit of `plugin.toml` registers the contributions again; a folder that appears is a plugin, one
/// that goes takes its plugin with it — all without a restart, in the folder of the project too.
#[test]
fn pl2_pl20_the_folders_and_the_manifests_are_followed_without_a_restart() {
    let world = World::new();
    world.plugins.first_frame();
    std::thread::sleep(Duration::from_millis(200));
    write_plugin(
        &world.of_project(),
        "acme.new",
        &command("acme.new"),
        &tracing("acme.new", "1"),
    );
    world.wait_for("acme.new", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    world.run("acme.new.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.new", "refresh ran acme.new.go 1"]
    );

    let more = format!(
        "{}[[command]]\nid = \"acme.new.more\"\ntitle-key = \"go\"\n",
        command("acme.new")
    );
    let manifest = format!(
        "id = \"acme.new\"\nname-key = \"name\"\nversion = \"0.2.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n{more}"
    );
    write(&world.of_project().join("acme.new/plugin.toml"), &manifest);
    eventually(|| {
        world
            .test
            .registry
            .find::<Command>("acme.new.more")
            .is_some()
    });
    let status = world.status("acme.new", Origin::Project).unwrap();
    assert_eq!(status.version.as_deref(), Some("0.2.0"));
    world.run("acme.new.more").unwrap();
    assert_eq!(
        world.log(),
        ["refresh ran acme.new.more 1"],
        "the same version of the code"
    );

    write(
        &world.of_project().join("acme.new/plugin.toml"),
        &manifest.replace("title-key", "titel"),
    );
    eventually(|| {
        !world
            .status("acme.new", Origin::Project)
            .unwrap()
            .problems
            .is_empty()
    });
    assert!(
        world
            .test
            .registry
            .find::<Command>("acme.new.more")
            .is_some(),
        "the manifest before works on"
    );
    assert_eq!(world.told_codes(), ["manifest.missing-key"]);

    std::fs::remove_dir_all(world.of_project().join("acme.new")).unwrap();
    eventually(|| world.status("acme.new", Origin::Project).is_none());
    assert!(!world.registered("acme.new"));
}

/// PL-21: an edit while a call runs: the call ends with the version it began with, the next one has the new one.
#[test]
fn pl21_an_edit_during_a_call_leaves_the_call_with_its_version() {
    let waiting = |marker: &str| {
        format!(
            "import {{ documents, toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
             export default {{ commandHandler: {{ async run(): Promise<void> {{\n  \
             await documents.apply([{{ path: \"a.ts\", version: undefined, edits: [] }}]);\n  \
             toolWindows.refresh(\"ended {marker}\", undefined);\n}} }} }} satisfies Plugin;\n"
        )
    };
    let first = waiting("1");
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            // It changes a file of the project: it asks to, and the test grants what it asks for.
            let manifest = format!(
                "{}\n[permissions]\nfiles = {{ write = [\"project\"] }}\n",
                command("acme.slow")
            );
            write_plugin(global, "acme.slow", &manifest, &first);
        }),
        ..Options::default()
    });
    world.test.documents.add_file("a.ts", "let a;\n");
    write(&world.project.path().join("a.ts"), "let a;\n");
    world.wait_for("acme.slow", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.slow.go").unwrap();
    assert_eq!(world.log(), ["refresh ended 1"]);

    let hold = world.test.documents.hold_apply();
    let call = world
        .test
        .calls
        .run_command("acme.slow.go", Vec::new())
        .unwrap();
    let running = std::thread::spawn(move || wait(call));
    write(&world.global().join("acme.slow/src/main.ts"), &waiting("2"));
    eventually(|| {
        world
            .status("acme.slow", Origin::Global)
            .unwrap()
            .account
            .reloads
            == 1
    });
    assert_eq!(world.log(), [""; 0], "the call still waits");
    drop(hold);
    running.join().unwrap().unwrap();
    assert_eq!(
        world.log(),
        ["refresh ended 1"],
        "with the version it began with"
    );
    world.run("acme.slow.go").unwrap();
    assert_eq!(world.log(), ["refresh ended 2"]);
}
