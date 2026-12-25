//! The files of requests in the window (R27), against a server of the test on this computer.

use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

use rune::{Key, Mods, Runtime};
use webcyclone_core::{TrustLevel, UserPath, api::settings::Setting};

use super::{
    BAR, ENVIRONMENT_BUTTON, NEW_FILE, SEND_ALL_BUTTON,
    client::Outcome,
    mark_key,
    window::{BODY, HEADERS_TAB, OPEN, PICTURE, STATUS, TESTS, TESTS_TAB, WINDOW},
};
use crate::{
    editor::{
        code_view::menu::{MENU, item_key, opened},
        tests::{front_text, open, press, run, typed, window},
    },
    navigation::STRUCTURE,
    testing::{TestProject, click, element, press_keys, settle, wait_until},
    window::State,
};

const FILE: &str = "api/shop.http";
const LOGO: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"8\"><rect width=\"16\" height=\"8\"/></svg>";

/// Answers every request with its first line in a JSON, and writes down what it is asked.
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
            let whole = String::from_utf8_lossy(&bytes[..read]).into_owned();
            let first = whole.lines().next().unwrap_or_default().to_owned();
            writes.lock().unwrap().push(whole);
            let (kind, body) = match first.split(' ').nth(1).unwrap_or_default() {
                "/logo" => ("image/svg+xml", LOGO.to_owned()),
                "/token" => (
                    "application/json",
                    r#"{"access_token":"t0k","expires_in":600}"#.to_owned(),
                ),
                _ => (
                    "application/json",
                    format!("{{\"asked\":\"{first}\",\"ok\":true}}"),
                ),
            };
            let status = if first.contains("/gone") {
                "404 Not Found"
            } else {
                "200 OK"
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nX-Shop: 1\r\nSet-Cookie: seen=1; Path=/\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (site, asked)
}

fn started(site: &str) -> (TestProject, Runtime<State>, String) {
    let text = format!(
        "@host = {site}\n### List\nGET {{{{host}}}}/items\n\n### Gone\nGET {{{{host}}}}/gone?key={{{{key}}}}\n"
    );
    let project = TestProject::new().file(FILE, &text).file(
        "http-client.env.json",
        r#"{"dev": {"key": "a"}, "prod": {"key": "b"}}"#,
    );
    let mut rt = window(&project);
    open(&mut rt, FILE);
    settle(&mut rt, 2);
    (project, rt, text)
}

fn trust(rt: &Runtime<State>) {
    rt.state.project.as_ref().unwrap().trust.set(true);
}

/// What became of the requests, the latest first.
fn outcomes(s: &State) -> Vec<String> {
    let answers = s.editor.parts.http.client.window.answers.borrow();
    let outcomes = answers.entries().map(|entry| match &entry.outcome {
        Outcome::Waiting => format!("{} waits", entry.title),
        Outcome::Answered(answer) => format!("{} {}", entry.title, answer.status),
        Outcome::Failed(reason) => format!("{} {reason}", entry.title),
    });
    outcomes.collect()
}

fn note(s: &State) -> Option<String> {
    s.editor.language.tools.note().map(str::to_owned)
}

/// R27, RN-96, RN-97: a request has its mark, which sends it; the window shows its status and its body for reading, and its
/// headers. Without trust nothing goes to the server.
#[test]
fn r27_rn97_a_mark_sends_its_request() {
    let (site, asked) = server();
    let (_project, mut rt, text) = started(&site);
    assert!(rt.presented(BAR).is_some());
    let mark = mark_key(text.find("GET").unwrap());
    let label = element(&rt, &mark).label.clone();
    assert_eq!(label.as_deref(), Some("Send List"));
    click(&mut rt, &mark);
    settle(&mut rt, 2);
    let said = note(&rt.state).unwrap();
    assert!(said.contains("only in a project that you trust"), "{said}");
    assert!(outcomes(&rt.state).is_empty() && asked.lock().unwrap().is_empty());

    trust(&rt);
    click(&mut rt, &mark);
    wait_until(&mut rt, "the answer", |s| outcomes(s) == ["List 200"]);
    settle(&mut rt, 4);
    assert!(rt.state.shell.places.is_shown(WINDOW));
    let status = element(&rt, STATUS).label.clone().unwrap();
    assert!(status.starts_with("HTTP/1.1 200 OK · "), "{status}");
    let body = element(&rt, BODY).label.clone().unwrap();
    assert_eq!(
        body,
        "{\n  \"asked\": \"GET /items HTTP/1.1\",\n  \"ok\": true\n}"
    );
    click(&mut rt, HEADERS_TAB);
    settle(&mut rt, 2);
    let headers = element(&rt, BODY).label.clone().unwrap();
    assert!(headers.contains("X-Shop: 1"), "{headers}");
    click(&mut rt, OPEN);
    wait_until(&mut rt, "the body is a file", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name.contains("/response-1-") && tab.name.ends_with(".json"))
    });
}

/// R27, RN-98: a variable that nobody knows is told and nothing is sent; the environment of the list gives it, and the
/// project remembers it. The keys send the request of the caret.
#[test]
fn r27_rn98_the_environment_of_a_request() {
    let (site, asked) = server();
    let (_project, mut rt, text) = started(&site);
    trust(&rt);
    let put_caret = |rt: &mut Runtime<State>| {
        let at = text.find("/gone").unwrap();
        rt.update(move |s, _| {
            let id = s.editor.front.unwrap();
            s.editor.tab_mut(id).unwrap().edit.set_caret(at);
            s.editor.touched();
        });
        settle(rt, 2);
    };
    put_caret(&mut rt);
    press_keys(&mut rt, "ctrl-enter");
    let unknown = "Gone Nobody knows the value of {{key}}";
    wait_until(&mut rt, "the unknown value", |s| {
        outcomes(s)
            .first()
            .is_some_and(|it| it.starts_with(unknown))
    });
    assert!(asked.lock().unwrap().is_empty());

    click(&mut rt, ENVIRONMENT_BUTTON);
    wait_until(&mut rt, "the list", |s| opened(s).is_some());
    settle(&mut rt, 2);
    assert!(rt.presented(MENU).is_some());
    let titles: Vec<String> = {
        let menu = opened(&rt.state).unwrap();
        menu.items().map(|item| item.title.clone()).collect()
    };
    assert_eq!(titles, ["No Environment", "dev", "prod"]);
    click(&mut rt, &item_key(2));
    settle(&mut rt, 2);
    let button = element(&rt, ENVIRONMENT_BUTTON).label.clone();
    assert_eq!(button.as_deref(), Some("Run with: prod"));
    put_caret(&mut rt);
    press_keys(&mut rt, "ctrl-enter");
    wait_until(&mut rt, "the answer", |s| outcomes(s)[0] == "Gone 404");
    assert!(asked.lock().unwrap()[0].starts_with("GET /gone?key=b "));
}

/// R27, RN-97: Run All sends the requests in the order of the file, one after another.
#[test]
fn r27_rn97_every_request_of_the_file() {
    let (site, asked) = server();
    let (_project, mut rt, _text) = started(&site);
    trust(&rt);
    click(&mut rt, SEND_ALL_BUTTON);
    wait_until(&mut rt, "both ended", |s| {
        let outcomes = outcomes(s);
        outcomes.len() == 2 && !outcomes.iter().any(|it| it.ends_with("waits"))
    });
    let ended = outcomes(&rt.state);
    assert_eq!(ended[1], "List 200");
    assert!(ended[0].starts_with("Gone Nobody knows"), "{ended:?}");
    assert_eq!(asked.lock().unwrap().len(), 1);
}

/// R27, RN-96: the names of the headers and their values come as they are typed, only the rest of a name goes in; and
/// Structure has the variables and the requests of the file.
#[test]
fn r27_rn96_a_file_is_written_as_any_code() {
    let (_project, mut rt, text) = started("http://127.0.0.1:1");
    let at = text.find("/items").unwrap() + "/items".len();
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(at);
        s.editor.touched();
    });
    settle(&mut rt, 2);
    let offers = |s: &State, name: &str| {
        let labels = s.editor.language.completion_labels();
        labels.first().is_some_and(|label| label == name)
    };
    typed(&mut rt, "\nCont");
    wait_until(&mut rt, "the headers", |s| offers(s, "Content-Disposition"));
    typed(&mut rt, "ent-T");
    wait_until(&mut rt, "the one header", |s| offers(s, "Content-Type"));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt, 2);
    assert!(front_text(&rt).contains("/items\nContent-Type: \n"));
    typed(&mut rt, "application/js");
    wait_until(&mut rt, "the kinds", |s| offers(s, "application/json"));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt, 2);
    let line = "/items\nContent-Type: application/json\n";
    assert!(front_text(&rt).contains(line), "{}", front_text(&rt));

    press_keys(&mut rt, "cmd-7");
    wait_until(&mut rt, "the symbols", |s| {
        s.tool_windows.rows(STRUCTURE) == ["host", "List", "Gone"]
    });
}

/// R27, RN-97: an answer that is a picture is seen in the window.
#[test]
fn r27_rn97_a_picture_in_the_window() {
    let (site, _asked) = server();
    let text = format!("GET {site}/logo\n");
    let project = TestProject::new().file(FILE, &text);
    let mut rt = window(&project);
    open(&mut rt, FILE);
    settle(&mut rt, 2);
    trust(&rt);
    click(&mut rt, SEND_ALL_BUTTON);
    wait_until(&mut rt, "the answer", |s| {
        outcomes(s).first().is_some_and(|it| it.ends_with(" 200"))
    });
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    while rt.presented(PICTURE).is_none() && std::time::Instant::now() < deadline {
        rt.frame(1. / 60.);
        thread::sleep(std::time::Duration::from_millis(3));
    }
    assert_eq!(element(&rt, PICTURE).label.as_deref(), Some("16 × 8"));
    // Its text is a click away: the file is an SVG.
    assert!(rt.presented(BODY).is_none());
}

/// R27, RN-96: requests to try something are in a file that is no part of the project; each time it is another one.
#[test]
fn r27_rn96_a_file_outside_of_the_project() {
    let project = TestProject::new();
    let mut rt = window(&project);
    for number in 1..=2 {
        run(&rt, NEW_FILE, Vec::new());
        let name = format!("/requests-{number}.http");
        wait_until(&mut rt, "the new file", |s| {
            let front = s.editor.front();
            front.is_some_and(|tab| tab.name.ends_with(&name) && tab.language == "http")
        });
    }
    assert!(front_text(&rt).starts_with("### New Request\nGET "));
}

/// What every script leaves here: the variable that the request needs, two checks and a line.
const LEFT: &str = r#"{"globals":{"token":"g"},"variables":{"id":7},"tests":[{"name":"it is there","error":null},{"name":"it is new","error":"too old"}],"log":["said"]}"#;

/// The window has this program for its scripts.
fn node(project: TestProject) -> TestProject {
    let program = project.root().join("node-of-the-test");
    write_node(&program);
    let program = program.display().to_string();
    project.settings(&format!("[lsp]\nnode = {program:?}\n"))
}

/// A program for the scripts: it writes down the module that it gets, and leaves [`LEFT`] behind the mark of it.
fn write_node(program: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt as _;

    let script = format!(
        "#!/bin/sh\ncat > module.txt\nmark=$(sed -n 's/^const \\$mark = \"\\(.*\\)\";$/\\1/p' module.txt)\n\
         cat module.txt >> modules.txt\nprintf '\\n%s%s\\n' \"$mark\" '{LEFT}'\n"
    );
    std::fs::write(program, script).unwrap();
    std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The window with a file of requests in a project that the person trusts.
fn with(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    // The Node.js of the person is a setting of the servers of the languages, which this window has not.
    let node = Setting {
        program: true,
        ..webcyclone_core::testing::setting("lsp.node", String::new())
    };
    let servers = webcyclone_core::testing::plugin("lsp", vec![node.into()]);
    let registry = &rt.state.project.as_ref().unwrap().registry;
    let registered = registry.register(servers, TrustLevel::BuiltIn);
    registered.expect("the setting");
    open(&mut rt, FILE);
    settle(&mut rt, 2);
    trust(&rt);
    rt
}

/// R28, RN-99: the script before a request gives it a variable, the one after it knows the answer; the window has what they
/// checked and wrote.
#[test]
fn r28_rn99_the_scripts_of_a_request() {
    let (site, asked) = server();
    let text = format!(
        "< {{% before() %}}\nGET {site}/items/{{{{id}}}}?{{{{token}}}}\n\n> {{% after() %}}\n"
    );
    let project = node(TestProject::new().file(FILE, &text));
    let mut rt = with(&project);
    click(&mut rt, SEND_ALL_BUTTON);
    wait_until(&mut rt, "the answer", |s| {
        outcomes(s).first().is_some_and(|it| !it.ends_with("waits"))
    });
    settle(&mut rt, 4);
    let outcome = outcomes(&rt.state).remove(0);
    assert!(outcome.ends_with(" 200"), "{outcome}");
    let first = asked.lock().unwrap()[0].clone();
    assert!(first.starts_with("GET /items/7?g "), "{first}");
    let modules = std::fs::read_to_string(project.root().join("api/modules.txt")).unwrap();
    let (before, after) = modules.split_once("before()").unwrap();
    assert!(before.contains("\"response\":null"));
    assert!(after.contains("\"status\":200") && after.trim_end().ends_with("after()"));
    let tab = element(&rt, TESTS_TAB).label.clone();
    assert_eq!(tab.as_deref(), Some("Tests 2 of 4"));
    click(&mut rt, TESTS_TAB);
    settle(&mut rt, 2);
    assert!(rt.presented(TESTS).is_some() && rt.presented(BODY).is_none());
    let checked = {
        let answers = rt.state.editor.parts.http.client.window.answers.borrow();
        answers.shown().unwrap().checked.clone().unwrap()
    };
    assert_eq!(checked.log, ["said", "said"]);
    assert_eq!(checked.tests[1].error.as_deref(), Some("too old"));
    assert_eq!(checked.error, None);
}

/// R28, RN-99: without the setting Node.js is the one that the shell of the person has: the program itself may have been
/// started without its `PATH`.
#[test]
fn r28_rn99_node_is_where_the_shell_has_it() {
    let (site, _) = server();
    let text = format!("GET {site}/a\n\n> {{% after() %}}\n");
    let project = TestProject::new().file(FILE, &text).file("bin/node", "");
    write_node(&project.root().join("bin/node"));
    let mut rt = with(&project);
    let path = format!("{}/bin:/usr/bin:/bin", project.root().display());
    let processes = rt.state.project.as_ref().unwrap().processes.clone();
    let _ = processes.with_user_path(UserPath::given(path));
    click(&mut rt, SEND_ALL_BUTTON);
    wait_until(&mut rt, "the answer", |s| {
        outcomes(s).first().is_some_and(|it| !it.ends_with("waits"))
    });
    let answers = rt.state.editor.parts.http.client.window.answers.borrow();
    let checked = answers.shown().unwrap().checked.clone().unwrap();
    assert_eq!(checked.error, None);
    assert_eq!(checked.tests.len(), 2);
}

/// R28, RN-101: the token of a sign-in is asked for once and goes with every request; the cookies of an answer come back
/// with the next one, unless the request does not want them.
#[test]
fn r28_rn101_the_token_and_the_cookies() {
    let (site, asked) = server();
    let text = format!(
        "GET {site}/a\nAuthorization: Bearer {{{{$auth.token(\"shop\")}}}}\n\n###\nGET {site}/b\n\
         Authorization: Bearer {{{{$auth.token(\"shop\")}}}}\n\n###\n# @no-cookie-jar\nGET {site}/c\n"
    );
    let private = format!(
        r#"{{"$shared": {{"Security": {{"Auth": {{"shop": {{"Type": "OAuth2", "Grant Type": "Client Credentials",
            "Token URL": "{site}/token", "Client ID": "web", "Client Secret": "x"}}}}}}}}}}"#
    );
    let project = TestProject::new().file(FILE, &text);
    let project = project.file("http-client.private.env.json", &private);
    let mut rt = with(&project);
    click(&mut rt, SEND_ALL_BUTTON);
    wait_until(&mut rt, "the answers", |s| {
        let outcomes = outcomes(s);
        outcomes.len() == 3 && outcomes.iter().all(|it| it.ends_with(" 200"))
    });
    let asked = asked.lock().unwrap().clone();
    let first = |request: &String| request.lines().next().unwrap_or_default().to_owned();
    let lines: Vec<String> = asked.iter().map(first).collect();
    let expected = ["POST /token", "GET /a", "GET /b", "GET /c"];
    assert_eq!(lines, expected.map(|line| format!("{line} HTTP/1.1")));
    assert!(asked[0].contains("Authorization: Basic d2ViOng="));
    assert!(asked[1].contains("Authorization: Bearer t0k") && asked[2].contains("Bearer t0k"));
    assert!(asked[2].contains("Cookie: seen=1") && !asked[3].contains("Cookie:"));
}

/// R28, RN-101: a sign-in in the browser of the person: the page of the server opens there, and the code that it brings back
/// becomes the token of the request.
#[test]
fn r28_rn101_the_person_signs_in_in_the_browser() {
    let (site, asked) = server();
    let text = format!("GET {site}/a\nAuthorization: Bearer {{{{$auth.token(\"shop\")}}}}\n");
    let private = format!(
        r#"{{"$shared": {{"Security": {{"Auth": {{"shop": {{"Type": "OAuth2", "Grant Type": "Authorization Code",
            "Auth URL": "{site}/sign", "Token URL": "{site}/token", "Client ID": "web"}}}}}}}}}}"#
    );
    let project = TestProject::new().file(FILE, &text);
    let project = project.file("http-client.private.env.json", &private);
    let mut rt = with(&project);
    click(&mut rt, SEND_ALL_BUTTON);
    wait_until(&mut rt, "the page", |_| !project.links().is_empty());
    let page = project.links().remove(0);
    let begins = format!("{site}/sign?response_type=code&client_id=web&redirect_uri=");
    assert!(page.starts_with(&begins), "{page}");
    let value = |name: &str| {
        let mut pairs = page
            .split(['?', '&'])
            .filter_map(|pair| pair.split_once('='));
        let found = pairs.find(|(known, _)| *known == name);
        found.unwrap().1.replace("%3A", ":").replace("%2F", "/")
    };
    assert!(
        asked.lock().unwrap().is_empty(),
        "nothing goes before the person signed in"
    );
    let back = value("redirect_uri");
    let host = back.trim_start_matches("http://").trim_end_matches('/');
    let mut browser = TcpStream::connect(host).unwrap();
    let state = value("state");
    write!(browser, "GET /?code=c0de&state={state} HTTP/1.1\r\n\r\n").unwrap();
    let mut said = String::new();
    browser.read_to_string(&mut said).unwrap();
    assert!(said.contains("You are signed in."), "{said}");
    wait_until(&mut rt, "the answer", |s| {
        outcomes(s).first().is_some_and(|it| it.ends_with(" 200"))
    });
    let asked = asked.lock().unwrap().clone();
    assert!(asked[0].starts_with("POST /token "), "{}", asked[0]);
    assert!(asked[1].contains("Authorization: Bearer t0k"));
}

/// R28, RN-100: a command of curl is pasted as its request; the request goes to the clipboard as a command with its values.
#[test]
fn r28_rn100_curl_comes_and_goes() {
    let (_project, mut rt, text) = started("http://127.0.0.1:1");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let end = text.len();
    let put_caret = |rt: &mut Runtime<State>, at: usize| {
        rt.update(move |s, _| {
            let id = s.editor.front.unwrap();
            s.editor.tab_mut(id).unwrap().edit.set_caret(at);
            s.editor.touched();
        });
        settle(rt, 2);
    };
    put_caret(&mut rt, end);
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        crate::editor::typing::copying::paste(&mut s.editor, id, "curl -L -H 'X-A: 1' http://a/b");
    });
    settle(&mut rt, 2);
    assert!(front_text(&rt).ends_with("GET http://a/b\nX-A: 1\n"));
    put_caret(&mut rt, text.find("/items").unwrap());
    run(&rt, super::COPY_AS_CURL, Vec::new());
    wait_until(&mut rt, "it is in the clipboard", |s| {
        note(s).is_some_and(|it| it.contains("in the clipboard"))
    });
    let expected = "curl http://127.0.0.1:1/items \\\n  --location";
    let copied = clipboard.content().map(|content| content.text().to_owned());
    assert_eq!(copied.as_deref(), Some(expected));
}

/// R28, RN-100: the collection of Postman in front becomes a file of requests; a file of something else is told.
#[test]
fn r28_rn100_a_collection_of_postman_opens() {
    let collection = r#"{"info": {}, "item": [{"name": "List", "request": {"method": "GET", "url": "http://a"}}]}"#;
    let project = TestProject::new().file("shop.json", collection);
    let project = project.file("other.json", "{}\n");
    let mut rt = window(&project);
    open(&mut rt, "other.json");
    run(&rt, super::IMPORT_POSTMAN, Vec::new());
    wait_until(&mut rt, "why it is none", |s| {
        note(s).is_some_and(|it| it.starts_with("This is no file of Postman"))
    });
    open(&mut rt, "shop.json");
    run(&rt, super::IMPORT_POSTMAN, Vec::new());
    wait_until(&mut rt, "the requests", |s| {
        let front = s.editor.front();
        front.is_some_and(|tab| {
            tab.language == "http" && tab.edit.text == "### List\nGET http://a\n"
        })
    });
}
