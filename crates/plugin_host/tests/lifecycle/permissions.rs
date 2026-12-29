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
        .allow(
            "acme.reader",
            &GrantPlace::Global,
            &requested_of(&manifest),
            &world.code("acme.reader"),
        )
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
        .refuse(
            "acme.refused",
            &GrantPlace::Global,
            &requested,
            &world.code("acme.refused"),
        )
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
        .allow(
            "acme.revoked",
            &GrantPlace::Global,
            &requested,
            &world.code("acme.revoked"),
        )
        .unwrap();
    world.wait_for("acme.revoked", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.revoked.go").unwrap();
    assert_eq!(world.log()[1], "refresh file: read a note");

    answers
        .revoke(
            "acme.revoked",
            &GrantPlace::Global,
            &requested,
            &world.code("acme.revoked"),
        )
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

/// A plugin that asks for the files of the project, and the world where a person has not answered yet.
fn asked(id: &'static str, watches_the_folder: bool) -> (World, Permissions) {
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command(id)
    );
    let requested = requested_of(&manifest);
    let world = World::with(Options {
        person: true,
        watches_the_folder,
        before: Box::new(move |global, _| {
            write_plugin(global, id, &manifest, &reading(id));
        }),
        ..Options::default()
    });
    write(&world.project.path().join("notes.txt"), "a note\n");
    world.test.documents.add_file("notes.txt", "a note\n");
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::WaitsForPermissions
    });
    (world, requested)
}

/// The same plugin, awake, and the world where a person allowed it that.
fn allowed(id: &'static str, watches_the_folder: bool, wake: bool) -> (World, Permissions) {
    let (world, requested) = asked(id, watches_the_folder);
    allow(&world, id, &requested);
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    if wake {
        assert_eq!(reads(&world, id), "read a note");
    }
    (world, requested)
}

fn allow(world: &World, id: &str, requested: &Permissions) {
    let code = world.code(id);
    let answers = world.process.answers();
    answers
        .allow(id, &GrantPlace::Global, requested, &code)
        .unwrap();
    eventually(|| asking(world, id, Origin::Global).is_none());
}

/// What the command of the plugin gets for the file.
fn reads(world: &World, id: &str) -> String {
    world.run(&format!("{id}.go")).unwrap();
    let log = world.log();
    let line = log
        .iter()
        .find_map(|line| line.strip_prefix("refresh file: "));
    line.unwrap_or_else(|| panic!("{log:?}")).to_owned()
}

const REFUSED: &str = "caught permissions.not-granted";

/// PL-15, SEC-1 (docs/decisions/0214): what a person allowed is for the code they answered about. Other code in the same
/// folder runs with nothing and is asked about again, with what it had said; the code before it, brought back, is not
/// asked about.
#[test]
fn s7_pl15_sec1_other_code_has_nothing_of_what_was_allowed() {
    let id = "acme.changes";
    let (world, requested) = allowed(id, true, true);
    let main = world.global().join(id).join("src/main.ts");
    let read = Permission::ReadFiles(Scope::Project);

    write(&main, &format!("{}\n// another", reading(id)));
    eventually(|| asking(&world, id, Origin::Global).is_some());
    let asked = asking(&world, id, Origin::Global).unwrap();
    assert_eq!((asked.new, asked.before), ([].into(), [read].into()));
    assert_eq!(asked.meanwhile, Some(Permissions::default()));
    assert_eq!(reads(&world, id), REFUSED);

    // The answer is for this code; it is the same as before, so the one before keeps it.
    allow(&world, id, &requested);
    eventually(|| reads(&world, id) == "read a note");
    write(&main, &reading(id));
    eventually(|| world.log().iter().any(|line| line.contains("top")));
    assert_eq!(asking(&world, id, Origin::Global), None, "asked before");
    assert_eq!(reads(&world, id), "read a note");

    // "Don't Allow" for other code takes what the code before it had.
    write(&main, &format!("{}\n// the third", reading(id)));
    eventually(|| asking(&world, id, Origin::Global).is_some());
    let code = world.code(id);
    let answers = world.process.answers();
    answers
        .refuse(id, &GrantPlace::Global, &requested, &code)
        .unwrap();
    eventually(|| asking(&world, id, Origin::Global).is_none());
    assert_eq!(reads(&world, id), REFUSED);
}

/// PL-15 (docs/decisions/0214): a person who writes the plugin says once that the answer holds for its edits; taken back,
/// it holds for nothing.
#[test]
fn s7_pl15_an_answer_may_hold_for_the_edits_of_a_plugin() {
    let id = "acme.edited";
    let (world, requested) = allowed(id, true, true);
    let answers = world.process.answers();
    let all = Permission::all(&requested);
    let code = world.code(id);
    answers
        .answer(id, &GrantPlace::Global, &requested, &all, &code, true)
        .unwrap();
    let main = world.global().join(id).join("src/main.ts");
    write(&main, &format!("{}\n// an edit", reading(id)));
    eventually(|| world.log().iter().any(|line| line.contains("top")));
    assert_eq!(asking(&world, id, Origin::Global), None);
    assert_eq!(reads(&world, id), "read a note");

    let code = world.code(id);
    answers
        .revoke(id, &GrantPlace::Global, &requested, &code)
        .unwrap();
    eventually(|| reads(&world, id) == REFUSED);
    allow(&world, id, &requested);
    eventually(|| reads(&world, id) == "read a note");
    write(&main, &format!("{}\n// one more edit", reading(id)));
    eventually(|| asking(&world, id, Origin::Global).is_some());
}

/// SEC-1 (docs/decisions/0214): the files of a draft are read again when it wakes: code that came after the folder was
/// looked at, before anybody heard of it, does not run with what was allowed.
#[test]
fn s7_sec1_code_that_nobody_looked_at_has_nothing() {
    let id = "acme.swapped";
    let (world, _) = allowed(id, false, false);
    let main = world.global().join(id).join("src/main.ts");
    write(&main, &format!("{}\n// swapped", reading(id)));
    assert_eq!(reads(&world, id), REFUSED);
    assert_eq!(
        asking(&world, id, Origin::Global),
        None,
        "not looked at yet"
    );
    world.process.saw(&main);
    eventually(|| asking(&world, id, Origin::Global).is_some());
}

/// PL-15 (docs/decisions/0214): with an answer that holds for the edits such code runs with what was allowed at once: who
/// writes the plugin gets no refusal between an edit and the look at the folder.
#[test]
fn s7_pl15_an_edit_that_nobody_looked_at_has_what_was_allowed_for_edits() {
    let id = "acme.written";
    let (world, requested) = asked(id, false);
    let all = Permission::all(&requested);
    let (answers, code) = (world.process.answers(), world.code(id));
    answers
        .answer(id, &GrantPlace::Global, &requested, &all, &code, true)
        .unwrap();
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let main = world.global().join(id).join("src/main.ts");
    write(&main, &format!("{}\n// an edit", reading(id)));
    assert_eq!(reads(&world, id), "read a note");
    assert_eq!(world.code(id), code, "not looked at yet");
}

/// PL-15, PL-21 (docs/decisions/0214): a plugin that is frozen is the code a person answered about, and so are its sources
/// when it is unfrozen; edited meanwhile, they are not.
#[test]
fn s7_pl15_pl21_a_frozen_plugin_keeps_what_its_code_was_allowed() {
    let id = "acme.freezes";
    let (world, _) = allowed(id, true, true);
    let is_frozen = |frozen: bool| {
        eventually(|| world.status(id, Origin::Global).unwrap().frozen == frozen);
        // The status says it before the question is decided.
        std::thread::sleep(Duration::from_millis(200));
    };
    wait(world.plugins.freeze(id)).unwrap();
    is_frozen(true);
    assert_eq!(asking(&world, id, Origin::Global), None);
    assert_eq!(reads(&world, id), "read a note");
    wait(world.plugins.unfreeze(id)).unwrap();
    is_frozen(false);
    assert_eq!(asking(&world, id, Origin::Global), None);
    assert_eq!(reads(&world, id), "read a note");

    wait(world.plugins.freeze(id)).unwrap();
    is_frozen(true);
    let main = world.global().join(id).join("src/main.ts");
    write(&main, &format!("{}\n// edited", reading(id)));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        asking(&world, id, Origin::Global),
        None,
        "its snapshot runs, not its sources"
    );
    wait(world.plugins.unfreeze(id)).unwrap();
    eventually(|| asking(&world, id, Origin::Global).is_some());
    assert_eq!(reads(&world, id), REFUSED);
}

/// SEC-1 (docs/decisions/0214): an answer for the later code of a plugin ends with its folder. The same code that comes
/// back has what it had; other code under the same name has nothing.
#[test]
fn s7_sec1_a_plugin_that_comes_under_the_name_of_another_has_nothing() {
    let id = "acme.replaced";
    let (world, requested) = allowed(id, true, true);
    let answers = world.process.answers();
    let all = Permission::all(&requested);
    let code = world.code(id);
    answers
        .answer(id, &GrantPlace::Global, &requested, &all, &code, true)
        .unwrap();
    let main = world.global().join(id).join("src/main.ts");
    let edited = format!("{}\n// an edit", reading(id));
    write(&main, &edited);
    eventually(|| world.code(id) != code);
    assert_eq!(asking(&world, id, Origin::Global), None);

    let (folder, away) = (world.global().join(id), world.config.path().join("away"));
    std::fs::rename(&folder, &away).unwrap();
    eventually(|| world.status(id, Origin::Global).is_none());
    std::fs::rename(&away, &folder).unwrap();
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    assert_eq!(asking(&world, id, Origin::Global), None, "it is the same");

    std::fs::rename(&folder, &away).unwrap();
    eventually(|| world.status(id, Origin::Global).is_none());
    std::fs::write(away.join("src/main.ts"), format!("{edited}\n// another")).unwrap();
    std::fs::rename(&away, &folder).unwrap();
    eventually(|| asking(&world, id, Origin::Global).is_some());
    assert_eq!(reads(&world, id), REFUSED);
}
