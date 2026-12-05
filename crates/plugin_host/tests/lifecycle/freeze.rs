//! PL-21: a plugin is a draft or frozen (docs/decisions/0079). Frozen, it runs from the snapshot in `frozen/` of its
//! folder and from bytecode in the cache of the data of the application; edits of its sources and of its
//! `plugin.toml` do not reach it until it is unfrozen.

use std::{fs, os::unix::fs::MetadataExt as _};

use webcyclone_core::{
    GrantPlace,
    api::{commands::Argument, manifest::Manifest, manifest::Permissions},
};
use webcyclone_plugin_host::{
    engine_sha256,
    lifecycle::{Decision, FREEZE, PAUSE, UNFREEZE, UNFREEZE_CONFIRMED},
};

use super::*;

/// `src/main.ts` of a plugin of two modules: its command says what `./scan` says; `<id>.fail` throws in `./scan`.
fn main_of(id: &str) -> String {
    format!(
        "import {{ toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
         import {{ said, fail }} from \"./scan\";\n\
         toolWindows.refresh(\"top {id}\", undefined);\n\
         export default {{\n  commandHandler: {{\n    run(command: string): void {{\n      \
         if (command === \"{id}.fail\") fail();\n      \
         toolWindows.refresh(`ran ${{command}} ${{said()}}`, undefined);\n    }},\n  }},\n  \
         toolWindowHandler: {{ listItems: () => [] }},\n  projectHandler: {{ event(): void {{}} }},\n\
         }} satisfies Plugin;\n"
    )
}

/// `src/scan.ts`: what the command says, and the throw on its line 5.
fn scan(mark: &str) -> String {
    format!(
        "export function said(): string {{\n  return \"{mark}\";\n}}\n\
         export function fail(): never {{\n  throw new Error(\"broken in scan\");\n}}\n"
    )
}

/// The commands `<id>.go` and `<id>.fail`.
fn commands(id: &str) -> String {
    format!(
        "{}[[command]]\nid = \"{id}.fail\"\ntitle-key = \"go\"\n",
        command(id)
    )
}

/// A plugin of two files with an `import`, whose command says `mark`.
fn write_two_files(folder: &Path, id: &str, mark: &str) -> PathBuf {
    let plugin = write_plugin(folder, id, &commands(id), &main_of(id));
    write(&plugin.join("src/scan.ts"), &scan(mark));
    plugin
}

/// A world with the global plugin `id` of two files, registered, its window drawn.
fn world_with(id: &'static str, mark: &'static str) -> World {
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_two_files(global, id, mark);
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world
}

fn freeze(world: &World, id: &str) -> Result<(), ApiError> {
    wait(world.plugins.freeze(id))
}

fn unfreeze(world: &World, id: &str) -> Result<(), ApiError> {
    wait(world.plugins.unfreeze(id))
}

/// Waits until the status of the plugin is `what`; else fails with the last status.
fn wait_until(
    world: &World,
    id: &str,
    origin: Origin,
    what: &str,
    expected: impl Fn(&PluginStatus) -> bool,
) -> PluginStatus {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        match world.status(id, origin) {
            Some(status) if expected(&status) => return status,
            status if std::time::Instant::now() > deadline => {
                panic!("{id} is not {what}: {status:#?}\ntold: {:?}", world.told())
            }
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// Waits until the plugin runs from its snapshot.
fn wait_frozen(world: &World, id: &str, origin: Origin) -> PluginStatus {
    wait_until(world, id, origin, "frozen", |status| {
        status.frozen && matches!(status.state, PluginState::Registered | PluginState::Running)
    })
}

/// Waits until the folder of a frozen plugin is not its snapshot any more.
fn wait_differs(world: &World, id: &str) {
    wait_until(
        world,
        id,
        Origin::Global,
        "a draft that differs",
        |status| status.draft_differs,
    );
}

/// The files of the cache of bytecode of a plugin: `<engine>-<fingerprint>.wcbc`.
fn cached(id: &str) -> Vec<PathBuf> {
    let folder = cache().join("bytecode").join(id);
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let files = entries.map(|entry| entry.path()).filter(|path| {
        path.extension()
            .is_some_and(|extension| extension == "wcbc")
    });
    files.collect()
}

/// The fingerprint `frozen.toml` says.
fn fingerprint_of(plugin: &Path) -> String {
    let text = fs::read_to_string(plugin.join("frozen/frozen.toml")).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    table["fingerprint"].as_str().unwrap().to_owned()
}

/// Another project of the same process, without a watcher: a window where the global plugins are loaded again.
struct Another {
    test: TestHost,
    plugins: ProjectPlugins,
    _project: TempDir,
}

impl Another {
    fn of(world: &World) -> Self {
        let project = tempfile::tempdir().unwrap();
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::new(runtime.clone());
        test.trust.set(true);
        let plugins = ProjectPlugins::start(
            &world.process,
            ProjectParts {
                registry: test.registry.clone(),
                services: test.host(),
                runtime,
                root: project.path().to_owned(),
                trust: test.trust.clone(),
                changes: None,
                decision: Arc::new(GrantAsked),
                tell: Arc::new(|_| {}),
            },
        );
        plugins.first_frame();
        Self {
            test,
            plugins,
            _project: project,
        }
    }

    fn run(&self, command: &str) -> Result<(), ApiError> {
        eventually(|| {
            self.test
                .registry
                .plugin(command.rsplit_once('.').unwrap().0)
                .is_some()
        });
        wait(self.test.calls.run_command(command, Vec::new())?)
    }
}

/// PL-21: frozen, a plugin does not see edits of its sources or of its `plugin.toml`: it says what it said, its
/// contributions are the ones of the snapshot, and its status says that the draft differs. Unfrozen, it runs the
/// edits made meanwhile, and `frozen/` and its bytecode are gone.
#[test]
fn pl21_a_frozen_plugin_does_not_see_edits_and_unfreezing_brings_them() {
    let world = world_with("acme.pinned", "one");
    world.run("acme.pinned.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.pinned", "refresh ran acme.pinned.go one"]
    );

    freeze(&world, "acme.pinned").expect("the draft loads, so it freezes");
    let plugin = world.global().join("acme.pinned");
    assert!(plugin.join("frozen/frozen.toml").is_file());
    for file in [
        "plugin.toml",
        "strings/en.toml",
        "src/main.ts",
        "src/scan.ts",
    ] {
        assert_eq!(
            fs::read(plugin.join("frozen").join(file)).unwrap(),
            fs::read(plugin.join(file)).unwrap(),
            "{file} is in the snapshot as it was"
        );
    }
    let status = wait_frozen(&world, "acme.pinned", Origin::Global);
    assert!(!status.draft_differs);
    assert_eq!(
        cached("acme.pinned").len(),
        1,
        "its bytecode is in the cache"
    );
    eventually(|| world.run("acme.pinned.go").is_ok() && !world.log().is_empty());

    // Edits of every kind: the source, a module, plugin.toml with a command more and a permission.
    write(&plugin.join("src/scan.ts"), &scan("two"));
    let edited = format!(
        "{}[[command]]\nid = \"acme.pinned.more\"\ntitle-key = \"go\"\n[permissions]\nsecrets = true\n",
        commands("acme.pinned")
    );
    let toml = format!(
        "id = \"acme.pinned\"\nname-key = \"name\"\nversion = \"0.2.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n{edited}"
    );
    write(&plugin.join("plugin.toml"), &toml);
    wait_differs(&world, "acme.pinned");
    std::thread::sleep(PAUSE * 4);
    world.log();
    world.run("acme.pinned.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh ran acme.pinned.go one"],
        "the snapshot answers"
    );
    let error = world
        .run("acme.pinned.more")
        .expect_err("a command added to plugin.toml after the freeze is not registered");
    assert_eq!(error.code, "commands.unknown", "{error}");
    let status = world.status("acme.pinned", Origin::Global).unwrap();
    assert_eq!(status.version.as_deref(), Some("0.1.0"));
    assert_eq!(status.granted, Some(Permissions::default()), "no secrets");
    assert_eq!(
        status.account.reloads, 1,
        "the frozen version replaced the draft once"
    );
    assert_eq!(world.told(), [], "nothing is wrong");

    unfreeze(&world, "acme.pinned").expect("unfrozen");
    assert!(!plugin.join("frozen").exists());
    assert_eq!(
        cached("acme.pinned"),
        Vec::<PathBuf>::new(),
        "its bytecode is gone"
    );
    eventually(|| world.run("acme.pinned.more").is_ok());
    world.log();
    world.run("acme.pinned.go").unwrap();
    assert_eq!(world.log(), ["refresh ran acme.pinned.go two"]);
    let status = world.status("acme.pinned", Origin::Global).unwrap();
    assert!(!status.frozen && !status.draft_differs);
    assert_eq!(status.version.as_deref(), Some("0.2.0"));
}

/// PL-21: a frozen plugin of two files, which an `import "./scan"` links, is activated from bytecode in another
/// window of the process: from the file of the cache that the freeze wrote, which is read and not written again.
#[test]
fn pl21_a_frozen_plugin_of_two_files_is_activated_from_the_bytecode_of_the_cache() {
    let world = world_with("acme.cached", "one");
    freeze(&world, "acme.cached").unwrap();
    wait_frozen(&world, "acme.cached", Origin::Global);
    let [file] = &cached("acme.cached")[..] else {
        panic!("one file: {:?}", cached("acme.cached"));
    };
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    let fingerprint = fingerprint_of(&world.global().join("acme.cached"));
    assert_eq!(
        name,
        format!("{}-{}.wcbc", &engine_sha256()[..16], &fingerprint[..16])
    );
    let written = fs::metadata(file).unwrap().ino();
    // The sources go: only the snapshot and the cache are left to run from.
    fs::remove_dir_all(world.global().join("acme.cached/src")).unwrap();

    let another = Another::of(&world);
    another.run("acme.cached.go").unwrap();
    assert_eq!(
        another.test.take_log(),
        ["refresh top acme.cached", "refresh ran acme.cached.go one"]
    );
    assert_eq!(
        fs::metadata(file).unwrap().ino(),
        written,
        "read, not made again"
    );
}

/// PL-21: bytecode of another build of the engine is not used: the bytecode is made again from the snapshot and
/// replaces it in the cache.
#[test]
fn pl21_the_bytecode_is_made_again_for_another_engine() {
    let world = world_with("acme.engine", "one");
    freeze(&world, "acme.engine").unwrap();
    wait_frozen(&world, "acme.engine", Origin::Global);
    let before = cached("acme.engine");
    assert_eq!(before.len(), 1);

    let other = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    world.process.pretend_engine(other);
    let another = Another::of(&world);
    another.run("acme.engine.go").unwrap();
    assert_eq!(
        another.test.take_log(),
        ["refresh top acme.engine", "refresh ran acme.engine.go one"]
    );
    let after = cached("acme.engine");
    let names: Vec<_> = after
        .iter()
        .map(|file| file.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(after.len(), 1, "{names:?}");
    assert!(names[0].starts_with("0123456789abcdef-"), "{names:?}");
    assert!(
        !before[0].exists(),
        "the bytecode of the other engine is gone"
    );
}

/// PL-21: without the cache — removed, or never written in this data directory — the bytecode is made again from
/// the snapshot and kept.
#[test]
fn pl21_the_bytecode_is_made_again_when_the_cache_is_lost() {
    let world = world_with("acme.lost", "one");
    freeze(&world, "acme.lost").unwrap();
    wait_frozen(&world, "acme.lost", Origin::Global);
    fs::remove_dir_all(cache().join("bytecode/acme.lost")).unwrap();

    let another = Another::of(&world);
    another.run("acme.lost.go").unwrap();
    assert_eq!(
        another.test.take_log(),
        ["refresh top acme.lost", "refresh ran acme.lost.go one"]
    );
    assert_eq!(cached("acme.lost").len(), 1, "kept again");
}

/// PL-16, REL-1: a file of the cache with a byte changed, cut short or empty is no crash and no error of the plugin:
/// its bytecode is made again from the snapshot.
#[test]
fn pl16_rel1_a_broken_file_of_the_cache_of_bytecode_is_made_again() {
    let world = world_with("acme.broken-cache", "one");
    freeze(&world, "acme.broken-cache").unwrap();
    wait_frozen(&world, "acme.broken-cache", Origin::Global);
    let [file] = &cached("acme.broken-cache")[..] else {
        panic!("one file");
    };
    let whole = fs::read(file).unwrap();
    let mut changed = whole.clone();
    let middle = changed.len() / 2;
    changed[middle] ^= 0x5a;
    for broken in [changed, whole[..whole.len() / 3].to_vec(), Vec::new()] {
        fs::write(file, &broken).unwrap();
        let another = Another::of(&world);
        another.run("acme.broken-cache.go").unwrap();
        assert_eq!(
            another.test.take_log(),
            [
                "refresh top acme.broken-cache",
                "refresh ran acme.broken-cache.go one"
            ]
        );
        assert_eq!(fs::read(file).unwrap(), whole, "made again, the same bytes");
        another.plugins.close();
    }
}

/// AG-6, PL-21: an exception of a frozen plugin names the file and the line of its snapshot: the place in its stack
/// is the one of the draft, in `frozen/`.
#[test]
fn ag6_pl21_an_exception_of_a_frozen_plugin_names_the_file_and_the_line_of_its_snapshot() {
    let world = world_with("acme.thrower", "one");
    let draft = world.run("acme.thrower.fail").unwrap_err();
    assert_eq!(draft.code, "plugin.exception", "{draft}");
    let at = draft.source.clone().expect("a place in the draft");
    assert_eq!(at.path, "src/scan.ts");
    assert_eq!(at.position.line, 4, "line 5 of the file: {draft}");

    freeze(&world, "acme.thrower").unwrap();
    // Frozen in its status: the draft that answered is gone, the next call waits for the frozen version.
    wait_frozen(&world, "acme.thrower", Origin::Global);
    let frozen = world.run("acme.thrower.fail").unwrap_err();
    assert_eq!(frozen.code, "plugin.exception", "{frozen}");
    let place = frozen.source.clone().expect("a place in the snapshot");
    eprintln!("the draft threw at {at}, the frozen plugin at {place}");
    assert_eq!(place.path, "frozen/src/scan.ts");
    assert_eq!(place.position, at.position, "the same line and column");
    assert!(frozen.place.contains("frozen/src/scan.ts:5:"), "{frozen}");
    assert!(frozen.message.contains("broken in scan"), "{frozen}");
    let text = fs::read_to_string(world.global().join("acme.thrower/frozen/src/scan.ts")).unwrap();
    let line = text.lines().nth(place.position.line as usize).unwrap();
    assert!(line.contains("throw"), "{line}");
}

/// PL-21, AG-6: a draft that does not convert or load is not frozen: the answer is its error at its place, and no
/// `frozen/` is written. A draft whose earlier version answers is no exception.
#[test]
fn pl21_a_draft_with_an_error_is_not_frozen() {
    let world = world_with("acme.faulty", "one");
    world.run("acme.faulty.go").unwrap();
    let plugin = world.global().join("acme.faulty");
    write(
        &plugin.join("src/scan.ts"),
        "export function said(: string {}\n",
    );
    let error = freeze(&world, "acme.faulty").expect_err("a syntax error");
    assert_eq!(error.code, "typescript.syntax", "{error}");
    assert_eq!(
        error.source.as_ref().unwrap().path,
        "src/scan.ts",
        "{error}"
    );
    assert!(!plugin.join("frozen").exists());

    write(
        &plugin.join("src/scan.ts"),
        "export function said(): string { return \"x\"; }\nexport function fail(): void {}\nthrow new Error(\"top\");\n",
    );
    let error = freeze(&world, "acme.faulty").expect_err("an exception at the top level");
    assert_eq!(error.code, "plugin.exception", "{error}");
    assert_eq!(
        error.source.as_ref().unwrap().path,
        "src/scan.ts",
        "{error}"
    );
    assert!(!plugin.join("frozen").exists());
    assert_eq!(
        world.status("acme.faulty", Origin::Global).unwrap().state,
        PluginState::Running,
        "the version before answers on"
    );
}

/// PL-21: a snapshot edited by hand, `frozen.toml` of another format or of an API this build does not have — the
/// plugin is not registered and its status says why and what to do; Unfreeze runs its sources.
#[test]
fn pl21_a_snapshot_that_is_not_what_was_frozen_is_not_loaded() {
    let world = world_with("acme.edited", "one");
    freeze(&world, "acme.edited").unwrap();
    wait_frozen(&world, "acme.edited", Origin::Global);
    let frozen = world.global().join("acme.edited/frozen");
    let toml = fs::read_to_string(frozen.join("frozen.toml")).unwrap();
    let main = fs::read_to_string(frozen.join("src/main.ts")).unwrap();
    let cases: [(&str, &str, String, &str); 4] = [
        (
            "src/main.ts",
            "plugin.frozen-mismatch",
            format!("{main}// edited\n"),
            "was changed",
        ),
        (
            "frozen.toml",
            "plugin.frozen-unsupported",
            toml.replace("format = 1", "format = 2"),
            "format 2",
        ),
        (
            "frozen.toml",
            "plugin.frozen-unsupported",
            toml.replace("api-version = \"0.4.0\"", "api-version = \"9.0.0\""),
            "API 9.0.0",
        ),
        (
            "frozen.toml",
            "plugin.frozen-mismatch",
            toml.replace("version = \"0.1.0\"", "version = \"0.9.0\""),
            "`version`",
        ),
    ];
    for (file, code, text, says) in cases {
        world.told();
        write(&frozen.join(file), &text);
        let status = wait_until(
            &world,
            "acme.edited",
            Origin::Global,
            code,
            |status| matches!(&status.state, PluginState::Failed(error) if error.code == code),
        );
        let PluginState::Failed(error) = status.state else {
            unreachable!()
        };
        assert!(error.message.contains(says), "{error}");
        assert!(error.fix.contains("unfreeze"), "{error}");
        assert!(status.frozen, "it is listed as frozen, for Unfreeze");
        assert!(!world.registered("acme.edited"), "{file}");
        assert!(world.told_codes().contains(&code.to_owned()));
        write(&frozen.join("frozen.toml"), &toml);
        write(&frozen.join("src/main.ts"), &main);
        wait_frozen(&world, "acme.edited", Origin::Global);
    }
    write(&frozen.join("src/main.ts"), &format!("{main}// edited\n"));
    wait_until(&world, "acme.edited", Origin::Global, "failed", |status| {
        matches!(status.state, PluginState::Failed(_))
    });
    unfreeze(&world, "acme.edited").expect("a broken snapshot is unfrozen too");
    eventually(|| world.run("acme.edited.go").is_ok());
}

/// PL-21: a freeze that stops between the files of the snapshot leaves no folder that is taken for a frozen plugin:
/// at no time between the files is there `frozen/frozen.toml`; what a freeze that did not end left is hidden, and
/// the next freeze removes it.
#[test]
fn pl21_a_freeze_that_stops_on_the_way_leaves_no_frozen_plugin() {
    let world = world_with("acme.cut", "one");
    let plugin = world.global().join("acme.cut");
    let seen = Arc::new(Mutex::new(Vec::<(String, bool)>::new()));
    let (watched, during) = (plugin.clone(), seen.clone());
    world
        .process
        .between_frozen_files(Some(Arc::new(move |path: &str| {
            let frozen = watched.join("frozen/frozen.toml").exists();
            let mut seen = during.lock().unwrap();
            seen.push((path.to_owned(), frozen));
            match seen.len() {
                3 => Err(std::io::Error::other("the process ended")),
                _ => Ok(()),
            }
        })));
    let error = freeze(&world, "acme.cut").expect_err("stopped after three files");
    assert_eq!(error.code, "plugin.freeze-failed", "{error}");
    assert!(error.message.contains("the process ended"), "{error}");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(seen.iter().all(|(_, frozen)| !frozen), "{seen:?}");
    assert!(!plugin.join("frozen").exists());
    std::thread::sleep(PAUSE * 4);
    let status = world.status("acme.cut", Origin::Global).unwrap();
    assert!(!status.frozen);
    world.log();
    world.run("acme.cut.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh ran acme.cut.go one"],
        "the draft runs on"
    );

    // A process that ended in the middle left its hidden folder.
    let left = plugin.join(".frozen-new-1-0-0");
    fs::create_dir_all(left.join("src")).unwrap();
    write(&left.join("frozen.toml"), "format = 1\n");
    write(&left.join("src/main.ts"), "throw new Error(\"not me\");\n");
    std::thread::sleep(PAUSE * 4);
    world.run("acme.cut.go").unwrap();
    world.process.between_frozen_files(None);
    freeze(&world, "acme.cut").unwrap();
    assert!(!left.exists(), "removed by the next freeze");
    let hidden: Vec<_> = fs::read_dir(&plugin)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(hidden, Vec::<std::ffi::OsString>::new());
    wait_frozen(&world, "acme.cut", Origin::Global);
}

/// SEC-2, PL-21: a frozen plugin of a project that is not trusted runs no line, as a draft: its snapshot is not even
/// read.
#[test]
fn sec2_a_frozen_plugin_of_an_untrusted_project_does_not_run() {
    let trusted = World::with(Options {
        before: Box::new(|_, project| {
            write_two_files(project, "acme.local-frozen", "one");
        }),
        ..Options::default()
    });
    trusted.wait_for("acme.local-frozen", Origin::Project, |state| {
        *state == PluginState::Registered
    });
    trusted.plugins.first_frame();
    freeze(&trusted, "acme.local-frozen").unwrap();
    wait_frozen(&trusted, "acme.local-frozen", Origin::Project);
    let source = trusted.of_project().join("acme.local-frozen");

    let untrusted = World::with(Options {
        trusted: false,
        before: Box::new(move |_, project| {
            let copy = |from: &Path, to: &Path| {
                for entry in walk(from) {
                    let target = to.join(entry.strip_prefix(from).unwrap());
                    fs::create_dir_all(target.parent().unwrap()).unwrap();
                    fs::copy(&entry, target).unwrap();
                }
            };
            copy(&source, &project.join("acme.local-frozen"));
        }),
        ..Options::default()
    });
    wait_until(
        &untrusted,
        "acme.local-frozen",
        Origin::Project,
        "untrusted",
        |status| status.state == PluginState::UntrustedProject,
    );
    untrusted.plugins.first_frame();
    std::thread::sleep(Duration::from_millis(300));
    assert!(!untrusted.registered("acme.local-frozen"));
    let error = untrusted.run("acme.local-frozen.go").unwrap_err();
    assert_eq!(error.code, "commands.unknown", "{error}");
    assert_eq!(untrusted.log(), [""; 0], "no line ran");

    untrusted.test.trust.set(true);
    let status = wait_frozen(&untrusted, "acme.local-frozen", Origin::Project);
    assert!(!status.draft_differs);
    eventually(|| untrusted.run("acme.local-frozen.go").is_ok());
    assert!(
        untrusted
            .log()
            .contains(&"refresh ran acme.local-frozen.go one".to_owned())
    );
}

/// Every file under a folder.
fn walk(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).unwrap().flatten() {
        match entry.file_type().unwrap().is_dir() {
            true => files.extend(walk(&entry.path())),
            false => files.push(entry.path()),
        }
    }
    files
}

/// What the decision to load was asked, by plugin.
#[derive(Default)]
struct Asked(Mutex<Vec<(String, Option<Permissions>)>>);

impl LoadDecision for Asked {
    fn decide(&self, manifest: &Manifest, _: &GrantPlace) -> Decision {
        let asked = manifest.permissions.clone();
        self.0
            .lock()
            .unwrap()
            .push((manifest.id.clone(), asked.clone()));
        Decision::Load(asked.unwrap_or_default())
    }
}

/// PL-14, PL-21: the decision to load a frozen plugin gets the manifest of its snapshot: an edit of the permissions
/// in `plugin.toml` asks for nothing more and nothing less while it is frozen; unfrozen, it asks for them.
#[test]
fn pl14_pl21_a_frozen_plugin_asks_for_the_permissions_it_was_frozen_with() {
    let asked = Arc::new(Asked::default());
    let world = World::with(Options {
        decision: asked.clone(),
        before: Box::new(|global, _| {
            let manifest = format!(
                "[permissions]\nclipboard = [\"write\"]\n{}",
                commands("acme.asking")
            );
            let plugin = write_plugin(global, "acme.asking", &manifest, &main_of("acme.asking"));
            write(&plugin.join("src/scan.ts"), &scan("one"));
        }),
        ..Options::default()
    });
    world.wait_for("acme.asking", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    freeze(&world, "acme.asking").unwrap();
    wait_frozen(&world, "acme.asking", Origin::Global);
    let frozen_toml =
        fs::read_to_string(world.global().join("acme.asking/frozen/frozen.toml")).unwrap();
    assert!(
        frozen_toml.contains("[permissions]") && frozen_toml.contains("clipboard = [\"write\"]"),
        "{frozen_toml}"
    );
    let clipboard = Permissions {
        clipboard: vec![webcyclone_core::api::manifest::ClipboardAccess::Write],
        ..Permissions::default()
    };
    asked.0.lock().unwrap().clear();

    let plugin = world.global().join("acme.asking");
    let toml = fs::read_to_string(plugin.join("plugin.toml")).unwrap();
    write(
        &plugin.join("plugin.toml"),
        &toml.replace("clipboard = [\"write\"]", "secrets = true"),
    );
    wait_differs(&world, "acme.asking");
    let after: Vec<_> = asked
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|(_, asked)| asked.clone())
        .collect();
    assert!(!after.is_empty());
    assert!(
        after.iter().all(|asked| *asked == Some(clipboard.clone())),
        "the snapshot asks: {after:?}"
    );
    assert_eq!(
        world.status("acme.asking", Origin::Global).unwrap().granted,
        Some(clipboard)
    );

    unfreeze(&world, "acme.asking").unwrap();
    eventually(|| !world.status("acme.asking", Origin::Global).unwrap().frozen);
    let secrets = Permissions {
        secrets: true,
        ..Permissions::default()
    };
    eventually(|| {
        asked
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|(_, asked)| *asked == Some(secrets.clone()))
    });
}

/// PL-21: Freeze Plugin and Unfreeze Plugin run from Find Action: without an argument they show the plugins they
/// act on, or say that there are none; with the id of a plugin Freeze freezes it and says so, Unfreeze asks first —
/// the frozen version is gone after it — and its answer unfreezes.
#[test]
fn pl21_freeze_plugin_and_unfreeze_plugin_are_commands_of_find_action() {
    let world = world_with("acme.commanded", "one");
    let run = |command: &str, plugin: Option<&str>| -> Result<(), ApiError> {
        let arguments = plugin
            .map(|id| Argument::new("plugin", id))
            .into_iter()
            .collect();
        wait(world.test.calls.run_command(command, arguments)?)
    };
    let shown = || -> Vec<String> {
        let shown = world.test.services.notifications.shown("en");
        shown
            .into_iter()
            .map(|notification| notification.text)
            .collect()
    };
    let items = |list: &str| -> Vec<(String, String)> {
        let items = wait(world.test.calls.pick_list_items(list, None).unwrap()).unwrap();
        let items = items.into_iter().map(|item| {
            (
                format!("{:?}", item.label),
                format!("{:?}", item.command.arguments),
            )
        });
        items.collect()
    };
    let commands = world
        .test
        .registry
        .all::<webcyclone_core::api::commands::Command>();
    let titles: Vec<_> = [FREEZE, UNFREEZE]
        .iter()
        .map(|command| {
            let found = commands
                .iter()
                .find(|entry| entry.value.id == *command)
                .unwrap();
            world
                .test
                .registry
                .text("plugins", &found.value.title_key, "en")
        })
        .collect();
    assert_eq!(titles, ["Freeze Plugin", "Unfreeze Plugin"]);

    run(UNFREEZE, None).unwrap();
    assert_eq!(shown(), ["No third-party plugin is frozen."]);
    run(FREEZE, None).unwrap();
    assert_eq!(
        world.test.take_log(),
        ["show-list plugins.to-freeze - center"]
    );
    assert_eq!(items("plugins.to-freeze").len(), 1);
    assert!(
        items("plugins.to-freeze")[0].1.contains("acme.commanded"),
        "{:?}",
        items("plugins.to-freeze")
    );

    run(FREEZE, Some("acme.commanded")).unwrap();
    assert!(shown().contains(&"Test is frozen: it runs from its snapshot, and edits of its sources do not change it.".to_owned()), "{:?}", shown());
    wait_frozen(&world, "acme.commanded", Origin::Global);
    let error = run(FREEZE, Some("acme.commanded")).unwrap_err();
    assert_eq!(error.code, "plugin.already-frozen", "{error}");
    let error = run(FREEZE, Some("acme.nobody")).unwrap_err();
    assert_eq!(error.code, "plugin.not-found", "{error}");
    assert_eq!(items("plugins.to-freeze"), []);
    assert_eq!(items("plugins.to-unfreeze").len(), 1);

    world.test.take_log();
    run(UNFREEZE, Some("acme.commanded")).unwrap();
    assert_eq!(
        world.test.take_log(),
        [
            "confirm plugins.confirm-unfreeze name=Test -> plugins.unfreeze-confirmed plugin=acme.commanded"
        ]
    );
    assert!(
        world.global().join("acme.commanded/frozen").exists(),
        "asked, not done"
    );
    run(UNFREEZE_CONFIRMED, Some("acme.commanded")).unwrap();
    assert!(!world.global().join("acme.commanded/frozen").exists());
    assert!(
        shown().contains(&"Test is unfrozen: it runs from its sources.".to_owned()),
        "{:?}",
        shown()
    );
    let error = run(UNFREEZE_CONFIRMED, Some("acme.commanded")).unwrap_err();
    assert_eq!(error.code, "plugin.not-frozen", "{error}");
}

/// PL-21: unfrozen while its draft has an error, the plugin fails with that error: the frozen version that answered
/// is gone, it does not answer in its place.
#[test]
fn pl21_unfrozen_with_an_error_in_its_draft_the_plugin_fails_and_the_frozen_version_is_gone() {
    let world = world_with("acme.thawed", "one");
    freeze(&world, "acme.thawed").unwrap();
    wait_frozen(&world, "acme.thawed", Origin::Global);
    world.run("acme.thawed.go").unwrap();
    assert!(
        world
            .log()
            .contains(&"refresh ran acme.thawed.go one".to_owned())
    );
    let plugin = world.global().join("acme.thawed");
    write(
        &plugin.join("src/scan.ts"),
        "export function said(: string {}\n",
    );
    wait_differs(&world, "acme.thawed");

    unfreeze(&world, "acme.thawed").unwrap();
    let status = wait_until(&world, "acme.thawed", Origin::Global, "failed", |status| {
        !status.frozen && matches!(status.state, PluginState::Failed(_))
    });
    let PluginState::Failed(error) = status.state else {
        unreachable!()
    };
    assert_eq!(error.code, "typescript.syntax", "{error}");
    let error = world.run("acme.thawed.go").unwrap_err();
    assert_eq!(
        error.code, "typescript.syntax",
        "the frozen version does not answer: {error}"
    );
    assert!(world.told_codes().contains(&"typescript.syntax".to_owned()));
}
