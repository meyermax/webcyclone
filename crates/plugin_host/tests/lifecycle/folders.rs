//! PL-2, PL-19, PL-20, SEC-2: where plugins are found, which of them are taken, and what is said about the rest.

use super::*;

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
    assert!(world.told_codes().contains(&"plugin.duplicate".to_owned()));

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
    let mut told = world.told_codes();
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
