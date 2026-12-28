//! PL-2, PL-19, PL-20, SEC-2: where plugins are found, which of them are taken, and what is said about the rest.

use super::*;
use webcyclone_plugin_host::lifecycle::PAUSE;

/// PL-20, SEC-2: a plugin of a project that is not trusted is listed and nothing of it is read or run; the trust
/// given later registers it without a restart, and its command runs; the trust taken away removes it.
#[test]
fn pl20_sec2_a_plugin_of_an_untrusted_project_runs_no_line_until_it_is_trusted() {
    let world = World::with(Options {
        trusted: false,
        before: Box::new(|_, project| {
            write_plugin(
                project,
                "acme.local",
                &command("acme.local"),
                &tracing("acme.local", "1"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.local", Origin::Project, |state| {
        *state == PluginState::UntrustedProject
    });
    world.plugins.first_frame();
    std::thread::sleep(Duration::from_millis(300));
    assert!(!world.registered("acme.local"));
    assert_eq!(world.log(), [""; 0], "no line ran");

    world.test.trust.set(true);
    world.wait_for("acme.local", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    world.run("acme.local.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.local", "refresh ran acme.local.go 1"]
    );

    world.test.trust.set(false);
    world.wait_for("acme.local", Origin::Project, |state| {
        *state == PluginState::UntrustedProject
    });
    assert!(!world.registered("acme.local"));
    assert_eq!(world.told(), [], "nothing is wrong");
}

/// PL-20: one id in both folders — the global plugin is taken, the one of the project is listed with the error
/// `plugin.duplicate`; when the global one goes, the one of the project is taken.
#[test]
fn pl20_the_global_plugin_is_taken_over_the_one_of_the_project_with_its_id() {
    let world = World::with(Options {
        before: Box::new(|global, project| {
            write_plugin(
                global,
                "acme.same",
                &command("acme.same"),
                &tracing("acme.same", "global"),
            );
            write_plugin(
                project,
                "acme.same",
                &command("acme.same"),
                &tracing("acme.same", "project"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.same", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    let project = world.wait_for(
        "acme.same",
        Origin::Project,
        |state| matches!(state, PluginState::Failed(error) if error.code == "plugin.duplicate"),
    );
    assert_eq!(project.problems[0].place, "plugin acme.same");
    assert!(
        project.problems[0]
            .message
            .contains("a global plugin has the same id"),
        "{:?}",
        project.problems
    );
    world.plugins.first_frame();
    world.run("acme.same.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.same", "refresh ran acme.same.go global"]
    );
    world.hears_of("plugin.duplicate");

    std::fs::remove_dir_all(world.global().join("acme.same")).unwrap();
    eventually(|| world.status("acme.same", Origin::Global).is_none());
    world.wait_for("acme.same", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    world.run("acme.same.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.same", "refresh ran acme.same.go project"]
    );
}

/// PL-20 (webcyclone-6rp): what changed in the plugins of the project after they were read and before the system
/// watched the project is read when it watches: a plugin whose files were written, and only it, then one that came.
#[test]
fn pl20_the_plugins_that_changed_before_the_system_watched_the_project_are_read_again() {
    let world = World::with(Options {
        watches_the_project: false,
        before: Box::new(|_, project| {
            for id in ["acme.whole", "acme.half"] {
                write_plugin(project, id, &command(id), &tracing(id, "1"));
            }
            write(
                &project.join("acme.half/plugin.toml"),
                "id = \"acme.half\"\n",
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.whole", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    world.wait_for("acme.half", Origin::Project, |state| {
        matches!(state, PluginState::Failed(_))
    });
    let looks = world.plugins.looks_at_folders();

    let whole = world.of_project().join("acme.whole/plugin.toml");
    let whole = std::fs::read_to_string(whole).unwrap();
    write(
        &world.of_project().join("acme.half/plugin.toml"),
        &whole.replace("acme.whole", "acme.half"),
    );
    world.watcher.begins();
    world.wait_for("acme.half", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    assert_eq!(world.plugins.looks_at_folders(), looks + 1, "only it");

    write_plugin(
        &world.of_project(),
        "acme.late",
        &command("acme.late"),
        &tracing("acme.late", "1"),
    );
    assert!(world.status("acme.late", Origin::Project).is_none());
    world.watcher.begins();
    world.wait_for("acme.late", Origin::Project, |state| {
        *state == PluginState::Registered
    });
}

/// PL-19: in safe mode no plugin is read or run; they are listed as off, and the user is told once.
#[test]
fn pl19_safe_mode_reads_and_runs_no_plugin_and_says_so() {
    let world = World::with(Options {
        safe_mode: true,
        before: Box::new(|global, project| {
            write_plugin(
                global,
                "acme.off",
                &command("acme.off"),
                &tracing("acme.off", "1"),
            );
            write_plugin(
                project,
                "acme.local",
                &command("acme.local"),
                &tracing("acme.local", "1"),
            );
        }),
        ..Options::default()
    });
    world.plugins.first_frame();
    // Listed in the background: the disk is not read on the thread that starts the project (AR-4).
    eventually(|| world.plugins.statuses().len() == 2);
    let states: Vec<_> = world
        .plugins
        .statuses()
        .into_iter()
        .map(|status| (status.id, status.state))
        .collect();
    assert_eq!(
        states,
        [
            ("acme.local".to_owned(), PluginState::SafeMode),
            ("acme.off".to_owned(), PluginState::SafeMode)
        ]
    );
    assert_eq!(world.told_codes(), ["plugin.safe-mode"]);
    assert!(!world.registered("acme.off") && !world.registered("acme.local"));
    let error = world.run("acme.off.go").unwrap_err();
    assert_eq!(error.code, "commands.unknown");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(world.log(), [""; 0]);
}

/// PL-2, AG-6: a broken `plugin.toml`, a taken id, a folder that is not called by its id and a manifest that the
/// registry refuses are told with the plugin and the place; none of them is registered, the others are.
#[test]
fn pl2_ag6_what_cannot_be_registered_is_told_with_its_place() {
    let world = World::with(Options {
        before: Box::new(|global, _| {
            write_plugin(
                global,
                "acme.good",
                &command("acme.good"),
                &tracing("acme.good", "1"),
            );
            let broken = write_plugin(global, "acme.broken", "", &tracing("acme.broken", "1"));
            write(
                &broken.join("plugin.toml"),
                "id = \"acme.broken\"\nname-key = [\n",
            );
            write_plugin(
                global,
                "git.extra",
                &command("git.extra"),
                &tracing("git.extra", "1"),
            );
            let moved = write_plugin(global, "acme.moved", &command("acme.moved"), "");
            std::fs::rename(&moved, global.join("acme.elsewhere")).unwrap();
            let foreign = "[[command]]\nid = \"other.go\"\ntitle-key = \"go\"\n";
            write_plugin(
                global,
                "acme.foreign",
                foreign,
                &tracing("acme.foreign", "1"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.good", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    let failed = |id: &str| {
        let status = world.wait_for(id, Origin::Global, |state| {
            matches!(state, PluginState::Failed(_))
        });
        let PluginState::Failed(error) = status.state else {
            unreachable!()
        };
        let source = error
            .source
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        (error.code.clone(), source)
    };
    assert_eq!(
        failed("acme.broken"),
        ("manifest.syntax".to_owned(), "plugin.toml:2:13".to_owned())
    );
    assert_eq!(
        failed("git.extra"),
        (
            "plugin.reserved-id".to_owned(),
            "plugin.toml:1:1".to_owned()
        )
    );
    assert_eq!(
        failed("acme.elsewhere"),
        (
            "plugin.folder-mismatch".to_owned(),
            "plugin.toml:1:1".to_owned()
        )
    );
    assert_eq!(
        failed("acme.foreign"),
        (
            "contribution.foreign-id".to_owned(),
            "plugin.toml:6:1".to_owned()
        )
    );
    for id in [
        "acme.broken",
        "git.extra",
        "acme.elsewhere",
        "acme.moved",
        "acme.foreign",
    ] {
        assert!(!world.registered(id), "{id}");
    }
    let mut told = world.hears_codes(4);
    told.sort();
    assert_eq!(
        told,
        [
            "contribution.foreign-id",
            "manifest.syntax",
            "plugin.folder-mismatch",
            "plugin.reserved-id"
        ]
    );
    let broken = world.status("acme.broken", Origin::Global).unwrap();
    assert!(
        broken.problems[0].to_string().contains("acme.broken"),
        "{:?}",
        broken.problems
    );
}

/// Writes an extended attribute, as a program of data protection does on what is read (docs/decisions/0066).
fn attribute(path: &Path, value: &str) {
    let written = std::process::Command::new("/usr/bin/xattr")
        .args(["-w", "com.example.review", value])
        .arg(path)
        .status()
        .unwrap();
    assert!(written.success(), "xattr {}", path.display());
}

/// Waits for the watchers to tell what they saw, then the number of reads of folders of plugins.
fn looks_after_a_pause(world: &World) -> u64 {
    std::thread::sleep(PAUSE * 4 + Duration::from_millis(300));
    world.plugins.looks_at_folders()
}

/// AR-4, REL-1, AG-6 (review B, finding 6): an extended attribute written on the folder of the global plugins, on
/// the one of the project, on the folder of a plugin, its `frozen/` and their files reads no plugin again — only
/// the first event about a file the watcher never saw does; the error of a broken plugin is told once, also when an
/// answer of a person reads every plugin again, and told again when its files change.
#[cfg(target_os = "macos")]
#[test]
fn ar4_rel1_an_attribute_on_a_folder_of_plugins_reads_no_plugin_again() {
    let world = World::with(Options {
        before: Box::new(|global, project| {
            write_plugin(
                global,
                "acme.one",
                &command("acme.one"),
                &tracing("acme.one", "1"),
            );
            let broken = write_plugin(global, "acme.broken", "", &tracing("acme.broken", "1"));
            write(
                &broken.join("plugin.toml"),
                "id = \"acme.broken\"\nname-key = 3\n",
            );
            write_plugin(
                project,
                "acme.local",
                &command("acme.local"),
                &tracing("acme.local", "1"),
            );
        }),
        ..Options::default()
    });
    world.wait_for("acme.one", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.wait_for("acme.local", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    world.wait_for("acme.broken", Origin::Global, |state| {
        matches!(state, PluginState::Failed(_))
    });
    world.plugins.first_frame();
    wait(world.plugins.freeze("acme.one")).unwrap();
    eventually(|| {
        world
            .status("acme.one", Origin::Global)
            .is_some_and(|status| status.frozen)
    });
    let one = world.global().join("acme.one");
    let paths = [
        world.global(),
        world.of_project(),
        one.clone(),
        one.join("frozen"),
        one.join("plugin.toml"),
        one.join("src/main.ts"),
        one.join("frozen/frozen.toml"),
        one.join("frozen/src/main.ts"),
        world.of_project().join("acme.local/plugin.toml"),
        world.global().join("acme.broken/plugin.toml"),
    ];
    // The first event about each path is news to the watcher, whatever it says.
    for path in &paths {
        attribute(path, "first");
    }
    let before = looks_after_a_pause(&world);
    assert_eq!(
        world.told_codes(),
        ["manifest.wrong-type"],
        "the broken plugin, told once"
    );
    for round in 0..3 {
        for path in &paths {
            attribute(path, &round.to_string());
        }
        let after = looks_after_a_pause(&world);
        assert_eq!(
            after,
            before,
            "round {round}: attributes on folders and files of plugins read plugins again ({} reads)",
            after - before
        );
    }
    assert_eq!(world.told_codes(), [""; 0], "nothing told again");

    // A person turns another plugin off: every plugin is decided and read again, the same error is not told again.
    wait(world.plugins.set_enabled("acme.local", false)).unwrap();
    eventually(|| world.plugins.looks_at_folders() > before);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        world.told_codes(),
        [""; 0],
        "the same error, read again, is not told again"
    );

    // Its file changes, the error stays: told again, the person edited it.
    write(
        &world.global().join("acme.broken/plugin.toml"),
        "id = \"acme.broken\"\nname-key = 4\n",
    );
    eventually(|| !world.told.lock().unwrap().is_empty());
    assert_eq!(world.told_codes(), ["manifest.wrong-type"]);
}

/// PL-11: who hears that a plugin is in the registry knows its folder at once: the client of a language server starts a program
/// from it then.
#[test]
fn pl11_the_folder_of_a_plugin_is_known_when_the_registry_has_it() {
    const COUNT: usize = 20;
    let world = World::new();
    let mut changes = world.test.registry.subscribe();
    let (programs, folders) = (world.plugins.program_folders(), world.plugins.folders());
    let hearing = std::thread::spawn(move || {
        let until = std::time::Instant::now() + Duration::from_secs(60);
        let (mut heard, mut unknown) = (0, Vec::new());
        while heard < COUNT && std::time::Instant::now() < until {
            let Some(change) = changes.try_next() else {
                std::thread::yield_now();
                continue;
            };
            let Change::PluginRegistered(id) = change else {
                continue;
            };
            heard += 1;
            let id = id.as_str();
            if programs(id).is_none() || folders(id).is_none() {
                unknown.push(id.to_owned());
            }
        }
        (heard, unknown)
    });
    for number in 0..COUNT {
        let id = format!("acme.late{number}");
        write_plugin(&world.global(), &id, &command(&id), &tracing(&id, "1"));
    }
    assert_eq!(hearing.join().unwrap(), (COUNT, Vec::new()));
}
