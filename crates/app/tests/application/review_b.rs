//! Review B of stage 5 (the documentation and the API through the eyes of an agent without the sources,
//! docs/plans/stage-5/review-b.md): what the runs of a reader agent met that a test against the running application
//! can say. Each test fails now and is ignored with the finding; the station that mends it removes the `ignore`.

use std::{
    cell::RefCell,
    collections::BTreeSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_control_api::Run;

use crate::control_actions::{agent_call_until, call, settle_until, start, write};

fn repository() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    dir.ancestors()
        .nth(2)
        .expect("crates/app is two levels down")
        .to_owned()
}

/// A global plugin with one command that logs, and `permissions` as given.
fn plugin(config: &Path, id: &str, permissions: &str) {
    let folder = config.join("plugins").join(id);
    write(
        &folder.join("plugin.toml"),
        &format!(
            "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\nimplementation = \
             \"ts\"\nmain = \"src/main.ts\"\n{permissions}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n"
        ),
    );
    write(
        &folder.join("strings/en.toml"),
        "name = \"Review\"\ngo = \"Review: Go\"\n",
    );
    write(
        &folder.join("src/main.ts"),
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run() { console.log(\"went\"); } } } satisfies Plugin;\n",
    );
}

fn registered(id: &'static str) -> impl Fn(&crate::support::Running) -> bool {
    move |running| running.app.registry.plugin(id).is_some()
}

/// AG-2, AG-7 (review B): the examples of methods.md name settings an agent finds in `settings.list`. The examples of
/// `settings.list`, `settings.set`, `settings.reset` and `changes.list` are built on `editor.font-size`, which no
/// setting of WebCyclone is: an agent that tries the example of `settings.set` gets `settings.unknown`.
#[gpui_kit::test]
fn ag2_ag7_the_settings_the_examples_of_methods_name_exist(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    let listed = call(&running, "settings.list", json!({})).unwrap();
    let keys: BTreeSet<String> = listed["settings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|setting| setting["key"].as_str().map(str::to_owned))
        .collect();
    let page = std::fs::read_to_string(repository().join("docs/agent/methods.md")).unwrap();
    let namespaces = [
        "editor.",
        "ui.",
        "app.",
        "git.",
        "lsp.",
        "terminal.",
        "npm.",
        "themes.",
    ];
    let mut missing = Vec::new();
    for (number, line) in page.lines().enumerate() {
        let named = ["\"key\":", "\"subject\":"]
            .iter()
            .filter_map(|field| line.split(field).nth(1))
            .filter_map(|rest| rest.split('"').nth(1));
        for key in named {
            let is_setting = namespaces
                .iter()
                .any(|namespace| key.starts_with(namespace))
                && !key.contains(' ');
            if is_setting && !keys.contains(key) {
                missing.push(format!("methods.md:{}: `{key}`", number + 1));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "settings that the examples of methods.md name and settings.list does not have:\n{}\nthe settings: {keys:?}",
        missing.join("\n")
    );
}

/// AG-6 (review B): the code of a third-party plugin waits for the first frame of the window of its project (PL-3). A
/// window that the screen does not draw — covered, on another Space, the display asleep — never opens that gate, and
/// every command of a plugin an agent runs meanwhile ends in `call.timeout` "the handler did not answer within 5000
/// ms … do less work in the handler": the code never started. Three readers of the review spent 10–15 calls each on
/// it, made a plugin from the template to compare, and told the person to restart WebCyclone. The refusal should say
/// that the code waits for the window, not blame the handler.
#[gpui_kit::test]
#[ignore = "review B: a plugin waiting for the first frame of its window is refused as a handler too slow"]
fn ag6_a_command_whose_plugin_waits_for_the_window_is_not_refused_as_a_slow_handler(
    cx: &mut TestAppContext,
) {
    let (_profile, running) = start(cx, |config| plugin(config, "acme.wait", ""));
    settle_until(&running, "acme.wait registered", registered("acme.wait"));
    // No frame is drawn: the window is not on the screen. The call runs while the clock of the test goes on, so that
    // its limit comes.
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get("commands.execute").unwrap();
    let input = (handler.read)(json!({"command": "acme.wait.go"})).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let (agent_call, _cancel) = agent_call_until(&running, deadline);
    let Run::Long(run) = &handler.run else {
        panic!("commands.execute waits for the command")
    };
    let pending = running.cx.borrow().update(|cx| run(cx, agent_call, input));
    let answer = Rc::new(RefCell::new(None));
    let put = answer.clone();
    running.cx.borrow().update(|cx| {
        cx.spawn(async move |_| *put.borrow_mut() = Some(pending.await))
            .detach();
    });
    settle_until(&running, "the answer of commands.execute", |_| {
        answer.borrow().is_some()
    });
    let answered = answer.borrow_mut().take().unwrap();
    let refused = answered
        .err()
        .expect("the code of the plugin cannot run before the first frame");
    let words = format!("{} {} {}", refused.message, refused.expected, refused.fix);
    assert!(
        !words.contains("do less work") && words.contains("window"),
        "the refusal blames the handler instead of saying that the code waits for the window: {refused}"
    );
}

/// AG-6 (review B): a command of a plugin that waits for the person's answer about its permissions is refused as
/// `commands.unknown` "there is no such command" with the fix "correct the id or enable the plugin" — the id is right
/// and an agent cannot enable anything. The refusal should say that the plugin waits for permissions and what to tell
/// the person, as `plugins.list` does.
#[gpui_kit::test]
fn ag6_a_command_of_a_plugin_that_waits_for_permissions_says_so(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |config| {
        plugin(
            config,
            "acme.asks",
            "\n[permissions]\nprocesses = [\"git\"]\n",
        )
    });
    settle_until(&running, "acme.asks waits", |running| {
        running
            .app
            .plugins
            .statuses()
            .iter()
            .any(|status| status.id == "acme.asks" && status.asking.is_some())
    });
    let refused = call(
        &running,
        "commands.execute",
        json!({"command": "acme.asks.go"}),
    )
    .expect_err("its code does not run before the person answers");
    let words = format!("{} {} {}", refused.message, refused.expected, refused.fix);
    assert!(
        words.contains("permission"),
        "the refusal does not say that the plugin waits for the person's permissions: {refused}"
    );
}

/// AG-4 (review B): every change of an agent rolls back with one call. An agent that edits the files of its plugin and
/// runs a command before `changes.commit` — the natural loop of a reader: save, reload, run, read the log — finds its
/// edit committed by `commands.execute` as "Edits found", which is the person's: `changes.rollback` with `since` then
/// refuses its earlier changes of that file (`changes.rollback-conflict`) and cannot roll back the found edit. The edit
/// of an agent in the folder of the plugin it made should stay the agent's, or the command should refuse until it
/// is committed.
#[gpui_kit::test]
#[ignore = "review B: commands.execute commits an agent's own uncommitted plugin edit as the person's; rollback fails"]
fn ag4_an_agents_edit_of_its_plugin_before_its_commit_rolls_back_with_the_rest(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, |_| {});
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    let before = call(&running, "changes.list", json!({})).unwrap()["changes"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &running,
        "plugins.create",
        json!({"id": "acme.mine", "name": "Mine"}),
    )
    .unwrap();
    let folder = profile.plugins().join("acme.mine");
    settle_until(&running, "acme.mine registered", registered("acme.mine"));
    // The agent's edit, saved, not committed yet; then its command, as a reader checks it.
    let main = folder.join("src/main.ts");
    let text = std::fs::read_to_string(&main).unwrap();
    write(&main, &format!("{text}\n// the agent's edit\n"));
    let _ = call(
        &running,
        "commands.execute",
        json!({"command": "acme.mine.hello"}),
    );
    let _ = call(
        &running,
        "changes.commit",
        json!({"plugin": "acme.mine", "message": "mine"}),
    );
    let history = call(&running, "changes.list", json!({})).unwrap();
    let rolled = call(&running, "changes.rollback", json!({"since": before}));
    let found: Vec<&Value> = history["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|change| change["kind"] == "found")
        .collect();
    assert!(
        rolled.is_ok() && !folder.exists(),
        "one rollback does not take back what the agent did: {rolled:?}; the plugin is still there: {}; the \
         agent's own edit was committed as found: {found:?}",
        folder.exists()
    );
}

/// The identifiers an example of a method names, by the fields that lead to each (`error.code`), walked through the
/// whole value.
fn named_in(value: &Value, fields: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                let fields = match fields {
                    "" => key.clone(),
                    _ => format!("{fields}.{key}"),
                };
                named_in(value, &fields, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                named_in(item, fields, found);
            }
        }
        Value::String(text) => found.push((fields.to_owned(), text.clone())),
        _ => {}
    }
}

/// AG-2, AG-7 (review B of stage 5, finding B6, its class): every identifier the example of a method names — in the
/// data of the table of methods, which methods.md, the help of `ctl` and the tools of MCP show — is one an agent
/// finds in this WebCyclone: a setting and a prefix of settings of `settings.list`, a command of the core or of a
/// built-in plugin of `commands.list`, a plugin that is not the made-up third-party one of the examples (`acme.…`),
/// keys that parse, an error code of errors.md, a page of the documentation, a method of the table. An example that
/// an agent copies does not end in `settings.unknown`.
#[gpui_kit::test]
fn ag2_ag7_every_identifier_of_the_examples_of_methods_exists(cx: &mut TestAppContext) {
    let (_profile, running) = start(cx, |_| {});
    let listed = call(&running, "settings.list", json!({})).unwrap();
    let settings: BTreeSet<String> = listed["settings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|setting| setting["key"].as_str().map(str::to_owned))
        .collect();
    let commands: BTreeSet<String> = running
        .app
        .registry
        .all::<webcyclone_core::api::commands::Command>()
        .iter()
        .map(|entry| entry.value.id.clone())
        .collect();
    let codes: BTreeSet<&str> = webcyclone_control_api::codes::every()
        .iter()
        .map(|explained| explained.code)
        .collect();
    let made_up = |id: &str| id.starts_with("acme.");
    let mut missing = Vec::new();
    let mut checked = 0;
    for method in webcyclone_control_api::table::answering() {
        let example = &method.example;
        let mut named = Vec::new();
        for (part, text) in [
            ("input", example.input.to_owned()),
            ("answer", example.answer()),
        ] {
            let value: Value = serde_json::from_str(&text).unwrap();
            let mut here = Vec::new();
            named_in(&value, "", &mut here);
            named.extend(here.into_iter().map(|(field, id)| (part, field, id)));
        }
        for (part, fields, id) in named {
            let is_settings = method.name.starts_with("settings.");
            let (parent, field) = fields.rsplit_once('.').unwrap_or(("", fields.as_str()));
            let of_an_error = ["error", "last_error", "problems"]
                .iter()
                .any(|name| parent == *name || parent.ends_with(&format!(".{name}")));
            // A word of a line of the history that names a setting: `set ui.double-tap-interval to 400`.
            let unknown_in_subject = || {
                id.split_whitespace().find(|word| {
                    let namespace = word.split_once('.').map(|(namespace, _)| namespace);
                    namespace.is_some_and(|namespace| {
                        settings
                            .iter()
                            .any(|key| key.starts_with(&format!("{namespace}.")))
                    }) && !settings.contains(*word)
                        && !commands.contains(*word)
                })
            };
            let problem = match field {
                "subject" => unknown_in_subject().map(|_| "a line that names no setting"),
                "key" if is_settings => (!settings.contains(&id)).then_some("no such setting"),
                "prefix" if is_settings => (!settings.iter().any(|key| key.starts_with(&id)))
                    .then_some("no setting starts so"),
                "command" | "id"
                    if method.name.starts_with("commands.")
                        || method.name.starts_with("keymap.") =>
                {
                    (!made_up(&id) && !commands.contains(&id)).then_some("no such command")
                }
                "plugin" => (!made_up(&id) && running.app.registry.plugin(&id).is_none())
                    .then_some("no such plugin"),
                "keys" => webcyclone_core::Keys::parse(&id)
                    .err()
                    .map(|_| "keys that do not parse"),
                "code" if of_an_error => {
                    (!codes.contains(id.as_str())).then_some("no such error code")
                }
                "path" if method.name.starts_with("docs.") => {
                    webcyclone_control_api::documentation::file(&id)
                        .is_none()
                        .then_some("no such page")
                }
                "method" => webcyclone_control_api::table::find(&id)
                    .is_none()
                    .then_some("no such method"),
                _ => continue,
            };
            checked += 1;
            if let Some(problem) = problem {
                missing.push(format!(
                    "{} {part}: `{fields}` = `{id}`: {problem}",
                    method.name
                ));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "identifiers of the examples of methods an agent does not find:\n{}",
        missing.join("\n")
    );
    assert!(
        checked > 30,
        "the examples name identifiers: {checked} checked"
    );
}
