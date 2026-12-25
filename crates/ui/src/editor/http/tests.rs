//! The files of requests in the window (R27), against a server of the test on this computer.

use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
};

use rune::{Key, Mods, Runtime};

use super::{
    BAR, ENVIRONMENT_BUTTON, NEW_FILE, SEND_ALL_BUTTON,
    client::Outcome,
    mark_key,
    window::{BODY, HEADERS_TAB, NOT_RUN, OPEN, PICTURE, STATUS, WINDOW},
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
            let is_a_picture = first.contains("/logo");
            let (kind, body) = match is_a_picture {
                true => ("image/svg+xml", LOGO.to_owned()),
                false => (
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
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nX-Shop: 1\r\n\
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

/// R27, RN-97: an answer that is a picture is seen in the window; a script of the request is not run, and that is said.
#[test]
fn r27_rn97_a_picture_and_a_script() {
    let (site, _asked) = server();
    let text = format!("GET {site}/logo\n\n> {{% client.log(1) %}}\n");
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
    assert!(rt.presented(NOT_RUN).is_some());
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
