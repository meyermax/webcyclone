//! G27 (docs/decisions/0200): the window Merge Requests in the window of the project, with a server of the test on this
//! machine: the login, the list, its filters, the accounts, and where the token is and is not.

use std::{fs, path::Path};

use rune::{Key, Mods, Runtime};
use serde_json::{Value, json};
use webcyclone_builtin_git::views::review::{
    ACCOUNT, LIST, REFUSAL, SEARCH, SERVER, TOKEN, filter_key, review_key,
};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    palettes::{self, Kind},
    testing::{TestProject, click, element, settle},
};

use crate::git_views::{
    kit::{
        answer, dialog, execute, git, has, press, repository, trusted, type_text, wait_for, window,
        words,
    },
    server::Server,
};

pub const SECRET: &str = "glpat-of-the-test";
pub const OF_A_BRANCH: &str = "&source_branch=";
const LIST_OF: &str = "GET /api/v4/projects/shop%2Fsite/merge_requests?";

/// A trusted repository whose remote is a project of the server.
pub fn with_a_remote(server: &Server) -> TestProject {
    let project = repository();
    trusted(&project);
    let remote = format!("{}/shop/site.git", server.address());
    git(project.root(), &["remote", "add", "origin", &remote]);
    project
}

pub fn person(id: u64, login: &str, name: &str) -> Value {
    json!({"id": id, "username": login, "name": name})
}

pub fn merge_request(server: &Server, number: u64, title: &str) -> Value {
    json!({
        "iid": number, "title": title, "state": "opened", "draft": false,
        "author": person(2, "petrov", "Peter"), "labels": [], "user_notes_count": 0,
        "source_branch": "card", "target_branch": "main",
        "created_at": "2026-12-24T10:00:00.000Z", "updated_at": "2026-12-25T09:00:00.000Z",
        "web_url": format!("{}/shop/site/-/merge_requests/{number}", server.address()),
    })
}

/// The server knows the person and has two merge requests.
pub fn with_reviews(server: &Server) {
    server.answer("GET /api/v4/user", 200, &person(1, "ivanova", "Anna"));
    let reviews = json!([
        merge_request(server, 12, "Pay by card"),
        merge_request(server, 9, "Round the sum"),
    ]);
    server.answer(LIST_OF, 200, &reviews);
}

/// The window is shown and the person logged in with [`SECRET`].
pub fn log_in(rt: &mut Runtime<State>) {
    execute(rt, "git.reviews-toggle", Vec::new());
    log_in_there(rt);
    wait_for(rt, "the list", |rt| has(rt, &review_key(12)));
}

/// The token goes into the window, which is there.
pub fn log_in_there(rt: &mut Runtime<State>) {
    wait_for(rt, "the login", |rt| has(rt, TOKEN));
    click(rt, TOKEN);
    settle(rt, 2);
    type_text(rt, SECRET);
    press(rt, Key::Enter, Mods::NONE);
}

fn files_with(directory: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).expect("read").flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_with(&path, text));
            continue;
        }
        let bytes = fs::read(&path).unwrap_or_default();
        let mut windows = bytes.windows(text.len());
        if windows.any(|window| window == text.as_bytes()) {
            found.push(path.display().to_string());
        }
    }
    found
}

/// GT-181, GT-182: nothing is asked before the login; the token goes to the server of the project and is kept in no file;
/// the filters are asked of the server.
#[test]
fn g27_gt181_gt182_the_login_and_the_list() {
    let server = Server::start();
    with_reviews(&server);
    let project = with_a_remote(&server);
    let mut rt = window(&project);
    execute(&mut rt, "git.reviews-toggle", Vec::new());
    wait_for(&mut rt, "the login", |rt| has(rt, SERVER));
    assert_eq!(element(&rt, SERVER).text, Some(server.address()));
    assert!(server.asked().is_empty(), "nobody is logged in");
    // The title has no color of its own: it takes the one of the theme.
    for dark in [false, true] {
        webcyclone_ui::window::set_dark(&mut rt.state, dark);
        settle(&mut rt, 2);
        let mut elements = rt.elements().into_iter();
        let title = elements.find(|it| it.text.as_deref() == Some("Log In to GitLab"));
        let color = title.expect("the title").text_color;
        assert_eq!(color, Some(rt.state.look.text()), "dark: {dark}");
    }
    execute(&mut rt, "git.reviews-toggle", Vec::new());

    log_in(&mut rt);
    // The review of the current branch is asked for apart, on its own time.
    let asked = server.asked().into_iter();
    let asked = asked.filter(|asked| !asked.what.contains(OF_A_BRANCH));
    let asked: Vec<_> = asked.collect();
    assert_eq!(asked[0].what, "GET /api/v4/user");
    assert!(
        asked[1]
            .what
            .starts_with(&format!("{LIST_OF}state=opened&"))
    );
    assert!(asked.iter().all(|asked| asked.token == SECRET));
    assert_eq!(asked.len(), 2);
    let row = words(&rt, &review_key(12)).unwrap();
    assert!(row.contains("Pay by card") && row.contains("!12") && row.contains("Peter"));
    let screen = webcyclone_ui::testing::tree_text(&rt);
    assert!(!screen.contains(SECRET));
    assert_eq!(files_with(project.root(), SECRET), [""; 0]);
    let data = project.paths().settings();
    let data = data.parent().expect("the directory of the person");
    assert_eq!(files_with(data, SECRET), [""; 0]);

    // The search, and a filter with the people of the project.
    click(&mut rt, SEARCH);
    settle(&mut rt, 2);
    type_text(&mut rt, "card");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the search", |_| server.was_asked("&search=card"));
    server.asked();
    let people = json!([person(1, "ivanova", "Anna"), person(2, "petrov", "Peter")]);
    server.answer("GET /api/v4/projects/shop%2Fsite/users?", 200, &people);
    click(
        &mut rt,
        &filter_key(webcyclone_builtin_git::review::commands::By::Author),
    );
    wait_for(&mut rt, "the people", |rt| {
        palettes::labels(&rt.state).contains(&"Peter".into())
    });
    let labels = dialog(&mut rt, Kind::PickList, "Author");
    assert_eq!(labels, ["Anyone", "Anna", "Peter"]);
    server.asked();
    answer(&mut rt, "Peter");
    wait_for(&mut rt, "the list of the author", |_| {
        server.was_asked("&author_username=petrov&search=card")
    });

    // An agent or a plugin may filter too; what is no filter changes nothing.
    server.asked();
    let argument = |name, value: &str| Argument::new(name, value);
    let arguments = vec![argument("by", "state"), argument("value", "merged")];
    execute(&mut rt, "git.reviews-filter", arguments);
    wait_for(&mut rt, "the merged ones", |_| {
        server.was_asked("state=merged")
    });
}

/// GT-181: a server that does not take the token says so; an address of another server never gets it; Log Out forgets
/// it, and the window asks for a login again.
#[test]
fn g27_gt181_what_a_token_is_not_sent_to() {
    let server = Server::start();
    let other = Server::start();
    server.answer(
        "GET /api/v4/user",
        401,
        &json!({"message": "401 Unauthorized"}),
    );
    let project = with_a_remote(&server);
    let mut rt = window(&project);
    execute(&mut rt, "git.reviews-toggle", Vec::new());
    wait_for(&mut rt, "the login", |rt| has(rt, TOKEN));
    click(&mut rt, TOKEN);
    settle(&mut rt, 2);
    type_text(&mut rt, SECRET);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the refusal", |rt| has(rt, REFUSAL));
    let refusal = words(&rt, REFUSAL).unwrap();
    assert!(refusal.starts_with("The server does not accept the token."));

    // The name of the host has a slip in it: `127.0.0.1` with another port is the same host, `localhost` is not.
    let slip = other.address().replace("127.0.0.1", "localhost");
    click(&mut rt, SERVER);
    settle(&mut rt, 2);
    rt.key(rune::KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::NONE
        },
    });
    type_text(&mut rt, &slip);
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the token stays here", |rt| {
        words(rt, REFUSAL).is_some_and(|words| words.contains("was not sent"))
    });
    assert!(other.asked().is_empty());

    with_reviews(&server);
    execute(&mut rt, "git.reviews-toggle", Vec::new());
    let mut rt = window(&project);
    log_in(&mut rt);
    click(&mut rt, ACCOUNT);
    let labels = dialog(&mut rt, Kind::PickList, "Accounts");
    let log_out = "Log Out of the Server of the Merge Requests";
    assert_eq!(labels, ["Anna", "Log In to Another Account…", log_out]);
    server.asked();
    answer(&mut rt, log_out);
    wait_for(&mut rt, "the login", |rt| has(rt, TOKEN) && !has(rt, LIST));
    assert!(server.asked().is_empty());
}
