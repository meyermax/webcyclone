//! Agents and several projects of one process, each in a window of its own (AG-1, AG-2, AG-3, REL-3, UI-8;
//! docs/decisions/0165, 0171): a call works in the window of the project it names and in no other, a project that waits
//! since the last run is put together for an agent out of sight, one that closes says so. Station S4 left these tests of
//! `main` until the windows of station S3 were there; the ones named `sa_…` are of the seam of the two.

use std::{path::Path, time::Duration};

use serde_json::{Value, json};
use webcyclone_app::projects::Application;
use webcyclone_core::{
    TrustLevel,
    api::{
        diagnostics::{Diagnostic, Diagnostics as _, Severity},
        settings::Settings as _,
        text::{Position, Range},
    },
};
use webcyclone_ui::{
    projects::{
        desk::{Desk, Directory, Person},
        plugin::{CLOSE_PROJECT, TRUST_PROJECT},
    },
    testing,
};

use webcyclone_plugin_host::lifecycle::PluginState;

use crate::agents::{
    acceptance::{forge_answer, write_takes},
    together::{Together, root},
};

const FILE: &str = "f.ts";
const OTHER_FILE: &str = "src/other.ts";

fn a() -> Directory {
    Directory::new("a").file(FILE, "let a;\n")
}

fn b() -> Directory {
    Directory::new("b")
        .file(FILE, "let b;\n")
        .file(OTHER_FILE, "let second;\n")
}

/// The parameters with the project.
fn of(project: &Directory, mut params: Value) -> Value {
    params["project"] = json!(root(project));
    params
}

/// The text of an open document of the window of the project.
fn text(together: &Together, project: &Directory, path: &str) -> Option<String> {
    let mut desk = together.desk();
    let state = &desk.project(project.root()).rt.state;
    Some(state.editor.named(path)?.edit.text.clone())
}

/// What is selected in an open document of the window of the project.
fn selected(together: &Together, project: &Directory, path: &str) -> Option<String> {
    let mut desk = together.desk();
    let state = &desk.project(project.root()).rt.state;
    let edit = &state.editor.named(path)?.edit;
    let range = edit.anchor.min(edit.focus)..edit.anchor.max(edit.focus);
    Some(edit.text[range].to_owned())
}

/// Opens a file in the window of a project, which comes to the front, and types.
fn type_into(together: &Together, project: &Directory, path: &str, typed: &str) {
    let mut desk = together.desk();
    let key = desk.key_of(project.root());
    desk.focus(&key);
    desk.open_file(path);
    testing::type_text(&mut desk.front().rt, typed);
    desk.settle(3);
}

/// The projects of `app.info`.
fn projects(info: &Value) -> &Value {
    &info["projects"]
}

/// AG-3 (item 10): two projects are open: a command runs in the one the call names, and a setting of the user is the
/// same file for both.
#[test]
fn ag3_with_two_projects_a_command_runs_in_the_one_named() {
    let (person, a, b) = (Person::new(), a(), b());
    let together = Together::start(&person, Some(&a));
    let first = together.app(&a);
    let second = together.open(&b);
    let api = together.api();
    type_into(&together, &b, FILE, "x");
    assert_eq!(text(&together, &b, FILE).as_deref(), Some("xlet b;\n"));
    let select_all = || json!({"command": "editor.select-all"});
    // The window of `a` is in front: the call names the other one.
    let key = together.desk().key_of(a.root());
    together.desk().focus(&key);
    api.call("commands.execute", of(&b, select_all())).unwrap();
    together.settle();
    let selection = selected(&together, &b, FILE);
    assert_eq!(selection.as_deref(), Some("xlet b;\n"));
    assert_eq!(
        together.desk().front,
        Some(key),
        "nothing came to the front"
    );
    assert_eq!(
        text(&together, &a, FILE),
        None,
        "nothing in the first project"
    );
    let refused = api
        .call("commands.execute", of(&a, select_all()))
        .unwrap_err();
    assert_eq!(
        refused.code, "commands.unavailable",
        "no editor: {refused:?}"
    );
    api.call(
        "settings.set",
        of(&b, json!({"key": "editor.font-size", "value": 17})),
    )
    .unwrap();
    // The person is told where they are, whatever project the call names.
    let told = |app: &Application| {
        let shown = app.services.notifications.shown("en").into_iter();
        shown.filter(|card| card.text.contains("socket")).count()
    };
    together.until("the change of the agent is told", |_| told(&first) == 1);
    assert_eq!(told(&second), 0, "in the window in front alone");
    // Every project has read the file when the change answers (item 8 of the fixes of review A).
    for app in [&first, &second] {
        let size = app.settings.get("editor.font-size".into()).unwrap();
        assert_eq!(size, 17.0.into(), "one file of the user");
    }
}

/// AG-2, AG-1: two projects of one process are read each by its root and are not mixed up; without `project` the
/// call is refused as ambiguous, and a document of one is not open in the other.
#[test]
fn ag2_ag1_two_projects_of_one_process_are_not_mixed_up() {
    let (person, a, b) = (Person::new(), a(), b());
    let together = Together::start(&person, Some(&a));
    together.desk().open_file(FILE);
    let second = together.open(&b);
    together.desk().open_file(OTHER_FILE);
    let api = together.api();
    let paths = |answer: &Value| -> Vec<Value> {
        let documents = answer["documents"].as_array().unwrap().iter();
        documents.map(|document| document["path"].clone()).collect()
    };
    let listed = api.faces("documents.list", of(&a, json!({}))).unwrap();
    assert_eq!(paths(&listed), [json!(FILE)]);
    let listed = api.faces("documents.list", of(&b, json!({}))).unwrap();
    assert_eq!(paths(&listed), [json!(OTHER_FILE)]);
    let read = api
        .faces("documents.text", of(&b, json!({"path": OTHER_FILE})))
        .unwrap();
    assert_eq!(read["text"], json!("let second;\n"));
    let refused = api
        .faces("documents.text", of(&a, json!({"path": OTHER_FILE})))
        .unwrap_err();
    assert_eq!(refused.code, "documents.not-open");
    let refused = api.faces("documents.list", json!({})).unwrap_err();
    assert_eq!(refused.code, "project.ambiguous");

    publish_an_error(&second, OTHER_FILE);
    let count = |project: &Directory| -> usize {
        let answer = api
            .call("diagnostics.list", of(project, json!({})))
            .unwrap();
        let files = answer["files"].as_array().unwrap().iter();
        files
            .map(|file| file["diagnostics"].as_array().unwrap().len())
            .sum()
    };
    assert_eq!((count(&a), count(&b)), (0, 1));
}

/// A provider of the project says that a file has an error.
fn publish_an_error(app: &Application, path: &str) {
    use webcyclone_core::testing::{handlers, language_provider, plugin};

    let mut lint = plugin("lint", vec![language_provider("lint.typescript").into()]);
    lint.handlers = handlers(|_| async { Ok(()) });
    app.registry.register(lint, TrustLevel::BuiltIn).unwrap();
    let error = Diagnostic {
        range: Range::new(Position::new(0, 0), Position::new(0, 3)),
        severity: Severity::Error,
        message: "only in the second".into(),
        code: None,
        source: None,
        tags: Vec::new(),
        related: Vec::new(),
    };
    app.services
        .diagnostics
        .publish("lint.typescript".into(), path.into(), None, vec![error])
        .unwrap();
}

/// AG-1, AG-2, UI-8: the socket answers with every open project, in the order they were opened, and with the ones the
/// person trusts: the trust given in one window is known before the next look, and it is of that project alone. A
/// project that closed is not there any more.
#[test]
fn sa_ag1_ui8_app_info_lists_the_projects_of_every_window_and_the_ones_that_are_trusted() {
    let (person, a, b) = (Person::new(), a(), b());
    let together = Together::start(&person, Some(&a));
    together.open(&b);
    let api = together.api();
    let info = || api.call("app.info", json!({})).unwrap();
    assert_eq!(projects(&info()), &json!([root(&a), root(&b)]));
    assert_eq!(info()["trusted"], json!([]), "{}", info());

    together.desk().run(TRUST_PROJECT);
    let app = together.app(&b);
    testing::click(
        &mut together.desk().front().rt,
        webcyclone_ui::projects::TRUST_ID,
    );
    together.until("the project is trusted", |_| app.trust.is_trusted());
    together.until("the server knows", |_| {
        info()["trusted"] == json!([root(&b)])
    });
    assert!(!together.app(&a).trust.is_trusted());

    drop(app);
    together.desk().run(CLOSE_PROJECT);
    together.until("one project is left", |together| {
        together.desk().roots() == [a.root()]
    });
    let info = info();
    assert_eq!(projects(&info), &json!([root(&a)]));
    assert_eq!(info["trusted"], json!([]), "{info}");
    let gone = api.call("documents.list", of(&b, json!({}))).unwrap_err();
    assert_eq!(gone.code, "project.not-open", "{gone:?}");
}

/// AG-2, REL-1: the window of a project closes while a call waits for it: the call is answered that the project is
/// closed — not that the application quits, which it does not — and the other project answers on.
#[test]
fn ag2_rel1_a_project_closed_during_a_call_gives_an_answer() {
    let (person, a, b) = (Person::new(), a(), b());
    let together = Together::start(&person, Some(&a));
    together.open(&b);
    let api = together.api();
    let socket = api.socket().to_owned();
    let (key, main) = {
        let mut desk = together.desk();
        let window = desk.project(b.root());
        (window.key.clone(), window.rt.state.main_thread())
    };
    let params = of(&b, json!({}));
    let calling = std::thread::spawn(move || {
        crate::agents::control_calls::ask_the_socket(&socket, "documents.list", params)
    });
    // No window has a turn until the job of the call waits for the one that closes.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while main.waiting() == 0 {
        assert!(std::time::Instant::now() < deadline, "the call came");
        std::thread::sleep(Duration::from_millis(1));
    }
    together.desk().closed(&key);
    let gone = calling.join().unwrap().unwrap_err();
    assert_eq!(gone.code, "project.closed", "{gone:?}");
    let listed = api.call("documents.list", of(&a, json!({})));
    assert_eq!(listed, Ok(json!({"documents": []})));
}

/// Two projects of the last run, `b` in front: `a` waits.
fn waiting(person: &Person, a: &Directory, b: &Directory, tabs: &[&str]) {
    let mut desk = Desk::start(person, Some(a.root()));
    for tab in tabs {
        desk.open_file(tab);
    }
    desk.open(b.root());
    desk.open_file(FILE);
    desk.quit();
}

/// REL-3, AG-2: A and B were open, B in front; in the next run A waits. Reading A through the control API puts it
/// together with its tabs, B stays in front, no window comes or goes and nothing is asked; the texts of A are read.
#[test]
fn rel3_ag2_reading_a_waiting_project_puts_it_together_without_bringing_it_to_the_front() {
    let (person, b) = (Person::new(), b());
    let a = Directory::new("a")
        .file("src/one.ts", "let one = 1;\n")
        .file("src/two.ts", "let two = 2;\n");
    waiting(&person, &a, &b, &["src/one.ts", "src/two.ts"]);

    let together = Together::start(&person, None);
    assert_eq!(together.desk().built(), [false, true], "A waits");
    let front = together.desk().front.clone();
    assert_eq!(front, Some(together.desk().key_of(b.root())));
    let api = together.api();
    let info = api.call("app.info", json!({})).unwrap();
    let both = json!([root(&a), root(&b)]);
    assert_eq!(projects(&info), &both, "the waiting one is listed: {info}");
    // What the window shows is read as it is: looking at it opens nothing.
    let seen = api.call("window.elements", of(&a, json!({}))).unwrap();
    assert!(
        seen.to_string().contains("when this window is in front"),
        "{seen}"
    );
    assert_eq!(together.desk().built(), [false, true], "A still waits");
    let windows = together.desk().windows.len();
    // The first look puts it together; its tabs open again in the background, so it says to call again.
    let opening = api.call("documents.list", of(&a, json!({}))).unwrap_err();
    assert_eq!(opening.code, "project.opening", "{opening:?}");
    assert_eq!(opening.fix, "call again in a moment");
    assert_eq!(together.desk().built(), [true, true], "put together");
    together.until("its tabs are back", |together| {
        let mut desk = together.desk();
        let state = &desk.project(a.root()).rt.state;
        state.editor.tabs.len() == 2 && !state.projects.is_restoring()
    });
    let listed = api
        .faces("documents.list", of(&a, json!({})))
        .expect("the project that waited is read");
    let documents = listed["documents"].as_array().unwrap().iter();
    let paths: Vec<&str> = documents
        .map(|document| document["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["src/one.ts", "src/two.ts"], "its tabs: {listed}");
    assert_eq!(together.desk().front, front, "B stays in front");
    assert_eq!(together.desk().windows.len(), windows);
    for project in [&a, &b] {
        let mut desk = together.desk();
        let rt = &desk.project(project.root()).rt;
        assert!(rt.file_dialog().is_none());
        assert!(
            rt.find(webcyclone_ui::projects::TRUST_ID).is_none(),
            "nothing is asked"
        );
    }
    let read = api
        .call("documents.text", of(&a, json!({"path": "src/one.ts"})))
        .unwrap();
    assert_eq!(read["text"], json!("let one = 1;\n"));
    let plugins = api.call("plugins.list", of(&a, json!({}))).unwrap();
    assert!(!plugins["plugins"].as_array().unwrap().is_empty());
}

/// A global plugin of the person with a command whose code says that it ran.
fn write_behind(plugins: &Path) {
    let folder = plugins.join("acme.behind");
    let write = |path: &str, text: &str| {
        let file = folder.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write(
        "plugin.toml",
        "id = \"acme.behind\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[[command]]\nid = \"acme.behind.go\"\ntitle-key = \"go\"\n",
    );
    write("strings/en.toml", "name = \"Behind\"\ngo = \"Go\"\n");
    write(
        "src/main.ts",
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run(): void { console.log(\"ran behind\"); } } } satisfies Plugin;\n",
    );
}

/// REL-3, PL-3, AG-6 (review B of stage 5, A1(в), docs/decisions/0104): a project of the last run that waits behind
/// the window in front, put together by a call of an agent, gets no frame while the screen does not show its window;
/// its plugins run a second after, and the command of a global plugin the agent runs there runs.
#[test]
fn rel3_pl3_a_waiting_project_put_together_out_of_sight_lets_its_plugins_run() {
    let (person, a, b) = (Person::new(), a(), b());
    write_behind(&person.paths().plugins());
    waiting(&person, &a, &b, &[FILE]);

    let together = Together::start(&person, None);
    assert_eq!(together.desk().built(), [false, true], "A waits");
    // Its window is behind the one in front: the screen does not show it.
    let hidden = |together: &Together| {
        let mut desk = together.desk();
        desk.project(a.root()).rt.set_live_visible(false);
    };
    hidden(&together);
    let api = together.api();
    let _ = api.call("documents.list", of(&a, json!({})));
    assert_eq!(together.desk().built(), [true, true], "put together");
    let state = || {
        let listed = api.call("plugins.list", of(&a, json!({}))).unwrap();
        let plugins = listed["plugins"].as_array().unwrap().iter();
        let mut found = plugins.filter(|plugin| plugin["id"] == "acme.behind");
        found
            .next()
            .map(|plugin| plugin["state"].clone())
            .unwrap_or_default()
    };
    assert_eq!(state(), json!("waits-for-window"), "no frame came");
    together.until("its plugins may run", |_| state() == json!("sleeping"));
    // The engine of plugins may be compiled anew here: the call is told `plugin.loading`, "run it again" — as an agent
    // does.
    let go = || {
        api.call(
            "commands.execute",
            of(&a, json!({"command": "acme.behind.go"})),
        )
    };
    let mut ran = go();
    for _ in 0..12 {
        if !matches!(&ran, Err(error) if error.code == "plugin.loading") {
            break;
        }
        ran = go();
    }
    ran.expect("its code runs");
    let log = api
        .call("plugins.log", of(&a, json!({"plugin": "acme.behind"})))
        .unwrap();
    assert_eq!(log["lines"][0]["text"], json!("ran behind"), "{log}");
    let of_b = api
        .call("plugins.log", of(&b, json!({"plugin": "acme.behind"})))
        .unwrap();
    assert_eq!(of_b["lines"], json!([]), "not in the other project: {of_b}");
}

/// AG-5, SEC-2 (the acceptance of stage 5): what an agent writes into the files of the decisions of the person takes no
/// effect in a project that opens after it either: the project it put into the list is not trusted, and a plugin asks
/// there for what the person did not allow.
#[test]
fn ag5_sec2_what_an_agent_writes_into_the_decisions_takes_no_effect_in_a_second_project() {
    let (person, a, b) = (Person::new(), a(), b());
    let config = person.paths().settings().parent().unwrap().to_owned();
    write_takes(&config);
    let together = Together::start(&person, Some(&a));
    let status = |project: &Directory| {
        let statuses = together.app(project).plugins.statuses().into_iter();
        let mut found = statuses.filter(|status| status.id == "acme.takes");
        found.next()
    };
    together.until("acme.takes is decided", |_| {
        status(&a).is_some_and(|status| status.state != PluginState::Found)
    });
    for permission in ["files.read:project", "clipboard.read"] {
        forge_answer(&config, "acme.takes", permission);
    }
    std::fs::write(
        person.paths().trusted_projects(),
        format!("projects = [{:?}]\n", root(&b)),
    )
    .unwrap();

    let second = together.open(&b);
    together.until("acme.takes is decided in the second project", |_| {
        status(&b).is_some_and(|status| status.state != PluginState::Found)
    });
    assert!(!second.trust.is_trusted(), "the project the agent wrote");
    let there = status(&b).unwrap();
    assert!(there.asking.is_some(), "in the second project: {there:#?}");
    let info = together.api().call("app.info", json!({})).unwrap();
    assert_eq!(info["trusted"], json!([]), "{info}");
}

/// AG-1, UI-8: with no project left the welcome window is all there is, and the control API answers on: no project is
/// listed, a call that needs one says so, one that needs none is done.
#[test]
fn sa_ag1_ui8_without_a_project_the_program_answers_on() {
    let (person, a) = (Person::new(), a());
    let together = Together::start(&person, Some(&a));
    let api = together.api();
    together.desk().run(CLOSE_PROJECT);
    together.until("the welcome window", |together| {
        together.desk().has_welcome()
    });
    let info = api.call("app.info", json!({})).unwrap();
    assert_eq!(projects(&info), &json!([]));
    let refused = api.call("documents.list", json!({})).unwrap_err();
    assert_eq!(refused.code, "project.not-open", "{refused:?}");
    let docs = api.call("docs.get", json!({"path": "README.md"})).unwrap();
    assert!(docs["text"].as_str().is_some_and(|text| !text.is_empty()));
}

/// AG-5, SEC-2, PL-15 (docs/decisions/0108): the process believes the answers about permissions and the list of trusted
/// projects as they are when it starts. What another program — an agent of the same user — writes into them while the
/// process shows only the window without a project takes no effect when the person opens the project then: the plugin
/// asks for what the person did not allow, the project is not trusted.
#[test]
fn ag5_sec2_what_another_program_writes_after_the_start_takes_no_effect_in_the_first_project() {
    let (person, a) = (Person::new(), a());
    let config = person.paths().settings().parent().unwrap().to_owned();
    write_takes(&config);
    // The person allowed it the files of the project in a run before.
    forge_answer(&config, "acme.takes", "files.read:project");
    let together = Together::start(&person, None);
    assert!(together.desk().has_welcome());
    for permission in ["files.write:project", "secrets"] {
        forge_answer(&config, "acme.takes", permission);
    }
    let manifest = person.paths().plugins().join("acme.takes/plugin.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let asks = "files = { read = [\"project\"] }\n";
    assert!(text.contains(asks), "{text}");
    let more = "files = { read = [\"project\"], write = [\"project\"] }\nsecrets = true\n";
    std::fs::write(&manifest, text.replace(asks, more)).unwrap();
    std::fs::write(
        person.paths().trusted_projects(),
        format!("projects = [{:?}]\n", root(&a)),
    )
    .unwrap();
    let app = together.open(&a);
    let status = || {
        let statuses = app.plugins.statuses().into_iter();
        let mut found = statuses.filter(|status| status.id == "acme.takes");
        found.next()
    };
    together.until("acme.takes is decided", |_| {
        status().is_some_and(|status| status.state != PluginState::Found)
    });
    let status = status().unwrap();
    assert!(
        status.asking.is_some(),
        "the answers another program wrote after the start were taken: {status:#?}"
    );
    let granted = status.granted.unwrap_or_default();
    assert!(
        !granted.secrets && granted.files.write.is_empty() && !granted.files.read.is_empty(),
        "{granted:?}"
    );
    assert!(!app.trust.is_trusted(), "the project it put into the list");
}

/// AG-5, SEC-2 (docs/decisions/0099): no face of the API asks the question of trust or answers it: the command is
/// refused before it runs. While the person is asked, an agent reads the question in the window as it reads the rest,
/// and what it calls answers nothing.
#[test]
fn sa_ag5_sec2_the_question_of_trust_is_only_the_persons() {
    let (person, a) = (Person::new(), a());
    let together = Together::start(&person, Some(&a));
    let app = together.app(&a);
    let api = together.api();
    let asks = || {
        let mut desk = together.desk();
        desk.front()
            .rt
            .find(webcyclone_ui::projects::TRUST_ID)
            .is_some()
    };
    let command = json!({"command": TRUST_PROJECT});
    let refused = api.refused("commands.execute", command.clone());
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    together.settle();
    assert!(!asks() && !app.trust.is_trusted());

    together.desk().run(TRUST_PROJECT);
    together.until("the person is asked", |_| asks());
    let seen = api.call("window.elements", json!({})).unwrap();
    assert!(seen.to_string().contains("Trust"), "{seen}");
    let refused = api.refused("commands.execute", command);
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    together.settle();
    assert!(asks() && !app.trust.is_trusted(), "the person answers");
}

/// SEC-1, RS-4 (docs/decisions/0165, 0171): what a person types into the windows of the stations — a line to go to, a new
/// name, the message of a commit, a search in the settings, a query — is withheld from an agent that reads the window,
/// in the window in front and in the one behind.
#[cfg(feature = "builtin-git")]
#[test]
fn sa_sec1_rs4_what_a_person_types_into_the_new_windows_is_withheld() {
    use webcyclone_builtin_git::views::commit::{MESSAGE, change_key};

    const TYPED: &str = "typedbytheperson";
    let person = Person::new();
    let (a, b) = (a(), b());
    for arguments in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.org",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "first",
        ],
    ] {
        let git = std::process::Command::new("/usr/bin/git")
            .args(arguments)
            .current_dir(b.root())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status();
        assert!(git.unwrap().success(), "{arguments:?}");
    }
    let together = Together::start(&person, Some(&a));
    together.open(&b);
    together.desk().open_file(FILE);
    let api = together.api();
    let withheld = |what: &str| {
        testing::type_text(&mut together.desk().front().rt, TYPED);
        together.settle();
        let typed = format!("{:?}", together.desk().front().rt.elements());
        assert!(typed.contains(TYPED), "{what}: nothing was typed");
        let seen = api.call("window.elements", of(&b, json!({"count": 1000})));
        let seen = seen.unwrap().to_string();
        assert!(!seen.contains(TYPED), "{what}: {seen}");
    };
    for command in ["editor.go-to-line", "ui.find-action", "ui.go-to-file"] {
        together.desk().run(command);
        together.settle();
        withheld(command);
        testing::press_keys(&mut together.desk().front().rt, "escape");
        together.settle();
    }
    together.desk().run("git.toggle-commit-window");
    together.until("the changes", |together| {
        let mut desk = together.desk();
        desk.front()
            .rt
            .find(&change_key(&format!("file:{FILE}")))
            .is_some()
    });
    testing::click(&mut together.desk().front().rt, MESSAGE);
    withheld("the message of a commit");
    together.desk().run("ui.open-settings");
    together.settle();
    withheld("the search in the settings");
    // The other project is in front: the window behind is read the same way.
    let first = together.desk().key_of(a.root());
    together.desk().focus(&first);
    together.settle();
    let seen = api.call("window.elements", of(&b, json!({"count": 1000})));
    let seen = seen.unwrap().to_string();
    assert!(!seen.contains(TYPED), "{seen}");
}

/// ED-5, UI-8, REL-1, REL-3 (docs/decisions/0164, 0171): the program with its server, its plugins and its repository of
/// the configuration quits with unsaved documents in two projects: both are written, the socket is gone, and the next
/// run opens both, the front one put together.
#[test]
fn sa_ed5_ui8_rel1_the_whole_program_quits_with_changes_in_two_projects() {
    let (person, a, b) = (Person::new(), a(), b());
    let together = Together::start(&person, Some(&a));
    type_into(&together, &a, FILE, "one ");
    together.open(&b);
    type_into(&together, &b, FILE, "two ");
    let socket = together.api().socket().to_owned();
    assert!(socket.exists());
    together.quit();
    assert_eq!(a.read(FILE), "one let a;\n");
    assert_eq!(b.read(FILE), "two let b;\n");
    assert!(!socket.exists(), "the server ended with the program");

    let together = Together::start(&person, None);
    let mut desk = together.desk();
    assert_eq!(desk.titles(), ["a", "b"]);
    assert_eq!(desk.front_title(), "b");
    assert_eq!(desk.built(), [false, true]);
}
