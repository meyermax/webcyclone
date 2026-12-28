//! AG-12 (docs/decisions/0130): the project of the port of each example of the SDK — frozen, `rust/` begun —, what the
//! task is made of, a port again, and the start compiled by the builder of the application (`rust_build::build`,
//! docs/decisions/0127, 0129) under the sandbox of the system, with the closed set the host carries, on the toolchain
//! of the tests (`WEBCYCLONE_TEST_RUST_TOOLCHAIN`; without it the builds say SKIPPED and pass).

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use webcyclone_core::{
    api::plugins::PortState,
    rust_build::{BUILDS, BuildRequest, Built, Mode, Stop, build},
};
use webcyclone_plugin_host::{
    Module, manifest,
    port::{
        Begun, Facts, LIB_RS, Reached, SOURCES, TASK,
        handlers::SDK_HANDLERS,
        stub::{self, Of},
    },
    set,
};

use super::*;

/// The handlers the contributions of each example reach: its `plugin.toml` says them.
fn handlers_of(id: &str) -> Vec<&'static str> {
    match id {
        // A command and a setting.
        "acme.hello" => vec!["command-handler.run", "settings-handler.changed"],
        "acme.todo" => vec![
            "command-handler.run",
            "settings-handler.changed",
            "tool-window-handler.list-items",
            "tool-window-handler.event",
            "document-handler.event",
            "project-handler.event",
            "search-handler.search",
        ],
        "acme.no-console" => vec![
            "command-handler.run",
            "settings-handler.changed",
            "document-handler.event",
            "language-handler.code-actions",
            "language-handler.resolve-code-action",
        ],
        "acme.headings" => vec![
            "command-handler.run",
            "settings-handler.changed",
            "tool-window-handler.tree-children",
            "tool-window-handler.event",
            "project-handler.event",
        ],
        id => panic!("no handlers for {id}"),
    }
}

/// The world of one example, frozen.
fn frozen(id: &str) -> World {
    let world = World::with(&[id], &[]);
    wait(world.plugins.freeze(id)).unwrap_or_else(|error| panic!("{id} is not frozen: {error}"));
    world.wait_until(id, "frozen", |status| status.frozen);
    world
}

/// Begins the port; the task is `task` with the id.
fn begin(world: &World, id: &str, task: &str) -> Result<Begun, ApiError> {
    let task = task.to_owned();
    wait(
        world
            .plugins
            .begin_port(id, move |facts: &Facts| format!("{task} {}", facts.id)),
    )
}

/// Every file under `dir`, relative, with `/`.
fn files_under(dir: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(next) = dirs.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let relative = path.strip_prefix(dir).unwrap();
                found.insert(relative.display().to_string());
            }
        }
    }
    found
}

/// AG-12: the port of each example begins from its snapshot: `rust/` has `src/lib.rs` and `TASK.md` and nothing
/// else; the start has a function for each handler its contributions reach — and only for them —, with the place of
/// the method in its TypeScript; the task is the text the caller made of the facts, which name the modules of the
/// snapshot in their order, the entry last; the host reads the folder again, and the port of the plugin is `project`.
#[test]
fn ag12_the_project_of_a_port_is_begun_from_each_example() {
    for id in EXAMPLES {
        let world = frozen(id);
        let folder = world.folder(id);
        assert!(!folder.join("rust").exists(), "{id}");
        let begun =
            begin(&world, id, "the task of").unwrap_or_else(|error| panic!("{id}: {error}"));
        assert_eq!(begun.written, [LIB_RS], "{id}");
        assert_eq!(begun.task, folder.join(TASK), "{id}");
        assert_eq!(
            files_under(&folder.join("rust")),
            BTreeSet::from(["TASK.md".to_owned(), "src/lib.rs".to_owned()]),
            "{id}: only the sources and the task"
        );
        assert!(
            !fs::symlink_metadata(folder.join("rust"))
                .unwrap()
                .file_type()
                .is_symlink(),
            "{id}"
        );
        assert_eq!(
            fs::read_to_string(folder.join(TASK)).unwrap(),
            format!("the task of {id}"),
            "{id}: the text of the caller"
        );
        let facts = &begun.facts;
        assert_eq!(facts.folder, folder, "{id}");
        assert_eq!(
            facts.modules.last().map(String::as_str),
            Some("frozen/src/main.ts"),
            "{id}"
        );
        for module in &facts.modules {
            assert!(folder.join(module).is_file(), "{id}: {module}");
        }
        let names: Vec<&str> = facts
            .handlers
            .iter()
            .map(|reached| reached.handler.name)
            .collect();
        assert_eq!(names, handlers_of(id), "{id}");
        assert!(
            facts.recordings.is_empty(),
            "{id}: the examples have no recordings"
        );
        assert_eq!(
            facts.uncovered(),
            handlers_of(id),
            "{id}: no recording calls any"
        );
        let start = fs::read_to_string(folder.join(SOURCES).join(LIB_RS)).unwrap();
        let main = fs::read_to_string(folder.join("frozen/src/main.ts")).unwrap();
        for reached in &facts.handlers {
            let handler = reached.handler;
            assert!(
                start.contains(&format!(".{0}({0})", handler.builder)),
                "{id}: {} is not given in activate:\n{start}",
                handler.name
            );
            assert!(
                start.contains(&format!("async fn {}(", handler.builder)),
                "{id}: {}",
                handler.name
            );
            assert!(
                start.contains(&format!("Err(not_ported(\"{}\"))", handler.name)),
                "{id}: {}",
                handler.name
            );
            // Where its method is in the TypeScript, when the default export has it.
            let (object, function) = handler.method.split_once('.').unwrap();
            let has =
                main.contains(&format!("{object}: {{")) && main.contains(&format!("{function}("));
            if has {
                assert!(
                    start.contains(&format!(
                        "`{}` of the default export of `frozen/src/main.ts`, at line",
                        handler.method
                    )),
                    "{id}: no place of {}:\n{start}",
                    handler.method
                );
            }
        }
        for handler in SDK_HANDLERS {
            if !handlers_of(id).contains(&handler.name) {
                assert!(
                    !start.contains(&format!("async fn {}(", handler.builder)),
                    "{id}: {} is not reached",
                    handler.name
                );
            }
        }
        world.wait_until(id, "a project of a port", |status| {
            status.port == PortState::Project
        });
        println!("{id}:\n{start}");
    }
}

/// AG-12: a port again writes over nothing of the sources — what an agent wrote is the start of the next port —, and
/// writes the task anew; `rust/src/lib.rs` is written again only when it is gone.
#[test]
fn ag12_a_port_again_keeps_the_sources_and_writes_the_task_anew() {
    let id = "acme.hello";
    let world = frozen(id);
    let folder = world.folder(id);
    begin(&world, id, "first").unwrap();
    let lib = folder.join(SOURCES).join(LIB_RS);
    let ported = "// ported by an agent\n";
    fs::write(&lib, ported).unwrap();
    fs::write(folder.join(SOURCES).join("greeting.rs"), "// a module\n").unwrap();
    let again = begin(&world, id, "second").unwrap();
    assert!(again.written.is_empty(), "{:?}", again.written);
    assert_eq!(fs::read_to_string(&lib).unwrap(), ported);
    assert_eq!(
        fs::read_to_string(folder.join(SOURCES).join("greeting.rs")).unwrap(),
        "// a module\n"
    );
    assert_eq!(
        fs::read_to_string(folder.join(TASK)).unwrap(),
        format!("second {id}")
    );
    // No hidden file of a write is left.
    assert_eq!(
        files_under(&folder.join("rust")),
        BTreeSet::from([
            "TASK.md".to_owned(),
            "src/greeting.rs".to_owned(),
            "src/lib.rs".to_owned()
        ])
    );
    fs::remove_file(&lib).unwrap();
    let third = begin(&world, id, "third").unwrap();
    assert_eq!(third.written, [LIB_RS]);
    assert!(
        fs::read_to_string(&lib)
            .unwrap()
            .contains("Err(not_ported(")
    );
}

/// AG-12: the port is of a frozen plugin — the control API and the command of the person freeze a draft first —, and
/// `rust/` or `rust/src/` that is a link or a file is refused before anything is written, as nothing of a plugin is
/// read through a link.
#[test]
fn ag12_a_draft_and_a_rust_that_is_no_folder_of_its_own_are_refused() {
    let id = "acme.hello";
    let world = World::with(&[id], &[]);
    let folder = world.folder(id);
    let refused = begin(&world, id, "task").unwrap_err();
    assert_eq!(refused.code, "plugin.not-frozen", "{refused}");
    assert!(!folder.join("rust").exists());
    wait(world.plugins.freeze(id)).unwrap();
    world.wait_until(id, "frozen", |status| status.frozen);
    let elsewhere = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), folder.join("rust")).unwrap();
    let refused = begin(&world, id, "task").unwrap_err();
    assert_eq!(refused.code, "port.unwritable", "{refused}");
    assert!(refused.message.contains("is a link"), "{refused}");
    assert!(
        files_under(elsewhere.path()).is_empty(),
        "nothing written through the link"
    );
    fs::remove_file(folder.join("rust")).unwrap();
    fs::create_dir(folder.join("rust")).unwrap();
    fs::write(folder.join("rust/src"), "a file").unwrap();
    let refused = begin(&world, id, "task").unwrap_err();
    assert_eq!(refused.code, "port.unwritable", "{refused}");
    assert!(refused.message.contains("is not a folder"), "{refused}");
    assert!(!folder.join(TASK).exists(), "nothing is written");
}

/// AG-12: the facts of the task name each recording of the plugin with its calls and the handlers it calls, and the
/// handlers of the start that none calls.
#[test]
fn ag12_the_task_names_the_recordings_and_the_handlers_none_calls() {
    let id = "acme.hello";
    let world = frozen(id);
    let name = wait(world.plugins.start_recording(id, Some("greet".into()))).unwrap();
    assert_eq!(name, "greet");
    world.run("acme.hello.greet").unwrap();
    world.run("acme.hello.greet").unwrap();
    wait(world.plugins.stop_recording(id)).unwrap();
    let begun = begin(&world, id, "task").unwrap();
    let recordings = &begun.facts.recordings;
    assert_eq!(recordings.len(), 1, "{recordings:?}");
    let recording = &recordings[0];
    assert_eq!(recording.name, "greet");
    assert_eq!(
        recording.file,
        world.folder(id).join("recordings/greet.json")
    );
    assert_eq!(recording.calls, 3, "activate and two commands");
    assert_eq!(recording.handlers, BTreeSet::from(["command-handler.run"]));
    assert!(recording.unreadable.is_none());
    assert_eq!(begun.facts.uncovered(), ["settings-handler.changed"]);
    // A recording a replay cannot read is named with why, and calls nothing.
    fs::write(
        world.folder(id).join("recordings/broken.json"),
        "{\"format\":\"webcyclone-recording/1\"}",
    )
    .unwrap();
    let begun = begin(&world, id, "task").unwrap();
    let broken = begun
        .facts
        .recordings
        .iter()
        .find(|recording| recording.name == "broken");
    let broken = broken.expect("the broken recording is named");
    assert!(broken.unreadable.is_some(), "{broken:?}");
    assert!(broken.handlers.is_empty());
    assert_eq!(begun.facts.uncovered(), ["settings-handler.changed"]);
}

/// The variable that names the root of a toolchain of Rust for the tests (docs/decisions/0127).
const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";

/// The toolchain of the tests, or `None` with a line that the test is skipped.
fn toolchain(test: &str) -> Option<PathBuf> {
    match std::env::var_os(TOOLCHAIN).map(PathBuf::from) {
        Some(root) if root.join("bin").join("cargo").is_file() => Some(root),
        Some(root) => panic!("{TOOLCHAIN}={} has no bin/cargo", root.display()),
        None => {
            eprintln!(
                "SKIPPED {test}: {TOOLCHAIN} names no toolchain of Rust (docs/decisions/0127)"
            );
            None
        }
    }
}

/// Builds `rust/src/` of the folder of the plugin `id` as the application builds its version in Rust: the set laid
/// out in a data directory under `work`, its copy there, `cargo` of the toolchain under the sandbox of the system.
fn build_port(toolchain: &Path, work: &Path, id: &str, sources: &Path) -> Built {
    let data = work.join("data");
    let set = set::lay_out(&data.join(set::SETS)).expect("the set is laid out");
    let request = BuildRequest::new(
        id,
        sources,
        set.build_set().expect("the set of a build"),
        toolchain,
        &data.join(BUILDS),
        Mode::Build,
    );
    build(&request, &Stop::new()).unwrap_or_else(|error| panic!("{id}: no build: {error}"))
}

/// What the compiler said, a line each.
fn said(built: &Built) -> String {
    built
        .messages
        .iter()
        .map(|message| format!("{message:?}\n"))
        .collect()
}

/// AG-12, AG-13: the builder of the application — the set the host carries, the sandbox of the system — compiles the
/// start of the port of each example as it is, without a warning: the builder methods, the parameters and the answers
/// of the start are the SDK's. The module runs in the host in place of the TypeScript: its handlers answer
/// `port.not-ported`, and the instance lives on after the answer (an error, not a panic).
#[test]
fn ag12_ag13_the_builder_of_the_application_compiles_the_start_of_each_example_and_it_answers_not_ported()
 {
    let Some(toolchain) = toolchain(
        "ag12_ag13_the_builder_of_the_application_compiles_the_start_of_each_example_and_it_answers_not_ported",
    ) else {
        return;
    };
    let work = tempfile::tempdir().unwrap();
    for id in EXAMPLES {
        let world = frozen(id);
        begin(&world, id, "task").unwrap();
        let sources = world.folder(id).join(SOURCES);
        let start = fs::read_to_string(sources.join(LIB_RS)).unwrap();
        let built = build_port(&toolchain, work.path(), id, &sources);
        assert!(
            built.passed,
            "{id}: the start does not compile:\n{}\n{start}",
            said(&built)
        );
        assert!(
            built.messages.is_empty(),
            "{id}: not a warning:\n{}",
            said(&built)
        );
        let module = built.module.expect("the module");
        let module = fs::read(&module.path).unwrap();
        println!(
            "{id}: the start compiles in {:?}, {} bytes",
            built.took,
            module.len()
        );
        if id == "acme.hello" {
            // The host runs it in place of the TypeScript — by a record of the gate the test writes, as the gate of
            // step 6 writes it (docs/decisions/0131) —: every call answers that it is not ported, the instance stays
            // the same.
            let folder = world.folder(id);
            fs::write(
                folder.join(webcyclone_plugin_host::lifecycle::port::MODULE),
                &module,
            )
            .unwrap();
            let checked = webcyclone_plugin_host::lifecycle::port::Checked {
                snapshot: world.plugins.snapshot_fingerprint(id).unwrap(),
                sources: webcyclone_plugin_host::lifecycle::port::sources_fingerprint(&folder)
                    .unwrap(),
                module: Module::of(module.clone()).sha256().to_owned(),
                contract: webcyclone_core::api::VERSION.to_owned(),
                compiler: "1.100.0".to_owned(),
                set: webcyclone_plugin_host::set::sha256().to_owned(),
                recordings: Vec::new(),
            };
            let data = world.config.path().join("data");
            checked.write(&data, id).unwrap();
            wait(world.plugins.reload(id)).unwrap();
            for _ in 0..2 {
                let answered = world.run("acme.hello.greet").unwrap_err();
                assert_eq!(answered.code, "port.not-ported", "{answered}");
                assert!(
                    answered.message.contains("command-handler.run"),
                    "{answered}"
                );
            }
            let status = world.status(id).unwrap();
            assert_eq!(status.account.errors, 2, "{status:#?}");
        }
    }
}

/// AG-12, AG-13: a start with every handler of the SDK compiles: the parameters and the answers of the table the start
/// is written from are the ones of the builder methods of the SDK, for the handlers no example reaches too.
#[test]
fn ag12_ag13_a_start_with_every_handler_of_the_sdk_compiles() {
    let Some(toolchain) = toolchain("ag12_ag13_a_start_with_every_handler_of_the_sdk_compiles")
    else {
        return;
    };
    let text = "id = \"acme.every\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
                implementation = \"ts\"\nmain = \"src/main.ts\"\n";
    let (manifest, _) = manifest::parse(text, "acme.every").unwrap();
    let every: Vec<Reached> = SDK_HANDLERS
        .iter()
        .map(|handler| Reached {
            handler,
            by: vec!["the test".to_owned()],
        })
        .collect();
    let modules = std::collections::BTreeMap::new();
    let start = stub::lib_rs_with(
        Of {
            manifest: &manifest,
            modules: &modules,
            order: &[],
            main: None,
        },
        &every,
    );
    let work = tempfile::tempdir().unwrap();
    let sources = work.path().join("acme.every/rust/src");
    fs::create_dir_all(&sources).unwrap();
    fs::write(sources.join(LIB_RS), &start).unwrap();
    let built = build_port(&toolchain, work.path(), "acme.every", &sources);
    assert!(
        built.passed,
        "a start with every handler does not compile:\n{}\n{start}",
        said(&built)
    );
    assert!(
        built.messages.is_empty(),
        "not a warning:\n{}",
        said(&built)
    );
    for handler in SDK_HANDLERS {
        assert!(
            start.contains(&format!(".{0}({0})", handler.builder)),
            "{}",
            handler.name
        );
    }
}

/// AG-7, AG-12 (review B of stage 6, finding 7): the recipe of a port shows the start that `plugins.port` writes for its
/// plugin, `rust/src/lib.rs`, as the port writes it — the block ```` ```rust ```` without a path in section 3 of
/// `docs/agent/recipes/port-to-rust.md`.
#[test]
fn ag7_ag12_the_recipe_shows_the_start_as_the_port_writes_it() {
    const ID: &str = "acme.letters";
    let recipe = repository().join("docs/agent/recipes/port-to-rust");
    let world = World::with(&[], &[]);
    let folder = world.config.path().join("plugins").join(ID);
    for file in ["plugin.toml", "strings/en.toml", "src/main.ts"] {
        let to = folder.join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(recipe.join(file), &to).unwrap();
    }
    // Registered, not only found: a plugin whose manifest is still being read is not frozen (`plugin.freeze-failed`,
    // "it is being read"), which this wait let through under load.
    world.wait_until(ID, "registered", |status| {
        matches!(status.state, PluginState::Registered | PluginState::Running)
    });
    wait(world.plugins.freeze(ID)).unwrap_or_else(|error| panic!("{error}"));
    world.wait_until(ID, "frozen", |status| status.frozen);
    begin(&world, ID, "the task").unwrap_or_else(|error| panic!("{error}"));
    let start = fs::read_to_string(folder.join(SOURCES).join(LIB_RS)).unwrap();
    let page = fs::read_to_string(repository().join("docs/agent/recipes/port-to-rust.md")).unwrap();
    let shown = page
        .split("\n```rust\n")
        .nth(1)
        .and_then(|rest| rest.split("\n```\n").next())
        .map(|block| format!("{block}\n"));
    assert_eq!(
        shown.as_deref(),
        Some(start.as_str()),
        "the start the port writes:\n{start}"
    );
}
