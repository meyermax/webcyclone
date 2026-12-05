//! A plugin of TypeScript in a folder and what a person answers about its permissions (PL-14, PL-15, SEC-2,
//! docs/decisions/0078): the product's decision ([`Answers`](webcyclone_plugin_host::lifecycle::Answers)) in the
//! data directory of the test, the real checks of the host.

use webcyclone_core::{
    GrantPlace, Permission, Scope,
    api::manifest::{FileScope, Permissions},
};
use webcyclone_plugin_host::lifecycle::Asking;

use super::*;

/// A command `<id>.go` that reads `notes.txt` of the project and the clipboard and says what happened: the code of an
/// error is caught by the plugin.
fn reading(id: &str) -> String {
    format!(
        "import {{ documents, clipboard, toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
         toolWindows.refresh(\"top {id}\", undefined);\n\
         async function said(work: () => Promise<string | undefined>): Promise<string> {{\n  \
         try {{ return `read ${{(await work() ?? \"\").trim()}}`; }}\n  \
         catch (error) {{ return `caught ${{(error as {{ code: string }}).code}}`; }}\n}}\n\
         export default {{ commandHandler: {{ async run(): Promise<void> {{\n  \
         toolWindows.refresh(`file: ${{await said(() => documents.read(\"notes.txt\"))}}`, undefined);\n  \
         toolWindows.refresh(`clipboard: ${{await said(() => clipboard.readText())}}`, undefined);\n\
         }} }} }} satisfies Plugin;\n"
    )
}

fn asking(world: &World, id: &str, origin: Origin) -> Option<Asking> {
    world.status(id, origin).and_then(|status| status.asking)
}

fn requested_of(manifest: &str) -> Permissions {
    let mut permissions = Permissions::default();
    if manifest.contains("read = [\"project\"]") {
        permissions.files.read.push(FileScope::Project);
    }
    permissions
}

/// PL-14, PL-15: a plugin that asks for nothing runs and gets the error of a file it may not read in its `catch`;
/// its manifest asks for the files of the project — it runs on with what it had, its call is refused again, and
/// the person is asked about the new permission only; after "Allow" the same instance reads, without a reload.
#[test]
fn pl14_pl15_a_plugin_reads_a_file_once_a_person_allows_it() {
    let world = World::with(Options {
        person: true,
        before: Box::new(|global, _| {
            write_plugin(
                global,
                "acme.reader",
                &command("acme.reader"),
                &reading("acme.reader"),
            );
        }),
        ..Options::default()
    });
    write(&world.project.path().join("notes.txt"), "a note\n");
    world.test.documents.add_file("notes.txt", "a note\n");
    world.wait_for("acme.reader", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    assert_eq!(
        asking(&world, "acme.reader", Origin::Global),
        None,
        "it asks for nothing"
    );
    world.plugins.first_frame();
    world.run("acme.reader.go").unwrap();
    assert_eq!(
        world.log(),
        [
            "refresh top acme.reader",
            "refresh file: caught permissions.not-granted",
            "refresh clipboard: caught permissions.not-granted",
        ]
    );

    // An extension: the manifest asks for the files of the project.
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command("acme.reader")
    );
    write(
        &world.global().join("acme.reader/plugin.toml"),
        &format!(
            "id = \"acme.reader\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n{manifest}"
        ),
    );
    eventually(|| asking(&world, "acme.reader", Origin::Global).is_some());
    let asked = asking(&world, "acme.reader", Origin::Global).unwrap();
    assert_eq!(
        asked.new,
        [Permission::ReadFiles(Scope::Project)].into(),
        "only the new one"
    );
    assert_eq!(
        asked.meanwhile,
        Some(Permissions::default()),
        "it runs with what it had"
    );
    let status = world.status("acme.reader", Origin::Global).unwrap();
    assert_eq!(
        status.name.as_deref(),
        Some("Test"),
        "the question says its name"
    );
    assert_eq!(status.place, Some(GrantPlace::Global));
    world.run("acme.reader.go").unwrap();
    assert_eq!(
        world.log(),
        [
            "refresh file: caught permissions.not-granted",
            "refresh clipboard: caught permissions.not-granted",
        ],
        "editing plugin.toml gives nothing"
    );

    let answers = world.process.answers();
    answers
        .allow("acme.reader", &GrantPlace::Global, &requested_of(&manifest))
        .unwrap();
    eventually(|| asking(&world, "acme.reader", Origin::Global).is_none());
    world.run("acme.reader.go").unwrap();
    assert_eq!(
        world.log(),
        [
            "refresh file: read a note",
            "refresh clipboard: caught permissions.not-granted",
        ]
    );
    let status = world.status("acme.reader", Origin::Global).unwrap();
    assert_eq!(
        status.account.reloads, 0,
        "the same version reads: the answer holds from its next call"
    );
    let file = world
        .config
        .path()
        .join("data")
        .join(webcyclone_core::GRANTS_FILE);
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(kept.contains("files.read:project"), "{kept}");
    assert!(
        !world
            .global()
            .join("acme.reader")
            .join(webcyclone_core::GRANTS_FILE)
            .exists()
    );
}

/// PL-15: the first time a plugin asks, it is not loaded until a person answers; "Don't Allow" is remembered by the
/// fingerprint of the request: the plugin runs with nothing and the same request is not asked again; asking again is
/// a command of a person.
#[test]
fn pl15_a_refusal_is_not_asked_again() {
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command("acme.refused")
    );
    let world = World::with(Options {
        person: true,
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.refused", &manifest, &reading("acme.refused"));
        }),
        ..Options::default()
    });
    world.test.documents.add_file("notes.txt", "a note\n");
    let status = world.wait_for("acme.refused", Origin::Global, |state| {
        *state == PluginState::WaitsForPermissions
    });
    assert_eq!(
        status.asking.and_then(|asking| asking.meanwhile),
        None,
        "not loaded first"
    );
    assert!(!world.registered("acme.refused"));
    world.plugins.first_frame();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(world.log(), [""; 0], "no line of it ran");

    let answers = world.process.answers();
    let mut requested = Permissions::default();
    requested.files.read.push(FileScope::Project);
    answers
        .refuse("acme.refused", &GrantPlace::Global, &requested)
        .unwrap();
    world.wait_for("acme.refused", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    assert_eq!(
        asking(&world, "acme.refused", Origin::Global),
        None,
        "not asked again"
    );
    world.run("acme.refused.go").unwrap();
    let log = world.log();
    assert_eq!(
        log[1], "refresh file: caught permissions.not-granted",
        "{log:?}"
    );

    // The same files again (an event of the folder): still not asked.
    write(
        &world.global().join("acme.refused/src/main.ts"),
        &reading("acme.refused"),
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(asking(&world, "acme.refused", Origin::Global), None);

    answers
        .ask_again("acme.refused", &GrantPlace::Global)
        .unwrap();
    eventually(|| asking(&world, "acme.refused", Origin::Global).is_some());
}

/// PL-15: what a person took back is gone from the next call of the plugin that runs, without a reload.
#[test]
fn pl15_a_permission_taken_back_ends_with_the_next_call() {
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command("acme.revoked")
    );
    let requested = requested_of(&manifest);
    let world = World::with(Options {
        person: true,
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.revoked", &manifest, &reading("acme.revoked"));
        }),
        ..Options::default()
    });
    write(&world.project.path().join("notes.txt"), "a note\n");
    world.test.documents.add_file("notes.txt", "a note\n");
    world.wait_for("acme.revoked", Origin::Global, |state| {
        *state == PluginState::WaitsForPermissions
    });
    let answers = world.process.answers();
    answers
        .allow("acme.revoked", &GrantPlace::Global, &requested)
        .unwrap();
    world.wait_for("acme.revoked", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.revoked.go").unwrap();
    assert_eq!(world.log()[1], "refresh file: read a note");

    answers
        .revoke("acme.revoked", &GrantPlace::Global, &requested)
        .unwrap();
    eventually(|| {
        let status = world.status("acme.revoked", Origin::Global).unwrap();
        status.granted == Some(Permissions::default())
    });
    world.run("acme.revoked.go").unwrap();
    assert_eq!(
        world.log(),
        [
            "refresh file: caught permissions.not-granted",
            "refresh clipboard: caught permissions.not-granted",
        ],
        "the same instance, refused from its next call"
    );
    let status = world.status("acme.revoked", Origin::Global).unwrap();
    assert_eq!(status.state, PluginState::Running);
    assert_eq!(status.asking, None, "taken back is not asked again");
}

/// SEC-2, PL-20: a plugin of a project that is not trusted runs no line and asks nothing — no question, nothing
/// written in the answers; trusted, it is asked about per project.
#[test]
fn sec2_a_plugin_of_an_untrusted_project_runs_nothing_and_asks_nothing() {
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command("acme.local")
    );
    let world = World::with(Options {
        person: true,
        trusted: false,
        before: Box::new(move |_, project| {
            write_plugin(
                project,
                "acme.local",
                &manifest,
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
    assert_eq!(world.log(), [""; 0], "no line ran");
    assert_eq!(
        asking(&world, "acme.local", Origin::Project),
        None,
        "nothing is asked"
    );
    let file = world
        .config
        .path()
        .join("data")
        .join(webcyclone_core::GRANTS_FILE);
    assert!(!file.exists(), "nothing is written");

    world.test.trust.set(true);
    let status = world.wait_for("acme.local", Origin::Project, |state| {
        *state == PluginState::WaitsForPermissions
    });
    let root = std::fs::canonicalize(world.project.path()).unwrap();
    assert_eq!(
        status.place,
        Some(GrantPlace::Project(root)),
        "asked about in this project"
    );
    assert_eq!(world.log(), [""; 0], "still no line until a person answers");
}
