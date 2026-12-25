//! A Dockerfile (R31), the tool window Docker and a file of Compose (R30) in the window, with a program `docker` of the
//! test.

use std::{fs, io::Write as _, os::unix::fs::PermissionsExt as _, path::Path};

use rune::Runtime;
use webcyclone_core::api::commands::Argument;

use super::{
    mark_key,
    plugin::{DELETE, ELEMENT, REFRESH, STOP, TOGGLE_WINDOW, WINDOW},
    service_key,
    things::Thing,
};
use crate::{
    editor::{
        code_view::menu::opened as opened_menu,
        tests::{open, run, typed, window},
    },
    navigation::STRUCTURE,
    testing::{TestProject, click, element, press_keys, settle, wait_until},
    window::State,
};

const FILE: &str = "api/Dockerfile";
const TEXT: &str =
    "FROM node:22 AS build\nRUM npm ci\nFROM nginx AS web\nCOPY --from=build /a /b\n";

/// A project whose `docker` knows two images.
fn project() -> TestProject {
    let project = TestProject::new().file(FILE, TEXT);
    let program = project.root().join("docker-of-the-test");
    let script = "#!/bin/sh\n[ \"$1 $2\" = 'image ls' ] && printf 'team/api:1\\nteam/web:2\\n<none>:<none>\\n'\n";
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let settings = format!("[docker]\npath = {:?}\n", program.display().to_string());
    project.settings(&settings)
}

fn opened(project: &TestProject) -> Runtime<State> {
    opened_with(project, FILE)
}

fn put_caret(rt: &mut Runtime<State>, at: usize) {
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

/// R31, RN-109: a Dockerfile has its language, what is wrong in it is told, each image it builds has a mark, and
/// Structure has its stages.
#[test]
fn r31_rn109_a_dockerfile_is_code() {
    let project = project();
    let mut rt = opened(&project);
    assert_eq!(rt.state.editor.front().unwrap().language, "dockerfile");
    let problems = |s: &State| -> Vec<String> {
        let project = s.project.as_ref().unwrap();
        let found = project.services.diagnostics.of(FILE);
        found
            .iter()
            .flat_map(|published| published.diagnostics.iter())
            .map(|problem| problem.message.clone())
            .collect()
    };
    wait_until(&mut rt, "the problem", |s| {
        problems(s) == ["There is no instruction RUM"]
    });
    let label = |rt: &Runtime<State>, at: usize| element(rt, &mark_key(at)).label.clone();
    assert_eq!(label(&rt, 0).as_deref(), Some("Build Image"));
    let second = TEXT.find("FROM nginx").unwrap();
    assert_eq!(label(&rt, second).as_deref(), Some("Build Stage web"));
    put_caret(&mut rt, TEXT.find("M npm").unwrap() + 1);
    press_keys(&mut rt, "backspace");
    typed(&mut rt, "N");
    wait_until(&mut rt, "nothing is wrong", |s| problems(s).is_empty());
    press_keys(&mut rt, "escape");
    press_keys(&mut rt, "cmd-7");
    wait_until(&mut rt, "the symbols", |s| {
        s.tool_windows.rows(STRUCTURE) == ["build", "  RUN", "web", "  COPY"]
    });
}

/// R31, LG-071: the images that the computer has are offered in a project that the person trusts; without trust the
/// program is not asked.
#[test]
fn r31_lg071_the_images_of_the_computer() {
    let project = project();
    let mut rt = opened(&project);
    let offers = |s: &State, name: &str| {
        let labels = s.editor.language.completion_labels();
        labels.iter().any(|label| label == name)
    };
    put_caret(&mut rt, TEXT.len());
    typed(&mut rt, "FROM ngin");
    wait_until(&mut rt, "the usual images", |s| offers(s, "nginx"));
    press_keys(&mut rt, "escape");
    rt.state.project.as_ref().unwrap().trust.set(true);
    typed(&mut rt, "\nFROM team/");
    wait_until(&mut rt, "the images of the computer", |s| {
        s.editor.language.completion_labels() == ["team/api:1", "team/web:2"]
    });
}

const COMPOSE: &str = "compose.yaml";
const SERVICES: &str = "services:\n  api:\n    build: .\n  db:\n    image: postgres\n";

/// The container is in another state, and Docker tells of it.
fn now(root: &Path, state: &str) {
    fs::write(root.join("state"), state).unwrap();
    let told = fs::OpenOptions::new().append(true).open(root.join("told"));
    writeln!(told.unwrap(), "event").unwrap();
}

/// A `docker` with one container of Compose, whose state is in a file beside it: `start` and `stop` write it, `events` tells
/// of each change, also of two that come one right after the other. Every call is written down, but for the lists.
fn docker(project: TestProject) -> TestProject {
    let root = project.root().to_owned();
    let script = format!(
        r#"#!/bin/sh
cd '{root}'
case "$1" in
  ps) state=$(cat state); echo '{{"ID":"a1","Names":"shop-api-1","Image":"shop-api","State":"'$state'","Status":"'$state' now","Ports":"0.0.0.0:3000->3000/tcp","Labels":"com.docker.compose.project=shop,com.docker.compose.service=api,com.docker.compose.project.config_files={root}/{COMPOSE}"}}' ;;
  image) echo '{{"ID":"i1","Repository":"node","Tag":"22","Size":"1GB"}}' ;;
  volume|network) ;;
  events) said=0; while [ -f told ]; do all=$(grep -c . told); while [ $said -lt $all ]; do said=$((said + 1)); echo start; done; sleep 0.05; done ;;
  start) echo "$@" >> calls; echo running > state; echo start >> told ;;
  stop) echo "$@" >> calls; echo exited > state; echo stop >> told ;;
  *) echo "$@" >> calls; echo "no such command: $1" >&2; exit 1 ;;
esac
"#,
        root = root.display()
    );
    let program = root.join("docker-of-the-test");
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(root.join("told"), "").unwrap();
    now(&root, "running");
    let settings = format!("[docker]\npath = {:?}\n", program.display().to_string());
    project.file(COMPOSE, SERVICES).settings(&settings)
}

fn rows(s: &State) -> Vec<String> {
    s.tool_windows.rows(WINDOW)
}

/// R30, RN-107: the window has the containers under their project; what a person does with one is seen by itself; without
/// trust the program is not asked.
#[test]
fn r30_rn107_the_window_has_the_containers() {
    let project = docker(TestProject::new().file("a.txt", "a\n"));
    let mut rt = opened_with(&project, "a.txt");
    run(&rt, TOGGLE_WINDOW, Vec::new());
    wait_until(&mut rt, "why there is nothing", |s| {
        rows(s) == ["Docker is asked only in a project that you trust"]
    });
    rt.state.project.as_ref().unwrap().trust.set(true);
    run(&rt, REFRESH, Vec::new());
    let top = [
        "shop",
        "  api",
        "Containers",
        "Images",
        "Volumes",
        "Networks",
    ];
    wait_until(&mut rt, "the containers", |s| rows(s) == top);
    let container = Thing::Container("a1".into()).id();
    let state = |s: &State| {
        let known = s.project.as_ref().unwrap().docker.lock();
        known.things.container("a1").map(|it| it.status.clone())
    };
    let row = || vec![Argument::new(ELEMENT, container.as_str())];
    run(&rt, STOP, row());
    wait_until(&mut rt, "it stopped", |s| {
        state(s).as_deref() == Some("exited now")
    });
    // Somebody else starts it: the events tell.
    now(project.root(), "running");
    wait_until(&mut rt, "it runs", |s| {
        state(s).as_deref() == Some("running now")
    });
    let calls = fs::read_to_string(project.root().join("calls")).unwrap();
    assert_eq!(calls, "stop a1\n");
    // Nothing goes without the question.
    run(&rt, DELETE, row());
    settle(&mut rt, 10);
    let calls = fs::read_to_string(project.root().join("calls")).unwrap();
    assert_eq!(calls, "stop a1\n");
}

fn opened_with(project: &TestProject, path: &str) -> Runtime<State> {
    let mut rt = window(project);
    open(&mut rt, path);
    settle(&mut rt, 2);
    rt
}

/// R30, RN-108: a file of Compose has a mark for all its services and for each; the one of a service that runs says so, and
/// its press is a menu.
#[test]
fn r30_rn108_the_services_of_a_file_have_marks() {
    let project = docker(TestProject::new());
    let mut rt = window(&project);
    rt.state.project.as_ref().unwrap().trust.set(true);
    open(&mut rt, COMPOSE);
    let api = service_key(SERVICES.find("api").unwrap());
    let db = service_key(SERVICES.find("db").unwrap());
    let label = |rt: &Runtime<State>, key: &str| element(rt, key).label.clone().unwrap();
    wait_until(&mut rt, "the state of the services", |s| {
        let known = s.project.as_ref().unwrap().docker.lock();
        !known.things.containers.is_empty()
    });
    settle(&mut rt, 4);
    assert_eq!(label(&rt, &service_key(0)), "Start All Services");
    assert_eq!(label(&rt, &api), "api: running now");
    assert_eq!(label(&rt, &db), "Start db");
    click(&mut rt, &api);
    wait_until(&mut rt, "the menu", |s| opened_menu(s).is_some());
    let titles: Vec<String> = {
        let menu = opened_menu(&rt.state).unwrap();
        menu.items().map(|item| item.title.clone()).collect()
    };
    let expected = [
        "Compose Up",
        "Restart",
        "Stop",
        "Show Log",
        "Open Terminal in the Container",
        "Open in Browser",
    ];
    assert_eq!(titles, expected);
    press_keys(&mut rt, "escape");
    now(project.root(), "exited");
    wait_until(&mut rt, "the service stopped", |s| {
        let known = s.project.as_ref().unwrap().docker.lock();
        known
            .things
            .container("a1")
            .is_some_and(|it| it.status == "exited now")
    });
    settle(&mut rt, 4);
    assert_eq!(label(&rt, &api), "api: exited now");
}
