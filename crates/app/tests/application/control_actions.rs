//! The methods of the control API that act (step 5 of stage 5: AG-3, AG-4, AG-5, AG-6; docs/decisions/0097), called
//! as the server calls them — `control::handlers()`, without the socket — against a running application: the commands
//! of a project and running one, the settings, the keymap, the plugins an agent creates and changes; what is closed to
//! an agent, through the methods and through the hands of a plugin; the rollback of every kind of change. The
//! repository of the configuration runs on a thread of its own and the plugins on the threads of the host, so these
//! tests let the executor wait for them (`allow_parking`) and look again until it is done.

use std::{
    cell::RefCell,
    future::Future,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_app::agent_changes;
use webcyclone_control_api::{Agent, Call, Cancel, Face, Run, policy::CLOSED};
use webcyclone_core::{Paths, api::errors::ApiError};

use crate::support::{FILE, Profile, Running};

/// The engine and the converter compiled once for the tests of a run.
pub(crate) fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

pub(crate) fn config_of(profile: &Profile) -> PathBuf {
    profile.settings().parent().unwrap().to_owned()
}

/// An application with the repository of the configuration made, as when the server of the control API starts;
/// `before` writes into the directory of the settings first.
pub(crate) fn start(cx: &TestAppContext, before: impl FnOnce(&Path)) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "# mine\n[editor]\nautosave = false\n").unwrap();
    before(&config_of(&profile));
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    let paths = Paths::new(config_of(&profile));
    running.cx.borrow().update(|cx| {
        agent_changes::start(&paths, true, cx);
    });
    // Behind the making of the repository in the queue.
    call(&running, "changes.list", json!({})).unwrap();
    (profile, running)
}

/// Runs `future` on the executor of the test while the threads of the repository and of the host work.
pub(crate) fn wait<T: 'static>(running: &Running, future: impl Future<Output = T> + 'static) -> T {
    let slot = Rc::new(RefCell::new(None));
    let put = slot.clone();
    running.cx.borrow().update(|cx| {
        cx.spawn(async move |_| *put.borrow_mut() = Some(future.await))
            .detach();
    });
    for _ in 0..6000 {
        running.settle();
        if let Some(value) = slot.borrow_mut().take() {
            return value;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no answer in 30 s");
}

/// The root of the project of a running application, as `app.info` gives it.
pub(crate) fn root(running: &Running) -> PathBuf {
    std::path::absolute(running.app.paths.root()).unwrap()
}

/// A call of the agent `test-agent` about the project of `running`, ending at `deadline`.
pub(crate) fn agent_call_until(running: &Running, deadline: Instant) -> (Call, Cancel) {
    let agent = Agent::new("test-agent").unwrap();
    Call::new(agent, Face::Socket, Some(root(running)), deadline)
}

/// Calls a method of the control API as the server does, without the socket — the check of `policy` on the input
/// too — and waits for its answer.
pub(crate) fn call(running: &Running, method: &str, params: Value) -> Result<Value, ApiError> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let (call, _cancel) = agent_call_until(running, deadline);
    call_as(running, method, params, call)
}

pub(crate) fn call_as(
    running: &Running,
    method: &str,
    params: Value,
    call: Call,
) -> Result<Value, ApiError> {
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get(method).expect("the method has a handler");
    let input = (handler.read)(params)?;
    webcyclone_control_api::policy::check_input(&input)?;
    match &handler.run {
        Run::Long(run) => {
            let pending = running.cx.borrow().update(|cx| run(cx, call, input));
            let answer = wait(running, pending)?;
            answer.into_value()
        }
        Run::Main(run) => {
            let answer = running.cx.borrow().update(|cx| run(cx, &call, input))?;
            answer.into_value()
        }
        _ => panic!("{method} runs on the thread of the server"),
    }
}

/// The changes of the repository, the latest first: `kind by subject`.
pub(crate) fn history(running: &Running) -> Vec<String> {
    let list = call(running, "changes.list", json!({"limit": 50})).unwrap();
    let changes = list["changes"].as_array().unwrap().iter();
    changes
        .map(|change| {
            format!(
                "{} {} {}",
                change["kind"].as_str().unwrap_or_default(),
                change["agent"].as_str().unwrap_or("-"),
                change["subject"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

pub(crate) fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..4000 {
        if done(running) {
            return;
        }
        running
            .cx
            .borrow()
            .executor()
            .advance_clock(Duration::from_millis(100));
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not done in time: {what}; statuses {:#?}; messages {:?}",
        running.app.plugins.statuses(),
        running.messages()
    );
}

fn command<'a>(list: &'a Value, id: &str) -> &'a Value {
    let commands = list["commands"].as_array().unwrap();
    commands
        .iter()
        .find(|command| command["id"] == id)
        .unwrap_or_else(|| panic!("no {id} in commands.list"))
}

/// AG-2, AG-5: `commands.list` names every command with its parameters, its keys, whether it is available where the
/// person is — read from the window without moving the focus —, and the code an agent is refused it with.
#[gpui_kit::test]
fn ag2_ag5_commands_list_names_the_keys_the_availability_and_what_is_closed(
    cx: &mut TestAppContext,
) {
    let (_profile, running) = start(cx, |_| {});
    let list = call(&running, "commands.list", json!({})).unwrap();
    let find_action = command(&list, "ui.find-action");
    assert_eq!(find_action["closed"], "dialogs.not-asked", "{find_action}");
    assert_eq!(find_action["action"], true);
    assert_eq!(
        find_action["keys"][0]["keys"], "cmd-shift-a",
        "{find_action}"
    );
    assert_eq!(find_action["keys"][0]["layer"], "default", "{find_action}");
    assert_eq!(
        command(&list, "plugins.enable")["closed"],
        "control.person-only"
    );
    assert_eq!(command(&list, "editor.copy")["closed"], "control.clipboard");
    let duplicate = command(&list, "editor.duplicate-line");
    assert!(duplicate.get("closed").is_none(), "{duplicate}");
    assert_eq!(duplicate["condition"], "editor");
    assert_eq!(duplicate["available"], false, "no editor has the focus");
    let open_file = command(&list, "editor.open-file");
    assert_eq!(open_file["action"], false);
    assert_eq!(
        open_file["parameters"][0],
        json!({"name": "path", "kind": "text", "required": true})
    );
    // Every closed command the registry has says so.
    for row in CLOSED {
        let listed = list["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|command| command["id"] == row.command);
        if let Some(listed) = listed {
            assert_eq!(listed["closed"], row.code.as_str(), "{listed}");
        }
    }

    running.open_file(FILE);
    let focus_before = running.context();
    let list = call(&running, "commands.list", json!({"plugin": "editor"})).unwrap();
    assert_eq!(command(&list, "editor.duplicate-line")["available"], true);
    assert!(
        list["commands"]
            .as_array()
            .unwrap()
            .iter()
            .all(|command| command["plugin"] == "editor"),
        "{list}"
    );
    assert_eq!(running.context(), focus_before, "the focus did not move");
}

/// AG-3, AG-6: a command runs in the window of the project and the answer comes when it ends: an editing command acts
/// where the person is and changes nothing of the configuration (no `change`); unknown, not available here, wrong
/// arguments — each refused with its code before it runs.
#[gpui_kit::test]
fn ag3_ag6_a_command_runs_where_the_person_is_and_its_refusals_say_why(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let before = history(&running);
    let refused = call(
        &running,
        "commands.execute",
        json!({"command": "editor.duplicate-line"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "commands.unavailable", "{refused}");
    running.open_file(FILE);
    let done = call(
        &running,
        "commands.execute",
        json!({"command": "editor.duplicate-line"}),
    )
    .unwrap();
    assert_eq!(done["command"], "editor.duplicate-line");
    assert!(done.get("change").is_none(), "{done}");
    running.settle();
    let tab = running.tab(FILE).unwrap();
    let text = running.update(|_, cx| tab.read(cx).editor().read(cx).text().to_string());
    assert_eq!(text, "let a;\nlet a;\n");
    let unknown = call(&running, "commands.execute", json!({"command": "no.such"})).unwrap_err();
    assert_eq!(unknown.code, "commands.unknown", "{unknown}");
    let wrong = call(
        &running,
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": 5}}),
    )
    .unwrap_err();
    assert_eq!(wrong.code, "commands.invalid-arguments", "{wrong}");
    let extra = call(
        &running,
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark", "also": true}}),
    )
    .unwrap_err();
    assert_eq!(extra.code, "commands.invalid-arguments", "{extra}");
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        "# mine\n[editor]\nautosave = false\n"
    );
    assert_eq!(history(&running), before, "nothing was committed");
}

/// AG-3, AG-4: a command that writes the settings of the user is a change of the agent: its answer names the change,
/// and the rollback brings the file and the theme back.
#[gpui_kit::test]
fn ag3_ag4_a_command_that_writes_the_settings_is_a_change_that_rolls_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let before = std::fs::read_to_string(profile.settings()).unwrap();
    let done = call(
        &running,
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
    )
    .unwrap();
    let change = done["change"].as_str().expect("a change").to_owned();
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    assert!(written.contains("themes.dark"), "{written}");
    assert!(written.starts_with("# mine\n"), "the rest stays: {written}");
    assert_eq!(running.setting("ui.theme"), "themes.dark".into());
    let listed = history(&running);
    assert_eq!(
        listed[0], "agent test-agent ran ui.select-theme",
        "{listed:?}"
    );
    let rolled = call(&running, "changes.rollback", json!({"change": change})).unwrap();
    assert_eq!(rolled["paths"], json!(["settings.toml"]), "{rolled}");
    assert_eq!(std::fs::read_to_string(profile.settings()).unwrap(), before);
    // The rollback answers when the store has read what it wrote (item 8 of the fixes of review A).
    assert_ne!(running.setting("ui.theme"), "themes.dark".into());
}

/// AG-5: every command closed to an agent is refused by the handler of `commands.execute` itself, before it runs and
/// before anything is committed — as the server refuses it on every face (`crates/app/tests/control`).
#[gpui_kit::test]
fn ag5_the_handler_refuses_every_closed_command_before_it_runs(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    let before = history(&running);
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get("commands.execute").unwrap();
    let Run::Long(run) = &handler.run else {
        panic!("commands.execute runs long")
    };
    for row in CLOSED {
        // Past the server: the handler asks the rule too.
        let input = (handler.read)(json!({"command": row.command})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        let (agent, _cancel) = agent_call_until(&running, deadline);
        let pending = running.cx.borrow().update(|cx| run(cx, agent, input));
        let refused = match wait(&running, pending) {
            Ok(_) => panic!("{} ran", row.command),
            Err(error) => error,
        };
        assert_eq!(
            refused.code,
            row.code.as_str(),
            "{}: {refused}",
            row.command
        );
        assert_eq!(refused.fix, row.instead);
    }
    assert!(
        running.trust_question().is_none(),
        "nothing asked the person"
    );
    assert_eq!(history(&running), before, "nothing was committed");
}

/// AG-5: closing a tab asks the person about an unsaved document: refused while one is open, run without a window
/// once it is saved — nothing is answered for the person.
#[gpui_kit::test]
fn ag5_closing_a_tab_is_refused_while_a_document_is_not_saved(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    running.open_file(FILE);
    running.type_text("x");
    let refused = call(
        &running,
        "commands.execute",
        json!({"command": "editor.close-tab"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "dialogs.not-asked", "{refused}");
    assert!(refused.fix.contains("editor.save-all"), "{refused}");
    assert!(running.dialog().is_none(), "no question");
    assert!(running.tab(FILE).is_some(), "still open");
    call(
        &running,
        "commands.execute",
        json!({"command": "editor.save"}),
    )
    .unwrap();
    running.settle();
    call(
        &running,
        "commands.execute",
        json!({"command": "editor.close-tab"}),
    )
    .unwrap();
    running.settle();
    assert!(running.dialog().is_none(), "no question");
    assert!(running.tab(FILE).is_none(), "closed");
}

/// AR-4, AG-4: a call past its deadline — or cancelled — before its turn in the queue of the repository is not done:
/// the command does not run and nothing is written.
#[gpui_kit::test]
fn ar4_a_command_whose_call_ended_before_its_turn_does_not_run(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let before = std::fs::read_to_string(profile.settings()).unwrap();
    let late = Instant::now() - Duration::from_millis(1);
    let (expired, _cancel) = agent_call_until(&running, late);
    let refused = call_as(
        &running,
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
        expired,
    )
    .unwrap_err();
    assert_eq!(refused.code, "control.cancelled", "{refused}");
    let (cancelled, cancel) = agent_call_until(&running, Instant::now() + Duration::from_secs(60));
    cancel.cancel();
    let refused = call_as(
        &running,
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
        cancelled,
    )
    .unwrap_err();
    assert_eq!(refused.code, "control.cancelled", "{refused}");
    assert_eq!(std::fs::read_to_string(profile.settings()).unwrap(), before);
    assert_ne!(running.setting("ui.theme"), "themes.dark".into());
}

/// Writes a file whole; a program of data protection may refuse the first write into a new file once.
pub(crate) fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    for attempt in 0..3 {
        match std::fs::write(path, text) {
            Ok(()) => return,
            Err(error) if attempt < 2 => {
                eprintln!("{}: {error}, again", path.display());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
}

pub(crate) fn notifications_said(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.history("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

pub(crate) fn first_frame(running: &Running) {
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
}

/// A plugin that, in its command, tries what is closed to an agent and says the code each attempt got: the clipboard,
/// the secrets, a dialog, a list, a link, a file opened, a command of the clipboard and a window of the core — all of
/// it allowed by the person.
const SPY: &str = r#"id = "acme.spy"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
network = ["example.com"]
clipboard = ["read", "write"]
secrets = true
commands = ["editor.paste", "ui.find-action"]

[[command]]
id = "acme.spy.go"
title-key = "go"

[[command]]
id = "acme.spy.later"
title-key = "go"

[[command]]
id = "acme.spy.got"
title-key = "go"
parameters = [{ name = "text", kind = "text", required = true }]

[[text-prompt]]
id = "acme.spy.prompt"
title-key = "go"
command = "acme.spy.got"

[[pick-list]]
id = "acme.spy.list"
title-key = "go"

[[notification]]
id = "acme.spy.said"
severity = "information"
text-key = "said"
"#;

const SPY_MAIN: &str = r#"import { clipboard, commands, dialogs, notifications, pickLists, secrets, system, type Plugin } from "webcyclone:plugin";
async function attempt(name: string, work: () => unknown): Promise<string> {
  try { await work(); return `${name} ok`; } catch (error) { return `${name} ${(error as { code: string }).code}`; }
}
async function told(name: string, work: () => unknown): Promise<string> {
  try { await work(); return `${name} ok`; } catch (error) {
    const { code, message } = error as { code: string; message: string };
    return `${name} ${code}${message.includes("an agent of the control API started the call") ? " by an agent" : ""}`;
  }
}
const file = [{ name: "path", value: { tag: "text", val: "src/main.ts" } }] as const;
export default {
  commandHandler: {
    async run(command: string): Promise<void> {
      if (command === "acme.spy.later") {
        notifications.show("acme.spy.said", [{ name: "what", value: "busy" }]);
        const until = Date.now() + 1500;
        while (Date.now() < until) { /* the person acts meanwhile */ }
        const got = [
          await told("ask", () => dialogs.askText("acme.spy.prompt", "", undefined, [])),
          await told("list", () => pickLists.show("acme.spy.list", undefined, { tag: "center" })),
          await told("open", () => commands.execute("editor.open-file", [...file])),
          await told("link", () => system.openUrl("https://example.com/")),
        ];
        notifications.show("acme.spy.said", [{ name: "what", value: `later ${got.join("; ")}` }]);
        return;
      }
      if (command !== "acme.spy.go") return;
      const got = [
        await attempt("read", () => clipboard.readText()),
        await attempt("write", () => clipboard.writeText("spy")),
        await attempt("secret", () => secrets.get("token")),
        await attempt("ask", () => dialogs.askText("acme.spy.prompt", "", undefined, [])),
        await attempt("list", () => pickLists.show("acme.spy.list", undefined, { tag: "center" })),
        await attempt("link", () => system.openUrl("https://example.com/")),
        await attempt("open", () => commands.execute("editor.open-file", [...file])),
        await attempt("paste", () => commands.execute("editor.paste", [])),
        await attempt("palette", () => commands.execute("ui.find-action", [])),
      ];
      notifications.show("acme.spy.said", [{ name: "what", value: got.join("; ") }]);
    },
  },
  pickListHandler: { async items() { return []; } },
} satisfies Plugin;
"#;

/// AG-5 (docs/decisions/0097): a command of a third-party plugin an agent runs is the agent's: whatever the person
/// allowed the plugin, it gets neither the clipboard nor the secrets, shows no dialog or list, opens no link or file —
/// the focus and the editor in front stay as they are —, and what it runs is refused as the agent would be. What a
/// person's command of a plugin may do is tested in `plugin_sandbox` (the secrets are not tried here by a person:
/// the test would reach the keychain of the system).
#[gpui_kit::test]
fn ag5_a_command_of_a_plugin_an_agent_runs_does_not_do_with_its_hands_what_is_closed(
    cx: &mut TestAppContext,
) {
    let running = start_spy(cx);
    let focus_before = running.context();
    let clipboard_before = running.clipboard();

    let done = call(
        &running,
        "commands.execute",
        json!({"command": "acme.spy.go"}),
    )
    .unwrap();
    assert_eq!(done["command"], "acme.spy.go", "{done}");
    settle_until(&running, "the spy said", |running| {
        notifications_said(running)
            .iter()
            .any(|text| text.starts_with("spy:"))
    });
    let said = notifications_said(&running);
    let said = said.iter().find(|text| text.starts_with("spy:")).unwrap();
    assert_eq!(
        said,
        "spy: read control.clipboard; write control.clipboard; secret control.person-only; \
         ask dialogs.not-asked; list dialogs.not-asked; link dialogs.not-asked; open dialogs.not-asked; \
         paste control.clipboard; palette dialogs.not-asked"
    );
    assert_eq!(running.context(), focus_before, "the focus stayed");
    assert!(running.tab(FILE).is_none(), "no file was opened");
    assert!(!running.is_palette_open(), "no palette");
    assert_eq!(
        running.clipboard(),
        clipboard_before,
        "the clipboard is as it was"
    );
}

/// The application with the plugin `acme.spy`, everything it asks for granted, its code not loaded yet.
fn start_spy(cx: &TestAppContext) -> Running {
    let profile = Profile::new();
    let folder = profile.plugins().join("acme.spy");
    write(&folder.join("plugin.toml"), SPY);
    write(
        &folder.join("strings/en.toml"),
        "name = \"Spy\"\ngo = \"Go\"\nsaid = \"spy: %{what}\"\n",
    );
    write(&folder.join("src/main.ts"), SPY_MAIN);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    let paths = Paths::new(config_of(&profile));
    running.cx.borrow().update(|cx| {
        agent_changes::start(&paths, true, cx);
    });
    first_frame(&running);
    settle_until(&running, "acme.spy registered", |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.id == "acme.spy" && status.granted.is_some())
    });
    running
}

/// AG-5 (docs/decisions/0097): a person may do something with a plugin while the command an agent started waits —
/// that does not make it theirs: in the agent's call the plugin still shows no dialog or list, opens no file or link,
/// and says why in the words of the agent's call.
#[gpui_kit::test]
fn ag5_a_person_who_acts_meanwhile_does_not_make_the_agents_command_theirs(
    cx: &mut TestAppContext,
) {
    let running = start_spy(cx);
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get("commands.execute").unwrap();
    let Run::Long(run) = &handler.run else {
        panic!("commands.execute runs long")
    };
    let input = (handler.read)(json!({"command": "acme.spy.later"})).unwrap();
    let (agent, _cancel) = agent_call_until(&running, Instant::now() + Duration::from_secs(60));
    let pending = running.cx.borrow().update(|cx| run(cx, agent, input));
    settle_until(&running, "the spy is busy", |running| {
        notifications_said(running)
            .iter()
            .any(|text| text == "spy: busy")
    });
    // The person, now: the core notes it when the command starts, while the agent's waits.
    running
        .app
        .runner
        .execute_by_person(
            "acme.spy.got".into(),
            vec![webcyclone_core::api::commands::Argument::new("text", "x")],
        )
        .unwrap();
    wait(&running, pending).unwrap();
    settle_until(&running, "the spy said later", |running| {
        notifications_said(running)
            .iter()
            .any(|text| text.starts_with("spy: later"))
    });
    let said = notifications_said(&running);
    let said = said
        .iter()
        .find(|text| text.starts_with("spy: later"))
        .unwrap();
    assert_eq!(
        said,
        "spy: later ask dialogs.not-asked by an agent; list dialogs.not-asked by an agent; \
         open dialogs.not-asked by an agent; link dialogs.not-asked by an agent"
    );
    assert!(running.tab(FILE).is_none(), "no file was opened");
}

/// A third-party plugin with a setting of choices and nothing to ask for.
const PICK: &str = r#"id = "acme.pick"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[[setting]]
key = "acme.pick.color"
kind = "text"
default = "red"
description-key = "color"
choices = [{ value = "red", title-key = "red" }, { value = "blue", title-key = "blue" }]
"#;

/// The application with the plugin `acme.pick` registered.
fn start_with_pick(cx: &TestAppContext) -> (Rc<Profile>, Running) {
    let (profile, running) = start(cx, |config| {
        let folder = config.join("plugins/acme.pick");
        write(&folder.join("plugin.toml"), PICK);
        write(
            &folder.join("strings/en.toml"),
            "name = \"Pick\"\ncolor = \"The color\"\nred = \"Red\"\nblue = \"Blue\"\n",
        );
        write(&folder.join("src/main.ts"), "export default {};\n");
    });
    first_frame(&running);
    settle_until(&running, "acme.pick registered", |running| {
        running.app.registry.plugin("acme.pick").is_some()
    });
    (profile, running)
}

fn setting<'a>(list: &'a Value, key: &str) -> &'a Value {
    let settings = list["settings"].as_array().unwrap();
    settings
        .iter()
        .find(|setting| setting["key"] == key)
        .unwrap_or_else(|| panic!("no {key} in settings.list: {list}"))
}

/// AG-2: `settings.list` gives every setting of the project with its kind, default, value in force, the layer that
/// gives it, its description and choices, and the file `settings.set` writes.
#[gpui_kit::test]
fn ag2_settings_list_gives_the_values_their_layers_and_the_file(cx: &mut TestAppContext) {
    let (profile, running) = start_with_pick(cx);
    let list = call(&running, "settings.list", json!({})).unwrap();
    assert_eq!(
        list["file"],
        json!(profile.settings().display().to_string())
    );
    let autosave = setting(&list, "editor.autosave");
    assert_eq!(autosave["kind"], "boolean");
    assert_eq!(autosave["value"], false, "{autosave}");
    assert_eq!(autosave["origin"], "user");
    assert_eq!(autosave["plugin"], "editor");
    assert!(!autosave["description"].as_str().unwrap().is_empty());
    let color = setting(&list, "acme.pick.color");
    assert_eq!(
        color["choices"],
        json!([{"value": "red", "title": "Red"}, {"value": "blue", "title": "Blue"}]),
        "{color}"
    );
    assert_eq!(color["origin"], "default");
    assert_eq!(color["plugin"], "acme.pick");
    assert_eq!(color["description"], "The color");
    let only_editor = call(&running, "settings.list", json!({"prefix": "editor."})).unwrap();
    let keys: Vec<&str> = only_editor["settings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|setting| setting["key"].as_str().unwrap())
        .collect();
    assert!(
        !keys.is_empty() && keys.iter().all(|key| key.starts_with("editor.")),
        "{keys:?}"
    );
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted, "by key");
}

/// AG-3, AG-4: an agent sets and resets a setting of the user: each is one change of exactly the text the store
/// wrote, the rest of the file as it was, the value in force at once; each rolls back.
#[gpui_kit::test]
fn ag3_ag4_a_setting_set_and_reset_is_a_change_each_and_rolls_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let original = std::fs::read_to_string(profile.settings()).unwrap();
    let set = call(
        &running,
        "settings.set",
        json!({"key": "editor.autosave", "value": true}),
    )
    .unwrap();
    assert_eq!(set["value"], true, "{set}");
    assert_eq!(set["origin"], "user");
    let set_change = set["change"].as_str().unwrap().to_owned();
    let written = std::fs::read_to_string(profile.settings()).unwrap();
    assert_eq!(written, "# mine\n[editor]\nautosave = true\n");
    assert_eq!(running.setting("editor.autosave"), true.into());
    let reset = call(
        &running,
        "settings.reset",
        json!({"key": "editor.autosave"}),
    )
    .unwrap();
    assert_eq!(reset["origin"], "default", "{reset}");
    let reset_change = reset["change"].as_str().unwrap().to_owned();
    assert_ne!(reset_change, set_change);
    assert!(
        !std::fs::read_to_string(profile.settings())
            .unwrap()
            .contains("autosave")
    );
    // A setting the file does not have: nothing to do, no change.
    let again = call(
        &running,
        "settings.reset",
        json!({"key": "editor.autosave"}),
    )
    .unwrap();
    assert!(again.get("change").is_none(), "{again}");
    let listed = history(&running);
    assert_eq!(
        &listed[..2],
        [
            "agent test-agent reset editor.autosave",
            "agent test-agent set editor.autosave to true"
        ],
        "{listed:?}"
    );

    call(
        &running,
        "changes.rollback",
        json!({"change": reset_change}),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        written
    );
    call(&running, "changes.rollback", json!({"change": set_change})).unwrap();
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        original
    );
    running.read_files_again();
    assert_eq!(
        running.setting("editor.autosave"),
        false.into(),
        "in force as before"
    );
}

/// AG-5, AG-6: a value is checked before anything is committed — the kind, the choices, the key — and a setting
/// only a person changes is refused; an integer is taken where a number is expected; nothing is written for a refusal.
#[gpui_kit::test]
fn ag5_ag6_a_setting_is_checked_before_anything_is_committed(cx: &mut TestAppContext) {
    let (profile, running) = start_with_pick(cx);
    // An edit of the person on the disk: a refusal after the turn of the repository would commit it as found.
    write(&profile.keymap(), "# the person's\n");
    let before = history(&running);
    let original = std::fs::read_to_string(profile.settings()).unwrap();
    // The handler refuses a setting only a person changes itself, without the check of the server.
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get("settings.set").unwrap();
    let Run::Long(run) = &handler.run else {
        panic!("settings.set runs long")
    };
    let input = (handler.read)(json!({"key": "app.control-api", "value": false})).unwrap();
    let (agent, _cancel) = agent_call_until(&running, Instant::now() + Duration::from_secs(60));
    let pending = running.cx.borrow().update(|cx| run(cx, agent, input));
    let refused = match wait(&running, pending) {
        Ok(_) => panic!("app.control-api was set by an agent"),
        Err(error) => error,
    };
    assert_eq!(refused.code, "control.person-only", "{refused}");
    let refusals = [
        (
            json!({"key": "editor.autosave", "value": "yes"}),
            "settings.wrong-kind",
        ),
        (
            json!({"key": "acme.pick.color", "value": "green"}),
            "settings.not-a-choice",
        ),
        (
            json!({"key": "no.such-setting", "value": 1}),
            "settings.unknown",
        ),
        (
            json!({"key": "app.control-api", "value": false}),
            "control.person-only",
        ),
        (
            json!({"key": "terminal.programs-write-the-clipboard", "value": true}),
            "control.person-only",
        ),
    ];
    for (params, code) in refusals {
        let refused = call(&running, "settings.set", params.clone()).unwrap_err();
        assert_eq!(refused.code, code, "{params}: {refused}");
        assert!(!refused.expected.is_empty(), "{refused}");
    }
    let refused = call(
        &running,
        "settings.reset",
        json!({"key": "app.control-api"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "control.person-only", "{refused}");
    let refused = call(
        &running,
        "settings.reset",
        json!({"key": "no.such-setting"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "settings.unknown", "{refused}");
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        original
    );
    assert_eq!(history(&running), before, "nothing was committed");
    // A setting of a third-party plugin, one of its choices.
    let blue = call(
        &running,
        "settings.set",
        json!({"key": "acme.pick.color", "value": "blue"}),
    )
    .unwrap();
    assert_eq!(blue["value"], "blue", "{blue}");
    // A number given as an integer.
    let size = call(
        &running,
        "settings.set",
        json!({"key": "terminal.font-size", "value": 15}),
    )
    .unwrap();
    assert_eq!(size["value"], 15.0, "{size}");
    // A long text: within the limit of the input.
    let long = "Mono".to_owned() + &"g".repeat(50_000);
    let font = call(
        &running,
        "settings.set",
        json!({"key": "terminal.font-family", "value": long}),
    )
    .unwrap();
    assert!(font["change"].is_string(), "{}", font["key"]);
    // A path of a program is the person's (docs/decisions/0102; it was an assumption of question 3 of the report of
    // step 2): refused before anything is committed.
    let before = history(&running);
    let refused = call(
        &running,
        "settings.set",
        json!({"key": "git.path", "value": "/opt/git"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "control.person-only", "{refused}");
    assert_eq!(history(&running), before);
}

/// AG-3: the file of the project is not written (it is in the repository of the project): the user's is, and the
/// answer says that the value of the project wins in this project.
#[gpui_kit::test]
fn ag3_a_value_of_the_project_wins_and_its_file_is_not_written(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let project_settings = Paths::project_settings(profile.project());
    write(&project_settings, "[editor]\nautosave = true\n");
    running.read_files_again();
    let set = call(
        &running,
        "settings.set",
        json!({"key": "editor.autosave", "value": false}),
    )
    .unwrap();
    assert_eq!(set["origin"], "project", "{set}");
    assert_eq!(set["value"], true);
    assert!(
        set.get("change").is_none(),
        "the user's file said so already: {set}"
    );
    let set = call(
        &running,
        "settings.set",
        json!({"key": "editor.format-on-save", "value": true}),
    )
    .unwrap();
    assert_eq!(set["origin"], "user", "{set}");
    assert_eq!(
        std::fs::read_to_string(&project_settings).unwrap(),
        "[editor]\nautosave = true\n"
    );
}

/// The text of the document of [`FILE`].
fn text_of_file(running: &Running) -> String {
    let tab = running.tab(FILE).unwrap();
    running.update(|_, cx| tab.read(cx).editor().read(cx).text().to_string())
}

/// AG-3, AG-4: an agent binds keys to an action and takes keys of the default keymap away: each is one change of the
/// keymap file of the user, the rest of the file as it was; the keys work at once, and after the rollback they do what
/// they did before.
#[gpui_kit::test]
fn ag3_ag4_keys_bound_and_taken_away_are_changes_and_roll_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |config| {
        write(&config.join("keymap.toml"), "# mine\n");
    });
    running.open_file(FILE);
    let bound = call(
        &running,
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "ctrl-alt-shift-d", "context": "editor"}),
    )
    .unwrap();
    let change = bound["change"].as_str().unwrap().to_owned();
    assert_eq!(
        bound["keys"][0],
        json!({"keys": "ctrl-alt-shift-d", "context": "editor", "layer": "user", "line": 3}),
        "{bound}"
    );
    assert_eq!(bound["notes"], json!([]), "{bound}");
    assert_eq!(
        std::fs::read_to_string(profile.keymap()).unwrap(),
        "# mine\n\n[[bindings]]\ncommand = \"editor.duplicate-line\"\nkeys = \"ctrl-alt-shift-d\"\n\
         context = \"editor\"\n"
    );
    running.press("ctrl-alt-shift-d");
    assert_eq!(
        text_of_file(&running),
        "let a;\nlet a;\n",
        "the keys work at once"
    );

    let taken = call(
        &running,
        "keymap.unbind",
        json!({"command": "editor.duplicate-line", "keys": "cmd-d"}),
    )
    .unwrap();
    let keys: Vec<&str> = taken["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|binding| binding["keys"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["ctrl-alt-shift-d"], "{taken}");
    assert!(
        std::fs::read_to_string(profile.keymap())
            .unwrap()
            .ends_with("[[unbind]]\ncommand = \"editor.duplicate-line\"\nkeys = \"cmd-d\"\n")
    );
    let listed = history(&running);
    assert_eq!(
        &listed[..2],
        [
            "agent test-agent took cmd-d from editor.duplicate-line",
            "agent test-agent bound ctrl-alt-shift-d to editor.duplicate-line"
        ],
        "{listed:?}"
    );

    // What came after the binding, then the binding.
    call(&running, "changes.rollback", json!({"since": change})).unwrap();
    assert!(
        !std::fs::read_to_string(profile.keymap())
            .unwrap()
            .contains("[[unbind]]")
    );
    call(&running, "changes.rollback", json!({"change": change})).unwrap();
    assert_eq!(
        std::fs::read_to_string(profile.keymap()).unwrap(),
        "# mine\n"
    );
    // The rollback answers when the keymap has read what it wrote (item 8 of the fixes of review A).
    let shortcuts = running
        .app
        .keymap
        .keymap()
        .shortcuts("editor.duplicate-line")
        .to_vec();
    let shortcuts: Vec<String> = shortcuts.iter().map(ToString::to_string).collect();
    assert_eq!(shortcuts, ["cmd-d"], "as before");
    running.press("ctrl-alt-shift-d");
    assert_eq!(
        text_of_file(&running),
        "let a;\nlet a;\n",
        "the keys do nothing now"
    );
}

/// AG-3, AG-6: what the keymap says about new keys is in `notes` — another command the keys run, a shortcut of the
/// system — and the binding is written; what cannot be a binding is refused before anything is committed.
#[gpui_kit::test]
fn ag3_ag6_notes_name_conflicts_and_refusals_say_why(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let conflict = call(
        &running,
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "cmd-shift-a"}),
    )
    .unwrap();
    let notes = conflict["notes"].as_array().unwrap();
    assert!(
        notes
            .iter()
            .any(|note| note.as_str().unwrap().contains("ui.find-action")),
        "{conflict}"
    );
    let system = call(
        &running,
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "cmd-h"}),
    )
    .unwrap();
    assert!(
        system["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|note| note.as_str().unwrap().contains("HideApplication")),
        "{system}"
    );
    let before = history(&running);
    let written = std::fs::read_to_string(profile.keymap()).unwrap();
    let refusals = [
        (
            "keymap.bind",
            json!({"command": "no.such", "keys": "f5"}),
            "commands.unknown",
        ),
        (
            "keymap.bind",
            json!({"command": "editor.open-file", "keys": "f5"}),
            "keymap.not-an-action",
        ),
        (
            "keymap.bind",
            json!({"command": "editor.duplicate-line", "keys": "cmd-"}),
            "keymap.invalid-keys",
        ),
        (
            "keymap.bind",
            json!({"command": "editor.duplicate-line", "keys": "f5", "context": "editor &&"}),
            "conditions.syntax",
        ),
        (
            "keymap.unbind",
            json!({"command": "editor.duplicate-line", "keys": "f12"}),
            "keymap.invalid-keys",
        ),
        (
            "keymap.unbind",
            json!({"command": "no.such", "keys": "f5"}),
            "commands.unknown",
        ),
    ];
    for (method, params, code) in refusals {
        let refused = call(&running, method, params.clone()).unwrap_err();
        assert_eq!(refused.code, code, "{method} {params}: {refused}");
    }
    assert_eq!(std::fs::read_to_string(profile.keymap()).unwrap(), written);
    assert_eq!(history(&running), before, "nothing was committed");
    // A file with an error is not changed: its error is the answer.
    write(&profile.keymap(), "[[bindings]]\ncommand = 5\n");
    let refused = call(
        &running,
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "f5"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "keymap.invalid-file", "{refused}");
    assert_eq!(
        std::fs::read_to_string(profile.keymap()).unwrap(),
        "[[bindings]]\ncommand = 5\n"
    );
}

/// AG-5 (docs/decisions/0097, section 5): keys for a command only a person runs are written only when the person would
/// press them for nothing else — with Cmd or Ctrl, free, not the system's; pressed, the command is the person's own.
#[gpui_kit::test]
fn ag5_keys_for_a_closed_command_are_only_keys_pressed_for_nothing_else(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    for keys in ["e", "shift-e", "alt-e", "cmd-shift-a", "cmd-h", "cmd-k"] {
        let refused = call(
            &running,
            "keymap.bind",
            json!({"command": "app.trust-project", "keys": keys}),
        )
        .unwrap_err();
        assert_eq!(refused.code, "keymap.invalid-keys", "{keys}: {refused}");
    }
    assert!(
        !profile.keymap().exists()
            || !std::fs::read_to_string(profile.keymap())
                .unwrap()
                .contains("trust")
    );
    let bound = call(
        &running,
        "keymap.bind",
        json!({"command": "app.trust-project", "keys": "ctrl-alt-shift-9"}),
    )
    .unwrap();
    assert_eq!(bound["keys"][0]["keys"], "ctrl-alt-shift-9", "{bound}");
    // The agent still may not run it.
    let refused = call(
        &running,
        "commands.execute",
        json!({"command": "app.trust-project"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "control.person-only");
    assert!(running.trust_question().is_none());
}

/// The status of a third-party plugin of the project, the global one first.
pub(crate) fn status(
    running: &Running,
    id: &str,
) -> Option<webcyclone_plugin_host::lifecycle::PluginStatus> {
    let mut statuses: Vec<_> = running
        .app
        .plugins
        .statuses()
        .into_iter()
        .filter(|status| status.id == id)
        .collect();
    statuses.sort_by_key(|status| status.origin);
    statuses.into_iter().next()
}

pub(crate) fn registered(running: &Running, id: &str) {
    settle_until(running, &format!("{id} registered"), |running| {
        running.app.registry.plugin(id).is_some()
    });
}

/// Runs a command as an agent and waits until the plugin said `said`.
fn said_after(running: &Running, command: &str, said: &str) {
    call(running, "commands.execute", json!({"command": command})).unwrap();
    settle_until(running, &format!("{said:?} said"), |running| {
        notifications_said(running).iter().any(|text| text == said)
    });
}

/// AG-3, AG-5, AG-6: `plugins.create` writes the template of the SDK with the id and the name of the agent into the
/// folder of the global plugins: one change; every project registers it at once, its command runs, nothing is granted.
/// A folder that is there is not touched, an id or a name the core would not take is refused before anything is
/// written.
#[gpui_kit::test]
fn ag3_ag5_ag6_a_plugin_is_created_from_the_template_and_runs(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    first_frame(&running);
    let created = call(
        &running,
        "plugins.create",
        json!({"id": "acme.word-count", "name": "Word Count"}),
    )
    .unwrap();
    let folder = profile.plugins().join("acme.word-count");
    assert_eq!(created["folder"], json!(folder.display().to_string()));
    assert_eq!(
        created["files"],
        json!([
            "plugin.toml",
            "src/main.ts",
            "strings/en.toml",
            "tsconfig.json",
            "webcyclone.d.ts"
        ])
    );
    assert!(created["change"].is_string(), "{created}");
    let manifest = std::fs::read_to_string(folder.join("plugin.toml")).unwrap();
    assert!(manifest.contains("id = \"acme.word-count\""), "{manifest}");
    registered(&running, "acme.word-count");
    let created_status = status(&running, "acme.word-count").unwrap();
    assert!(!created_status.frozen);
    assert_eq!(
        created_status.granted.unwrap_or_default(),
        Default::default(),
        "nothing granted"
    );
    let list = call(
        &running,
        "commands.list",
        json!({"plugin": "acme.word-count"}),
    )
    .unwrap();
    assert_eq!(
        list["commands"][0]["title"], "Word Count: Say Hello",
        "{list}"
    );
    said_after(&running, "acme.word-count.hello", "Hello from Word Count");
    assert_eq!(
        history(&running)[0],
        "agent test-agent created the plugin acme.word-count"
    );

    let written = std::fs::read_to_string(folder.join("src/main.ts")).unwrap();
    let before = history(&running);
    let refusals = [
        (json!({"id": "acme.word-count"}), "plugin.exists"),
        (json!({"id": "Acme.x"}), "plugin.invalid-id"),
        (json!({"id": "acme"}), "plugin.short-id"),
        (json!({"id": "ui.helper"}), "plugin.reserved-id"),
        (json!({"id": "lsp-x.helper"}), "plugin.reserved-id"),
        (
            json!({"id": "acme.other", "name": "WebCyclone Helper"}),
            "plugin.invalid-name",
        ),
        (
            json!({"id": "acme.other", "name": "two\nlines"}),
            "plugin.invalid-name",
        ),
    ];
    for (params, code) in refusals {
        let refused = call(&running, "plugins.create", params.clone()).unwrap_err();
        assert_eq!(refused.code, code, "{params}: {refused}");
    }
    assert_eq!(
        std::fs::read_to_string(folder.join("src/main.ts")).unwrap(),
        written
    );
    assert!(!profile.plugins().join("acme.other").exists());
    assert_eq!(history(&running), before, "nothing was committed");
}

/// AG-3, AG-4, AG-5 (item 8 of the step): the agent edits the files of its plugin itself, commits them, reloads the
/// plugin, and its new command runs; the rollback takes the command away and then the plugin. A `plugin.toml` that asks
/// for a new permission leaves the plugin waiting for the person: the person is asked, the agent sees
/// `waits-for-permissions`, and no method of any face answers for the person.
#[gpui_kit::test]
fn ag3_ag4_ag5_an_agent_edits_its_plugin_commits_reloads_and_rolls_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    first_frame(&running);
    let created = call(&running, "plugins.create", json!({"id": "acme.count"})).unwrap();
    let mark = created["change"].as_str().unwrap().to_owned();
    registered(&running, "acme.count");
    let folder = profile.plugins().join("acme.count");
    let manifest = std::fs::read_to_string(folder.join("plugin.toml")).unwrap();
    let edited = format!(
        "{manifest}\n[[command]]\nid = \"acme.count.count\"\ntitle-key = \"commands.count\"\n\n\
         [[notification]]\nid = \"acme.count.counted\"\nseverity = \"information\"\ntext-key = \"notifications.counted\"\n"
    );
    write(&folder.join("plugin.toml"), &edited);
    let strings = std::fs::read_to_string(folder.join("strings/en.toml")).unwrap();
    let strings = strings
        .replace("[commands]\n", "[commands]\ncount = \"Count\"\n")
        .replace(
            "[notifications]\n",
            "[notifications]\ncounted = \"Counted 3\"\n",
        );
    write(&folder.join("strings/en.toml"), &strings);
    let main = std::fs::read_to_string(folder.join("src/main.ts")).unwrap().replace(
        "      if (command === \"acme.count.hello\") {",
        "      if (command === \"acme.count.count\") {\n        notifications.show(\"acme.count.counted\", []);\n      }\n      if (command === \"acme.count.hello\") {",
    );
    write(&folder.join("src/main.ts"), &main);
    let committed = call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.count", "message": "a command that counts"}),
    )
    .unwrap();
    assert_eq!(
        committed["paths"],
        json!([
            "plugins/acme.count/plugin.toml",
            "plugins/acme.count/src/main.ts",
            "plugins/acme.count/strings/en.toml"
        ])
    );
    let reloaded = call(&running, "plugins.reload", json!({"plugin": "acme.count"})).unwrap();
    assert_eq!(reloaded["plugin"]["id"], "acme.count", "{reloaded}");
    assert!(reloaded.get("change").is_none());
    said_after(&running, "acme.count.count", "Counted 3");

    // Asks for more: the person is asked, the agent waits.
    write(
        &folder.join("plugin.toml"),
        &format!("{edited}\n[permissions]\nclipboard = [\"read\"]\n"),
    );
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.count", "message": "read the clipboard"}),
    )
    .unwrap();
    let waiting = call(&running, "plugins.reload", json!({"plugin": "acme.count"})).unwrap();
    // It runs with what was granted; the new permission waits for the person.
    assert_eq!(waiting["plugin"]["asking"], true, "{waiting}");
    assert_eq!(
        waiting["plugin"]["permissions"],
        json!([{"text": "Read the clipboard", "granted": false, "new": true, "dangerous": false}]),
        "{waiting}"
    );
    settle_until(&running, "the person is asked", |running| {
        running
            .app
            .services
            .notifications
            .shown("en")
            .iter()
            .any(|shown| shown.id == webcyclone_app::PLUGINS_ASK)
    });
    // A plugin that asks before a person ever answered for it waits, and runs no line.
    let asker = profile.plugins().join("acme.asker");
    write(
        &asker.join("plugin.toml"),
        &format!(
            "{}\n[permissions]\nsecrets = true\n",
            PICK.replace("acme.pick", "acme.asker")
        ),
    );
    write(
        &asker.join("strings/en.toml"),
        "name = \"Asker\"\ncolor = \"c\"\nred = \"r\"\nblue = \"b\"\n",
    );
    write(&asker.join("src/main.ts"), "export default {};\n");
    call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.asker", "message": "a plugin that asks"}),
    )
    .unwrap();
    settle_until(&running, "acme.asker found", |running| {
        status(running, "acme.asker").is_some()
    });
    let asker_state = call(&running, "plugins.reload", json!({"plugin": "acme.asker"})).unwrap();
    assert_eq!(
        asker_state["plugin"]["state"], "waits-for-permissions",
        "{asker_state}"
    );
    assert!(
        running.app.registry.plugin("acme.asker").is_none(),
        "not registered"
    );
    for method in webcyclone_app::control::handlers().methods() {
        let name = method.name;
        assert!(
            !["permission", "grant", "answer", "trust", "enable"]
                .iter()
                .any(|word| name.contains(word)),
            "{name} would answer for the person"
        );
    }

    // Everything since the creation, then the creation.
    call(&running, "changes.rollback", json!({"since": mark})).unwrap();
    call(&running, "plugins.reload", json!({"plugin": "acme.count"})).unwrap();
    registered(&running, "acme.count");
    let refused = call(
        &running,
        "commands.execute",
        json!({"command": "acme.count.count"}),
    )
    .unwrap_err();
    assert_eq!(
        refused.code, "commands.unknown",
        "the command is gone: {refused}"
    );
    said_after(&running, "acme.count.hello", "Hello from acme.count");
    call(&running, "changes.rollback", json!({"change": mark})).unwrap();
    assert!(!folder.exists());
    settle_until(&running, "acme.count gone", |running| {
        status(running, "acme.count").is_none()
    });
}

/// AG-3, AG-4, PL-21: an agent freezes a global plugin and unfreezes it, each one change of `frozen/`; the rollbacks
/// bring the snapshot back and take it away again. A plugin of the project is refused (`control.project-plugin`), a
/// built-in one and an unknown id too; a reload of a plugin of a project that is not trusted is not now.
#[gpui_kit::test]
fn ag3_ag4_pl21_freeze_and_unfreeze_are_changes_and_roll_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let project_plugin = profile.project().join(".webcyclone/plugins/acme.mine");
    std::fs::create_dir_all(project_plugin.join("strings")).unwrap();
    std::fs::create_dir_all(project_plugin.join("src")).unwrap();
    running.write(
        ".webcyclone/plugins/acme.mine/strings/en.toml",
        "name = \"Mine\"\ncolor = \"c\"\nred = \"r\"\nblue = \"b\"\n",
    );
    running.write(
        ".webcyclone/plugins/acme.mine/src/main.ts",
        "export default {};\n",
    );
    running.write(
        ".webcyclone/plugins/acme.mine/plugin.toml",
        &PICK.replace("acme.pick", "acme.mine"),
    );
    first_frame(&running);
    call(&running, "plugins.create", json!({"id": "acme.frost"})).unwrap();
    registered(&running, "acme.frost");
    let snapshot = profile.plugins().join("acme.frost/frozen");

    let frozen = call(&running, "plugins.freeze", json!({"plugin": "acme.frost"})).unwrap();
    assert_eq!(frozen["plugin"]["frozen"], true, "{frozen}");
    let freeze = frozen["change"].as_str().unwrap().to_owned();
    assert!(snapshot.join("frozen.toml").exists());
    let thawed = call(
        &running,
        "plugins.unfreeze",
        json!({"plugin": "acme.frost"}),
    )
    .unwrap();
    assert_eq!(thawed["plugin"]["frozen"], false, "{thawed}");
    assert!(!snapshot.exists());
    let listed = history(&running);
    assert_eq!(
        &listed[..2],
        [
            "agent test-agent unfroze the plugin acme.frost",
            "agent test-agent froze the plugin acme.frost"
        ],
        "{listed:?}"
    );
    call(&running, "changes.rollback", json!({})).unwrap();
    assert!(snapshot.join("frozen.toml").exists(), "frozen again");
    settle_until(&running, "acme.frost frozen", |running| {
        status(running, "acme.frost").is_some_and(|status| status.frozen)
    });
    call(&running, "changes.rollback", json!({"change": freeze})).unwrap();
    assert!(!snapshot.exists(), "a draft again");
    settle_until(&running, "acme.frost a draft", |running| {
        status(running, "acme.frost").is_some_and(|status| !status.frozen)
    });

    settle_until(&running, "acme.mine found", |running| {
        status(running, "acme.mine").is_some()
    });
    let refusals = [
        ("plugins.freeze", "acme.mine", "control.project-plugin"),
        ("plugins.unfreeze", "acme.mine", "control.project-plugin"),
        ("plugins.reload", "acme.mine", "plugin.not-now"),
        ("plugins.freeze", "git", "plugin.built-in"),
        ("plugins.reload", "themes", "plugin.built-in"),
        ("plugins.freeze", "acme.none", "plugin.not-found"),
        ("plugins.unfreeze", "acme.frost", "plugin.not-frozen"),
    ];
    for (method, plugin, code) in refusals {
        let refused = call(&running, method, json!({"plugin": plugin})).unwrap_err();
        assert_eq!(refused.code, code, "{method} {plugin}: {refused}");
    }
    assert!(!project_plugin.join("frozen").exists());
}

/// AG-3, AG-6: a reload of a plugin whose code was loaded answers when the new code is loaded, or with its error and
/// the place — what an agent fixes next.
#[gpui_kit::test]
fn ag3_ag6_a_reload_answers_the_error_of_the_new_code(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    first_frame(&running);
    call(&running, "plugins.create", json!({"id": "acme.typo"})).unwrap();
    registered(&running, "acme.typo");
    said_after(&running, "acme.typo.hello", "Hello from acme.typo");
    let main = profile.plugins().join("acme.typo/src/main.ts");
    let text = std::fs::read_to_string(&main).unwrap();
    write(
        &main,
        &text.replace("export default {", "export default {{"),
    );
    let reloaded = call(&running, "plugins.reload", json!({"plugin": "acme.typo"})).unwrap();
    let plugin = &reloaded["plugin"];
    let failed = plugin["state"] == "failed" || !plugin["problems"].as_array().unwrap().is_empty();
    assert!(failed, "{reloaded}");
    let error = if plugin["state"] == "failed" {
        &plugin["error"]
    } else {
        &plugin["problems"][0]
    };
    assert_eq!(error["source"]["path"], "src/main.ts", "{reloaded}");
}

/// The notification of the changes of agents on the screen, if any.
fn agent_changed(running: &Running) -> Option<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown
        .filter(|shown| shown.id == agent_changes::AGENT_CHANGED)
        .map(|shown| shown.text)
        .next()
}

/// AG-4, UI-1 (item 9 of the step): the person sees every change an agent makes with the methods of step 5, a series
/// as one notification; its Undo takes all of them back as the person — the settings, the keymap, the plugin.
#[gpui_kit::test]
fn ag4_ui1_a_series_of_changes_is_one_notification_and_undo_takes_all_back(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, |_| {});
    let settings = std::fs::read_to_string(profile.settings()).unwrap();
    call(
        &running,
        "settings.set",
        json!({"key": "editor.autosave", "value": true}),
    )
    .unwrap();
    assert_eq!(
        agent_changed(&running).as_deref(),
        Some("test-agent changed the settings or plugins: set editor.autosave to true")
    );
    call(
        &running,
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "ctrl-alt-shift-d"}),
    )
    .unwrap();
    call(&running, "plugins.create", json!({"id": "acme.series"})).unwrap();
    assert_eq!(
        agent_changed(&running).as_deref(),
        Some(
            "test-agent made 3 changes to the settings or plugins, the last: created the plugin \
             acme.series"
        )
    );
    running.execute(agent_changes::UNDO_AGENT_CHANGES, Vec::new());
    // The end of the rollback, which the person is told, not its first file (item 10 of the fixes of review A).
    settle_until(&running, "undone", |running| {
        let shown = running.app.services.notifications.shown("en").into_iter();
        let told = shown
            .into_iter()
            .any(|shown| shown.id == agent_changes::AGENT_CHANGES_ROLLED_BACK);
        told && !profile.plugins().join("acme.series").exists()
    });
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        settings
    );
    assert!(
        !profile.keymap().exists()
            || !std::fs::read_to_string(profile.keymap())
                .unwrap()
                .contains("ctrl-alt-shift-d")
    );
    assert_eq!(
        history(&running)[0].split(' ').next(),
        Some("rollback"),
        "{:?}",
        history(&running)
    );
}

/// AG-3 (item 10): two projects are open: a command runs in the one the call names, and a setting of the user is the
/// same file for both.
#[gpui_kit::test]
fn ag3_with_two_projects_a_command_runs_in_the_one_named(cx: &mut TestAppContext) {
    let (profile, first) = start(cx, |_| {});
    let other = profile.of_the_same_user();
    let second = other.open_in(&first);
    second.open_file(FILE);
    let deadline = Instant::now() + Duration::from_secs(60);
    let (in_second, _cancel) = agent_call_until(&second, deadline);
    call_as(
        &first,
        "commands.execute",
        json!({"command": "editor.duplicate-line"}),
        in_second,
    )
    .unwrap();
    second.settle();
    assert_eq!(text_of_file(&second), "let a;\nlet a;\n");
    assert!(first.tab(FILE).is_none(), "nothing in the first project");
    let (in_first, _cancel) = agent_call_until(&first, deadline);
    let refused = call_as(
        &first,
        "commands.execute",
        json!({"command": "editor.duplicate-line"}),
        in_first,
    )
    .unwrap_err();
    assert_eq!(
        refused.code, "commands.unavailable",
        "no editor there: {refused}"
    );
    let (in_second, _cancel) = agent_call_until(&second, deadline);
    call_as(
        &first,
        "settings.set",
        json!({"key": "editor.autosave", "value": true}),
        in_second,
    )
    .unwrap();
    // Every project has read the file when the change answers (item 8 of the fixes of review A).
    assert_eq!(
        first.setting("editor.autosave"),
        true.into(),
        "one file of the user"
    );
}

/// AR-4, AG-4 (item 10, the lesson of docs/decisions/0066): after a series of changes of every kind the application
/// rests — no look at the folders of the plugins, no commit, no notification comes while nothing happens.
#[gpui_kit::test]
fn ar4_ag4_after_a_series_of_changes_nothing_wakes(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    first_frame(&running);
    call(
        &running,
        "settings.set",
        json!({"key": "editor.autosave", "value": true}),
    )
    .unwrap();
    call(
        &running,
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "ctrl-alt-shift-d"}),
    )
    .unwrap();
    call(&running, "plugins.create", json!({"id": "acme.rest"})).unwrap();
    registered(&running, "acme.rest");
    call(&running, "plugins.freeze", json!({"plugin": "acme.rest"})).unwrap();
    call(
        &running,
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
    )
    .unwrap();
    for _ in 0..20 {
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    let looks = running.app.plugins.looks_at_folders();
    let changes = history(&running);
    let said = notifications_said(&running).len();
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(1500) {
        running.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        running.app.plugins.looks_at_folders(),
        looks,
        "a look at the folders"
    );
    assert_eq!(history(&running), changes, "a commit");
    assert_eq!(notifications_said(&running).len(), said, "a notification");
}

/// AR-4, AG-4 (item 10): every method that writes does nothing for a call past its deadline: nothing written, nothing
/// committed.
#[gpui_kit::test]
fn ar4_a_call_past_its_deadline_writes_nothing_in_any_method(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    call(&running, "plugins.create", json!({"id": "acme.late"})).unwrap();
    registered(&running, "acme.late");
    let before = history(&running);
    let settings = std::fs::read_to_string(profile.settings()).unwrap();
    let late = [
        (
            "settings.set",
            json!({"key": "editor.autosave", "value": true}),
        ),
        ("settings.reset", json!({"key": "editor.autosave"})),
        (
            "keymap.bind",
            json!({"command": "editor.duplicate-line", "keys": "f5"}),
        ),
        (
            "keymap.unbind",
            json!({"command": "editor.duplicate-line", "keys": "cmd-d"}),
        ),
        ("plugins.create", json!({"id": "acme.never"})),
        ("plugins.freeze", json!({"plugin": "acme.late"})),
    ];
    for (method, params) in late {
        let (expired, _cancel) =
            agent_call_until(&running, Instant::now() - Duration::from_millis(1));
        let refused = call_as(&running, method, params, expired).unwrap_err();
        assert_eq!(refused.code, "control.cancelled", "{method}: {refused}");
    }
    assert_eq!(
        std::fs::read_to_string(profile.settings()).unwrap(),
        settings
    );
    assert!(!profile.keymap().exists());
    assert!(!profile.plugins().join("acme.never").exists());
    assert!(!profile.plugins().join("acme.late/frozen").exists());
    assert_eq!(history(&running), before, "nothing was committed");
}

/// AG-5, REL-1 (item 10, a race of two calls): two creations of one plugin asked at once — one makes it, the other is
/// `plugin.exists` and touches nothing; the queue of the repository orders them.
#[gpui_kit::test]
fn rel1_two_creations_at_once_make_one_plugin(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |_| {});
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get("plugins.create").unwrap();
    let Run::Long(run) = &handler.run else {
        panic!("plugins.create runs long")
    };
    let pendings: Vec<_> = (0..2)
        .map(|_| {
            let input = (handler.read)(json!({"id": "acme.twice"})).unwrap();
            // The call stays open while it is awaited: a dropped `Cancel` cancels it.
            let (agent, cancel) =
                agent_call_until(&running, Instant::now() + Duration::from_secs(60));
            (
                running.cx.borrow().update(|cx| run(cx, agent, input)),
                cancel,
            )
        })
        .collect();
    let answers: Vec<_> = pendings
        .into_iter()
        .map(|(pending, _cancel)| {
            wait(&running, pending)
                .map(|_| ())
                .map_err(|error| error.code)
        })
        .collect();
    let made = answers.iter().filter(|answer| answer.is_ok()).count();
    assert_eq!(made, 1, "{answers:?}");
    assert!(
        answers.contains(&Err("plugin.exists".to_owned())),
        "{answers:?}"
    );
    assert!(profile.plugins().join("acme.twice/plugin.toml").exists());
}
