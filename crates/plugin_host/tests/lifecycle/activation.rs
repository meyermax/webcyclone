//! PL-3: a plugin is registered from its manifest and none of its code runs until something needs it.

use webcyclone_core::api::{project::ProjectEvent, values::Value};

use super::*;

/// PL-3: registered, the plugin is seen — its command in the catalog, its window in the list, its setting, the
/// initial text of its status item — and the top level of its module has not run: not after the first frame,
/// not for a change of its setting or of the files of the project. Its command wakes it: the trace and the
/// command, in this order.
#[test]
fn pl3_a_registered_plugin_runs_no_line_until_its_command() {
    let manifest = format!(
        "{}[[tool-window]]\nid = \"acme.lazy.list\"\ntitle-key = \"list\"\nlocation = \"bottom\"\n\
         toggle-command = \"acme.lazy.go\"\ncontent = \"list\"\n\
         [[setting]]\nkey = \"acme.lazy.words\"\nkind = \"text\"\ndefault = \"TODO\"\ndescription-key = \"name\"\n\
         [[project-listener]]\nfile-changes = true\n\
         [permissions]\nfiles = {{ read = [\"project\"] }}\n\
         [[status-item]]\nid = \"acme.lazy.state\"\nside = \"right\"\norder = 1\n\
         initial = {{ text = {{ key = \"idle\" }}, level = \"normal\", command = \"acme.lazy.go\" }}\n",
        command("acme.lazy")
    );
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.lazy", &manifest, &tracing("acme.lazy", "1"));
        }),
        ..Options::default()
    });
    world.wait_for("acme.lazy", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    let registry = &world.test.registry;
    assert!(
        registry
            .find::<webcyclone_core::api::commands::Command>("acme.lazy.go")
            .is_some()
    );
    assert!(
        registry
            .find::<webcyclone_core::api::tool_windows::ToolWindow>("acme.lazy.list")
            .is_some()
    );
    assert!(
        registry
            .find::<webcyclone_core::api::settings::Setting>("acme.lazy.words")
            .is_some()
    );
    assert_eq!(status_items(&world), ["Idle"]);

    world.plugins.first_frame();
    let changed = world
        .test
        .calls
        .setting_changed("acme.lazy.words", Value::Text("FIXME".into()));
    wait(changed.unwrap()).expect("a sleeping plugin is not told");
    world
        .test
        .calls
        .project_event(ProjectEvent::Rescan(Vec::new()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(world.log(), [""; 0], "no line of the plugin ran");
    assert_eq!(
        world.status("acme.lazy", Origin::Global).unwrap().state,
        PluginState::Registered
    );

    world.run("acme.lazy.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.lazy", "refresh ran acme.lazy.go 1"]
    );
    let status = world.wait_for("acme.lazy", Origin::Global, |state| {
        *state == PluginState::Running
    });
    assert!(
        status.account.memory_bytes.is_some_and(|bytes| bytes > 0),
        "{status:?}"
    );
    assert_eq!(world.told(), [], "nothing is wrong");
}

/// PL-3: a document of the language of a listener that is open before the first frame wakes the plugin after
/// it, not before, and the plugin hears that the event of the document was lost (docs/decisions/0090); a document
/// of a language of `activation` wakes its plugin when it opens, without telling it about the document; a file of
/// `activation` that appears in the project wakes its plugin.
#[test]
fn pl3_documents_and_files_wake_plugins_after_the_first_frame() {
    let listener = "[[document-listener]]\nlanguages = [\"typescript\"]\n";
    let listening = "import { toolWindows, type DocumentEvent, type Plugin } from \"webcyclone:plugin\";\n\
         toolWindows.refresh(\"top acme.listener\", undefined);\n\
         export default { documentHandler: { event(event: DocumentEvent): void {\n  \
         toolWindows.refresh(`event ${event.tag}`, undefined);\n} } } satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, "acme.listener", listener, listening);
            let on_json = "activation = [{ language = \"json\" }]\n";
            write_plugin(global, "acme.json", on_json, &tracing("acme.json", "1"));
            let on_file = "activation = [{ project-file = \"package.json\" }]\n";
            write_plugin(global, "acme.npm", on_file, &tracing("acme.npm", "1"));
        }),
        ..Options::default()
    });
    for id in ["acme.listener", "acme.json", "acme.npm"] {
        world.wait_for(id, Origin::Global, |state| {
            *state == PluginState::Registered
        });
    }
    let documents = &world.test.documents;
    documents.add_file("a.ts", "let a = 1;\n");
    documents.add_file("b.json", "{}\n");
    documents.open("a.ts");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(world.log(), [""; 0], "before the first frame");

    world.plugins.first_frame();
    world.wait_for("acme.listener", Origin::Global, |state| {
        *state == PluginState::Running
    });
    // The event of the document waited for the plugin no longer than 40 ms, before the first frame: the plugin
    // hears that it lost it once it answers (docs/decisions/0090).
    eventually(|| {
        let log = world.test.log.lock().unwrap();
        log.iter().any(|line| line == "refresh event lost")
    });
    assert_eq!(
        world.status("acme.json", Origin::Global).unwrap().state,
        PluginState::Registered,
        "no document of its language is open"
    );
    assert_eq!(
        world.log(),
        ["refresh top acme.listener", "refresh event lost"]
    );

    documents.open("b.json");
    world.wait_for("acme.json", Origin::Global, |state| {
        *state == PluginState::Running
    });
    eventually(|| {
        world
            .test
            .log
            .lock()
            .unwrap()
            .contains(&"refresh top acme.json".to_owned())
    });
    assert_eq!(
        world.log(),
        ["refresh top acme.json"],
        "not told about the document"
    );

    assert_eq!(
        world.status("acme.npm", Origin::Global).unwrap().state,
        PluginState::Registered
    );
    write(&world.project.path().join("package.json"), "{}\n");
    world.wait_for("acme.npm", Origin::Global, |state| {
        *state == PluginState::Running
    });
    eventually(|| {
        world
            .test
            .log
            .lock()
            .unwrap()
            .contains(&"refresh top acme.npm".to_owned())
    });
}

/// PL-3, AG-6: a handler that a contribution needs and the code does not have is told after the plugin loads,
/// at the line of the contribution; the plugin works on with what it has.
#[test]
fn pl3_ag6_a_missing_handler_is_told_at_the_line_of_its_contribution() {
    let manifest = format!(
        "{}\n[[tool-window]]\nid = \"acme.half.list\"\ntitle-key = \"list\"\nlocation = \"bottom\"\n\
         toggle-command = \"acme.half.go\"\ncontent = \"list\"\n",
        command("acme.half")
    );
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            let half = "export default { commandHandler: { run(): void {} } };\n";
            write_plugin(global, "acme.half", &manifest, half);
        }),
        ..Options::default()
    });
    world.wait_for("acme.half", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    world.run("acme.half.go").unwrap();
    let status = world.wait_for("acme.half", Origin::Global, |state| {
        *state == PluginState::Running
    });
    let told = world.hears(1);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].code, "plugin.missing-handler");
    assert!(
        told[0].message.contains("toolWindowHandler.listItems"),
        "{}",
        told[0]
    );
    assert_eq!(
        told[0].place,
        "plugin acme.half, tool window acme.half.list"
    );
    let source = told[0]
        .source
        .clone()
        .expect("the line of the contribution");
    assert_eq!(source.to_string(), "plugin.toml:10:1");
    assert_eq!(status.problems, told);
}

/// AG-6, PL-14 (review B, finding 11): a listener of documents, of the files of the project, or a language provider
/// of a plugin that asks to read no file would hear nothing: the core tells a plugin only about the files it may
/// read. The author is told once, at the line of the contribution, and the window Plugins shows it as a problem;
/// with `files.read` nothing is said.
#[test]
fn ag6_pl14_a_listener_of_a_plugin_that_reads_no_file_is_told() {
    let listeners = |id: &str| {
        format!(
            "{}\n[[document-listener]]\nlanguages = []\n\n[[project-listener]]\nfile-changes = true\n",
            command(id)
        )
    };
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(
                global,
                "acme.deaf",
                &listeners("acme.deaf"),
                &tracing("acme.deaf", "1"),
            );
            let reading = format!(
                "[permissions]\nfiles = {{ read = [\"project\"] }}\n\n{}",
                listeners("acme.ears")
            );
            write_plugin(global, "acme.ears", &reading, &tracing("acme.ears", "1"));
        }),
        ..Options::default()
    });
    world.wait_for("acme.deaf", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.wait_for("acme.ears", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    let deaf = world.status("acme.deaf", Origin::Global).unwrap();
    let problems: Vec<(String, Option<String>)> = deaf
        .problems
        .iter()
        .map(|problem| {
            (
                problem.code.clone(),
                problem.source.as_ref().map(ToString::to_string),
            )
        })
        .collect();
    assert_eq!(
        problems,
        [
            (
                "plugin.reads-no-files".to_owned(),
                Some("plugin.toml:10:1".to_owned())
            ),
            (
                "plugin.reads-no-files".to_owned(),
                Some("plugin.toml:13:1".to_owned())
            ),
        ],
        "a problem at the line of each contribution that would hear nothing: {:#?}",
        deaf.problems
    );
    assert!(
        deaf.problems[0].fix.contains("[permissions]"),
        "{}",
        deaf.problems[0].fix
    );
    let ears = world.status("acme.ears", Origin::Global).unwrap();
    assert_eq!(ears.problems, [], "it may read the files of the project");
    assert_eq!(
        world.hears_codes(2),
        ["plugin.reads-no-files", "plugin.reads-no-files"],
        "told once"
    );
    // Woken, its version keeps saying so.
    world.plugins.first_frame();
    world.run("acme.deaf.go").unwrap();
    let deaf = world.status("acme.deaf", Origin::Global).unwrap();
    let unheard = deaf
        .problems
        .iter()
        .filter(|problem| problem.code == "plugin.reads-no-files");
    assert_eq!(unheard.count(), 2, "{:#?}", deaf.problems);
}

/// PL-3, AR-4 (review B, finding 4): plugins with code that sleep cost no engine and no converter, also after the
/// first frame; the first call makes both; the converter, needed only to load a draft, is let go when no draft was
/// converted for a while, and made again by the next edit.
#[test]
fn pl3_ar4_a_plugin_that_sleeps_makes_no_engine_and_no_converter() {
    let id = "acme.sleepy";
    // The engine and the converter in the cache of wasmtime of the tests, put there by a process of their own: this
    // one makes neither before its first call, which then loads them from the cache instead of compiling them —
    // minutes when the cache is empty and every test compiles at once, past the 5 s of `waking` and the 20 s a call of
    // the test waits (step 10 of stage 5: `plugin.loading` in 7 runs of 7, then "neither a result nor an error").
    drop(World::with(Options::default()));
    let world = World::with(Options {
        prepare: false,
        converter_idle: Some(Duration::from_millis(400)),
        // The limit of the loading is the subject of `limits::ag6_rel1_a_loading_past_its_limit_says_so_and_goes_on`.
        limits: Limits {
            waking: Duration::from_secs(300),
            ..Limits::default()
        },
        before: Box::new(move |global, _| {
            write_plugin(global, id, &command(id), &tracing(id, "1"));
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        world.process.made(),
        (false, false),
        "(engine, converter) made for a plugin that sleeps"
    );
    world.run("acme.sleepy.go").unwrap();
    assert_eq!(
        world.process.made(),
        (true, true),
        "the first call makes both"
    );
    eventually(|| world.process.made() == (true, false));
    assert_eq!(
        world.log(),
        ["refresh top acme.sleepy", "refresh ran acme.sleepy.go 1"]
    );
    // An edit: the converter comes back for the new version, and goes again.
    write(
        &world.global().join("acme.sleepy/src/main.ts"),
        &tracing(id, "2"),
    );
    eventually(|| world.status(id, Origin::Global).unwrap().account.reloads == 1);
    world.log();
    world.run("acme.sleepy.go").unwrap();
    assert_eq!(world.log(), ["refresh ran acme.sleepy.go 2"]);
    eventually(|| world.process.made() == (true, false));
}

/// PL-3, docs/decisions/0083: a process makes no module of WASM before a plugin needs one — the report of the startup
/// says what it made, and the benchmark checks that a run without third-party plugins made nothing. Preparing makes
/// the engine and the converter; the grammars wait for a document of their language.
#[test]
fn pl3_a_process_makes_no_module_of_wasm_until_a_plugin_needs_one() {
    let config = tempfile::tempdir().unwrap();
    let process = ProcessPlugins::new(ProcessSettings {
        global: Some(config.path().join("plugins")),
        cache: Some(cache()),
        safe_mode: false,
        watch_the_disk: false,
        host: Settings {
            cache: None,
            threads: 1,
            limits: Limits::default(),
        },
        data: None,
    });
    assert_eq!(process.wasm_started(), [""; 0], "nothing yet");
    futures_lite::future::block_on(process.prepare()).expect("the engine and the converter start");
    assert_eq!(process.wasm_started(), ["engine", "converter"]);
}

/// A listener of every document that tells what it hears — `opened <path>`, `lost` — and reads nothing at its top
/// level, which takes `top_ms` first.
fn hearing(top_ms: u32) -> String {
    format!(
        "import {{ toolWindows, type DocumentEvent, type Plugin }} from \"webcyclone:plugin\";\n\
         const until = Date.now() + {top_ms}; while (Date.now() < until) {{}}\n\
         export default {{ documentHandler: {{ event(event: DocumentEvent): void {{\n  \
         const path = event.tag === \"opened\" ? ` ${{event.val.path}}` : \"\";\n  \
         toolWindows.refresh(`heard ${{event.tag}}${{path}}`, undefined);\n}} }} }} satisfies Plugin;\n"
    )
}

/// Waits until the plugin heard the document `path` open or that events were lost, at most `limit`.
fn heard_open_or_lost(world: &World, path: &str, limit: Duration) -> Option<String> {
    let opened = format!("refresh heard opened {path}");
    let deadline = std::time::Instant::now() + limit;
    while std::time::Instant::now() < deadline {
        let log = world.test.log.lock().unwrap().clone();
        let heard = log
            .into_iter()
            .find(|line| *line == opened || line == "refresh heard lost");
        if heard.is_some() {
            return heard;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

/// PL-3, REL-1 (docs/decisions/0090, review B, finding B-2): an event of a document that wakes a plugin, or that comes
/// while a version of it is made, reaches the plugin, or the plugin hears `lost` once a version answers — never
/// neither, though an event waits for the plugin no longer than 40 ms. A hundred rounds: the first one wakes the plugin
/// with the engine not made yet in the process, the others make a version anew (Reload) whose top level takes 0 to
/// 72 ms, around the time an event waits. The plugin reads nothing at its top level: what it knows comes from events.
/// A round whose handler began and was ended by the limit of an event — under the load of a full run of the tests —
/// is not silent: the core counts it as an error of the plugin.
#[test]
fn pl3_rel1_an_event_that_wakes_a_plugin_reaches_it_or_is_told_lost() {
    let id = "acme.woken";
    let manifest = "[permissions]\nfiles = { read = [\"project\"] }\n\n[[document-listener]]\nlanguages = []\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, manifest, &hearing(60));
        }),
        prepare: false,
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let documents = &world.test.documents;
    let main = world.global().join(id).join("src/main.ts");
    let errors = || {
        let account = world
            .status(id, Origin::Global)
            .map(|status| status.account);
        let account = account.unwrap_or_default();
        (account.errors, account.last_error.map(|error| error.code))
    };
    // A version of the plugin answers: its instance has memory.
    let answers = || {
        let status = world.status(id, Origin::Global);
        status.is_some_and(|status| status.account.memory_bytes.is_some())
    };
    let (mut delivered, mut lost, mut cut, mut silent) = (0, 0, 0, Vec::new());
    for round in 0..100u32 {
        if round > 0 {
            write(&main, &hearing((round % 10) * 8));
            wait(world.plugins.reload(id)).unwrap();
        }
        world.log();
        let (errors_before, _) = errors();
        let path = format!("f{round}.ts");
        documents.add_file(&path, "let a = 1;\n");
        documents.open(&path);
        // A version answers — the first one makes the engine of the process, minutes when every test compiles
        // at once —, then the plugin hears the event or its loss in its turn, at once.
        let deadline = std::time::Instant::now() + Duration::from_secs(300);
        while !answers() {
            assert!(
                std::time::Instant::now() < deadline,
                "round {round}: no version answers"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        match heard_open_or_lost(&world, &path, Duration::from_secs(10)).as_deref() {
            Some("refresh heard lost") => lost += 1,
            Some(_) => delivered += 1,
            None => match errors() {
                (count, Some(code)) if count > errors_before && code == "call.timeout" => cut += 1,
                (count, code) => silent.push(format!(
                    "{round} (errors {errors_before} → {count}, last {code:?})"
                )),
            },
        }
        if silent.len() == 3 {
            break;
        }
    }
    eprintln!(
        "delivered {delivered}, told lost {lost}, ended by the limit {cut}, silent {silent:?}"
    );
    assert!(
        silent.is_empty(),
        "the plugin heard neither the event that woke it nor that it was lost in the rounds {silent:?} \
         (delivered {delivered}, told lost {lost}, ended by the limit {cut})"
    );
}

/// PL-3, REL-1 (docs/decisions/0090, review B, finding B-2): what changes while a woken plugin is loaded — the files of
/// the project, its setting — reaches it once it answers: the project as `rescan` of the whole project, the setting
/// with its last value. A plugin that sleeps is told nothing: it reads the state when it wakes.
#[test]
fn pl3_rel1_what_changes_while_a_plugin_is_loaded_reaches_it_once_it_answers() {
    use webcyclone_core::api::project::{ChangeKind, FileChange};

    let id = "acme.slow";
    let manifest = format!(
        "{}[[setting]]\nkey = \"acme.slow.words\"\nkind = \"text\"\ndefault = \"TODO\"\ndescription-key = \"name\"\n\
         [[setting]]\nkey = \"acme.slow.other\"\nkind = \"text\"\ndefault = \"\"\ndescription-key = \"name\"\n\
         [[project-listener]]\nfile-changes = true\n\
         [permissions]\nfiles = {{ read = [\"project\"] }}\n",
        command(id)
    );
    let main = "import { toolWindows, type Plugin, type ProjectEvent, type Value } from \"webcyclone:plugin\";\n\
        const until = Date.now() + 1000; while (Date.now() < until) {}\n\
        export default {\n  commandHandler: { run(): void { toolWindows.refresh(\"ran\", undefined); } },\n  \
        projectHandler: { event(event: ProjectEvent): void { toolWindows.refresh(`project ${event.tag}`, undefined); } },\n  \
        settingsHandler: { changed(key: string, value: Value): void {\n    \
        toolWindows.refresh(`setting ${key} ${String(value.val)}`, undefined);\n  } },\n} satisfies Plugin;\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, &manifest, main);
        }),
        // The limits by default: what it owes is told as events once it answers, and their limit of 50 ms counts
        // from the start of their code — the instance runs its command meanwhile (docs/decisions/0109; before it the
        // core ended the last value of the setting before its code ran, one run of 20 at a load of 17–19).
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let calls = &world.test.calls;
    // As the store of the settings does: the value is the setting's, then the plugin is told; the event has ended.
    let setting = |key: &str, value: &str| {
        let changed = world
            .test
            .settings
            .set_and_tell(key, Value::Text(value.into()));
        wait(changed).unwrap();
    };
    // Asleep: nothing is owed.
    setting("acme.slow.other", "ASLEEP");
    calls.project_event(ProjectEvent::Rescan(Vec::new()));

    // Its command wakes it; its top level takes a second, and meanwhile the project and its setting change.
    let woken = calls.run_command("acme.slow.go", Vec::new()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        world.status(id, Origin::Global).unwrap().state,
        PluginState::Registered,
        "still loaded"
    );
    setting("acme.slow.words", "FIRST");
    setting("acme.slow.words", "LAST");
    let created = FileChange {
        path: "a.txt".into(),
        kind: ChangeKind::Created,
    };
    calls.project_event(ProjectEvent::FilesChanged(vec![created]));
    // Whether the changes came while it was loaded, as the test means them to: under load its second may be over.
    let loaded = what_it_heard(&world, id);
    wait(woken).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let log = world.test.log.lock().unwrap().clone();
        if log.contains(&"refresh project rescan".to_owned())
            && log.contains(&"refresh setting acme.slow.words LAST".to_owned())
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the rescan and the last value not told in 20 s; right after the changes: {loaded}; now: {}",
            what_it_heard(&world, id)
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    std::thread::sleep(Duration::from_millis(200));
    let mut log = world.log();
    log.sort();
    assert_eq!(
        log,
        [
            "refresh project rescan",
            "refresh ran",
            "refresh setting acme.slow.words LAST"
        ],
        "what changed while it was loaded, once; nothing of the time it slept"
    );
}

/// REL-1 (docs/decisions/0090, 0109): an event of a document that waits for the plugin to be loaded longer than the
/// limit of an event of the core — the host waits 800 ms here, the core's limit is 50 ms — is not ended by the core:
/// its limit counts from the start of its code. The plugin hears the event itself, and no error is counted to it.
/// Before 0109 the core ended it at 50 ms, and the plugin heard `lost`.
#[test]
fn rel1_an_event_that_waits_for_the_load_past_the_limit_of_the_core_reaches_the_plugin() {
    let id = "acme.cut";
    let manifest = "[permissions]\nfiles = { read = [\"project\"] }\n\n[[document-listener]]\nlanguages = []\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, manifest, &hearing(400));
        }),
        // The host waits 800 ms for the plugin; the core's limit of an event is 50 ms.
        limits: Limits {
            event: Duration::from_secs(1),
            ..Limits::default()
        },
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let documents = &world.test.documents;
    documents.add_file("a.ts", "let a = 1;\n");
    documents.open("a.ts");
    let heard = heard_open_or_lost(&world, "a.ts", Duration::from_secs(30));
    assert_eq!(
        heard.as_deref(),
        Some("refresh heard opened a.ts"),
        "{}",
        what_it_heard(&world, id)
    );
    let account = world.status(id, Origin::Global).unwrap().account;
    assert_eq!(
        (account.errors, account.last_error),
        (0, None),
        "the wait for the load is not an error of the plugin"
    );
}

/// REL-1 (docs/decisions/0090, 0109; step 10 of stage 5, the test that failed once in many runs): an event of a
/// document that the plugin did not get while it was loaded — the host waits 40 ms, its top level takes 400 ms — is
/// told `lost` once a version answers, also on a busy machine: the `lost` is not ended before its code starts — the
/// check of the files the plugin may read, the instance that has just loaded —, its limit counts from the start of its
/// code. Before 0109 a `lost` ended so had no `lost` of its own, and the plugin heard nothing.
#[test]
fn rel1_an_event_the_plugin_did_not_get_while_it_was_loaded_is_told_lost() {
    let id = "acme.cut";
    let manifest = "[permissions]\nfiles = { read = [\"project\"] }\n\n[[document-listener]]\nlanguages = []\n";
    let world = World::with(Options {
        before: Box::new(move |global, _| {
            write_plugin(global, id, manifest, &hearing(400));
        }),
        ..Options::default()
    });
    world.wait_for(id, Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    let documents = &world.test.documents;
    documents.add_file("a.ts", "let a = 1;\n");
    documents.open("a.ts");
    let heard = heard_open_or_lost(&world, "a.ts", Duration::from_secs(30));
    assert_eq!(
        heard.as_deref(),
        Some("refresh heard lost"),
        "{}",
        what_it_heard(&world, id)
    );
}

/// What a failed wait says about the plugin: woken or not, whether a version answers, the errors its calls ended
/// with, what it told — so that a run under load says whether an event was lost or came after the wait (step 10 of
/// stage 5, `docs/backlog.md`).
fn what_it_heard(world: &World, id: &str) -> String {
    let log = world.test.log.lock().unwrap().clone();
    match world.status(id, Origin::Global) {
        Some(status) => format!(
            "state {:?}, a version answers: {}, errors {}, the last one {:?}; told {log:?}",
            status.state,
            status.account.memory_bytes.is_some(),
            status.account.errors,
            status
                .account
                .last_error
                .map(|error| (error.code, error.message)),
        ),
        None => format!("no plugin {id}; told {log:?}"),
    }
}
