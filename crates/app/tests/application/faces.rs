//! Every method of the control API that answers, through the three faces of the running application (AG-1: the debt
//! of steps 5–8 of stage 5): the socket, `webcyclone ctl` and the bridge of MCP of the binary, on the base of step 4
//! (`tests/control_calls/mod.rs`, docs/decisions/0096). A method that reads answers the same by each face; a method
//! that writes leaves the same trace by each — its commit named after the agent of that face, the notification of the
//! person — and the next face rolls it back; each method is refused with one code by each face. [`THROUGH`] names the
//! tests of each method, and a test fails while a method that answers is not there.
//!
//! Nothing here sleeps or polls: the base waits for the next job of the server or the answer; [`Faces::until`] for the
//! next change of a status of a plugin or of a notification.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

use futures_lite::future;
use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_app::agent_changes;
use webcyclone_control_api::table;
use webcyclone_core::{Paths, api::notifications::Notifications as _};

use crate::{
    control_calls::{Api, Face, api_with},
    support::{FILE, Profile, Running},
};

/// The tests of each method that answers through the three faces — the one place that says which (task "Three faces",
/// item 2). Together they call the method by each face once with an answer (`faces`, `acts` or `writes`) and once
/// with a refusal (`refused`, or `faces` with `unwrap_err`/`expect_err`), the name of the method written as the
/// first argument of the call. A method that answers and is not here fails
/// `ag1_qa1_every_method_that_answers_has_its_tests_through_the_three_faces`.
pub const THROUGH: &[(&str, &[&str])] = &[
    (
        "app.info",
        &[
            "control_calls::ag1_a_method_of_the_running_application_answers_through_the_three_faces",
            "faces::ag1_ag2_what_reads_answers_alike_by_each_face",
        ],
    ),
    (
        "documents.list",
        &[
            "reading::ag2_ag1_the_open_documents_their_selection_and_their_texts_by_each_face",
            "faces::ag1_ag2_what_reads_answers_alike_by_each_face",
        ],
    ),
    (
        "documents.text",
        &[
            "reading::ag2_ag1_the_open_documents_their_selection_and_their_texts_by_each_face",
            "reading::ag6_sec1_documents_text_refuses_what_is_not_an_open_document_of_the_project",
        ],
    ),
    (
        "diagnostics.list",
        &["reading::ag2_ag6_sec1_the_diagnostics_of_the_files_of_the_project"],
    ),
    (
        "plugins.list",
        &[
            "reading::ag2_ag6_the_plugins_of_the_project_and_their_consoles",
            "faces::ag1_ag2_what_reads_answers_alike_by_each_face",
        ],
    ),
    (
        "plugins.log",
        &[
            "reading::ag2_ag6_the_plugins_of_the_project_and_their_consoles",
            "faces::ag6_ag1_what_an_agent_cannot_use_says_why_and_what_to_do_by_each_face",
        ],
    ),
    (
        "plugins.create",
        &["faces::ag1_ag3_ag4_a_plugin_created_reloaded_frozen_and_unfrozen_by_each_face"],
    ),
    (
        "plugins.reload",
        &["faces::ag1_ag3_ag4_a_plugin_created_reloaded_frozen_and_unfrozen_by_each_face"],
    ),
    (
        "plugins.freeze",
        &["faces::ag1_ag3_ag4_a_plugin_created_reloaded_frozen_and_unfrozen_by_each_face"],
    ),
    (
        "plugins.unfreeze",
        &["faces::ag1_ag3_ag4_a_plugin_created_reloaded_frozen_and_unfrozen_by_each_face"],
    ),
    (
        "plugins.test",
        &["replay::ag11_ag1_a_recording_of_the_application_replays_through_the_three_faces"],
    ),
    (
        "plugins.port",
        &[
            "port_project::ag1_ag12_ag4_a_plugin_ported_by_each_face_gets_its_task_and_rolls_back",
            "port_project::ag12_ag6_a_port_is_refused_to_a_built_in_an_unknown_and_a_broken_plugin",
        ],
    ),
    (
        "plugins.port-check",
        &["port_check::ag13_ag6_a_port_is_checked_by_each_face_with_the_messages_of_the_compiler"],
    ),
    (
        "plugins.port-activate",
        &[
            "port_gate::ag14_ag6_ag1_the_gate_refuses_what_it_cannot_check_by_each_face",
            "port_gate::ag14_ag1_ag4_sec1_acme_todo_is_turned_on_by_each_face_and_rolled_back",
        ],
    ),
    (
        "plugins.port-info",
        &["port_gate::ag14_ag6_ag1_the_gate_refuses_what_it_cannot_check_by_each_face"],
    ),
    (
        "commands.list",
        &["faces::ag1_ag2_what_reads_answers_alike_by_each_face"],
    ),
    (
        "commands.execute",
        &[
            "faces::ag1_ag3_ag4_a_command_settings_and_keys_by_each_face",
            "faces::ag6_ag1_what_an_agent_cannot_use_says_why_and_what_to_do_by_each_face",
        ],
    ),
    (
        "settings.list",
        &["faces::ag1_ag2_what_reads_answers_alike_by_each_face"],
    ),
    (
        "settings.set",
        &[
            "faces::ag1_ag3_ag4_a_command_settings_and_keys_by_each_face",
            "faces::ag6_ag1_what_an_agent_cannot_use_says_why_and_what_to_do_by_each_face",
        ],
    ),
    (
        "settings.reset",
        &["faces::ag1_ag3_ag4_a_command_settings_and_keys_by_each_face"],
    ),
    (
        "keymap.bind",
        &[
            "faces::ag1_ag3_ag4_a_command_settings_and_keys_by_each_face",
            "faces::ag6_ag1_what_an_agent_cannot_use_says_why_and_what_to_do_by_each_face",
        ],
    ),
    (
        "keymap.unbind",
        &["faces::ag1_ag3_ag4_a_command_settings_and_keys_by_each_face"],
    ),
    (
        "changes.list",
        &["faces::ag1_ag2_what_reads_answers_alike_by_each_face"],
    ),
    (
        "changes.commit",
        &["faces::ag1_ag4_edits_committed_and_rolled_back_by_each_face"],
    ),
    (
        "changes.rollback",
        &["faces::ag1_ag4_edits_committed_and_rolled_back_by_each_face"],
    ),
    (
        "recording.start",
        &["faces::ag1_ag9_ag4_a_recording_started_and_stopped_by_each_face"],
    ),
    (
        "recording.stop",
        &["faces::ag1_ag9_ag4_a_recording_started_and_stopped_by_each_face"],
    ),
    (
        "recording.list",
        &["control_calls::ag1_a_method_of_the_running_application_answers_through_the_three_faces"],
    ),
    (
        "docs.list",
        &["recipes::ag1_ag7_the_documentation_by_each_face"],
    ),
    (
        "docs.get",
        &["recipes::ag1_ag7_the_documentation_by_each_face"],
    ),
    (
        "contract.list",
        &[
            "contract_points::ag2_ag6_ag7_the_extension_points_by_each_face",
            "faces::ag1_ag2_what_reads_answers_alike_by_each_face",
        ],
    ),
    (
        "contract.get",
        &[
            "contract_points::ag2_ag6_ag7_the_extension_points_by_each_face",
            "faces::ag1_ag2_what_reads_answers_alike_by_each_face",
        ],
    ),
    // What the person sees of the plugins (docs/decisions/0107).
    (
        "tool-windows.content",
        &["visible::ag2_ag1_the_rows_of_a_table_are_the_ones_the_window_draws_by_each_face"],
    ),
    (
        "tool-windows.event",
        &[
            "window_events::ag2_ag5_ag1_what_a_person_does_in_a_window_is_told_to_the_plugin_as_the_agents_call",
            "window_events::ag6_ag1_an_event_that_does_not_fit_is_refused_by_each_face",
        ],
    ),
    (
        "search.results",
        &["visible::ag2_ag1_ag6_the_results_of_a_search_source_and_what_they_open"],
    ),
    (
        "notifications.list",
        &["visible::ag2_ag1_ag6_the_notifications_about_a_plugin_and_their_history"],
    ),
    (
        "status-bar.items",
        &["visible::ag2_ag1_the_items_of_the_status_bar_of_a_plugin"],
    ),
];

/// The engine and the converter compiled once for the tests of a run.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// How long [`Faces::until`] waits at most: a limit that turns a hang into a failure that says what did not happen.
const LIMIT: Duration = Duration::from_secs(120);

/// The fields of an answer that differ from call to call by their nature, not by the face: the ids of changes, times,
/// the size of a recording (it has its times), what a plugin cost.
const VARYING: [&str; 6] = [
    "change",
    "rolled_back",
    "milliseconds",
    "ended",
    "bytes",
    "account",
];

/// The answer with the fields of [`VARYING`] replaced by a mark: its shape, which every face gives alike.
fn shape(answer: &Value) -> Value {
    match answer {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, value)| match VARYING.contains(&name.as_str()) {
                    true => (name.clone(), json!(format!("<{name}>"))),
                    false => (name.clone(), shape(value)),
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(shape).collect()),
        other => other.clone(),
    }
}

/// To what the files of the configuration are back after the rollback of the next face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// As right before the call: the method wrote them.
    BeforeTheCall,
    /// As before the parameters were made: the agent wrote them itself, and the method committed its edit.
    BeforeTheEdit,
}

/// The faces of the control API of a running application whose server made the repository of the configuration, as
/// in the product.
pub struct Faces<'a> {
    pub api: Api<'a>,
    running: &'a Running,
    config: PathBuf,
}

impl<'a> Faces<'a> {
    pub fn start(profile: &Profile, running: &'a Running) -> Self {
        let config = profile.settings().parent().unwrap().to_owned();
        let paths = Paths::new(&config);
        let api = api_with(profile, running, |startup| {
            startup.configuration = Some(paths);
        })
        .with_threads();
        // The server makes the repository in the background when it starts: the list waits for it in its queue.
        let history = api.call("changes.list", json!({})).expect("the history");
        assert_eq!(history["changes"][0]["kind"], "initial", "{history}");
        Self {
            api,
            running,
            config,
        }
    }

    /// The answer of a method that reads, the same by each face.
    pub fn faces(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Value, webcyclone_control_api::types::Error> {
        self.api.faces(method, params)
    }

    /// The refusal of a method, the same by each face.
    pub fn refused(&self, method: &str, params: Value) -> webcyclone_control_api::types::Error {
        self.api.refused(method, params)
    }

    /// A method that acts and changes no file — it may run once by each face —, by each face in turn: each answers,
    /// `after` looks at what it did, and the answers have one shape ([`shape`]).
    pub fn acts(&self, method: &str, params: Value, after: impl Fn(Face, &Value)) -> Vec<Value> {
        let files = self.files();
        let mut answers: Vec<Value> = Vec::new();
        for face in Face::ALL {
            let answer = self
                .api
                .by(face, method, params.clone())
                .unwrap_or_else(|error| panic!("{method} {params} by {face:?}: {error:?}"));
            after(face, &answer);
            if let Some(first) = answers.first() {
                assert_eq!(
                    shape(&answer),
                    shape(first),
                    "{method} by {face:?} and by the socket"
                );
            }
            answers.push(answer);
        }
        assert_eq!(self.files(), files, "{method} wrote no file");
        answers
    }

    /// A method that writes the configuration, by each face in turn: `params` makes what the call needs; the face
    /// answers its change; the history has the change of the agent of the face, made by the method, and nothing else;
    /// the person is told who did what; `done` looks at the effect. Then the next face rolls it back: its rollback is
    /// in the history and told to the person, the files are as before (`back`), `undone` looks at the effect again.
    /// The answers of the faces have one shape ([`shape`]).
    pub fn writes(
        &self,
        method: &str,
        back: Back,
        params: impl Fn(Face) -> Value,
        done: impl Fn(Face, &Value),
        undone: impl Fn(Face),
    ) -> Vec<Value> {
        let mut answers: Vec<Value> = Vec::new();
        for face in Face::ALL {
            let before_the_edit = self.files();
            let params = params(face);
            let before = self.files();
            let history = self.history();
            let answer = self.made(face, method, params.clone(), &history);
            done(face, &answer);
            if let Some(first) = answers.first() {
                assert_eq!(
                    shape(&answer),
                    shape(first),
                    "{method} by {face:?} and by the socket"
                );
            }
            let change = answer["change"].as_str().unwrap().to_owned();
            let next = face.next();
            let history = self.history();
            let rolled = self.made(
                next,
                "changes.rollback",
                json!({"change": change}),
                &history,
            );
            let rolled_back = rolled["rolled_back"].as_array().unwrap();
            assert!(
                rolled_back.len() == 1 && same_change(rolled_back[0].as_str().unwrap(), &change),
                "{method} by {face:?}, rolled back by {next:?}: {rolled}"
            );
            let expected = match back {
                Back::BeforeTheCall => before,
                Back::BeforeTheEdit => before_the_edit,
            };
            assert_eq!(
                self.files(),
                expected,
                "{method} by {face:?}, rolled back by {next:?}: the files of the configuration"
            );
            undone(face);
            answers.push(answer);
        }
        answers
    }

    /// Calls `method` by `face` as a change of its agent: the person closed the notification of the changes of agents
    /// before; the answer names a change; the history has it on top — of the agent of the face, by the method, a
    /// rollback for `changes.rollback` — over `before`, and the notification says the agent and the subject.
    fn made(&self, face: Face, method: &str, params: Value, before: &[Value]) -> Value {
        self.running
            .app
            .services
            .notifications
            .hide(agent_changes::AGENT_CHANGED.into())
            .unwrap();
        let answer = self
            .api
            .by(face, method, params.clone())
            .unwrap_or_else(|error| panic!("{method} {params} by {face:?}: {error:?}"));
        let change = answer["change"]
            .as_str()
            .filter(|change| !change.is_empty())
            .unwrap_or_else(|| panic!("{method} by {face:?}: no change in {answer}"));
        let history = self.history();
        let latest = &history[0];
        let kind = match method {
            "changes.rollback" => "rollback",
            _ => "agent",
        };
        assert!(
            latest["kind"] == kind
                && latest["agent"] == face.agent()
                && latest["method"] == method
                && same_change(latest["id"].as_str().unwrap(), change),
            "{method} by {face:?}: the latest change is not a change of {kind} by {} with {change}: {latest}",
            face.agent()
        );
        let ids = |changes: &[Value]| -> Vec<Value> {
            changes.iter().map(|change| change["id"].clone()).collect()
        };
        assert_eq!(
            ids(&history[1..]),
            ids(before),
            "{method} by {face:?}: one change and no other"
        );
        let subject = latest["subject"].as_str().unwrap();
        let told = format!(
            "{} changed the settings or plugins: {subject}",
            face.agent()
        );
        assert_eq!(
            self.told().as_deref(),
            Some(told.as_str()),
            "{method} by {face:?}: the notification of the person"
        );
        answer
    }

    /// The notification of the changes of agents on the screen, if any.
    fn told(&self) -> Option<String> {
        let shown = self.running.app.services.notifications.shown("en");
        shown
            .into_iter()
            .find(|shown| shown.id == agent_changes::AGENT_CHANGED)
            .map(|shown| shown.text)
    }

    /// The history of the configuration, the latest first.
    pub fn history(&self) -> Vec<Value> {
        let listed = self
            .api
            .call("changes.list", json!({"limit": 1000}))
            .expect("the history");
        listed["changes"].as_array().unwrap().clone()
    }

    /// The files of the repository of the configuration and their bytes: the settings, the keymap, the folders of
    /// the global plugins.
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::new();
        for file in ["settings.toml", "keymap.toml"] {
            if let Ok(bytes) = std::fs::read(self.config.join(file)) {
                files.insert(file.to_owned(), bytes);
            }
        }
        let plugins = files_of(&self.config.join("plugins"));
        files.extend(
            plugins
                .into_iter()
                .map(|(path, bytes)| (format!("plugins/{path}"), bytes)),
        );
        files
    }

    /// Waits until `done` without sleeping: each change of a status of a plugin of the project and each change of
    /// its notifications wakes the test, which lets everything run and looks again; [`LIMIT`] turns a hang into a
    /// failure that says `what`.
    pub fn until(&self, what: &str, done: impl Fn() -> bool) {
        let running = self.running;
        let statuses = running.app.plugins.subscribe();
        let mut notifications = running.app.services.notifications.subscribe();
        let (late, too_late) = async_channel::bounded::<()>(1);
        let (stop, stopped) = mpsc::channel::<()>();
        let limit = std::thread::spawn(move || {
            if stopped.recv_timeout(LIMIT) == Err(mpsc::RecvTimeoutError::Timeout) {
                let _ = late.try_send(());
            }
        });
        loop {
            running.settle();
            if done() {
                break;
            }
            let executor = running.cx.borrow().foreground_executor().clone();
            let woke = executor.block_test(future::or(
                future::or(async { statuses.recv().await.is_ok() }, async {
                    notifications.next().await.is_some()
                }),
                async {
                    let _ = too_late.recv().await;
                    false
                },
            ));
            if !woke {
                panic!(
                    "not {what} in {LIMIT:?}: statuses {:#?}",
                    running.app.plugins.statuses()
                );
            }
        }
        drop(stop);
        limit.join().unwrap();
    }
}

/// Whether two ids name one commit: the history gives at least 7 characters, an answer may give more.
pub(crate) fn same_change(one: &str, other: &str) -> bool {
    !one.is_empty() && !other.is_empty() && (one.starts_with(other) || other.starts_with(one))
}

/// The application with its first frame drawn — the code of third-party plugins waits for it (PL-3) —, the settings
/// of the user as `settings` says, and `before` written into the directory of the settings.
pub(crate) fn start(
    cx: &TestAppContext,
    settings: &str,
    before: impl FnOnce(&Path),
) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), settings).unwrap();
    before(profile.settings().parent().unwrap());
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    (profile, running)
}

/// A global plugin with a command that counts and says the count, as the person wrote it.
const COUNTER: &str = "import { notifications, type Plugin } from \"webcyclone:plugin\";\nlet count = 0;\n\
    export default { commandHandler: { run(): void {\n  count += 1;\n  \
    notifications.show(\"acme.counter.counted\", [{ name: \"count\", value: String(count) }]);\n} } } \
    satisfies Plugin;\n";

pub(crate) fn write_counter(config: &Path) {
    let plugin = config.join("plugins/acme.counter");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = "id = \"acme.counter\"\nname-key = \"name\"\nversion = \"0.2.0\"\napi-version = \"0.4.0\"\n\
                    implementation = \"ts\"\n\n[[command]]\nid = \"acme.counter.go\"\ntitle-key = \"go\"\n\n\
                    [[notification]]\nid = \"acme.counter.counted\"\nseverity = \"information\"\n\
                    text-key = \"counted\"\n";
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Acme Counter\"\ngo = \"Count\"\ncounted = \"Counted %{count}\"\n",
    )
    .unwrap();
    std::fs::write(plugin.join("src/main.ts"), COUNTER).unwrap();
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

/// What the person was told, the latest first: also what is hidden now.
pub(crate) fn said(running: &Running) -> Vec<String> {
    let history = running.app.services.notifications.history("en").into_iter();
    history.map(|shown| shown.text).collect()
}

pub(crate) const SETTINGS: &str = "# mine\n[editor]\nautosave = false\n";

/// AG-1, AG-2, AG-6: what reads answers the same by each face — the commands with their keys and availability, the
/// settings, the history of the configuration, the information of the application — and each refuses alike.
#[gpui_kit::test]
fn ag1_ag2_what_reads_answers_alike_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, |_| {});
    let faces = Faces::start(&profile, &running);
    running.open_file(FILE);
    let commands = faces.faces("commands.list", json!({})).unwrap();
    let duplicate = commands["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|command| command["id"] == "editor.duplicate-line")
        .unwrap_or_else(|| panic!("no editor.duplicate-line in {commands}"));
    assert_eq!(duplicate["available"], true, "{duplicate}");
    let settings = faces
        .faces("settings.list", json!({"prefix": "editor."}))
        .unwrap();
    let autosave = settings["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|setting| setting["key"] == "editor.autosave")
        .unwrap_or_else(|| panic!("no editor.autosave in {settings}"));
    assert_eq!(
        (autosave["value"].clone(), autosave["origin"].clone()),
        (json!(false), json!("user")),
        "{autosave}"
    );
    let history = faces.faces("changes.list", json!({"limit": 5})).unwrap();
    assert_eq!(history["changes"][0]["kind"], "initial", "{history}");
    let plugins = faces.faces("plugins.list", json!({})).unwrap();
    assert!(plugins["plugins"].is_array(), "{plugins}");

    let elsewhere = json!({"project": "/nowhere/at/all"});
    let refused = faces.refused("documents.list", elsewhere.clone());
    assert_eq!(refused.code, "project.not-open", "{refused:?}");
    let refused = faces.refused("commands.list", elsewhere.clone());
    assert_eq!(refused.code, "project.not-open", "{refused:?}");
    let refused = faces.refused("settings.list", elsewhere.clone());
    assert_eq!(refused.code, "project.not-open", "{refused:?}");
    let refused = faces.refused("plugins.list", elsewhere);
    assert_eq!(refused.code, "project.not-open", "{refused:?}");
    let refused = faces.refused("changes.list", json!({"limit": 0}));
    assert_eq!(refused.code, "control.invalid-params", "{refused:?}");
    let refused = faces.refused("app.info", json!({"verbose": true}));
    assert_eq!(refused.code, "control.invalid-params", "{refused:?}");
    let refused = faces.refused("contract.list", json!({"verbose": true}));
    assert_eq!(refused.code, "control.invalid-params", "{refused:?}");
    let refused = faces.refused("contract.get", json!({"name": "commandHandler"}));
    assert_eq!(refused.code, "contract.unknown-point", "{refused:?}");
}

/// AG-1, AG-3, AG-4, AG-6: a command that writes the settings, a setting set and reset, keys bound and taken away —
/// by each face a change of its agent that the person is told of and the next face rolls back, the effect gone with
/// it; each method refused alike by each face, with nothing written.
#[gpui_kit::test]
fn ag1_ag3_ag4_a_command_settings_and_keys_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, |config| {
        std::fs::write(config.join("keymap.toml"), "# mine\n").unwrap();
    });
    let faces = Faces::start(&profile, &running);
    running.open_file(FILE);
    let theme = running.setting("ui.theme");
    assert_ne!(theme, "themes.dark".into());
    faces.writes(
        "commands.execute",
        Back::BeforeTheCall,
        |_| json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
        |face, answer| {
            assert_eq!(answer["command"], "ui.select-theme", "{face:?}: {answer}");
            assert_eq!(
                running.setting("ui.theme"),
                "themes.dark".into(),
                "{face:?}"
            );
        },
        |face| {
            running.read_files_again();
            assert_eq!(running.setting("ui.theme"), theme, "{face:?}");
        },
    );
    faces.writes(
        "settings.set",
        Back::BeforeTheCall,
        |_| json!({"key": "editor.complete-while-typing", "value": false}),
        |face, answer| {
            assert_eq!(
                (answer["value"].clone(), answer["origin"].clone()),
                (json!(false), json!("user")),
                "{face:?}: {answer}"
            );
            assert_eq!(
                running.setting("editor.complete-while-typing"),
                false.into(),
                "{face:?}"
            );
        },
        |face| {
            running.read_files_again();
            assert_eq!(
                running.setting("editor.complete-while-typing"),
                true.into(),
                "{face:?}"
            );
        },
    );
    faces.writes(
        "settings.reset",
        Back::BeforeTheCall,
        |_| json!({"key": "editor.autosave"}),
        |face, answer| {
            assert_eq!(
                (answer["value"].clone(), answer["origin"].clone()),
                (json!(true), json!("default")),
                "{face:?}: {answer}"
            );
            assert_eq!(running.setting("editor.autosave"), true.into(), "{face:?}");
        },
        |face| {
            running.read_files_again();
            assert_eq!(running.setting("editor.autosave"), false.into(), "{face:?}");
        },
    );
    let shortcuts = |command: &str| -> Vec<String> {
        let keymap = running.app.keymap.keymap();
        keymap
            .shortcuts(command)
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    let duplicate = shortcuts("editor.duplicate-line");
    assert_eq!(duplicate, ["cmd-d"]);
    faces.writes(
        "keymap.bind",
        Back::BeforeTheCall,
        |_| json!({"command": "editor.duplicate-line", "keys": "ctrl-alt-shift-d"}),
        |face, answer| {
            assert_eq!(
                answer["keys"][0]["keys"], "ctrl-alt-shift-d",
                "{face:?}: {answer}"
            );
            assert_eq!(
                shortcuts("editor.duplicate-line"),
                ["ctrl-alt-shift-d", "cmd-d"],
                "{face:?}: the keys work at once"
            );
        },
        |face| {
            running.read_files_again();
            assert_eq!(shortcuts("editor.duplicate-line"), duplicate, "{face:?}");
        },
    );
    faces.writes(
        "keymap.unbind",
        Back::BeforeTheCall,
        |_| json!({"command": "editor.duplicate-line", "keys": "cmd-d"}),
        |face, answer| {
            assert_eq!(answer["keys"], json!([]), "{face:?}: {answer}");
            assert!(shortcuts("editor.duplicate-line").is_empty(), "{face:?}");
        },
        |face| {
            running.read_files_again();
            assert_eq!(shortcuts("editor.duplicate-line"), duplicate, "{face:?}");
        },
    );

    let history = faces.history();
    let files = faces.files();
    let refused = faces.refused("commands.execute", json!({"command": "no.such-command"}));
    assert_eq!(refused.code, "commands.unknown", "{refused:?}");
    let refused = faces.refused(
        "commands.execute",
        json!({"command": "app.plugin-permissions"}),
    );
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    let refused = faces.refused(
        "settings.set",
        json!({"key": "editor.autosave", "value": "yes"}),
    );
    assert_eq!(refused.code, "settings.wrong-kind", "{refused:?}");
    let refused = faces.refused("settings.reset", json!({"key": "editor.no-such-setting"}));
    assert_eq!(refused.code, "settings.unknown", "{refused:?}");
    let refused = faces.refused(
        "keymap.bind",
        json!({"command": "editor.duplicate-line", "keys": "cmd-shift-"}),
    );
    assert_eq!(refused.code, "keymap.invalid-keys", "{refused:?}");
    let refused = faces.refused(
        "keymap.unbind",
        json!({"command": "editor.duplicate-line", "keys": "ctrl-alt-shift-q"}),
    );
    assert_eq!(refused.code, "keymap.invalid-keys", "{refused:?}");
    assert_eq!(faces.history(), history, "a refusal commits nothing");
    assert_eq!(faces.files(), files, "a refusal writes nothing");
}

/// AG-1, AG-4: an agent commits its own edit of a file of the configuration, and rolls back a change of another
/// agent — by each face a change of its agent that the person is told of and that the next face rolls back: the edit
/// is gone with the commit, the change is back with the rollback of the rollback; each refused alike by each face.
#[gpui_kit::test]
fn ag1_ag4_edits_committed_and_rolled_back_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, |_| {});
    let faces = Faces::start(&profile, &running);
    let settings = profile.settings();
    faces.writes(
        "changes.commit",
        Back::BeforeTheEdit,
        |_| {
            std::fs::write(&settings, format!("{SETTINGS}format-on-save = true\n")).unwrap();
            json!({"paths": ["settings.toml"], "message": "format on save"})
        },
        |face, answer| {
            assert_eq!(
                answer["paths"],
                json!(["settings.toml"]),
                "{face:?}: {answer}"
            );
            assert_eq!(answer["found"], json!([]), "{face:?}: {answer}");
        },
        |face| {
            assert_eq!(
                std::fs::read_to_string(&settings).unwrap(),
                SETTINGS,
                "{face:?}"
            )
        },
    );
    // A change of the socket for each face to roll back; the next face rolls the rollback back.
    let typing = "editor.complete-while-typing";
    let set_to = std::cell::Cell::new(true);
    faces.writes(
        "changes.rollback",
        Back::BeforeTheCall,
        |_| {
            set_to.set(!set_to.get());
            let set = faces
                .api
                .call(
                    "settings.set",
                    json!({"key": typing, "value": set_to.get()}),
                )
                .unwrap();
            json!({"change": set["change"]})
        },
        |face, answer| {
            assert_eq!(
                answer["paths"],
                json!(["settings.toml"]),
                "{face:?}: {answer}"
            );
            running.read_files_again();
            assert_eq!(
                running.setting(typing),
                (!set_to.get()).into(),
                "{face:?}: rolled back"
            );
        },
        |face| {
            running.read_files_again();
            assert_eq!(
                running.setting(typing),
                set_to.get().into(),
                "{face:?}: made again"
            );
        },
    );

    let history = faces.history();
    let files = faces.files();
    let refused = faces.refused(
        "changes.commit",
        json!({"paths": ["settings.toml"], "message": "nothing"}),
    );
    assert_eq!(refused.code, "changes.nothing", "{refused:?}");
    let refused = faces.refused("changes.rollback", json!({"change": "0123456789abcdef"}));
    assert_eq!(refused.code, "changes.unknown-change", "{refused:?}");
    assert_eq!(faces.history(), history, "a refusal commits nothing");
    assert_eq!(faces.files(), files, "a refusal writes nothing");
}

/// AG-1, AG-3, AG-4: a plugin created by each face is a change of its agent, registered at once and gone with the
/// rollback of the next face; a reload by each face loads it anew and answers it alike; a freeze and an unfreeze by
/// each face are changes of the snapshot that the next face rolls back; each refused alike by each face.
#[gpui_kit::test]
fn ag1_ag3_ag4_a_plugin_created_reloaded_frozen_and_unfrozen_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, write_counter);
    let faces = Faces::start(&profile, &running);
    let registered = |id: &str| running.app.registry.plugin(id).is_some();
    faces.until("acme.counter registered", || registered("acme.counter"));
    faces.writes(
        "plugins.create",
        Back::BeforeTheCall,
        |_| json!({"id": "acme.made", "name": "Made"}),
        |face, answer| {
            assert_eq!(answer["id"], "acme.made", "{face:?}: {answer}");
            faces.until("acme.made registered", || registered("acme.made"));
        },
        |_| faces.until("acme.made gone", || !registered("acme.made")),
    );

    // Its code is loaded once a command of it runs: a reload loads it anew.
    let ran = faces
        .api
        .call("commands.execute", json!({"command": "acme.counter.go"}))
        .unwrap();
    assert_eq!(ran["command"], "acme.counter.go", "{ran}");
    let answers = faces.acts(
        "plugins.reload",
        json!({"plugin": "acme.counter"}),
        |face, answer| {
            assert_eq!(answer["plugin"]["id"], "acme.counter", "{face:?}: {answer}");
            assert!(answer.get("change").is_none(), "{face:?}: {answer}");
        },
    );
    let reloads: Vec<u64> = answers
        .iter()
        .map(|answer| answer["plugin"]["account"]["reloads"].as_u64().unwrap())
        .collect();
    assert!(
        reloads.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "each face loads it anew: {reloads:?}"
    );

    let snapshot = profile.plugins().join("acme.counter/frozen");
    let frozen = |face: Face| {
        faces.until("acme.counter frozen", || {
            status(&running, "acme.counter").is_some_and(|status| status.frozen)
        });
        assert!(snapshot.join("frozen.toml").exists(), "{face:?}");
    };
    let a_draft = |face: Face| {
        faces.until("acme.counter a draft", || {
            status(&running, "acme.counter").is_some_and(|status| !status.frozen)
        });
        assert!(!snapshot.exists(), "{face:?}");
    };
    faces.writes(
        "plugins.freeze",
        Back::BeforeTheCall,
        |_| json!({"plugin": "acme.counter"}),
        |face, answer| {
            assert_eq!(answer["plugin"]["frozen"], true, "{face:?}: {answer}");
            frozen(face);
        },
        a_draft,
    );
    faces
        .api
        .call("plugins.freeze", json!({"plugin": "acme.counter"}))
        .unwrap();
    frozen(Face::Socket);
    faces.writes(
        "plugins.unfreeze",
        Back::BeforeTheCall,
        |_| json!({"plugin": "acme.counter"}),
        |face, answer| {
            assert_eq!(answer["plugin"]["frozen"], false, "{face:?}: {answer}");
            a_draft(face);
        },
        frozen,
    );

    let history = faces.history();
    let files = faces.files();
    let refused = faces.refused("plugins.create", json!({"id": "webcyclone.mine"}));
    assert_eq!(refused.code, "plugin.reserved-id", "{refused:?}");
    let refused = faces.refused("plugins.reload", json!({"plugin": "themes"}));
    assert_eq!(refused.code, "plugin.built-in", "{refused:?}");
    let refused = faces.refused("plugins.freeze", json!({"plugin": "acme.counter"}));
    assert_eq!(refused.code, "plugin.already-frozen", "{refused:?}");
    let refused = faces.refused("plugins.unfreeze", json!({"plugin": "acme.none"}));
    assert_eq!(refused.code, "plugin.not-found", "{refused:?}");
    assert_eq!(faces.history(), history, "a refusal commits nothing");
    assert_eq!(faces.files(), files, "a refusal writes nothing");
}

/// AG-1, AG-9, AG-4: a recording started by each face loads the plugin anew and is shown to the person; stopped by
/// each face, its file is a change of its agent that the next face rolls back; each refused alike by each face.
#[gpui_kit::test]
fn ag1_ag9_ag4_a_recording_started_and_stopped_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, write_counter);
    let faces = Faces::start(&profile, &running);
    faces.until("acme.counter registered", || {
        running.app.registry.plugin("acme.counter").is_some()
    });
    let recording = || status(&running, "acme.counter").and_then(|status| status.recording);
    let start = json!({"plugin": "acme.counter", "name": "faces"});
    faces.acts("recording.start", start.clone(), |face, answer| {
        assert_eq!(
            answer,
            &json!({"plugin": "acme.counter", "recording": "faces"}),
            "{face:?}"
        );
        faces.until("the person is told", || {
            running
                .app
                .services
                .notifications
                .shown("en")
                .iter()
                .any(|shown| shown.id == webcyclone_app::recordings::RECORDING)
        });
        assert!(recording().is_some(), "{face:?}");
        // Stopped and its file rolled back by the socket: the next face starts it anew.
        let stopped = faces
            .api
            .call("recording.stop", json!({"plugin": "acme.counter"}))
            .unwrap();
        let change = stopped["change"].as_str().unwrap_or_else(|| {
            panic!("{face:?}: the file of the recording is no change: {stopped}")
        });
        faces
            .api
            .call("changes.rollback", json!({"change": change}))
            .unwrap();
    });
    let file = profile.plugins().join("acme.counter/recordings/faces.json");
    faces.writes(
        "recording.stop",
        Back::BeforeTheCall,
        |_| {
            faces.api.call("recording.start", start.clone()).unwrap();
            let counted = faces
                .api
                .call("commands.execute", json!({"command": "acme.counter.go"}))
                .unwrap();
            assert!(counted.get("change").is_none(), "{counted}");
            json!({"plugin": "acme.counter"})
        },
        |face, answer| {
            assert_eq!(answer["recording"]["name"], "faces", "{face:?}: {answer}");
            assert_eq!(answer["recording"]["calls"], 2, "{face:?}: {answer}");
            assert!(file.exists(), "{face:?}");
            assert!(recording().is_none(), "{face:?}");
        },
        |face| assert!(!file.exists(), "{face:?}"),
    );
    assert!(said(&running).contains(&"Counted 1".to_owned()));

    let history = faces.history();
    let files = faces.files();
    let refused = faces.refused("recording.stop", json!({"plugin": "acme.counter"}));
    assert_eq!(refused.code, "recording.not-on", "{refused:?}");
    let refused = faces.refused(
        "recording.start",
        json!({"plugin": "acme.counter", "name": "../out"}),
    );
    assert_eq!(refused.code, "recording.invalid-name", "{refused:?}");
    assert_eq!(faces.history(), history, "a refusal commits nothing");
    assert_eq!(faces.files(), files, "a refusal writes nothing");
}

/// The body of the test `module::name` of this binary (or `restore::module::name`), from its signature to the brace
/// that ends it at the start of a line, as `cargo fmt` writes it; `None` when there is no such test.
fn body_of(test: &str) -> Option<String> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let parts: Vec<&str> = test.split("::").collect();
    let (file, name) = match parts.as_slice() {
        ["restore", module, name] => (tests.join(format!("restore/{module}.rs")), *name),
        [module, name] => (tests.join(format!("application/{module}.rs")), *name),
        _ => return None,
    };
    let text = std::fs::read_to_string(file).ok()?;
    let start = text.find(&format!("\nfn {name}("))?;
    let attributes = text[..start].rsplit("\n\n").next().unwrap_or_default();
    if !attributes.contains("test]") {
        return None;
    }
    let rest = &text[start..];
    let end = rest.find("\n}\n")?;
    Some(rest[..end].to_owned())
}

/// AG-1, QA-1 (task "Three faces", item 2): every method that answers in this build has its tests through the three
/// faces in [`THROUGH`], and they call it there by each face with an answer and with a refusal; a row of a method that
/// does not answer, or of a test that is not there, fails too.
#[test]
fn ag1_qa1_every_method_that_answers_has_its_tests_through_the_three_faces() {
    let answering: Vec<&str> = table::answering().map(|method| method.name).collect();
    let mut problems = Vec::new();
    for method in &answering {
        if !THROUGH.iter().any(|(named, _)| named == method) {
            problems.push(format!(
                "{method} answers and has no test through the three faces: call it by each face with an answer \
                 (`faces`, `acts`, `writes`) and a refusal (`refused`) in a test of the application, and name the \
                 test in THROUGH (tests/application/faces.rs)"
            ));
        }
    }
    for (method, tests) in THROUGH {
        if !answering.contains(method) {
            problems.push(format!("{method} is in THROUGH and does not answer"));
        }
        let literal = format!("\"{method}\"");
        let mut statements = Vec::new();
        for test in *tests {
            match body_of(test) {
                Some(body) => {
                    let body: String = body.chars().filter(|char| !char.is_whitespace()).collect();
                    statements.extend(body.split(';').map(str::to_owned));
                }
                None => problems.push(format!("{method}: no test {test}")),
            }
        }
        let refusing = |statement: &str| {
            statement.contains(".refused(")
                || (statement.contains(".faces(")
                    && (statement.contains("unwrap_err()") || statement.contains("expect_err(")))
        };
        let calling =
            |statement: &str, helper: &str| statement.contains(&format!(".{helper}({literal}"));
        let answered = statements.iter().any(|statement| {
            (calling(statement, "faces")
                || calling(statement, "acts")
                || calling(statement, "writes"))
                && !refusing(statement)
        });
        let refused = statements.iter().any(|statement| {
            (calling(statement, "refused") || calling(statement, "faces")) && refusing(statement)
        });
        if !answered {
            problems.push(format!(
                "{method}: {tests:?} do not call it by each face with an answer (`faces`, `acts`, `writes`)"
            ));
        }
        if !refused {
            problems.push(format!(
                "{method}: {tests:?} do not call it by each face with a refusal (`refused`)"
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The files of a folder and their bytes, by their paths in it.
pub(crate) fn files_of(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, folder: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                walk(root, &path, files);
            } else {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                files.insert(name, std::fs::read(&path).unwrap_or_default());
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(folder, folder, &mut files);
    files
}

/// Replaces `old` in the file at `path` by `new`; `old` must be there.
pub(crate) fn edit(path: &Path, old: &str, new: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(
        text.contains(old),
        "{}: no {old:?} in {text}",
        path.display()
    );
    std::fs::write(path, text.replacen(old, new, 1)).unwrap();
}

/// AG-1, AG-3, AG-4, AG-5 (task "Three faces", item 3; step 10 repeats it): the chain of the stage through `webcyclone
/// ctl` of the running application. An agent creates a plugin, edits its files on the disk, commits them, reloads it
/// and runs its new command; a `plugin.toml` that asks for a new permission leaves the plugin waiting for the person,
/// who is asked, and no method answers for the person on any face; the rollback brings back the files and the
/// behaviour — the command is gone, the plugin says what the template said — and then takes the plugin away.
#[gpui_kit::test]
fn ag1_ag3_ag4_ag5_the_chain_of_the_stage_through_ctl(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, |_| {});
    let faces = Faces::start(&profile, &running);
    let ctl = |method: &str, params: Value| {
        faces
            .api
            .by(Face::Ctl, method, params.clone())
            .unwrap_or_else(|error| panic!("ctl {method} {params}: {error:?}"))
    };
    let registered = || running.app.registry.plugin("acme.chain").is_some();
    let created = ctl("plugins.create", json!({"id": "acme.chain"}));
    let mark = created["change"].as_str().unwrap().to_owned();
    let folder = profile.plugins().join("acme.chain");
    assert_eq!(
        created["folder"],
        json!(folder.display().to_string()),
        "{created}"
    );
    let template = files_of(&folder);
    faces.until("acme.chain registered", registered);
    ctl("commands.execute", json!({"command": "acme.chain.hello"}));
    assert_eq!(said(&running)[0], "Hello from acme.chain");

    // The agent edits the files itself: a command that counts.
    edit(
        &folder.join("plugin.toml"),
        "[[notification]]",
        "[[command]]\nid = \"acme.chain.count\"\ntitle-key = \"commands.count\"\n\n[[notification]]\n\
         id = \"acme.chain.counted\"\nseverity = \"information\"\ntext-key = \"notifications.counted\"\n\n\
         [[notification]]",
    );
    edit(
        &folder.join("strings/en.toml"),
        "[notifications]\n",
        "[notifications]\ncounted = \"Counted 3\"\n",
    );
    edit(
        &folder.join("strings/en.toml"),
        "[commands]\n",
        "[commands]\ncount = \"Count\"\n",
    );
    edit(
        &folder.join("src/main.ts"),
        "      if (command === \"acme.chain.hello\") {",
        "      if (command === \"acme.chain.count\") {\n        notifications.show(\"acme.chain.counted\", []);\n      }\n      if (command === \"acme.chain.hello\") {",
    );
    let committed = ctl(
        "changes.commit",
        json!({"plugin": "acme.chain", "message": "a command that counts"}),
    );
    assert_eq!(
        committed["paths"],
        json!([
            "plugins/acme.chain/plugin.toml",
            "plugins/acme.chain/src/main.ts",
            "plugins/acme.chain/strings/en.toml"
        ]),
        "{committed}"
    );
    let latest = &faces.history()[0];
    assert_eq!(
        (latest["agent"].clone(), latest["subject"].clone()),
        (json!("ctl"), json!("a command that counts")),
        "{latest}"
    );
    let reloaded = ctl("plugins.reload", json!({"plugin": "acme.chain"}));
    assert_eq!(reloaded["plugin"]["state"], "running", "{reloaded}");
    ctl("commands.execute", json!({"command": "acme.chain.count"}));
    assert_eq!(said(&running)[0], "Counted 3");

    // It asks for more: the person is asked, the plugin runs with what was granted — nothing.
    edit(
        &folder.join("plugin.toml"),
        "main = \"src/main.ts\"\n",
        "main = \"src/main.ts\"\n\n[permissions]\nclipboard = [\"read\"]\n",
    );
    ctl(
        "changes.commit",
        json!({"plugin": "acme.chain", "message": "read the clipboard"}),
    );
    let waiting = ctl("plugins.reload", json!({"plugin": "acme.chain"}));
    assert_eq!(waiting["plugin"]["asking"], true, "{waiting}");
    assert_eq!(
        waiting["plugin"]["permissions"],
        json!([{"text": "Read the clipboard", "granted": false, "new": true, "dangerous": false}]),
        "{waiting}"
    );
    faces.until("the person is asked", || {
        let shown = running.app.services.notifications.shown("en");
        shown
            .iter()
            .any(|shown| shown.id == webcyclone_app::PLUGINS_ASK)
    });
    // No method answers for the person, on any face: the table every face lists its methods from has none
    // (`tests/control`: the faces list the same), and the commands of the person are refused by each.
    for method in table::all() {
        let name = method.name;
        assert!(
            !["permission", "grant", "allow", "answer", "trust", "enable"]
                .iter()
                .any(|word| name.contains(word)),
            "{name} would answer for the person"
        );
    }
    let refused = faces.refused(
        "commands.execute",
        json!({"command": "app.plugin-permissions", "arguments": {"plugin": "acme.chain"}}),
    );
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    let refused = faces.refused(
        "commands.execute",
        json!({"command": "plugins.review-permissions"}),
    );
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    let still = faces.faces("plugins.list", json!({})).unwrap();
    let chain = still["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plugin| plugin["id"] == "acme.chain")
        .unwrap_or_else(|| panic!("acme.chain in {still}"));
    assert_eq!(
        (
            chain["asking"].clone(),
            chain["permissions"][0]["granted"].clone()
        ),
        (json!(true), json!(false)),
        "still waiting for the person: {chain}"
    );

    // Every change since the creation, then the creation.
    let rolled = ctl("changes.rollback", json!({"since": mark}));
    assert_eq!(
        rolled["rolled_back"].as_array().map(Vec::len),
        Some(2),
        "both commits of the edits since the creation are rolled back: {rolled}"
    );
    assert_eq!(rolled["plugins"], json!(["acme.chain"]), "{rolled}");
    assert_eq!(
        files_of(&folder),
        template,
        "the files of the template again"
    );
    let back = ctl("plugins.reload", json!({"plugin": "acme.chain"}));
    assert_eq!(back["plugin"]["asking"], false, "{back}");
    let gone = faces
        .api
        .by(
            Face::Ctl,
            "commands.execute",
            json!({"command": "acme.chain.count"}),
        )
        .unwrap_err();
    assert_eq!(
        gone.code, "commands.unknown",
        "the command is gone: {gone:?}"
    );
    ctl("commands.execute", json!({"command": "acme.chain.hello"}));
    assert_eq!(said(&running)[0], "Hello from acme.chain");
    ctl("changes.rollback", json!({"change": mark}));
    assert!(!folder.exists());
    faces.until("acme.chain gone", || !registered());
    let kinds: Vec<(Value, Value)> = faces
        .history()
        .iter()
        .map(|change| (change["kind"].clone(), change["agent"].clone()))
        .collect();
    let ctl = || json!("ctl");
    assert_eq!(
        kinds,
        [
            (json!("rollback"), ctl()),
            (json!("rollback"), ctl()),
            (json!("agent"), ctl()),
            (json!("agent"), ctl()),
            (json!("agent"), ctl()),
            (json!("initial"), Value::Null),
        ],
        "every change by the agent of ctl, nothing found"
    );
}

/// AG-1, AG-6, REL-1 (task "Three faces", item 4): the limit of the request of a method is one for every face. `ctl`
/// and the bridge of MCP write the line of the request themselves, with `_meta` of their agent, an agent on the socket
/// writes its own: the same parameters at the limit are read by each face — and refused by the method alike —, one
/// byte more is `control.too-large` by each, and so are parameters that fit only without the words of a face.
#[gpui_kit::test]
fn ag1_ag6_rel1_the_limit_of_a_request_is_the_same_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, |_| {});
    let faces = Faces::start(&profile, &running);
    let limit = table::find("settings.reset").unwrap().limits.input;
    let of_length = |length: usize| {
        let key = "k".repeat(length - json!({"key": ""}).to_string().len());
        json!({"key": key})
    };
    // Short of the limit by the words JSON-RPC wraps them in on the socket: read there, and by `ctl` and MCP too.
    let envelope = json!({"jsonrpc": "2.0", "id": 1, "method": "settings.reset", "params": {}})
        .to_string()
        .len();
    let short = of_length(limit - envelope);
    let refused = faces.refused("settings.reset", short);
    assert_eq!(refused.code, "settings.unknown", "{refused:?}");
    let at = of_length(limit);
    assert_eq!(at.to_string().len(), limit);
    let refused = faces.refused("settings.reset", at);
    assert_eq!(
        refused.code, "settings.unknown",
        "at the limit: {refused:?}"
    );
    let refused = faces.refused("settings.reset", of_length(limit + 1));
    assert_eq!(refused.code, "control.too-large", "{refused:?}");
    assert_eq!(
        refused.place, "method settings.reset, params",
        "{refused:?}"
    );
}

/// A global plugin `id` with a command `<id>.go`, a setting `<id>.greeting` and `extra` in its manifest.
fn write_asking(config: &Path, id: &str, extra: &str) {
    let plugin = config.join("plugins").join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\
         main = \"src/main.ts\"\n{extra}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n[[setting]]\n\
         key = \"{id}.greeting\"\nkind = \"text\"\ndefault = \"Hi\"\ndescription-key = \"greeting\"\n"
    );
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Asks\"\ngo = \"Go\"\ngreeting = \"The greeting\"\n",
    )
    .unwrap();
    std::fs::write(
        plugin.join("src/main.ts"),
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run(): void {} } } satisfies Plugin;\n",
    )
    .unwrap();
}

/// AG-6, AG-1 (review B of stage 5, findings B4, C7, C9, C10): a refusal of an id an agent cannot use says what it can
/// do, alike by each face. A command, keys or a setting of a plugin that waits for the person's answer about its
/// permissions, or whose manifest failed, are `plugin.not-now` with that state, what the plugin asks for and who
/// acts — not `commands.unknown` "enable the plugin"; an id that is just wrong names the nearest ones; a command of
/// the editor without an editor says how to open one, and opening one makes it run.
#[gpui_kit::test]
fn ag6_ag1_what_an_agent_cannot_use_says_why_and_what_to_do_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, |config| {
        write_asking(
            config,
            "acme.asks",
            "\n[permissions]\nprocesses = [\"git\"]\n",
        );
        write_asking(config, "acme.broken", "colour = \"red\"\n");
    });
    let faces = Faces::start(&profile, &running);
    faces.until("acme.asks waits and acme.broken failed", || {
        let state = |id| status(&running, id).map(|status| status.state);
        matches!(
            state("acme.asks"),
            Some(webcyclone_plugin_host::lifecycle::PluginState::WaitsForPermissions)
        ) && matches!(
            state("acme.broken"),
            Some(webcyclone_plugin_host::lifecycle::PluginState::Failed(_))
        )
    });

    let waits = faces.refused("commands.execute", json!({"command": "acme.asks.go"}));
    assert_eq!(waits.code, "plugin.not-now", "{waits:?}");
    assert!(
        waits.message.contains("acme.asks")
            && waits.message.contains("permissions")
            && waits.message.contains("git"),
        "the state and what it asks for: {waits:?}"
    );
    assert!(
        waits
            .fix
            .starts_with("tell the person to allow the plugin acme.asks"),
        "{waits:?}"
    );
    let keys = faces.refused(
        "keymap.bind",
        json!({"command": "acme.asks.go", "keys": "cmd-alt-shift-9"}),
    );
    assert_eq!(
        (keys.code.as_str(), keys.fix.as_str()),
        ("plugin.not-now", waits.fix.as_str()),
        "{keys:?}"
    );
    let setting = faces.refused(
        "settings.set",
        json!({"key": "acme.asks.greeting", "value": "Hello"}),
    );
    assert_eq!(setting.code, "plugin.not-now", "{setting:?}");
    assert!(
        setting
            .message
            .starts_with("the setting acme.asks.greeting is of the plugin acme.asks"),
        "{setting:?}"
    );
    let broken = faces.refused("commands.execute", json!({"command": "acme.broken.go"}));
    assert_eq!(broken.code, "plugin.not-now", "{broken:?}");
    assert!(
        broken.message.contains("failed to load") && broken.message.contains("colour"),
        "{broken:?}"
    );
    assert_eq!(
        broken.source.as_ref().map(|source| source.path.as_str()),
        Some("plugin.toml"),
        "where to fix it: {broken:?}"
    );

    let command = faces.refused(
        "commands.execute",
        json!({"command": "editor.duplicate-lines"}),
    );
    assert_eq!(command.code, "commands.unknown", "{command:?}");
    assert!(
        command.fix.contains("`editor.duplicate-line`") && !command.fix.contains("enable"),
        "{command:?}"
    );
    let unbound = faces.refused(
        "keymap.bind",
        json!({"command": "editor.duplicate-lines", "keys": "cmd-alt-shift-9"}),
    );
    assert!(
        unbound.fix.contains("`editor.duplicate-line`"),
        "{unbound:?}"
    );
    let key = faces.refused(
        "settings.set",
        json!({"key": "editor.autosav", "value": true}),
    );
    assert_eq!(key.code, "settings.unknown", "{key:?}");
    assert!(
        key.fix
            .starts_with("correct the key; the nearest are `editor.autosave`"),
        "{key:?}"
    );
    let log = faces.refused("plugins.log", json!({"plugin": "acme.ask"}));
    assert_eq!(log.code, "plugin.not-found", "{log:?}");
    assert!(
        log.fix.contains("plugins.list") && log.fix.contains("`acme.asks`"),
        "{log:?}"
    );

    // The editor is not open: the fix says how to open one, and that is enough.
    let unavailable = faces.refused(
        "commands.execute",
        json!({"command": "editor.duplicate-line"}),
    );
    assert_eq!(unavailable.code, "commands.unavailable", "{unavailable:?}");
    assert!(
        unavailable.fix.contains("`editor.open-file`"),
        "{unavailable:?}"
    );
    faces
        .api
        .call(
            "commands.execute",
            json!({"command": "editor.open-file", "arguments": {"path": FILE}}),
        )
        .unwrap();
    running.settle();
    faces
        .api
        .call(
            "commands.execute",
            json!({"command": "editor.duplicate-line"}),
        )
        .expect("an editor has the focus after editor.open-file");
}
