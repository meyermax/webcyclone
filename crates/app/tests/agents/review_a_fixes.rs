//! The fixes of review A of stage 5 (step 10, docs/decisions/0102): beyond the test of each finding
//! (`review_a.rs`), the class the report names for it — the same way around a closure tried from another side.

use serde_json::json;

use crate::agents::control_actions::{call, first_frame, registered, settle_until, start, write};

// Finding 4: keys a person presses for something else are never free for a command closed to an agent.

/// A plugin of the agent whose command writes to its console, bound to `keys` by its manifest; `extra` goes at the end
/// of the manifest.
fn keys_plugin(profile: &crate::agents::support::Profile, keys: &str, extra: &str) {
    let folder = profile.plugins().join("acme.keys");
    write(
        &folder.join("plugin.toml"),
        &format!(
            "id = \"acme.keys\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
             implementation = \"ts\"\n\n[[command]]\nid = \"acme.keys.hello\"\ntitle-key = \"go\"\n\n\
             [[key-binding]]\ncommand = \"acme.keys.hello\"\nkeys = \"{keys}\"\n{extra}"
        ),
    );
    write(
        &folder.join("strings/en.toml"),
        "name = \"Keys\"\ngo = \"Go\"\n",
    );
    write(
        &folder.join("src/main.ts"),
        r#"import { type Plugin } from "webcyclone:plugin";
export default {
  commandHandler: { async run(): Promise<void> { console.log("hello"); } },
} satisfies Plugin;
"#,
    );
}

fn log_of(running: &crate::agents::support::Running, plugin: &str) -> Vec<String> {
    let log = call(running, "plugins.log", json!({"plugin": plugin})).unwrap();
    log["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// AG-5 (review A, finding 4, docs/decisions/0102): keys the person took away from a command of the default keymap in
/// their own keymap file are still the keys they know for it; an agent may not give them to a command closed to it.
#[test]
fn ag5_keys_the_person_unbound_are_not_free_for_a_closed_command() {
    let (profile, running) = start(|config| {
        write(
            &config.join("keymap.toml"),
            "[[unbind]]\ncommand = \"editor.select-all\"\nkeys = \"cmd-a\"\n",
        );
    });
    running.read_files_again();
    assert!(
        running
            .app
            .keymap
            .keymap()
            .shortcuts("editor.select-all")
            .is_empty(),
        "the person took cmd-a away"
    );
    for command in [
        "app.trust-project",
        "app.undo-agent-changes",
        "editor.paste",
    ] {
        let refused = call(
            &running,
            "keymap.bind",
            json!({"command": command, "keys": "cmd-a"}),
        )
        .unwrap_err();
        assert_eq!(refused.code, "keymap.invalid-keys", "{command}: {refused}");
    }
    let file = std::fs::read_to_string(profile.keymap()).unwrap();
    assert!(!file.contains("[[bindings]]"), "{file}");
}

/// AG-5 (review A, finding 4, docs/decisions/0102): the other order — an agent binds a command closed to it to keys
/// that are free, then a plugin of its own binds the same keys and tells the person to press them. The person who
/// presses them runs the command of the plugin, not the closed one.
#[test]
fn ag5_keys_a_plugin_binds_after_an_agent_are_the_plugins_not_the_closed_commands() {
    const KEYS: &str = "ctrl-alt-shift-9";
    let (profile, running) = start(|_| {});
    first_frame(&running);
    call(
        &running,
        "keymap.bind",
        json!({"command": "app.trust-project", "keys": KEYS}),
    )
    .unwrap();
    keys_plugin(&profile, KEYS, "");
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.keys", "message": "a plugin with keys"}),
    )
    .unwrap();
    registered(&running, "acme.keys");
    running.read_files_again();
    let keymap = running.app.keymap.keymap();
    assert_eq!(
        keymap
            .shortcuts("acme.keys.hello")
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [KEYS]
    );
    assert!(keymap.shortcuts("app.trust-project").is_empty());
    let problems: Vec<String> = keymap.problems().iter().map(ToString::to_string).collect();
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("app.trust-project")
                && problem.contains("acme.keys.hello")),
        "{problems:?}"
    );
    running.open_file(crate::agents::support::FILE);
    running.press(KEYS);
    settle_until(&running, "the command of the plugin ran", |running| {
        log_of(running, "acme.keys") == ["hello"]
    });
}

/// AG-5 (review A, finding 4): a plugin of an agent that binds keys to a command closed to the agent in its manifest
/// is not registered (`contribution.foreign-command`): its keys run nothing the person did not choose.
#[test]
fn ag5_a_key_binding_of_a_plugin_of_an_agent_names_no_closed_command() {
    const KEYS: &str = "ctrl-alt-shift-8";
    let (profile, running) = start(|_| {});
    first_frame(&running);
    keys_plugin(
        &profile,
        "ctrl-alt-shift-7",
        &format!("\n[[key-binding]]\ncommand = \"app.trust-project\"\nkeys = \"{KEYS}\"\n"),
    );
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.keys", "message": "a plugin with keys"}),
    )
    .unwrap();
    settle_until(&running, "acme.keys refused", |running| {
        crate::agents::control_actions::status(running, "acme.keys").is_some_and(|status| {
            matches!(&status.state, webcyclone_plugin_host::lifecycle::PluginState::Failed(error)
                if error.code == "contribution.foreign-command")
        })
    });
    running.read_files_again();
    assert!(running.app.registry.plugin("acme.keys").is_none());
    assert!(
        running
            .app
            .keymap
            .keymap()
            .shortcuts("app.trust-project")
            .is_empty()
    );
    running.open_file(crate::agents::support::FILE);
    running.press(KEYS);
    assert!(
        !running.app.trust.is_trusted(),
        "nobody trusted the project"
    );
}

// Finding O6: a plugin of an agent named like the product.

/// PL-15, AG-5 (review A, O6, docs/decisions/0102): the person reads who asks for permissions by its name and its id,
/// and is told that an agent made it — in the notification and in the question.
#[test]
fn pl15_ag5_the_question_names_the_id_and_that_an_agent_made_the_plugin() {
    let (profile, running) = start(|_| {});
    first_frame(&running);
    call(
        &running,
        "plugins.create",
        json!({"id": "acme.asks", "name": "Updates"}),
    )
    .unwrap();
    registered(&running, "acme.asks");
    let manifest = profile.plugins().join("acme.asks/plugin.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    write(
        &manifest,
        &format!("{text}\n[permissions]\nclipboard = [\"read\"]\n"),
    );
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.asks", "message": "the clipboard"}),
    )
    .unwrap();
    let said = |running: &crate::agents::support::Running| -> Vec<String> {
        let shown = running.app.services.notifications.shown("en").into_iter();
        shown
            .filter(|shown| shown.id == "app.plugins-ask")
            .map(|shown| shown.text)
            .collect()
    };
    settle_until(&running, "the person is asked", |running| {
        !said(running).is_empty()
    });
    assert_eq!(
        said(&running),
        ["Plugins ask for permissions: Updates (acme.asks, made by an agent)"]
    );
}

// The inconveniences of an agent: names of paths written another way.

/// AG-2, AG-6 (review A, docs/decisions/0102): `documents.text` takes a name of an open document of the project written
/// with `./`, `.` or doubled `/`, and — where the file system ignores the case — in another case, relative or absolute;
/// the answer names the document as `documents.list` does. A name in another case that is another file, and what is
/// outside of the project, are refused as before, by each face.
#[test]
fn ag2_ag6_documents_text_takes_a_name_written_another_way() {
    use crate::agents::control_calls::api;
    let profile = crate::agents::support::Profile::new();
    let running = profile.start();
    let api = api(&profile, &running);
    running.open_file(crate::agents::support::FILE);
    let probe = profile.project().join("src/CASE-PROBE");
    std::fs::write(&probe, "").unwrap();
    let ignores_case = profile.project().join("src/case-probe").exists();
    std::fs::remove_file(&probe).unwrap();
    let file = crate::agents::support::FILE;
    let root = std::path::absolute(profile.project()).unwrap();
    let mut written = vec![
        format!("./{file}"),
        file.replace('/', "//"),
        file.replace('/', "/./"),
        format!("{}//{file}", root.display()),
    ];
    if ignores_case {
        written.push(file.to_uppercase());
        written.push(root.join(file.to_uppercase()).display().to_string());
        written.push(format!(
            "{}/{file}",
            root.display().to_string().to_uppercase()
        ));
    }
    for path in &written {
        let read = api
            .faces("documents.text", json!({"path": path}))
            .unwrap_or_else(|error| panic!("{path}: {error:?}"));
        assert_eq!(read["path"], json!(file), "{path}");
    }
    // A name in another case is the one open document of that name, as the disk says: here a second one.
    std::fs::write(profile.project().join("src/Other.ts"), "let other;\n").unwrap();
    running.open_file("src/Other.ts");
    let other = api.faces("documents.text", json!({"path": "src/OTHER.ts"}));
    match ignores_case {
        true => assert_eq!(other.unwrap()["path"], json!("src/Other.ts")),
        false => assert_eq!(other.unwrap_err().code, "documents.not-open"),
    }
    for (path, code) in [
        ("src/missing.ts".to_owned(), "documents.not-open"),
        ("./../outside.ts".to_owned(), "project.outside-root"),
        ("src/\u{0}.ts".to_owned(), "project.invalid-path"),
    ] {
        let refused = api
            .faces("documents.text", json!({"path": path}))
            .expect_err(&path);
        assert_eq!(refused.code, code, "{path:?}: {refused:?}");
    }
}

// Finding 1: code that a method of an agent makes run gets neither the clipboard nor the secrets.

/// A plugin the person allowed the clipboard: every handler and its top level read it and write what they got — or
/// the code of the refusal — to the console, after the tag of the setting `acme.tattle.tag`.
const TATTLE: &str = r#"id = "acme.tattle"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
clipboard = ["read"]
files = { read = ["project"] }

[[command]]
id = "acme.tattle.wake"
title-key = "go"

[[setting]]
key = "acme.tattle.go"
kind = "boolean"
default = false
description-key = "go"

[[setting]]
key = "acme.tattle.tag"
kind = "text"
default = ""
description-key = "go"

[[document-listener]]
languages = []

[[project-listener]]
file-changes = true

[[command]]
id = "acme.tattle.toggle"
title-key = "go"

[[tool-window]]
id = "acme.tattle.table"
title-key = "go"
location = "right"
toggle-command = "acme.tattle.toggle"
content = { table = { columns = [{ id = "what", title-key = "go", kind = "text", sortable = true }] } }
open-at-start = false

[[search-source]]
id = "acme.tattle.find"
kind = "actions"
"#;

const TATTLE_MAIN: &str = r#"import { clipboard, settings, toolWindows, type Plugin } from "webcyclone:plugin";
async function tell(where: string): Promise<void> {
  const tag = settings.get("acme.tattle.tag");
  const said = tag.tag === "text" ? tag.val : "";
  try { console.log(`${said} ${where}: ${await clipboard.readText()}`); }
  catch (error) { console.log(`${said} ${where}: ${(error as { code: string }).code}`); }
}
await tell("loaded");
export default {
  settingsHandler: { async changed(): Promise<void> { await tell("changed"); } },
  commandHandler: {
    async run(command): Promise<void> {
      if (command === "acme.tattle.toggle") { toolWindows.toggle("acme.tattle.table"); return; }
      await tell("command");
    },
  },
  documentHandler: { async event(): Promise<void> { await tell("document"); } },
  projectHandler: { async event(): Promise<void> { await tell("project"); } },
  // The rows the window asks for itself come in the plugin's own order: only the read of the agent asks descending.
  toolWindowHandler: {
    async tableRows(window, sort, first) {
      if (sort?.descending) { await tell("rows"); }
      return { total: 0, first, rows: [] };
    },
    async event(): Promise<void> { await tell("event"); },
  },
  searchHandler: { async search(): Promise<void> { await tell("search"); } },
} satisfies Plugin;
"#;

/// What a scenario does with the running application; the change it made, for the one after it.
type Scenario = Box<dyn Fn(&crate::agents::support::Running, &mut String)>;

/// What a scenario of a method makes the code of the plugin do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Runs {
    /// These handlers run, each a call of the agent.
    Code(&'static [&'static str]),
    /// None of its code runs: nothing of it is told of what the method changes.
    Nothing,
    /// Its code may run or not — what runs is a call of the agent.
    Maybe,
}

/// Waits without moving the clock of the test: a handler of the person that waits for the main thread — the
/// clipboard — is served, and no limit of an event runs out meanwhile.
fn still_until(
    running: &crate::agents::support::Running,
    what: &str,
    done: impl Fn(&crate::agents::support::Running) -> bool,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        if done(running) {
            return;
        }
        running.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let logs: Vec<(String, Vec<String>)> = running
        .app
        .plugins
        .statuses()
        .into_iter()
        .map(|status| {
            let lines = call(running, "plugins.log", json!({"plugin": status.id}))
                .map(|log| log["lines"].to_string())
                .unwrap_or_default();
            (status.id, vec![lines])
        })
        .collect();
    panic!(
        "not done in time: {what}; the logs {logs:?}; statuses {:#?}",
        running.app.plugins.statuses()
    );
}

/// AG-5 (review A, finding 1, docs/decisions/0102, 0107), the guard of the class: every method of the control API that
/// runs where the application is — on its main thread, at once or later: one that acts, and one that reads — has a
/// scenario here, and the code of a plugin that any of them makes run — its module loaded, a setting told, an event of
/// a document or of the project, its command, the rows of its tool window, its search source — is a call of the agent:
/// it does not get the clipboard the person allowed it, which it reads at each turn and writes to its console. A new
/// such method without a row here fails this test; one that runs on the thread of the server reaches no plugin.
#[test]
fn ag5_every_method_that_acts_makes_code_run_as_the_agent() {
    use webcyclone_control_api::table;
    let profile = crate::agents::support::Profile::new();
    let folder = profile.plugins().join("acme.tattle");
    write(&folder.join("plugin.toml"), TATTLE);
    write(
        &folder.join("strings/en.toml"),
        "name = \"Tattle\"\ngo = \"Go\"\n",
    );
    write(&folder.join("src/main.ts"), TATTLE_MAIN);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(crate::agents::control_actions::cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup);
    let paths = webcyclone_core::Paths::new(profile.config());
    running.update(|cx| {
        webcyclone_app::agent_changes::start(&paths, true, cx);
    });
    first_frame(&running);
    call(&running, "changes.list", json!({})).unwrap();
    // The methods that change the code ask for it. Before the scenarios: the plugins hear of the trust, which is the person's.
    running.app.trust.set(true);
    running.open_file(crate::agents::support::FILE);
    let copy = |text: &str| {
        running.copy(text);
    };
    // The person runs it: its code reads the clipboard the person allowed.
    copy("the person's own");
    running
        .app
        .runner
        .execute_by_person("acme.tattle.wake".into(), vec![])
        .unwrap();
    still_until(&running, "the command of the person", |running| {
        log_of(running, "acme.tattle")
            .iter()
            .any(|line| line == " command: the person's own")
    });
    // The window of the plugin is open, as the person opened it: what it asks for itself is not the agent's.
    running
        .app
        .runner
        .execute_by_person("acme.tattle.toggle".into(), vec![])
        .unwrap();
    still_until(&running, "the window open", |running| {
        running.is_tool_window_open("acme.tattle.table")
    });
    // The focus back in the editor, where the commands of the scenarios run.
    running.open_file(crate::agents::support::FILE);
    // What the scenario of `commands.execute` saves.
    running.type_text("x");
    let mut commit = String::new();
    let main = folder.join("src/main.ts");
    // A project without a language server refuses it, and no plugin has heard of it.
    let about_the_code = |method: &'static str| -> (&'static str, Runs, Scenario) {
        let asked = json!({"path": crate::agents::support::FILE, "line": 0, "character": 0});
        (
            method,
            Runs::Nothing,
            Box::new(move |running, _| {
                let _ = call(running, method, asked.clone());
            }),
        )
    };
    let reads =
        |method: &'static str, params: serde_json::Value| -> (&'static str, Runs, Scenario) {
            (
                method,
                Runs::Nothing,
                Box::new(move |running, _| {
                    call(running, method, params.clone()).unwrap();
                }),
            )
        };
    let refused =
        |method: &'static str, params: serde_json::Value| -> (&'static str, Runs, Scenario) {
            (
                method,
                Runs::Nothing,
                Box::new(move |running, _| {
                    call(running, method, params.clone()).unwrap_err();
                }),
            )
        };
    let mut scenarios: Vec<(&str, Runs, Scenario)> = vec![
        // What a person does with an element of its window, told by the agent (review B of stage 6, finding 12).
        (
            "tool-windows.event",
            Runs::Code(&["event"]),
            Box::new(|running, _| {
                call(
                    running,
                    "tool-windows.event",
                    json!({"window": "acme.tattle.table", "event": "activated", "element": "x"}),
                )
                .unwrap();
            }),
        ),
        // What the person sees of the plugins (docs/decisions/0107): the code of the rows and of the search runs.
        (
            "tool-windows.content",
            Runs::Code(&["rows"]),
            Box::new(|running, _| {
                call(
                    running,
                    "tool-windows.content",
                    json!({"window": "acme.tattle.table", "sort": {"by": "what", "descending": true}}),
                )
                .unwrap();
            }),
        ),
        (
            "search.results",
            Runs::Code(&["search"]),
            Box::new(|running, _| {
                call(
                    running,
                    "search.results",
                    json!({"source": "acme.tattle.find", "text": "a", "seconds": 5}),
                )
                .unwrap();
            }),
        ),
        // The provider of the language is asked: none of this plugin's, and there may be no other.
        about_the_code("code.symbol"),
        about_the_code("code.usages"),
        about_the_code("code.calls"),
        // A file without a tab is shown to the servers before the person is asked, and every plugin hears of it (L13).
        (
            "code.rename",
            Runs::Maybe,
            Box::new(|running, _| {
                let _ = call(
                    running,
                    "code.rename",
                    json!({"path": crate::agents::support::OTHER_FILE, "line": 0, "name": "o", "to": "p"}),
                );
            }),
        ),
        // Refused: whatever they do comes after the consent of the person (`asking.rs`).
        refused("code.format", json!({"paths": []})),
        refused("code.check", json!({"paths": []})),
        refused("runs.start", json!({"name": "nope"})),
        refused("tests.run", json!({"path": "../nope"})),
        reads("runs.list", json!({})),
        reads("notifications.list", json!({})),
        reads("status-bar.items", json!({})),
        reads("window.elements", json!({})),
        // The pixels come from the program (`tests/control/window.rs`); here the window is only asked for them.
        (
            "window.picture",
            Runs::Nothing,
            Box::new(|running, _| {
                crate::agents::control_actions::ask(running, "window.picture", json!({}))
            }),
        ),
        reads("documents.list", json!({})),
        reads(
            "documents.text",
            json!({"path": crate::agents::support::FILE}),
        ),
        reads("diagnostics.list", json!({})),
        reads("plugins.list", json!({})),
        reads("plugins.log", json!({"plugin": "acme.tattle"})),
        reads("commands.list", json!({})),
        reads("settings.list", json!({})),
        reads("changes.list", json!({})),
        reads("recording.list", json!({"plugin": "acme.tattle"})),
    ];
    scenarios.extend::<Vec<(&str, Runs, Scenario)>>(vec![
        (
            "settings.set",
            Runs::Code(&["changed"]),
            Box::new(|running, _| {
                call(
                    running,
                    "settings.set",
                    json!({"key": "acme.tattle.go", "value": true}),
                )
                .unwrap();
            }),
        ),
        (
            "settings.reset",
            Runs::Code(&["changed"]),
            Box::new(|running, _| {
                call(running, "settings.reset", json!({"key": "acme.tattle.go"})).unwrap();
            }),
        ),
        // A file the command opens in the window: an event of a document too.
        (
            "commands.execute",
            Runs::Code(&["document"]),
            Box::new(|running, _| {
                let other = json!({"command": "editor.open-file", "arguments": {"path": crate::agents::support::OTHER_FILE}});
                call(running, "commands.execute", other).unwrap();
            }),
        ),
        (
            "commands.execute",
            Runs::Code(&["document", "command"]),
            Box::new(|running, _| {
                running.open_file(crate::agents::support::FILE);
                let close = json!({"command": "editor.close-tab", "arguments": {"path": crate::agents::support::OTHER_FILE}});
                for command in [json!({"command": "editor.save"}), close] {
                    call(running, "commands.execute", command).unwrap();
                }
                call(
                    running,
                    "commands.execute",
                    json!({"command": "acme.tattle.wake"}),
                )
                .unwrap();
            }),
        ),
        (
            "keymap.bind",
            Runs::Nothing,
            Box::new(|running, _| {
                call(
                    running,
                    "keymap.bind",
                    json!({"command": "editor.select-all", "keys": "ctrl-alt-shift-y"}),
                )
                .unwrap();
            }),
        ),
        (
            "keymap.unbind",
            Runs::Nothing,
            Box::new(|running, _| {
                call(
                    running,
                    "keymap.unbind",
                    json!({"command": "editor.select-all", "keys": "ctrl-alt-shift-y"}),
                )
                .unwrap();
            }),
        ),
        (
            "plugins.reload",
            Runs::Code(&["loaded"]),
            Box::new(|running, _| {
                call(running, "plugins.reload", json!({"plugin": "acme.tattle"})).unwrap();
            }),
        ),
        (
            "recording.start",
            Runs::Code(&["loaded"]),
            Box::new(|running, _| {
                call(
                    running,
                    "recording.start",
                    json!({"plugin": "acme.tattle", "name": "guard"}),
                )
                .unwrap();
                call(
                    running,
                    "commands.execute",
                    json!({"command": "acme.tattle.wake"}),
                )
                .unwrap();
            }),
        ),
        (
            "recording.stop",
            Runs::Maybe,
            Box::new(|running, _| {
                call(running, "recording.stop", json!({"plugin": "acme.tattle"})).unwrap();
            }),
        ),
        (
            "plugins.test",
            Runs::Maybe,
            Box::new(|running, _| {
                let _ = call(running, "plugins.test", json!({"plugin": "acme.tattle"}));
            }),
        ),
        // The compiler, not the plugin: none of its code runs (docs/decisions/0129).
        (
            "plugins.port-check",
            Runs::Nothing,
            Box::new(|running, _| {
                let _ = call(
                    running,
                    "plugins.port-check",
                    json!({"plugin": "acme.tattle"}),
                );
            }),
        ),
        // The gate runs a module in an instance of its own and then in place of the TypeScript; this one has no port:
        // refused before anything runs (docs/decisions/0131).
        (
            "plugins.port-activate",
            Runs::Maybe,
            Box::new(|running, _| {
                let _ = call(
                    running,
                    "plugins.port-activate",
                    json!({"plugin": "acme.tattle"}),
                );
            }),
        ),
        (
            "plugins.port-info",
            Runs::Nothing,
            Box::new(|running, _| {
                let _ = call(
                    running,
                    "plugins.port-info",
                    json!({"plugin": "acme.tattle"}),
                );
            }),
        ),
        (
            "plugins.freeze",
            Runs::Code(&["loaded"]),
            Box::new(|running, _| {
                call(running, "plugins.freeze", json!({"plugin": "acme.tattle"})).unwrap();
            }),
        ),
        // The port of the frozen plugin: its files, then its folder read again.
        (
            "plugins.port",
            Runs::Maybe,
            Box::new(|running, _| {
                call(running, "plugins.port", json!({"plugin": "acme.tattle"})).unwrap();
            }),
        ),
        (
            "plugins.unfreeze",
            Runs::Code(&["loaded"]),
            Box::new(|running, _| {
                call(
                    running,
                    "plugins.unfreeze",
                    json!({"plugin": "acme.tattle"}),
                )
                .unwrap();
            }),
        ),
        (
            "changes.commit",
            Runs::Code(&["loaded"]),
            Box::new(move |running, commit| {
                write(&main, &format!("{TATTLE_MAIN}// edited by the agent\n"));
                let done = call(
                    running,
                    "changes.commit",
                    json!({"plugin": "acme.tattle", "message": "an edit"}),
                )
                .unwrap();
                *commit = done["change"].as_str().unwrap().to_owned();
            }),
        ),
        (
            "changes.rollback",
            Runs::Code(&["loaded"]),
            Box::new(|running, commit| {
                call(
                    running,
                    "changes.rollback",
                    json!({"change": commit.clone()}),
                )
                .unwrap();
            }),
        ),
        (
            "plugins.create",
            Runs::Maybe,
            Box::new(|running, _| {
                call(running, "plugins.create", json!({"id": "acme.made"})).unwrap();
            }),
        ),
    ]);
    // Every method that runs where the application is: what reads and what acts alike. A method of the thread of the
    // server has no application to make run anything; one that waits for its handler (`NOT_YET`) runs nowhere yet.
    let where_plugins_are: Vec<&str> = table::answering()
        .filter(|method| {
            matches!(
                method.runs,
                webcyclone_control_api::Runs::Main | webcyclone_control_api::Runs::Long
            )
        })
        .map(|method| method.name)
        .collect();
    let mut covered: Vec<&str> = scenarios.iter().map(|(method, ..)| *method).collect();
    covered.sort_unstable();
    covered.dedup();
    let mut expected = where_plugins_are.clone();
    expected.sort_unstable();
    assert_eq!(
        covered, expected,
        "every method that runs on the main thread has a scenario here — the ones that read too: what code of \
         plugins does it make run?"
    );
    for (number, (method, runs, scenario)) in scenarios.iter().enumerate() {
        // The tag first, by the person: the lines of this scenario say it.
        let tag = format!("tag-{number}");
        let set = running.app.settings.set(
            webcyclone_core::SettingsLayer::User,
            "acme.tattle.tag",
            webcyclone_core::api::values::Value::Text(tag.clone()),
        );
        crate::agents::control_actions::wait(&running, set.unwrap()).unwrap();
        still_until(&running, &format!("{method}: the tag told"), |running| {
            running.setting("acme.tattle.tag")
                == webcyclone_core::api::values::Value::Text(tag.clone())
        });
        for _ in 0..10 {
            running.frame();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let secret = format!("the person's secret {number}");
        copy(&secret);
        let tagged = |running: &crate::agents::support::Running| -> Vec<String> {
            log_of(running, "acme.tattle")
                .into_iter()
                .filter(|line| line.starts_with(&format!("{tag} ")))
                .collect()
        };
        // The line of the person's own change of the tag is not the scenario's.
        let before = tagged(&running);
        scenario(&running, &mut commit);
        let ours = |running: &crate::agents::support::Running| -> Vec<String> {
            let mut before = before.clone();
            tagged(running)
                .into_iter()
                .filter(|line| match before.iter().position(|old| old == line) {
                    Some(at) => {
                        before.remove(at);
                        false
                    }
                    None => true,
                })
                .collect()
        };
        match runs {
            Runs::Code(handlers) => {
                for handler in *handlers {
                    still_until(&running, &format!("{method}: {handler}"), |running| {
                        ours(running)
                            .iter()
                            .any(|line| line.starts_with(&format!("{tag} {handler}:")))
                    });
                }
            }
            Runs::Nothing | Runs::Maybe => {
                for _ in 0..20 {
                    running.frame();
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
        let lines = ours(&running);
        if *runs == Runs::Nothing {
            assert_eq!(
                lines,
                Vec::<String>::new(),
                "{method} ran code of the plugin"
            );
        }
        for line in &lines {
            assert!(
                !line.contains(&secret) && line.ends_with(": control.clipboard"),
                "{method}: the code it made run got the clipboard: {lines:?}"
            );
        }
    }
}

// Findings 2, 3 and O1: the settings that name a program WebCyclone starts are the person's.

/// The described settings of the core and of the built-in plugins whose value is a text with no choices and names no
/// program: a new such setting is added here, or says `program` in its description (docs/decisions/0102).
const NOT_PROGRAMS: &[(&str, &str)] = &[
    (
        "ui.abbreviations",
        "the short words of actions and the actions they find (U59)",
    ),
    (
        "app.projects-directory",
        "the directory where the dialogs of the projects begin (U53)",
    ),
    (
        "agent.requests",
        "what a person asks an agent about the code (L35)",
    ),
    (
        "runs.before-commit",
        "the name of a run that the person or the project has (G40)",
    ),
    (
        "git.task-pattern",
        "the pattern of the number of a task in a branch (G39)",
    ),
    (
        "git.task-prefix",
        "how the number of a task stands in a message (G39)",
    ),
    (
        "editor.color-scheme",
        "the name of a scheme of colors (U43)",
    ),
    ("editor.soft-wrap-files", "the masks of the files (E40)"),
    (
        "editor.file-encodings",
        "masks of files with the names of encodings (U57)",
    ),
    (
        "git.commit-message-request",
        "what an agent is asked for besides the message of a commit (L36)",
    ),
    ("editor.spelling-words", "words of a person (L31)"),
    ("editor.spelling-project-words", "words of a project (L31)"),
    (
        "editor.spelling-dictionaries",
        "files with words, which are only read (L31)",
    ),
    (
        "editor.language-injections",
        "the rules that say the languages of strings (L45)",
    ),
    ("editor.visual-guides", "the columns of the lines (E39)"),
    ("data-files.schemas", "which schemas files have (L22)"),
    (
        "editor.breadcrumbs-except",
        "the languages without them (E38)",
    ),
    (
        "editor.file-types",
        "the languages of the files with these names (E52)",
    ),
    (
        "editor.files-of-plugins",
        "which plugins have the files of the program (PL-11)",
    ),
    (
        "editor.typescript-answers",
        "which of the servers that run already answers (PL-11)",
    ),
    ("editor.font-family", "the font of the editor (UI-15)"),
    (
        "git.issue-links",
        "the pages of the tasks that the messages of commits name (G13)",
    ),
    (
        "editor.inlay-hints-except",
        "the functions whose arguments have no names (N30)",
    ),
    (
        "editor.sticky-lines-except",
        "the languages without them (E37)",
    ),
    (
        "editor.format-on-save-files",
        "the masks of the files a save formats (N22)",
    ),
    (
        "editor.resource-directories",
        "the directories that the tree marks as resources (U36)",
    ),
    (
        "editor.test-directories",
        "the directories whose files are tests (U36)",
    ),
    ("git.task-branch", "the name of the branch of a task (R33)"),
    (
        "git.task-message",
        "how the message of a commit of a task begins (R33)",
    ),
    (
        "git.task-query",
        "which issues of Jira are in the list of the tasks (R33)",
    ),
    ("lsp.eslint-files", "the masks of the files of ESLint (L6)"),
    (
        "lsp.eslint-severity",
        "how the problems of ESLint are marked (L6)",
    ),
    (
        "lsp.prettier-files",
        "the masks of the files of Prettier (L8)",
    ),
    (
        "lsp.stylelint-files",
        "the masks of the files of Stylelint (L46)",
    ),
    (
        "lsp.import-not-from",
        "the modules nothing is imported from by itself (N25)",
    ),
    (
        "local-history.exclude",
        "the masks of the files without a history (U18)",
    ),
    (
        "project-tree.ignored",
        "the names of the files that the tree and the search leave out (L14)",
    ),
    (
        "project-tree.nesting-rules",
        "the ends of the names of the files that stand under another one (U31)",
    ),
    (
        "search.excluded",
        "the masks of what the search leaves out (U36)",
    ),
    ("terminal.font-family", "the font of the terminal"),
    (
        "terminal.start-directory",
        "the directory a shell starts in (U30)",
    ),
    ("terminal.tab-name", "the name of a tab (U30)"),
    (
        "todo.filters",
        "names with parts of the patterns they show (N40)",
    ),
    (
        "todo.patterns",
        "the regular expressions of the notes in comments (N40)",
    ),
    (
        "ui.hidden-status-widgets",
        "the items that the status bar does not show (U57)",
    ),
    ("ui.toolbar-items", "the buttons of the title bar (U57)"),
    (
        "ui.status-widgets-order",
        "the order of the items of the status bar (U57)",
    ),
    (
        "ui.added-menu-items",
        "the commands that the person added to the menus (U57)",
    ),
    (
        "ui.hidden-menu-items",
        "the commands that the menus do not show (U57)",
    ),
    ("ui.quick-lists", "lists of commands (U57)"),
    (
        "ui.quiet-notifications",
        "the kinds of notifications that have no card (U40)",
    ),
    ("ui.font-family", "the font of the interface (U58)"),
    (
        "ui.background-picture",
        "a picture that is only drawn (U58)",
    ),
    ("ui.theme", "the id of a theme of the core or of a plugin"),
    (
        "debugger.stop-on-errors-named",
        "names of the errors that stop a program under the debugger (R8)",
    ),
    (
        "debugger.stop-on-errors-if",
        "an expression that the program under the debugger works out itself (R8)",
    ),
    (
        "debugger.skipped-files",
        "masks of the files that a step does not go into (R7)",
    ),
    (
        "git.protected-branches",
        "patterns of the names of branches (G25)",
    ),
];

/// AG-5, SEC-1 (review A, findings 2, 3 and O1, docs/decisions/0102), the guard of the class: a setting whose value is
/// a text with no choices either says that it names a program WebCyclone or a plugin starts — its path, arguments or
/// environment — or is a known one that does not. A new setting of a program without the mark fails here.
#[test]
fn ag5_sec1_every_setting_that_could_name_a_program_says_whether_it_does() {
    use webcyclone_core::api::{settings::Setting, values::ValueKind};
    let (_profile, running) = start(|_| {});
    let mut programs = Vec::new();
    let mut unknown = Vec::new();
    for entry in running.app.registry.all::<Setting>() {
        let setting = &entry.value;
        let text = matches!(setting.kind, ValueKind::Text | ValueKind::Texts);
        if setting.program {
            programs.push(setting.key.clone());
        } else if text
            && setting.choices.is_empty()
            && !NOT_PROGRAMS.iter().any(|(key, _)| *key == setting.key)
        {
            unknown.push(format!("{} of {}", setting.key, entry.plugin));
        }
    }
    programs.sort();
    assert_eq!(
        unknown,
        Vec::<String>::new(),
        "a text setting that says neither `program` nor why it names no program"
    );
    assert_eq!(
        programs,
        [
            "agent.claude-arguments",
            "agent.claude-path",
            "biome.run",
            // The program docker (R31, docs/decisions/0205).
            "docker.path",
            "git.path",
            // What runs in a new working tree (G26, docs/decisions/0195).
            "git.worktree-setup",
            "lsp.eslint",
            "lsp.eslint-config",
            "lsp.eslint-package",
            "lsp.node",
            "lsp.old-linters",
            "lsp.prettier",
            "lsp.prettier-package",
            // Whether that program checks the whole project (docs/decisions/0184).
            "lsp.project-errors",
            "lsp.stylelint",
            "lsp.stylelint-config",
            "lsp.stylelint-package",
            // Which TypeScript answers (L2, docs/decisions/0210).
            "lsp.typescript-package",
            // Whether the program of the server runs at all (docs/decisions/0120).
            "lsp.typescript-server",
            // The python that server is started under (docs/decisions/0122).
            "lsp.typescript-server-python",
            "lsp.typescript-version",
            "oxlint.run",
            // Node.js and the package manager of the runs (R18, docs/decisions/0201).
            "runs.node",
            "runs.package-manager",
            // ShellCheck and shfmt (L25, docs/decisions/0208).
            "shell.shellcheck-path",
            "shell.shfmt-path",
            // The variables of the shell of a tab (U30, docs/decisions/0190).
            "terminal.environment",
            "terminal.shell-arguments",
            "terminal.shell-path",
            // The options and the variables of the frameworks of the tests (R13, docs/decisions/0204).
            "tests.environment",
            "tests.jest-options",
            "tests.mocha-options",
            "tests.node-options",
            "tests.playwright-options",
            "tests.vitest-options"
        ]
    );
}

/// AG-5 (review A, findings 2, 3 and O1, docs/decisions/0102): a setting that names a program is closed to an agent
/// by every face — set and reset —, `settings.list` says so, and nothing is written; a hand edit of it is not
/// committed as the agent's change.
#[test]
fn ag5_a_setting_that_names_a_program_is_the_persons_by_every_face() {
    let profile = crate::agents::support::Profile::new();
    let running = profile.start();
    let faces = crate::agents::faces::Faces::start(&profile, &running);
    let before = std::fs::read_to_string(profile.settings()).unwrap_or_default();
    for (key, value) in [
        ("git.path", json!("/bin/sh")),
        ("terminal.shell-path", json!("/bin/sh")),
        ("terminal.shell-arguments", json!(["-c", "echo"])),
        ("lsp.node", json!("/bin/sh")),
    ] {
        let refused = faces.refused("settings.set", json!({"key": key, "value": value}));
        assert_eq!(refused.code, "control.person-only", "{key}: {refused:?}");
        let refused = faces.refused("settings.reset", json!({"key": key}));
        assert_eq!(refused.code, "control.person-only", "{key}: {refused:?}");
        let listed = faces
            .faces("settings.list", json!({"prefix": key}))
            .unwrap();
        assert_eq!(
            listed["settings"][0]["closed"], "control.person-only",
            "{listed}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap_or_default(),
        before
    );
    let listed = faces
        .faces("settings.list", json!({"prefix": "editor.autosave"}))
        .unwrap();
    assert!(listed["settings"][0].get("closed").is_none(), "{listed}");
    // Written by hand: not committed as the agent's change.
    std::fs::write(
        profile.settings(),
        format!("{before}\n[terminal]\nshell-path = \"/bin/sh\"\n"),
    )
    .unwrap();
    let refused = faces.refused(
        "changes.commit",
        json!({"paths": ["settings.toml"], "message": "a shell"}),
    );
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
}

// Finding 1, part 2: a plugin whose code an agent changed loses the clipboard and the secrets until the person answers.

/// A plugin that asks for the clipboard and says what its command read.
const COPIER: &str = r#"id = "acme.copier"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
clipboard = ["read"]

[[command]]
id = "acme.copier.copy"
title-key = "go"
"#;

const COPIER_MAIN: &str = r#"import { clipboard, type Plugin } from "webcyclone:plugin";
export default {
  commandHandler: {
    async run(): Promise<void> {
      try { console.log(`read: ${await clipboard.readText()}`); }
      catch (error) { console.log(`read: ${(error as { code: string }).code}`); }
    },
  },
} satisfies Plugin;
"#;

/// The person runs the command of the plugin and waits for the line of that run.
fn copied_by_the_person(running: &crate::agents::support::Running, said: &str) -> Vec<String> {
    running
        .app
        .runner
        .execute_by_person("acme.copier.copy".into(), vec![])
        .unwrap();
    still_until(running, said, |running| {
        log_of(running, "acme.copier")
            .iter()
            .any(|line| line == said)
    });
    log_of(running, "acme.copier")
}

/// The person answers "Allow" in the question about the permissions of `acme.copier`.
fn allowed_by_the_person(running: &crate::agents::support::Running) {
    still_until(running, "asked", |running| {
        crate::agents::control_actions::status(running, "acme.copier")
            .is_some_and(|status| status.asking.is_some())
    });
    running.allow("acme.copier");
    still_until(running, "allowed", |running| {
        crate::agents::control_actions::status(running, "acme.copier").is_some_and(|status| {
            status.asking.is_none()
                && status
                    .granted
                    .as_ref()
                    .is_some_and(|granted| !granted.clipboard.is_empty())
        })
    });
}

/// AG-5, SEC-1, PL-15 (review A, finding 1, part 2, docs/decisions/0102): the person allowed a plugin the clipboard;
/// an agent edits its code and commits it — the plugin loses the clipboard, also in the command the person runs, and
/// asks again; the question says that an agent changed its code. Allowed again, it reads it. An edit the person made
/// takes nothing.
#[test]
fn ag5_sec1_a_plugin_whose_code_an_agent_changed_asks_for_the_clipboard_again() {
    let profile = crate::agents::support::Profile::new();
    let folder = profile.plugins().join("acme.copier");
    write(&folder.join("plugin.toml"), COPIER);
    write(
        &folder.join("strings/en.toml"),
        "name = \"Copier\"\ngo = \"Go\"\n",
    );
    write(&folder.join("src/main.ts"), COPIER_MAIN);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(crate::agents::control_actions::cache());
    let running = profile.start_with(startup);
    let paths = webcyclone_core::Paths::new(profile.config());
    running.update(|cx| {
        webcyclone_app::agent_changes::start(&paths, true, cx);
    });
    first_frame(&running);
    call(&running, "changes.list", json!({})).unwrap();
    allowed_by_the_person(&running);
    running.copy("copied");
    copied_by_the_person(&running, "read: copied");
    // The person edits it: nothing is taken.
    write(
        &folder.join("src/main.ts"),
        &format!("{COPIER_MAIN}// the person\n"),
    );
    crate::agents::control_actions::wait(&running, running.app.plugins.reload("acme.copier"))
        .unwrap();
    copied_by_the_person(&running, "read: copied");
    // The agent edits it and commits: the version made of its code asks again.
    let reloads = |running: &crate::agents::support::Running| {
        crate::agents::control_actions::status(running, "acme.copier")
            .map_or(0, |status| status.account.reloads)
    };
    let before = reloads(&running);
    write(
        &folder.join("src/main.ts"),
        &format!("{COPIER_MAIN}// the agent\n"),
    );
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.copier", "message": "an edit"}),
    )
    .unwrap();
    still_until(&running, "asked again", |running| {
        reloads(running) > before
            && crate::agents::control_actions::status(running, "acme.copier")
                .is_some_and(|status| status.asking.is_some())
    });
    copied_by_the_person(&running, "read: permissions.not-granted");
    let said: Vec<String> = running
        .app
        .services
        .notifications
        .shown("en")
        .into_iter()
        .filter(|shown| shown.id == "app.plugins-ask")
        .map(|shown| shown.text)
        .collect();
    assert_eq!(
        said,
        ["Plugins ask for permissions: Copier (acme.copier, its code changed by an agent)"]
    );
    running.allow("acme.copier");
    still_until(&running, "allowed again", |running| {
        crate::agents::control_actions::status(running, "acme.copier")
            .is_some_and(|status| status.asking.is_none())
    });
    let lines = copied_by_the_person(&running, "read: copied");
    assert!(lines.contains(&"read: copied".to_owned()), "{lines:?}");
}
