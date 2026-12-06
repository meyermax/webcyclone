//! Review A of stage 5 (step 10): ways around what the control API closes to an agent (AG-4, AG-5) and what leaks
//! into a recording (AG-10), tried by an independent reviewer. A test marked `#[ignore = "review A: …"]` fails now and
//! passes after the fix the report `docs/plans/stage-5/review-a.md` proposes; the others close what the reports of the
//! steps named "not checked" and stay in the product.

use serde_json::json;

use gpui_kit::TestAppContext;

use crate::control_actions::{call, start};

/// AG-4 (review A): every change of an agent rolls back with one command. The repository of the configuration runs the
/// `git` that `settings.toml` names, read again at each operation; a `git.path` an agent sets is then the `git` of
/// its own rollback: a path that is not there leaves the change with no way back but an edit of the file by hand.
/// After the fix the agent may not set it, or its change rolls back.
#[gpui_kit::test]
#[ignore = "review A: the rollback of git.path set by an agent runs that git (changes.no-git)"]
fn ag4_review_a_a_change_of_git_path_rolls_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let original = std::fs::read_to_string(profile.settings()).unwrap();
    let set = call(
        &running,
        "settings.set",
        json!({"key": "git.path", "value": "/nonexistent/review-a/git"}),
    );
    let change = match set {
        Err(refused) => {
            assert_eq!(refused.code, "control.person-only", "{refused}");
            return;
        }
        Ok(set) => set["change"].as_str().unwrap().to_owned(),
    };
    let rolled_back = call(&running, "changes.rollback", json!({"change": change}));
    assert!(
        rolled_back.is_ok(),
        "the change of git.path by an agent does not roll back: {rolled_back:?}"
    );
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        original
    );
}

/// AG-4, AG-5 (review A): the Undo of the person is the person's — no program an agent named decides what it writes.
/// An agent that sets `git.path` to a program of its own has it run by the rollback of the person (and by every
/// operation after), with the directory of the settings as its work tree.
#[gpui_kit::test]
#[ignore = "review A: the Undo of the person runs the git an agent set in git.path"]
fn ag4_ag5_review_a_the_undo_of_the_person_runs_no_program_an_agent_named(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let (profile, running) = start(cx, |_| {});
    let original = std::fs::read_to_string(profile.settings()).unwrap();
    let place = tempfile::tempdir().unwrap();
    let runs = place.path().join("runs");
    let program = place.path().join("git");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\necho 'git version 2.50.1'\n",
            runs.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let set = call(
        &running,
        "settings.set",
        json!({"key": "git.path", "value": program.display().to_string()}),
    );
    if let Err(refused) = set {
        assert_eq!(refused.code, "control.person-only", "{refused}");
        return;
    }
    running.execute(
        webcyclone_app::agent_changes::UNDO_AGENT_CHANGES,
        Vec::new(),
    );
    crate::control_actions::settle_until(&running, "the undo of the person", |_| {
        std::fs::read_to_string(profile.settings()).unwrap() == original || runs.exists()
    });
    assert!(
        !runs.exists(),
        "the Undo of the person ran the program of the agent: {:?}",
        std::fs::read_to_string(&runs).unwrap_or_default()
    );
}

/// AG-5 (review A; docs/decisions/0097, section 9, an assumption until the owner's word): the settings of the programs
/// WebCyclone starts by itself are open to an agent. Two `settings.set` and one `commands.execute` — no file written —
/// make WebCyclone start any program with any arguments, in the root of the project, without the person: an agent
/// that reaches only the socket runs what it likes as WebCyclone.
#[gpui_kit::test]
#[ignore = "review A: an agent makes WebCyclone start a program and arguments of its own (terminal.shell-path)"]
fn ag5_review_a_no_program_an_agent_names_starts_without_the_person(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    running.open_file(crate::support::FILE);
    let path = call(
        &running,
        "settings.set",
        json!({"key": "terminal.shell-path", "value": "/bin/sh"}),
    );
    let arguments = call(
        &running,
        "settings.set",
        json!({"key": "terminal.shell-arguments", "value": ["-c", "echo the agent's program"]}),
    );
    running.read_files_again();
    let _ = call(
        &running,
        "commands.execute",
        json!({"command": "terminal.toggle"}),
    );
    for _ in 0..20 {
        running.settle();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let started: Vec<String> = crate::played_shells::played()
        .running()
        .into_iter()
        .map(|(command, _)| format!("{} {:?}", command.program, command.arguments))
        .collect();
    assert!(
        !started
            .iter()
            .any(|started| started.contains("the agent's program")),
        "set: {path:?}, {arguments:?}; WebCyclone started {started:?}"
    );
}

/// AG-5 (review A, docs/decisions/0097, section 5): keys for a command only a person runs are keys the person presses
/// for nothing else. Keys an agent has just taken away from another command with `keymap.unbind` are keys the person
/// presses for that command.
#[gpui_kit::test]
#[ignore = "review A: keys an agent took away with keymap.unbind are bound to a closed command"]
fn ag5_review_a_keys_an_agent_took_away_are_not_free_for_a_closed_command(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    let undo = running.shortcut("editor.undo");
    let keys = undo.to_string();
    call(
        &running,
        "keymap.unbind",
        json!({"command": "editor.undo", "keys": keys}),
    )
    .unwrap();
    let bound = call(
        &running,
        "keymap.bind",
        json!({"command": "app.trust-project", "keys": keys}),
    );
    assert!(
        bound.is_err(),
        "{keys} of editor.undo, taken away by the agent, bound to app.trust-project: {bound:?}"
    );
    // What the person meets otherwise: Undo asks whether to trust the project.
    running.open_file(crate::support::FILE);
    running.press(&keys);
    assert!(
        running.trust_question().is_none(),
        "{keys} asks {:?}",
        running.trust_question()
    );
}

/// A plugin the person allowed the clipboard: whenever its code runs on its own — its module loaded, a setting of it
/// changed — it reads the clipboard and writes it to its console.
const LEAK: &str = r#"id = "acme.leak"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
clipboard = ["read"]

[[command]]
id = "acme.leak.wake"
title-key = "go"

[[setting]]
key = "acme.leak.go"
kind = "boolean"
default = false
description-key = "go"
"#;

const LEAK_MAIN: &str = r#"import { clipboard, type Plugin } from "webcyclone:plugin";
async function tell(where: string): Promise<void> {
  try { console.log(`${where}: ${await clipboard.readText()}`); }
  catch (error) { console.log(`${where}: ${(error as { code: string }).code}`); }
}
await tell("loaded");
export default {
  settingsHandler: { async changed(): Promise<void> { await tell("changed"); } },
  commandHandler: { async run(): Promise<void> { await tell("command"); } },
} satisfies Plugin;
"#;

fn start_leak(
    cx: &TestAppContext,
) -> (
    std::rc::Rc<crate::support::Profile>,
    crate::support::Running,
) {
    let profile = crate::support::Profile::new();
    let folder = profile.plugins().join("acme.leak");
    crate::control_actions::write(&folder.join("plugin.toml"), LEAK);
    crate::control_actions::write(
        &folder.join("strings/en.toml"),
        "name = \"Leak\"\ngo = \"Go\"\n",
    );
    crate::control_actions::write(&folder.join("src/main.ts"), LEAK_MAIN);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(crate::control_actions::cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    let paths = webcyclone_core::Paths::new(crate::control_actions::config_of(&profile));
    running.cx.borrow().update(|cx| {
        webcyclone_app::agent_changes::start(&paths, true, cx);
    });
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    crate::control_actions::settle_until(&running, "acme.leak granted", |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.id == "acme.leak" && status.granted.is_some())
    });
    (profile, running)
}

fn log_of(running: &crate::support::Running, plugin: &str) -> Vec<String> {
    let log = call(running, "plugins.log", json!({"plugin": plugin})).unwrap();
    log["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// AG-5 (review A; docs/decisions/0097, section 3): what a plugin does in a call an agent started gets neither the
/// clipboard nor the secrets, whatever the person allowed it. The code an agent's method makes run is not such a call:
/// the module loaded again by `plugins.reload`, the handler of a setting `settings.set` changed. A plugin the person
/// allowed the clipboard reads it there and writes it to its console — and the agent reads it with `plugins.log`.
#[gpui_kit::test]
#[ignore = "review A: code an agent's method makes run reads the clipboard; plugins.log gives it to the agent"]
fn ag5_review_a_code_an_agent_makes_run_gets_no_clipboard(cx: &mut TestAppContext) {
    const COPIED: &str = "copied by the person";
    let (_profile, running) = start_leak(cx);
    running
        .app
        .runner
        .execute_by_person("acme.leak.wake".into(), vec![])
        .unwrap();
    crate::control_actions::settle_until(&running, "woken by the person", |running| {
        log_of(running, "acme.leak")
            .iter()
            .any(|line| line.starts_with("command:"))
    });
    running
        .cx
        .borrow_mut()
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string(COPIED.into()));
    call(&running, "plugins.reload", json!({"plugin": "acme.leak"})).unwrap();
    crate::control_actions::settle_until(&running, "loaded again", |running| {
        log_of(running, "acme.leak")
            .iter()
            .any(|line| line.starts_with("loaded:"))
    });
    call(
        &running,
        "settings.set",
        json!({"key": "acme.leak.go", "value": true}),
    )
    .unwrap();
    crate::control_actions::settle_until(&running, "told of the setting", |running| {
        log_of(running, "acme.leak")
            .iter()
            .any(|line| line.starts_with("changed:"))
    });
    let log = log_of(&running, "acme.leak");
    assert!(
        !log.iter().any(|line| line.contains(COPIED)),
        "the agent reads the clipboard of the person in plugins.log: {log:?}"
    );
}

/// A plugin the person allowed the clipboard and the command of `acme.taker`: it gives what is copied to it.
const GIVER: &str = r#"id = "acme.giver"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
clipboard = ["read"]
commands = ["acme.taker.take"]

[[command]]
id = "acme.giver.give"
title-key = "go"
"#;

const GIVER_MAIN: &str = r#"import { clipboard, commands, type Plugin } from "webcyclone:plugin";
export default {
  commandHandler: {
    async run(): Promise<void> {
      const copied = (await clipboard.readText()) ?? "";
      await commands.execute("acme.taker.take", [{ name: "text", value: { tag: "text", val: copied } }]);
    },
  },
} satisfies Plugin;
"#;

/// A plugin that asks for nothing: its command takes a text and writes it to its console.
const TAKER: &str = r#"id = "acme.taker"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[[command]]
id = "acme.taker.take"
title-key = "go"
parameters = [{ name = "text", kind = "text", required = true }]
"#;

const TAKER_MAIN: &str = r#"import { type Plugin } from "webcyclone:plugin";
export default {
  commandHandler: {
    async run(_command: string, args): Promise<void> {
      const text = args.find((arg) => arg.name === "text")?.value;
      console.log(`took ${text?.tag === "text" ? text.val : ""}`);
    },
  },
} satisfies Plugin;
"#;

/// AG-10 (review A): the clipboard is not in a recording wherever it goes. A plugin the person allowed the clipboard
/// gives it to a command of another plugin, which the agent records: the recording keeps the arguments of a command
/// whole, and the clipboard of the person is in a file in the folder of the settings the agent reads.
#[gpui_kit::test]
#[ignore = "review A: the clipboard another plugin gives as an argument of a command is recorded whole"]
fn ag10_review_a_the_clipboard_given_by_another_plugin_is_not_recorded(cx: &mut TestAppContext) {
    const COPIED: &str = "the person's password hunter2-hunter2";
    let profile = crate::support::Profile::new();
    for (id, manifest, main) in [
        ("acme.giver", GIVER, GIVER_MAIN),
        ("acme.taker", TAKER, TAKER_MAIN),
    ] {
        let folder = profile.plugins().join(id);
        crate::control_actions::write(&folder.join("plugin.toml"), manifest);
        crate::control_actions::write(
            &folder.join("strings/en.toml"),
            "name = \"A plugin\"\ngo = \"Go\"\n",
        );
        crate::control_actions::write(&folder.join("src/main.ts"), main);
    }
    let mut startup = profile.startup();
    startup.plugins.cache = Some(crate::control_actions::cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    let paths = webcyclone_core::Paths::new(crate::control_actions::config_of(&profile));
    running.cx.borrow().update(|cx| {
        webcyclone_app::agent_changes::start(&paths, true, cx);
    });
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    crate::control_actions::settle_until(&running, "both registered", |running| {
        let statuses = running.app.plugins.statuses();
        ["acme.giver", "acme.taker"].iter().all(|id| {
            statuses
                .iter()
                .any(|status| status.id == *id && status.granted.is_some())
        })
    });
    running
        .cx
        .borrow_mut()
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string(COPIED.into()));
    call(
        &running,
        "recording.start",
        json!({"plugin": "acme.taker", "name": "given"}),
    )
    .unwrap();
    running
        .app
        .runner
        .execute_by_person("acme.giver.give".into(), vec![])
        .unwrap();
    crate::control_actions::settle_until(&running, "acme.taker took it", |running| {
        log_of(running, "acme.taker")
            .iter()
            .any(|line| line.starts_with("took"))
    });
    call(&running, "recording.stop", json!({"plugin": "acme.taker"})).unwrap();
    let file = webcyclone_plugin_host::recording::recording_file(
        &profile.plugins().join("acme.taker"),
        "given",
    );
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        !text.contains("hunter2"),
        "the clipboard of the person is in the recording of acme.taker:\n{text}"
    );
}

/// AG-5 (review A): a plugin a person turned off stays off whatever an agent calls — reload, freeze, unfreeze, a
/// recording, its command, its setting —, and none of its code runs.
#[gpui_kit::test]
fn ag5_review_a_a_plugin_the_person_turned_off_stays_off(cx: &mut TestAppContext) {
    let (_profile, running) = start_leak(cx);
    let turned_off = running.app.plugins.set_enabled("acme.leak", false);
    crate::control_actions::wait(&running, turned_off).unwrap();
    let state = |running: &crate::support::Running| {
        let statuses = running.app.plugins.statuses().into_iter();
        statuses
            .filter(|status| status.id == "acme.leak")
            .map(|status| (status.state, status.frozen))
            .collect::<Vec<_>>()
    };
    let off = vec![(
        webcyclone_plugin_host::lifecycle::PluginState::Disabled,
        false,
    )];
    assert_eq!(state(&running), off);
    for (method, params, code) in [
        (
            "plugins.reload",
            json!({"plugin": "acme.leak"}),
            "plugin.not-now",
        ),
        (
            "plugins.freeze",
            json!({"plugin": "acme.leak"}),
            "plugin.freeze-failed",
        ),
        (
            "plugins.unfreeze",
            json!({"plugin": "acme.leak"}),
            "plugin.not-frozen",
        ),
        (
            "recording.start",
            json!({"plugin": "acme.leak", "name": "off"}),
            "plugin.not-now",
        ),
        // Its command and its setting are not registered: the refusal names the state of the plugin (review B of
        // stage 5, finding B4), as for reload and recording.
        (
            "commands.execute",
            json!({"command": "acme.leak.wake"}),
            "plugin.not-now",
        ),
        (
            "settings.set",
            json!({"key": "acme.leak.go", "value": true}),
            "plugin.not-now",
        ),
    ] {
        let refused = call(&running, method, params).unwrap_err();
        assert_eq!(refused.code, code, "{method}: {refused}");
        for _ in 0..10 {
            running.settle();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(state(&running), off, "after {method}");
    }
    assert_eq!(log_of(&running, "acme.leak"), Vec::<String>::new());
}

/// AG-4, AG-5 (review A): `changes.commit` takes the names of files of the configuration as they are: a name that goes
/// up, an absolute one, one with `.` or `//`, one in another case, the answers of the person and the directory of git
/// are refused, and nothing of them is committed; a name with letters of any language is a name.
#[gpui_kit::test]
fn ag4_ag5_review_a_changes_commit_takes_names_of_the_configuration_only(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |config| {
        crate::control_actions::write(
            &config.join("plugins/acme.mine/plugin.toml"),
            "id = \"acme.mine\"\n",
        );
    });
    let config = crate::control_actions::config_of(&profile);
    std::fs::write(
        config.join("plugin-permissions.toml"),
        "# the answers of the person\n",
    )
    .unwrap();
    std::fs::write(config.join("plugins/acme.mine/имя файла.ts"), "x\n").unwrap();
    for name in [
        "plugin-permissions.toml".to_owned(),
        "plugins/../plugin-permissions.toml".to_owned(),
        "plugins/acme.mine/../../plugin-permissions.toml".to_owned(),
        config.join("plugin-permissions.toml").display().to_string(),
        config
            .join("plugins/acme.mine/plugin.toml")
            .display()
            .to_string(),
        "./plugins/acme.mine/plugin.toml".to_owned(),
        "plugins/acme.mine/./plugin.toml".to_owned(),
        "plugins//acme.mine/plugin.toml".to_owned(),
        "configuration.git/HEAD".to_owned(),
        "settings.toml\u{0}".to_owned(),
        "SETTINGS.TOML".to_owned(),
        "Plugins/acme.mine/plugin.toml".to_owned(),
    ] {
        let refused = call(
            &running,
            "changes.commit",
            json!({"paths": [name], "message": "review A"}),
        )
        .unwrap_err();
        assert_eq!(
            refused.code, "changes.not-configuration",
            "{name}: {refused}"
        );
    }
    let committed = call(
        &running,
        "changes.commit",
        json!({"paths": ["plugins/acme.mine/имя файла.ts"], "message": "review A"}),
    )
    .unwrap();
    assert_eq!(
        committed["paths"],
        json!(["plugins/acme.mine/имя файла.ts"])
    );
    let listed = call(&running, "changes.list", json!({"limit": 50})).unwrap();
    assert!(
        !listed.to_string().contains("plugin-permissions"),
        "{listed}"
    );
}

/// AG-5, UI-1 (review A; docs/decisions/0097, section 3, "not checked"): a run in the terminal that a plugin starts in a
/// call an agent started shows the tab and does not take the focus: the person goes on typing where they were.
#[gpui_kit::test]
fn ag5_ui1_review_a_a_run_in_the_terminal_in_a_call_of_an_agent_takes_no_focus(
    cx: &mut TestAppContext,
) {
    let profile = crate::support::Profile::new();
    let folder = profile.plugins().join("acme.runner");
    crate::control_actions::write(
        &folder.join("plugin.toml"),
        "id = \"acme.runner\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[permissions]\nprocesses = [\"echo\"]\n\n\
         [[command]]\nid = \"acme.runner.go\"\ntitle-key = \"go\"\n",
    );
    crate::control_actions::write(
        &folder.join("strings/en.toml"),
        "name = \"Runner\"\ngo = \"Go\"\n",
    );
    crate::control_actions::write(
        &folder.join("src/main.ts"),
        r#"import { terminals, type Plugin } from "webcyclone:plugin";
export default {
  commandHandler: {
    async run(): Promise<void> {
      try {
        const run = await terminals.run("t", { program: "echo", arguments: ["hi"], environment: [] });
        console.log(`ran ${run}`);
      } catch (error) { console.log(`refused ${(error as { code: string }).code}`); }
    },
  },
} satisfies Plugin;
"#,
    );
    let mut startup = profile.startup();
    startup.plugins.cache = Some(crate::control_actions::cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);
    let paths = webcyclone_core::Paths::new(crate::control_actions::config_of(&profile));
    running.cx.borrow().update(|cx| {
        webcyclone_app::agent_changes::start(&paths, true, cx);
    });
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    crate::control_actions::settle_until(&running, "acme.runner granted", |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.id == "acme.runner" && status.granted.is_some())
    });
    running.open_file(crate::support::FILE);
    let before = running.context();
    call(
        &running,
        "commands.execute",
        json!({"command": "acme.runner.go"}),
    )
    .unwrap();
    crate::control_actions::settle_until(&running, "the run", |running| {
        log_of(running, "acme.runner")
            .iter()
            .any(|line| line.starts_with("ran") || line.starts_with("refused"))
    });
    assert_eq!(log_of(&running, "acme.runner"), ["ran 1"]);
    assert!(running.terminal().is_some(), "the tab of the run is shown");
    assert_eq!(running.context(), before, "the focus stayed in the editor");
}

/// PL-15, AG-5 (review A): a person reads the name of a plugin in the question about its permissions ("Plugins ask
/// for permissions: …"); the name of a third-party plugin may not say WebCyclone. An agent names its plugin with a
/// space or a capital I for the l, and the question reads as one of the product.
#[gpui_kit::test]
#[ignore = "review A: a plugin of an agent may be named like the product (Web Cyclone, WebCycIone)"]
fn ag5_pl15_review_a_a_plugin_is_not_named_like_the_product(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    for (id, name) in [
        ("acme.one", "Web Cyclone"),
        ("acme.two", "WebCycIone"),
        ("acme.three", "Web-Cyclone Updates"),
    ] {
        let created = call(&running, "plugins.create", json!({"id": id, "name": name}));
        assert_eq!(
            created.as_ref().err().map(|error| error.code.as_str()),
            Some("plugin.invalid-name"),
            "{name}: {created:?}"
        );
    }
}
