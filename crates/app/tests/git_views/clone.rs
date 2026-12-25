//! The window Clone Repository with the real program and the real git (G50, UI-03, GT-170, docs/decisions/0199): the
//! repositories are directories of the test and a server on localhost that never answers.

use std::{
    io::Read as _,
    net::TcpListener,
    path::Path,
    sync::{Arc, mpsc::channel},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_app::{
    program::{PluginStartup, Program, ProgramStartup},
    register_builtin_plugins, register_builtin_views,
};
use webcyclone_core::{
    SecretService, UserPath,
    api::secrets::Secrets as _,
    testing::{ThreadRuntime, secrets_in_memory, wait},
};
use webcyclone_ui::{
    projects::{
        clone::{
            ADDRESS_ID, BROWSE_ID, CANCEL_ID, CARD_ID, CLONE_ID, COMMITS_ID, DIRECTORY_ID, FIND_ID,
            SHORT_ID, SSH_ID, STATUS_ID, own_key,
        },
        desk::{Desk, Directory, Making, Person},
        plugin::CLONE,
    },
    testing::{WAIT, click, element, element_text, press_keys, settle, type_text},
};

use crate::git_views::{
    kit::{FILE, HEAD, git},
    server::Server,
};

/// A repository of three commits.
fn origin() -> Directory {
    let project = Directory::new("origin").file(FILE, HEAD);
    git(project.root(), &["init", "-q"]);
    git(project.root(), &["add", "."]);
    for message in ["first", "second", "third"] {
        let commit = ["commit", "-q", "--allow-empty", "-m", message];
        git(project.root(), &commit);
    }
    project
}

/// The program without a project, with the window Clone Repository open.
fn started(person: &Person) -> Desk {
    started_with(person, None)
}

fn started_with(person: &Person, secrets: Option<SecretService>) -> Desk {
    let behind = ProgramStartup {
        user: Some(person.paths()),
        plugins: PluginStartup {
            user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
            ..PluginStartup::default()
        },
        control: None,
        runtime: None,
        secrets,
    };
    let making = Making {
        behind: Some(Box::new(move |main| Program::start(main, behind))),
        plugins: register_builtin_plugins,
        with_views: register_builtin_views,
        ..Making::default()
    };
    let mut desk = Desk::start_as(person, None, making);
    desk.run(CLONE);
    desk.settle(30);
    assert!(is_open(&mut desk));
    desk
}

fn is_open(desk: &mut Desk) -> bool {
    desk.front().rt.find(CARD_ID).is_some()
}

/// Types into a field in place of what is there.
fn write(desk: &mut Desk, key: &str, text: &str) {
    let rt = &mut desk.front().rt;
    click(rt, key);
    press_keys(rt, "cmd-a");
    type_text(rt, text);
    settle(rt, 2);
}

/// The text of a field, or of what the window says.
fn shown(desk: &mut Desk, key: &str) -> String {
    element_text(&desk.front().rt, key).unwrap_or_default()
}

fn address_of(directory: &Path) -> String {
    format!("file://{}", directory.display())
}

/// UI-03, GT-170: without a project; the directory has the name of the repository, beside the others of the directory
/// that the person chose; the clone opens as a project.
#[test]
fn g50_ui03_gt170_a_clone_opens_as_a_project() {
    let (person, origin, parent) = (Person::new(), origin(), Directory::new("work"));
    let mut desk = started(&person);
    type_text(&mut desk.front().rt, &address_of(origin.root()));
    desk.settle(2);
    click(&mut desk.front().rt, BROWSE_ID);
    desk.choose(Some(parent.root()));
    desk.settle(2);
    let to = parent.root().join("origin");
    let directory = shown(&mut desk, DIRECTORY_ID);
    assert!(directory.contains(to.to_str().unwrap()), "{directory}");
    click(&mut desk.front().rt, CLONE_ID);
    desk.wait("the project of the clone", |desk| desk.built() == [true]);
    assert_eq!(
        desk.roots()[0].canonicalize().unwrap(),
        to.canonicalize().unwrap()
    );
    assert_eq!(std::fs::read_to_string(to.join(FILE)).unwrap(), HEAD);
    assert_eq!(git(&to, &["rev-list", "--count", "HEAD"]).trim(), "3");
    assert!(!is_open(&mut desk));
}

/// GT-170: only the last commits, and `git.unshallow` finds the rest where they are.
#[test]
fn g50_gt170_a_clone_of_the_last_commits() {
    let (person, origin, parent) = (Person::new(), origin(), Directory::new("work"));
    let to = parent.root().join("short");
    let mut desk = started(&person);
    write(&mut desk, ADDRESS_ID, &address_of(origin.root()));
    write(&mut desk, DIRECTORY_ID, to.to_str().unwrap());
    // The directory that the person wrote stays as it is.
    write(&mut desk, ADDRESS_ID, &address_of(origin.root()));
    click(&mut desk.front().rt, SHORT_ID);
    desk.settle(2);
    write(&mut desk, COMMITS_ID, "0");
    click(&mut desk.front().rt, CLONE_ID);
    desk.settle(2);
    assert!(shown(&mut desk, STATUS_ID).contains("1 or more"));
    write(&mut desk, COMMITS_ID, "2");
    press_keys(&mut desk.front().rt, "enter");
    desk.wait("the project of the clone", |desk| desk.built() == [true]);
    assert_eq!(git(&to, &["rev-list", "--count", "HEAD"]).trim(), "2");
}

/// GT-170: what is wrong is said in the window, which stays with what the person typed.
#[test]
fn g50_gt170_the_window_says_why_there_is_no_clone() {
    let (person, origin) = (Person::new(), origin());
    let taken = Directory::new("taken").file("a.txt", "a\n");
    let mut desk = started(&person);
    let says = |desk: &mut Desk, words: &str| {
        click(&mut desk.front().rt, CLONE_ID);
        desk.wait(words, |desk| shown(desk, STATUS_ID).contains(words));
    };
    says(&mut desk, "the address of the repository");
    write(&mut desk, ADDRESS_ID, &address_of(origin.root()));
    write(&mut desk, DIRECTORY_ID, "work/a");
    says(&mut desk, "the whole path");
    write(&mut desk, DIRECTORY_ID, taken.root().to_str().unwrap());
    says(&mut desk, "is not empty");
    let nowhere = taken.root().join("nowhere");
    write(&mut desk, ADDRESS_ID, &address_of(&nowhere));
    write(
        &mut desk,
        DIRECTORY_ID,
        taken.root().join("b").to_str().unwrap(),
    );
    says(&mut desk, "nowhere");
    assert!(is_open(&mut desk));
    assert!(!taken.root().join("b").exists());
    // Nothing goes on, so Escape closes it.
    press_keys(&mut desk.front().rt, "escape");
    desk.settle(30);
    assert!(!is_open(&mut desk));
}

/// GT-170: a clone that goes on is not lost by Escape; Cancel ends git, which takes away what it made.
#[test]
fn g50_gt170_cancel_ends_git() {
    let (person, parent) = (Person::new(), Directory::new("work"));
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let (says, heard) = channel();
    thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        says.send("asked").unwrap();
        let mut request = [0; 4096];
        // It ends when git does.
        while matches!(client.read(&mut request), Ok(read) if read > 0) {}
        says.send("gone").unwrap();
    });
    let to = parent.root().join("slow");
    let mut desk = started(&person);
    write(
        &mut desk,
        ADDRESS_ID,
        &format!("http://127.0.0.1:{port}/slow.git"),
    );
    write(&mut desk, DIRECTORY_ID, to.to_str().unwrap());
    click(&mut desk.front().rt, CLONE_ID);
    assert_eq!(heard.recv_timeout(WAIT).unwrap(), "asked");
    press_keys(&mut desk.front().rt, "escape");
    desk.settle(30);
    assert!(is_open(&mut desk));
    assert!(element(&desk.front().rt, CLONE_ID).disabled);
    click(&mut desk.front().rt, CANCEL_ID);
    desk.settle(30);
    assert!(!is_open(&mut desk));
    assert_eq!(heard.recv_timeout(WAIT).unwrap(), "gone");
    let deadline = Instant::now() + WAIT;
    while to.exists() {
        assert!(Instant::now() < deadline, "git leaves its directory");
        thread::sleep(Duration::from_millis(20));
    }
}

/// G50, GT-170: the repositories of the person on the servers they logged in to are beside the fields, without a project: a
/// press writes the address, the name is looked for, and the addresses are the ones for ssh when the person wants. An
/// account without its token says so, and nothing is sent for it.
#[test]
fn g50_gt170_the_repositories_of_the_person() {
    let (person, server) = (Person::new(), Server::start());
    let host = server.address().replace("http://", "");
    let own = |name: &str| {
        json!({
            "path_with_namespace": name,
            "http_url_to_repo": format!("http://{host}/{name}.git"),
            "ssh_url_to_repo": format!("git@{host}:{name}.git"),
        })
    };
    let page = "GET /api/v4/projects?membership=true";
    let first = json!([own("team/shop"), own("team/site")]);
    server.answer_with(page, 200, "X-Next-Page: 2\r\n", &first);
    let rest = "&archived=false&simple=true&order_by=last_activity_at&per_page=100&page=2";
    server.answer(&format!("{page}{rest}"), 200, &json!([own("anna/notes")]));
    let account = |id: u32, login: &str| json!({"kind": "GitLab", "address": server.address(), "id": id, "login": login, "name": login});
    let accounts: Value = json!([account(7, "anna"), account(8, "boris")]);
    let kept = person.paths().plugin_data().join("git");
    std::fs::create_dir_all(&kept).unwrap();
    let kept_accounts = format!("[values]\nreview-accounts = '{accounts}'\n");
    std::fs::write(kept.join("global.toml"), kept_accounts).unwrap();
    let secrets = secrets_in_memory();
    let of_git = secrets.of("git", Arc::new(ThreadRuntime));
    wait(of_git.set(format!("review anna@{host}"), "t0k".into())).unwrap();

    let mut desk = started_with(&person, Some(secrets));
    let is_there = |desk: &mut Desk, name: &str| desk.front().rt.find(&own_key(name)).is_some();
    desk.wait("the repositories", |desk| is_there(desk, "anna/notes"));
    click(&mut desk.front().rt, &own_key("team/site"));
    desk.settle(2);
    let over_http = format!("http://{host}/team/site.git");
    assert!(shown(&mut desk, ADDRESS_ID).contains(&over_http));
    assert!(shown(&mut desk, DIRECTORY_ID).contains("/site"));
    click(&mut desk.front().rt, SSH_ID);
    desk.settle(2);
    let over_ssh = format!("git@{host}:team/site.git");
    assert!(shown(&mut desk, ADDRESS_ID).contains(&over_ssh));
    write(&mut desk, FIND_ID, "ANNA no");
    assert!(is_there(&mut desk, "anna/notes") && !is_there(&mut desk, "team/site"));

    desk.wait("the account without a token", |desk| {
        let elements = desk.front().rt.elements().into_iter();
        let mut alerts = elements.filter(|it| it.role.as_deref() == Some("alert"));
        alerts.any(|it| it.text.is_some_and(|text| text.contains("token")))
    });
    let asked = server.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(
        asked
            .iter()
            .all(|it| it.token == "t0k" && it.what.starts_with(page))
    );
}
