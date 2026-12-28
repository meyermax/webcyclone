//! The files beside the code in the window (L1).

use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use rune::Runtime;
use webcyclone_core::{
    SettingsLayer,
    api::{
        documents::Documents as _,
        languages::{RenameAnswer, Target},
        settings::Settings as _,
        text::Position,
        values::Value,
    },
    data_files::store::{ALWAYS, NETWORK, NEVER, Reason},
};

use super::view::{ALWAYS_ID, BAR, DOWNLOAD_ID, HIDE_ID, NEVER_ID};
use crate::{
    editor::tests::{documents, front_text, open, run, typed, window},
    testing::{TestProject, click, press_keys, rect, settle, wait_until},
    window::State,
};

fn put_caret(rt: &mut Runtime<State>, at: usize) {
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

/// Waits for these lines of the list of completion.
fn lists(rt: &mut Runtime<State>, expected: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        rt.frame(1. / 60.);
        let there = rt.state.editor.language.completion_labels();
        if there == expected {
            return;
        }
        let tab = rt.state.editor.front().unwrap();
        assert!(
            Instant::now() < deadline,
            "the list has {there:?} and not {expected:?} at {} of {:?}",
            tab.edit.focus,
            tab.snapshot
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn comment(rt: &mut Runtime<State>) {
    run(rt, "editor.comment-line", Vec::new());
    settle(rt, 3);
}

/// LG-001: a file beside the code has its language when it opens, and the comments and the quotes of it. In a component
/// the script and the styles have their own ones.
#[test]
fn l1_lg001_the_files_beside_the_code_are_typed_as_their_language() {
    let vue = "<p>a</p>\n<script lang=\"ts\">\nlet b;\n</script>\n";
    let project = TestProject::new()
        .file("api/.env.local", "KEY=1\n")
        .file("App.vue", vue)
        .file("ci.yml", "a: \n");
    let mut rt = window(&project);
    let language = |rt: &Runtime<State>| rt.state.editor.front().unwrap().language.clone();

    open(&mut rt, "api/.env.local");
    assert_eq!(language(&rt), "dotenv");
    comment(&mut rt);
    assert_eq!(front_text(&rt), "# KEY=1\n");

    open(&mut rt, "ci.yml");
    assert_eq!(language(&rt), "yaml");
    put_caret(&mut rt, 3);
    typed(&mut rt, "'");
    assert_eq!(front_text(&rt), "a: ''\n");

    open(&mut rt, "App.vue");
    assert_eq!(language(&rt), "vue");
    put_caret(&mut rt, vue.find("let").unwrap());
    comment(&mut rt);
    assert!(
        front_text(&rt).contains("\n// let b;\n"),
        "{}",
        front_text(&rt)
    );
    put_caret(&mut rt, 1);
    comment(&mut rt);
    assert!(
        front_text(&rt).starts_with("<!-- <p>a</p> -->\n"),
        "{}",
        front_text(&rt)
    );
}

/// Answers every request with a schema, and writes down what it is asked.
fn server() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let writes = asked.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut bytes = [0; 4096];
            let read = stream.read(&mut bytes).unwrap_or(0);
            let first = String::from_utf8_lossy(&bytes[..read]).into_owned();
            let first = first.lines().next().unwrap_or_default().to_owned();
            let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
            let (status, body) = match path.as_str() {
                "/main.json" => ("200 OK", MAIN),
                "/ports.json" => ("200 OK", PORTS),
                _ => ("404 Not Found", "{}"),
            };
            writes.lock().unwrap().push(path);
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (site, asked)
}

const MAIN: &str = r#"{
  "properties": {
    "$schema": {"type": "string"},
    "mode": {"enum": ["fast", "slow"], "description": "How it **works**"},
    "port": {"$ref": "ports.json"}
  },
  "additionalProperties": false
}"#;
const PORTS: &str = r#"{"type": "integer", "maximum": 65535}"#;

/// What is said of the document in front.
fn problems(s: &State) -> Vec<String> {
    let project = s.project.as_ref().unwrap();
    let found = project
        .services
        .diagnostics
        .of(&s.editor.front().unwrap().name);
    let found = found
        .iter()
        .flat_map(|published| published.diagnostics.iter());
    found.map(|problem| problem.message.clone()).collect()
}

fn network(rt: &Runtime<State>) -> String {
    let settings = &rt.state.project.as_ref().unwrap().settings;
    match settings.get(NETWORK.into()) {
        Ok(Value::Text(how)) => how,
        other => panic!("{other:?}"),
    }
}

/// LG-061: a mistake in JSON is said as it is typed, and comments are right only where they may be.
#[test]
fn l3_lg061_a_mistake_in_json_is_said() {
    let project = TestProject::new()
        .file("a.json", "{\n  \"a\": 1\n}\n")
        .file("tsconfig.json", "{\n  // a\n  \"a\": [1,],\n}\n");
    let mut rt = window(&project);
    open(&mut rt, "tsconfig.json");
    settle(&mut rt, 5);
    assert_eq!(problems(&rt.state), [""; 0]);
    open(&mut rt, "a.json");
    put_caret(&mut rt, 10);
    typed(&mut rt, ",");
    wait_until(&mut rt, "the comma is said", |s| {
        problems(s) == ["JSON has no comma after the last value"]
    });
    press_keys(&mut rt, "backspace");
    wait_until(&mut rt, "nothing is wrong", |s| problems(s).is_empty());
}

/// LG-062, SEC-2: a schema comes from the network only when the person lets it; then the file has what is wrong by it, the
/// list of its keys and values, and the words about them. The next window has it from the disk.
#[test]
fn l3_lg062_sec2_a_schema_comes_when_the_person_lets_it() {
    let (site, asked) = server();
    let text = format!(
        "{{\n  \"$schema\": \"{site}/main.json\",\n  \"mode\": \"quick\",\n  \"port\": 70000,\n  \"more\": 1\n}}\n"
    );
    let project = TestProject::new().file("a.json", &text);
    let mut rt = window(&project);
    open(&mut rt, "a.json");
    wait_until(&mut rt, "the question", |s| {
        s.project
            .as_ref()
            .unwrap()
            .data_files
            .schemas
            .wanted("a.json")
            .is_some()
    });
    settle(&mut rt, 3);
    assert!(rt.presented(BAR).is_some());
    assert!(asked.lock().unwrap().is_empty() && problems(&rt.state).is_empty());

    click(&mut rt, DOWNLOAD_ID);
    wait_until(&mut rt, "what is wrong by the schema", |s| {
        problems(s).len() == 3
    });
    assert_eq!(
        problems(&rt.state),
        [
            "The value has to be one of: \"fast\", \"slow\"",
            "The number has to be 65535 at most",
            "There is no property more here",
        ]
    );
    assert_eq!(*asked.lock().unwrap(), ["/main.json", "/ports.json"]);
    settle(&mut rt, 3);
    assert!(rt.presented(BAR).is_none());
    let is_in_the_text = rt.state.editor.front().unwrap().edit.focused;
    assert!(is_in_the_text, "the keys are of the text still");

    // The list of the values, in the quotes that are there.
    put_caret(&mut rt, text.find("quick").unwrap());
    run(&rt, "editor.complete", Vec::new());
    lists(&mut rt, &["fast", "slow"]);
    settle(&mut rt, 2);
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the value is right", |s| problems(s).len() == 2);
    assert!(
        front_text(&rt).contains("\"mode\": \"fast\","),
        "{}",
        front_text(&rt)
    );

    let calls = rt.state.project.as_ref().unwrap().calls.clone();
    let document = documents(&rt).open_documents().remove(0);
    let at = Position::new(2, 4);
    let said = calls.hover(&document, at).expect("a provider");
    let said = crate::editor::tests::answer_of(&mut rt, said)
        .unwrap()
        .expect("the words")
        .value;
    assert!(
        said.contents.contains("How it **works**"),
        "{}",
        said.contents
    );

    let mut other = window(&project);
    open(&mut other, "a.json");
    wait_until(&mut other, "the schema of the disk", |s| {
        !problems(s).is_empty()
    });
    assert_eq!(
        asked.lock().unwrap().len(),
        2,
        "nobody asked the network again"
    );
}

/// LG-062: in a narrow window the buttons of the bar go under its words, and both are whole.
#[test]
fn l3_lg062_the_bar_in_a_narrow_window() {
    // Nobody asks the network before a press.
    let text = "{\"$schema\": \"https://json.schemastore.org/a.json\"}\n";
    let project = TestProject::new().file("a.json", text);
    // No tool window is open: the bar is almost as wide as the window.
    for width in [1400., 560.] {
        let state = State::opening(project.startup(), None);
        let app = crate::window::app(state);
        let mut rt = app.headless_runtime((width, 700.), rune::Env::new(false, 2.));
        wait_until(&mut rt, "the project is open", |s| s.project.is_some());
        open(&mut rt, "a.json");
        wait_until(&mut rt, "the question", |s| {
            let schemas = &s.project.as_ref().unwrap().data_files.schemas;
            schemas.wanted("a.json").is_some()
        });
        settle(&mut rt, 3);
        let says = rect(&rt, "schema-says");
        let bar = rect(&rt, BAR);
        let buttons = [DOWNLOAD_ID, ALWAYS_ID, NEVER_ID, HIDE_ID].map(|key| rect(&rt, key));
        let is_beside = buttons[0][1] < says[1] + says[3];
        assert_eq!(is_beside, width > 700., "{width}: {says:?} {buttons:?}");
        assert!(says[2] > 200., "{width}: the words are whole, {says:?}");
        let mut last = if is_beside { says[0] + says[2] } else { bar[0] };
        for button in buttons {
            assert!(button[0] + 0.5 >= last && button[2] > 30., "{width}");
            last = button[0] + button[2];
        }
        assert!(last <= bar[0] + bar[2] + 0.5, "{width}: the last one");
    }
}

/// SEC-2: "always" holds in a project that the person trusts only; "never" asks nothing, and a file may be left alone.
#[test]
fn l3_sec2_whom_the_network_hears() {
    let (site, asked) = server();
    let file = |name: &str| format!("{{\"$schema\": \"{site}/{name}.json\", \"mode\": 1}}\n");
    let project = TestProject::new()
        .file("a.json", &file("main"))
        .file("b.json", &file("gone"));
    let mut rt = window(&project);
    let set = |rt: &Runtime<State>, how: &str| {
        let settings = &rt.state.project.as_ref().unwrap().settings;
        let set = settings.set(SettingsLayer::User, NETWORK, Value::Text(how.into()));
        set.expect("the setting is known").detach();
    };
    // The settings of a project let nothing come, whatever they say.
    rt.state.project.as_ref().unwrap().trust.set(true);
    let of_the_project = project.root().join(".webcyclone/settings.toml");
    std::fs::create_dir_all(of_the_project.parent().unwrap()).unwrap();
    let says = "[data-files]\nschemas-from-the-network = \"always\"\n";
    std::fs::write(of_the_project, says).unwrap();
    wait_until(&mut rt, "the setting of the project", |s| {
        let settings = &s.project.as_ref().unwrap().settings;
        settings.get(NETWORK.into()) == Ok(Value::Text(ALWAYS.into()))
    });
    open(&mut rt, "b.json");
    wait_until(&mut rt, "the question", |s| {
        let schemas = &s.project.as_ref().unwrap().data_files.schemas;
        schemas.wanted("b.json").is_some()
    });
    assert!(asked.lock().unwrap().is_empty());
    rt.state.project.as_ref().unwrap().trust.set(false);

    set(&rt, ALWAYS);
    open(&mut rt, "a.json");
    let asks = |s: &State, name: &str| {
        let schemas = &s.project.as_ref().unwrap().data_files.schemas;
        schemas.wanted(name).is_some()
    };
    wait_until(&mut rt, "the project is not trusted", |s| asks(s, "a.json"));
    assert!(asked.lock().unwrap().is_empty());
    rt.state.project.as_ref().unwrap().trust.set(true);
    wait_until(&mut rt, "the schema", |s| !problems(s).is_empty());
    let asked_for = |path: &str| asked.lock().unwrap().iter().any(|own| own == path);
    assert!(asked_for("/main.json"));

    // One that does not come says why, and the person leaves the file alone.
    open(&mut rt, "b.json");
    wait_until(&mut rt, "why it did not come", |s| {
        let schemas = &s.project.as_ref().unwrap().data_files.schemas;
        schemas
            .wanted("b.json")
            .is_some_and(|(_, reason)| reason.is_some())
    });
    settle(&mut rt, 3);
    click(&mut rt, HIDE_ID);
    settle(&mut rt, 3);
    assert!(rt.presented(BAR).is_none());

    let other = TestProject::new().file("c.json", &file("other"));
    let mut rt = window(&other);
    open(&mut rt, "c.json");
    wait_until(&mut rt, "the question", |s| asks(s, "c.json"));
    settle(&mut rt, 3);
    click(&mut rt, NEVER_ID);
    settle(&mut rt, 3);
    assert_eq!(network(&rt), NEVER);
    assert!(rt.presented(BAR).is_none());
}

/// SEC-2: a schema comes by https only, also when the person asks for it; the bar says why there is none.
#[test]
fn l3_sec2_an_address_without_https_is_not_asked() {
    let text = "{\"$schema\": \"ftp://127.0.0.1/a.json\"}\n";
    let project = TestProject::new().file("a.json", text);
    let mut rt = window(&project);
    open(&mut rt, "a.json");
    let wanted = |s: &State| {
        let schemas = &s.project.as_ref().unwrap().data_files.schemas;
        schemas.wanted("a.json")
    };
    wait_until(&mut rt, "the question", |s| wanted(s).is_some());
    settle(&mut rt, 3);
    click(&mut rt, DOWNLOAD_ID);
    wait_until(&mut rt, "why it did not come", |s| {
        wanted(s).is_some_and(|(_, reason)| reason.is_some())
    });
    let (address, reason) = wanted(&rt.state).unwrap();
    assert_eq!(address, "ftp://127.0.0.1/a.json");
    assert_eq!(reason, Some(Reason::NotHttps));
}

/// LG-062: a schema of the project is a file of it, and is read again when it changes.
#[test]
fn l3_lg062_a_schema_of_the_project() {
    let project = TestProject::new()
        .file(
            "schemas/a.json",
            MAIN.replace("ports.json", "#/properties/mode").as_str(),
        )
        .file(
            "config/a.json",
            "{\"$schema\": \"../schemas/a.json\", \"mode\": \"x\"}\n",
        );
    let mut rt = window(&project);
    open(&mut rt, "config/a.json");
    wait_until(&mut rt, "what is wrong", |s| problems(s).len() == 1);
    settle(&mut rt, 3);
    assert!(rt.presented(BAR).is_none(), "nothing has to come");
}

const CI: &str = "\
# $schema: ./ci.json
stages: [lint, ship]
.base: &base
  image: node
  script: [go]
one:
  <<: *base
  stage: lint
two:
  stage: 1
  extra: x
";
const CI_SCHEMA: &str = r#"{
  "properties": {"stages": {"type": "array"}},
  "additionalProperties": {
    "type": "object",
    "properties": {
      "image": {"type": "string"},
      "script": {"type": "array"},
      "stage": {"type": "string", "description": "When it runs"},
      "when": {"enum": ["always", "never"]}
    },
    "required": ["script"],
    "additionalProperties": false
  }
}"#;

fn list(rt: &Runtime<State>) -> Vec<String> {
    rt.state.editor.language.completion_labels()
}

/// LG-063, LG-064: a file of GitLab CI has what is wrong by its schema, the keys and the values of it, the names of its own
/// stages, and Add Missing Properties; what an alias brings is there.
#[test]
fn l4_lg064_a_file_of_gitlab_ci() {
    let project = TestProject::new()
        .file(".gitlab-ci.yml", CI)
        .file("ci.json", CI_SCHEMA);
    let mut rt = window(&project);
    open(&mut rt, ".gitlab-ci.yml");
    wait_until(&mut rt, "what is wrong", |s| problems(s).len() == 4);
    let mut said = problems(&rt.state);
    said.sort_unstable();
    assert_eq!(
        said,
        [
            // Of the pipeline itself, without a schema (G53).
            "The job two has nothing to do: it needs script, trigger or extends",
            "The property script is missing",
            "The value has to be of the type: string",
            "There is no property extra here",
        ]
    );

    put_caret(&mut rt, CI.find("\n  extra").unwrap());
    typed(&mut rt, "\nw");
    run(&rt, "editor.complete", Vec::new());
    lists(&mut rt, &["when"]);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert!(
        front_text(&rt).contains("  stage: 1\n  when: "),
        "{}",
        front_text(&rt)
    );
    run(&rt, "editor.complete", Vec::new());
    lists(&mut rt, &["always", "never"]);
    press_keys(&mut rt, "escape");

    let text = front_text(&rt);
    put_caret(&mut rt, text.find("stage: 1").unwrap() + 8);
    press_keys(&mut rt, "backspace");
    run(&rt, "editor.complete", Vec::new());
    lists(&mut rt, &["lint", "ship"]);
    press_keys(&mut rt, "escape");
    assert!(list(&rt).is_empty());

    let text = front_text(&rt);
    put_caret(&mut rt, text.find("two:").unwrap());
    press_keys(&mut rt, "alt-enter");
    let title = "Add missing properties: script";
    wait_until(&mut rt, "the fix", |s| {
        let pick = s.editor.language.tools.pick();
        pick.is_some_and(|pick| pick.rows.iter().any(|(own, _)| own == title))
    });
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the key is there", |s| {
        s.editor
            .front()
            .unwrap()
            .edit
            .text
            .trim_end()
            .ends_with("script: []")
    });
}

/// LG-063: an alias leads to its anchor, both have a new name at once, and a pasted way becomes keys.
#[test]
fn l4_lg063_the_anchors_of_a_file() {
    let text = "a: &one\n  b: 1\nc: *one\nd: *one\n";
    let project = TestProject::new().file("a.yaml", text);
    let mut rt = window(&project);
    open(&mut rt, "a.yaml");
    settle(&mut rt, 3);
    let at =
        |what: &str| webcyclone_core::api::positions::position(text, text.find(what).unwrap() + 1);
    let calls = rt.state.project.as_ref().unwrap().calls.clone();
    let document = documents(&rt).open_documents().remove(0);
    let target = Target::Declaration;
    let found = calls
        .locate(&document, at("*one"), target)
        .expect("a provider");
    let found = crate::editor::tests::answer_of(&mut rt, found).unwrap();
    let found = found.expect("the anchor").value;
    assert_eq!(found[0].range.start, at("&one"));

    let provider = "data-files.documents";
    let renamed = calls
        .rename(provider, &document, at("*one"), "two")
        .expect("a provider");
    let renamed = crate::editor::tests::answer_of(&mut rt, renamed).unwrap();
    let RenameAnswer::Edits(edits) = renamed else {
        panic!("{renamed:?}");
    };
    assert_eq!(edits[0].edits.len(), 3);

    put_caret(&mut rt, text.len());
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        assert!(crate::editor::typing::copying::paste(
            &mut s.editor,
            id,
            "x.y.z"
        ));
    });
    settle(&mut rt, 2);
    assert!(
        front_text(&rt).ends_with("x:\n  y:\n    z: "),
        "{}",
        front_text(&rt)
    );
}

/// ED-48, LG-064: a name of JSON gets its quotes with the colon, Enter behind a value brings the comma, a pasted piece has
/// the commas around it, and the line below a key of YAML stands deeper. The setting turns it off.
#[test]
fn l22_ed48_json_and_yaml_are_typed_with_less_keys() {
    let project = TestProject::new()
        .file("a.json", "{}\n")
        .file("a.yaml", "a:\n");
    let mut rt = window(&project);
    open(&mut rt, "a.json");
    put_caret(&mut rt, 1);
    typed(&mut rt, "\nname:1");
    assert_eq!(front_text(&rt), "{\n    \"name\": 1\n}\n");
    typed(&mut rt, "\n");
    typed(&mut rt, "b:");
    assert_eq!(front_text(&rt), "{\n    \"name\": 1,\n    \"b\": \n}\n");
    let paste = |rt: &mut Runtime<State>, content: &'static str| {
        rt.update(move |s, _| {
            let id = s.editor.front.unwrap();
            assert!(crate::editor::typing::copying::paste(
                &mut s.editor,
                id,
                content
            ));
        });
        settle(rt, 2);
    };
    paste(&mut rt, "2");
    put_caret(&mut rt, 6);
    paste(&mut rt, "\"c\": 3");
    assert_eq!(
        front_text(&rt),
        "{\n    \"c\": 3,\"name\": 1,\n    \"b\": 2\n}\n"
    );

    open(&mut rt, "a.yaml");
    put_caret(&mut rt, 2);
    typed(&mut rt, "\nb");
    assert_eq!(front_text(&rt), "a:\n  b\n");

    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let off = settings.set(
        SettingsLayer::User,
        super::plugin::SMART_TYPING,
        Value::Boolean(false),
    );
    off.expect("the setting is known").detach();
    open(&mut rt, "a.json");
    put_caret(&mut rt, 1);
    typed(&mut rt, "x:");
    assert!(front_text(&rt).starts_with("{x:\n"), "{}", front_text(&rt));
}

/// LG-069: Copy Reference on a key says the way to it.
#[test]
fn l22_lg069_the_reference_of_a_key() {
    let text = "{\"scripts\": {\"build\": \"x\"}}\n";
    let project = TestProject::new()
        .file("package.json", text)
        .file("a.yaml", "a:\n  - b: 1\n")
        .file("a.ts", "let a;\n");
    let mut rt = window(&project);
    let way = |rt: &mut Runtime<State>, path: &str, at: usize| {
        open(rt, path);
        put_caret(rt, at);
        super::way_in(rt.state.editor.front().unwrap())
    };
    let at = text.find("build").unwrap();
    assert_eq!(
        way(&mut rt, "package.json", at).as_deref(),
        Some("scripts.build")
    );
    assert_eq!(way(&mut rt, "a.yaml", 7).as_deref(), Some("a[0].b"));
    assert_eq!(way(&mut rt, "a.ts", 1), None);
}

/// LG-063: the status bar says the schema of the file; another one that is chosen, or none, is written into the settings
/// of the project and holds at once.
#[test]
fn l22_lg063_the_schema_of_a_file_is_chosen() {
    let project = TestProject::new()
        .file(
            "schemas/a.json",
            MAIN.replace("ports.json", "#/properties/mode").as_str(),
        )
        .file("config/b.json", "{\"mode\": \"x\"}\n")
        .file("a.ts", "let a;\n");
    let mut rt = window(&project);
    let says = |rt: &Runtime<State>| super::view::status(&rt.state).map(|(name, _)| name);
    open(&mut rt, "a.ts");
    assert_eq!(says(&rt), None);
    open(&mut rt, "config/b.json");
    settle(&mut rt, 3);
    assert_eq!(says(&rt).as_deref(), Some("No JSON Schema"));
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let schemas = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .data_files
        .schemas
        .clone();
    let before = schemas.begin_to_look();
    let of_the_person = vec!["config/*.json = schemas/a.json".to_owned()];
    let set = settings.set(
        SettingsLayer::User,
        "data-files.schemas",
        Value::Texts(of_the_person),
    );
    set.expect("the setting is known").detach();
    wait_until(&mut rt, "what is wrong by the schema", |s| {
        problems(s).len() == 1
    });
    // A look that began before the schema was here ends last: it does not take away what is wrong by the schema.
    schemas.say("config/b.json", before, || panic!("an older look is heard"));
    settle(&mut rt, 3);
    assert_eq!(says(&rt).as_deref(), Some("a.json"));

    click(&mut rt, crate::shell::status_bar::SCHEMA_KEY);
    settle(&mut rt, 3);
    click(&mut rt, &crate::editor::menu::view::item_key("no-schema"));
    wait_until(&mut rt, "nothing is wrong without a schema", |s| {
        problems(s).is_empty()
    });
    settle(&mut rt, 3);
    assert_eq!(says(&rt).as_deref(), Some("No JSON Schema"));
    let written = std::fs::read_to_string(project.root().join(".webcyclone/settings.toml"));
    let written = written.unwrap_or_default();
    assert!(written.contains("/config/b.json = none"), "{written}");
}

/// LG-070: a code has the names of the files `.env` beside it and above it after `process.env.`, a name leads to its files,
/// the nearest first, and a name that a file has twice is said. A file that changes is read again.
#[test]
fn l24_lg070_a_code_knows_the_variables_of_the_project() {
    let code = "const a = process.env.API_KEY;\n";
    let project = TestProject::new()
        .file(".env", "API_KEY=1\nHOST=a\nHOST=b\n")
        .file(
            "api/.env.local",
            "API_KEY=2\nPORT=3\nURL=http://x:${PORT}\n",
        )
        .file("api/src/a.ts", code)
        .file("b.ts", "");
    let mut rt = window(&project);
    open(&mut rt, "api/src/a.ts");
    let names = |s: &State, path: &str| {
        let envs = &s.project.as_ref().unwrap().data_files.envs;
        let names = envs.names_for(path).into_iter();
        names
            .map(|(name, files)| format!("{name}: {files}"))
            .collect::<Vec<_>>()
    };
    let all = [
        "API_KEY: api/.env.local, .env",
        "PORT: api/.env.local",
        "URL: api/.env.local",
        "HOST: .env",
    ];
    wait_until(&mut rt, "the variables", |s| {
        names(s, "api/src/a.ts") == all
    });
    assert_eq!(names(&rt.state, "b.ts"), ["API_KEY: .env", "HOST: .env"]);
    let offered = |rt: &Runtime<State>, at: usize| -> Vec<String> {
        let items = crate::editor::completion::own::items(&rt.state.editor, at).into_iter();
        let items = items.filter(|item| item.is_a_name());
        items.map(|item| item.item.label).collect()
    };
    settle(&mut rt, 2);
    let start = code.find("API").unwrap();
    assert_eq!(offered(&rt, start), ["API_KEY", "PORT", "URL", "HOST"]);
    assert!(offered(&rt, 0).is_empty());

    let calls = rt.state.project.as_ref().unwrap().calls.clone();
    let target = Target::Declaration;
    let leads = |rt: &mut Runtime<State>, path: &str, text: &str, at: usize| -> Vec<String> {
        let open = documents(rt).open_documents().into_iter();
        let document = open
            .into_iter()
            .find(|document| document.path == path)
            .unwrap();
        let place = webcyclone_core::api::positions::position(text, at);
        let found = calls.locate(&document, place, target).expect("a provider");
        let found = crate::editor::tests::answer_of(rt, found).unwrap();
        let found = found
            .map(|found| found.value)
            .unwrap_or_default()
            .into_iter();
        found
            .map(|place| format!("{}:{}", place.path, place.range.start.line))
            .collect()
    };
    let found = leads(&mut rt, "api/src/a.ts", code, start + 2);
    assert_eq!(found, ["api/.env.local:0", ".env:0"]);

    open(&mut rt, "api/.env.local");
    let text = front_text(&rt);
    let at = text.find("{PORT").unwrap() + 2;
    let found = leads(&mut rt, "api/.env.local", &text, at);
    assert_eq!(found, ["api/.env.local:1"]);
    put_caret(&mut rt, 0);
    typed(&mut rt, "X");
    wait_until(&mut rt, "the new name", |s| {
        names(s, "api/src/a.ts")[0].starts_with("XAPI_KEY")
    });

    open(&mut rt, ".env");
    wait_until(&mut rt, "the name that is there twice", |s| {
        problems(s) == ["The file has HOST above: only one of them counts"]
    });
}

/// LG-066: Structure has the parts of the languages without a server.
#[test]
fn l23_lg066_structure_of_the_files_beside_the_code() {
    let project = TestProject::new()
        .file("a.md", "# One\n## Two\n")
        .file("a.css", ".a {}\n")
        .file("a.yaml", "a:\n  b: 1\n")
        .file(".env", "A=1\n");
    let mut rt = window(&project);
    for (path, expected) in [
        ("a.md", vec!["One", "Two"]),
        ("a.css", vec![".a"]),
        ("a.yaml", vec!["a", "b"]),
        (".env", vec!["A"]),
    ] {
        open(&mut rt, path);
        let calls = rt.state.project.as_ref().unwrap().calls.clone();
        let mut open = documents(&rt).open_documents().into_iter();
        let document = open.find(|document| document.path == path).unwrap();
        let symbols = calls.document_symbols(&document).expect("a provider");
        let symbols = crate::editor::tests::answer_of(&mut rt, symbols).unwrap();
        let symbols = symbols.expect("the parts").value.into_iter();
        let names: Vec<String> = symbols.map(|symbol| symbol.name).collect();
        assert_eq!(names, expected, "{path}");
    }
}

/// The places that a byte of the document in front leads to: the file, the line and the column.
fn leads_to(rt: &mut Runtime<State>, target: Target, at: usize) -> Vec<String> {
    let calls = rt.state.project.as_ref().unwrap().calls.clone();
    let tab = rt.state.editor.front().unwrap();
    let (name, text) = (tab.name.clone(), tab.snapshot.clone());
    let mut open = documents(rt).open_documents().into_iter();
    let document = open.find(|document| document.path == name).unwrap();
    let place = webcyclone_core::api::positions::position(&text, at);
    let found = calls.locate(&document, place, target).expect("a provider");
    let found = crate::editor::tests::answer_of(rt, found).unwrap();
    let found = found.map(|found| found.value).unwrap_or_default();
    let found = found.into_iter().map(|place| {
        let start = place.range.start;
        format!("{}:{}:{}", place.path, start.line, start.character)
    });
    found.collect()
}

/// GT-194: a file of GitLab CI without a schema: the variables behind `$`, the jobs and the stages of the files it takes in,
/// the ways to a job, a variable and a file, the new name of a job everywhere, and a name that leads nowhere.
#[test]
fn g53_gt194_the_names_of_gitlab_ci() {
    let text = "include:\n  - local: /ci/base.yml\nvariables:\n  IMAGE: node\none:\n  extends: .base\n  \
                script: [echo $IMAGE $CI_JOB_ID]\ntwo:\n  needs: [one]\n  script: [echo $]\n";
    let base = "stages: [lint, ship]\n.base:\n  image: a\ninclude: ci/more.yml\n";
    let project = TestProject::new()
        .file(".gitlab-ci.yml", text)
        .file("ci/base.yml", base)
        .file("ci/more.yml", "far:\n  script: [a]\n")
        .file(
            "alone.gitlab-ci.yml",
            "one:\n  needs: [gone]\n  script: [a]\n",
        );
    let mut rt = window(&project);
    open(&mut rt, "alone.gitlab-ci.yml");
    wait_until(&mut rt, "the name that leads nowhere", |s| {
        problems(s) == ["There is no job gone in this file"]
    });
    open(&mut rt, ".gitlab-ci.yml");
    settle(&mut rt, 3);
    assert!(problems(&rt.state).is_empty(), "a name may be elsewhere");
    let at = |what: &str| text.find(what).unwrap();
    let mut way = |what: &str, forward: usize| {
        let found = leads_to(&mut rt, Target::Declaration, at(what) + forward);
        found.join(" ")
    };
    assert_eq!(way("/ci/base", 3), "ci/base.yml:0:0");
    assert_eq!(way(".base\n", 2), "ci/base.yml:1:0", "in the other file");
    assert_eq!(way("$IMAGE", 3), ".gitlab-ci.yml:3:2");
    assert_eq!(way("[one]", 2), ".gitlab-ci.yml:4:0");
    assert_eq!(way("$CI_JOB", 3), "");
    let usages = leads_to(&mut rt, Target::Usages, at("one:") + 1);
    assert_eq!(usages, [".gitlab-ci.yml:4:0", ".gitlab-ci.yml:8:10"]);

    put_caret(&mut rt, at("$]") + 1);
    typed(&mut rt, "IM");
    run(&rt, "editor.complete", Vec::new());
    wait_until(&mut rt, "the variables", |s| {
        let labels = s.editor.language.completion_labels();
        labels.first().is_some_and(|label| label == "IMAGE")
            && labels.iter().any(|label| label == "CI_JOB_IMAGE")
    });
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert!(
        front_text(&rt).contains("[echo $IMAGE]\n"),
        "{}",
        front_text(&rt)
    );

    // The jobs of the files that are taken in, and of the ones that they take in.
    let needs = front_text(&rt).find("[one]").unwrap() + 4;
    put_caret(&mut rt, needs);
    typed(&mut rt, ", ");
    run(&rt, "editor.complete", Vec::new());
    lists(&mut rt, &["one", "far"]);
    press_keys(&mut rt, "escape");

    let calls = rt.state.project.as_ref().unwrap().calls.clone();
    let mut documents = documents(&rt).open_documents().into_iter();
    let document = documents.find(|document| document.path == ".gitlab-ci.yml");
    let document = document.unwrap();
    let said = calls
        .hover(&document, Position::new(6, 26))
        .expect("a provider");
    let said = crate::editor::tests::answer_of(&mut rt, said).unwrap();
    let said = said.expect("the words").value.contents;
    assert!(said.contains("The number of the job"), "{said}");
    let renamed = calls.rename(
        "data-files.documents",
        &document,
        Position::new(4, 1),
        "first",
    );
    let renamed = renamed.expect("a provider");
    let renamed = crate::editor::tests::answer_of(&mut rt, renamed).unwrap();
    let RenameAnswer::Edits(edits) = renamed else {
        panic!("{renamed:?}");
    };
    assert_eq!(edits[0].edits.len(), 2);
}

/// GT-200: a workflow of GitHub has the names of its expressions with their words, leads to a step, a job and a file, and
/// says what is not there.
#[test]
fn g53_gt200_the_names_of_a_workflow() {
    let text = "jobs:\n  build:\n    runs-on: x\n    steps:\n      - id: meta\n        uses: ./ci/meta\n      \
                - run: echo ${{ steps.meta.outcome }}\n      - run: echo ${{ steps.gone.outcome }}\n  ship:\n    \
                runs-on: x\n    needs: build\n    steps:\n      - run: echo ${{ needs.build.result }} HERE\n";
    let path = ".github/workflows/a.yml";
    let project = TestProject::new().file(path, text).file(
        "ci/meta/action.yaml",
        "runs: {using: composite, steps: []}\n",
    );
    let mut rt = window(&project);
    open(&mut rt, path);
    wait_until(&mut rt, "the step that is not there", |s| {
        problems(s) == ["No step of the job has the id gone"]
    });
    let at = |what: &str| text.find(what).unwrap();
    let mut way = |what: &str, forward: usize| {
        let found = leads_to(&mut rt, Target::Declaration, at(what) + forward);
        found.join(" ")
    };
    assert_eq!(way("steps.meta", 8), format!("{path}:4:12"));
    assert_eq!(way("needs.build", 8), format!("{path}:1:2"));
    assert_eq!(way("needs: build", 8), format!("{path}:1:2"));
    assert_eq!(way("./ci/meta", 4), "ci/meta/action.yaml:0:0");

    let here = at("HERE");
    put_caret(&mut rt, here);
    typed(&mut rt, "${{ needs.");
    run(&rt, "editor.complete", Vec::new());
    lists(&mut rt, &["build"]);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    typed(&mut rt, ".");
    run(&rt, "editor.complete", Vec::new());
    lists(&mut rt, &["outputs", "result"]);
    press_keys(&mut rt, "escape");
    let made = front_text(&rt);
    assert_eq!(made.matches("${{ needs.build.").count(), 2, "{made}");
}
