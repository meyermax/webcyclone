//! R33 (docs/decisions/0206): the issues of Jira as tasks in the window of the project, with a server of the test on this
//! machine and a real repository: the login, the list, the branch, the state of the issue and the message of a commit.

use rune::{Key, Mods, Runtime};
use serde_json::{Value, json};
use webcyclone_builtin_git::{
    tasks::commands::{CHANGE_STATE, CLOSE, OPEN, OPEN_NOW, PREPARE, SEARCH, SET, SWITCH},
    views::{
        commit::check_key,
        jira::{SERVER, TOKEN},
        task::{BRANCH, REFUSAL},
    },
};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    palettes::Kind,
    testing::{TestProject, click, element, settle},
};

use crate::git_views::{
    kit::{
        FILE, answer, dialog, execute, git, has, press, repository, trusted, type_text, wait_for,
        window, words, write,
    },
    server::Server,
};

const SECRET: &str = "token-of-the-test";
const MESSAGE: &str = "commit-message";
const STEPS: &str = "/rest/api/2/issue/SHOP-12/transitions";

fn issue(key: &str, title: &str, status: &str) -> Value {
    json!({"key": key, "fields": {
        "summary": title, "issuetype": {"name": "Task"},
        "status": {"name": status, "statusCategory": {"key": "new"}}, "assignee": null,
    }})
}

/// A server of a company: it has the old address of the search only.
fn jira() -> Server {
    let server = Server::start();
    let get = |path: &str, value: &Value| {
        server.answer(&format!("GET /rest/api/2/{path}"), 200, value);
    };
    get("myself", &json!({"displayName": "Anna"}));
    let (pay, sum) = (
        issue("SHOP-12", "Pay by card", "To Do"),
        issue("SHOP-9", "Round the sum", "In Review"),
    );
    get("search?", &json!({"issues": [pay, sum]}));
    get("issue/SHOP-12?", &pay);
    get("issue/SHOP-9?", &sum);
    let steps = json!({"transitions": [
        {"id": "21", "name": "Start Progress", "to": {"name": "In Progress"}},
        {"id": "31", "name": "Done", "to": {"name": "Done"}},
    ]});
    server.answer(&format!("GET {STEPS}"), 200, &steps);
    server
}

fn log_in(rt: &mut Runtime<State>, server: &Server) {
    execute(rt, OPEN, Vec::new());
    wait_for(rt, "the login", |rt| has(rt, SERVER));
    type_text(rt, &server.address());
    press(rt, Key::Enter, Mods::NONE);
    click(rt, TOKEN);
    settle(rt, 2);
    type_text(rt, SECRET);
    press(rt, Key::Enter, Mods::NONE);
    wait_for(rt, "the end of the login", |rt| !has(rt, SERVER));
}

fn project() -> TestProject {
    let project = repository();
    trusted(&project);
    project
}

fn branch_now(project: &TestProject) -> String {
    let branch = git(project.root(), &["branch", "--show-current"]);
    branch.trim().to_owned()
}

fn message(rt: &Runtime<State>) -> String {
    element(rt, MESSAGE).text.unwrap_or_default()
}

fn on_the_branch(rt: &mut Runtime<State>, project: &TestProject, name: &str) {
    wait_for(rt, name, |_| branch_now(project) == name);
}

/// RN-115, RN-116, GT-203: the login comes first; the list has the issues of the person; the task gets a branch, its issue
/// the chosen state, and the next commit the words of the task.
#[test]
fn r33_gt203_an_issue_becomes_a_branch_with_its_number() {
    let (server, project) = (jira(), project());
    let mut rt = window(&project);
    log_in(&mut rt, &server);
    server.asked();
    execute(&mut rt, OPEN, Vec::new());
    wait_for(&mut rt, "the issues", |rt| {
        webcyclone_ui::palettes::labels(&rt.state).len() == 3
    });
    let labels = dialog(&mut rt, Kind::PickList, "Open Task");
    let (pay, sum) = ("SHOP-12 Pay by card", "SHOP-9 Round the sum");
    assert_eq!(labels, ["Search in Jira…", pay, sum]);
    let asked = server.asked();
    let query = "assignee%20%3D%20currentUser%28%29%20AND%20resolution%20%3D%20Unresolved";
    let whats: Vec<&str> = asked.iter().map(|asked| asked.what.as_str()).collect();
    assert!(whats[0].starts_with(&format!("GET /rest/api/2/search/jql?jql={query}")));
    assert!(whats[1].starts_with(&format!("GET /rest/api/2/search?jql={query}")));
    assert!(asked.iter().all(|asked| asked.token == SECRET));

    answer(&mut rt, pay);
    wait_for(&mut rt, "the tab", |rt| has(rt, BRANCH));
    assert_eq!(element(&rt, BRANCH).text.as_deref(), Some("SHOP-12"));
    server.answer(&format!("POST {STEPS}"), 204, &Value::Null);
    let set = [("what", "step"), ("value", "21"), ("title", "In Progress")];
    let set = set.map(|(name, value)| Argument::new(name, value));
    execute(&mut rt, SET, set.to_vec());
    server.asked();
    execute(&mut rt, OPEN_NOW, Vec::new());
    on_the_branch(&mut rt, &project, "SHOP-12");
    wait_for(&mut rt, "the end of the tab", |rt| !has(rt, BRANCH));
    let asked = server.asked().into_iter();
    let changes: Vec<_> = asked.filter(|one| one.what.starts_with("POST")).collect();
    assert_eq!(changes.len(), 1, "the state is changed once: {changes:?}");
    assert_eq!(changes[0].what, format!("POST {STEPS}"));
    assert_eq!(changes[0].body, json!({"transition": {"id": "21"}}));

    // The words of the task, before a commit and after it.
    execute(&mut rt, "git.toggle-commit-window", Vec::new());
    wait_for(&mut rt, "the words", |rt| {
        has(rt, MESSAGE) && message(rt) == pay
    });
    write(&project, FILE, "let card;\n");
    wait_for(&mut rt, "the change", |rt| {
        has(rt, &check_key(&format!("file:{FILE}")))
    });
    execute(&mut rt, "git.include-all-in-commit", Vec::new());
    execute(&mut rt, "git.commit", Vec::new());
    let subject = || git(project.root(), &["log", "-1", "--format=%s"]);
    wait_for(&mut rt, "the commit", |_| subject().trim() == pay);
    wait_for(&mut rt, "the words again", |rt| message(rt) == pay);
}

/// The rows of the list of the tasks: they come after the list itself.
fn tasks_to_switch(rt: &mut Runtime<State>) -> Vec<String> {
    execute(rt, SWITCH, Vec::new());
    dialog(rt, Kind::PickList, "Switch Task");
    wait_for(rt, "the tasks", |rt| {
        !webcyclone_ui::palettes::labels(&rt.state).is_empty()
    });
    webcyclone_ui::palettes::labels(&rt.state)
}

/// RN-116: Switch Task checks out the branch of another task, and the words go with it; Close Task leaves the branch without
/// a task. The tasks are there in the next window.
#[test]
fn r33_rn116_one_task_after_another() {
    let (server, project) = (jira(), project());
    let mut rt = window(&project);
    log_in(&mut rt, &server);
    execute(&mut rt, "git.toggle-commit-window", Vec::new());
    for key in ["SHOP-12", "SHOP-9"] {
        execute(&mut rt, PREPARE, vec![Argument::new("issue", key)]);
        wait_for(&mut rt, "the tab", |rt| has(rt, BRANCH));
        execute(&mut rt, OPEN_NOW, Vec::new());
        on_the_branch(&mut rt, &project, key);
        wait_for(&mut rt, "the end of the tab", |rt| !has(rt, BRANCH));
    }
    let (pay, sum) = ("SHOP-12 Pay by card", "SHOP-9 Round the sum");
    wait_for(&mut rt, "the last task", |rt| message(rt) == sum);
    crate::git_views::kit::quit(rt);

    let mut rt = window(&project);
    execute(&mut rt, "git.toggle-commit-window", Vec::new());
    wait_for(&mut rt, "the task of the branch", |rt| {
        has(rt, MESSAGE) && message(rt) == sum
    });
    let labels = tasks_to_switch(&mut rt);
    assert_eq!(labels[..3], [sum, pay, "Open Task…"]);
    answer(&mut rt, pay);
    on_the_branch(&mut rt, &project, "SHOP-12");
    wait_for(&mut rt, "its words", |rt| message(rt) == pay);

    execute(&mut rt, CLOSE, Vec::new());
    // The branch is still the one of the task: its number stays, as before any other task (G39).
    wait_for(&mut rt, "no words", |rt| message(rt).trim() == "SHOP-12:");
    assert_eq!(branch_now(&project), "SHOP-12");
    let labels = tasks_to_switch(&mut rt);
    assert_eq!(labels, [sum, "Open Task…"]);
}

/// What Jira or git does not take is said in the tab, and nothing is done; the words of a search go to the server.
#[test]
fn r33_rn116_what_is_refused_changes_nothing() {
    let (server, project) = (jira(), project());
    let mut rt = window(&project);
    log_in(&mut rt, &server);
    execute(&mut rt, SEARCH, Vec::new());
    dialog(&mut rt, Kind::Prompt, "Search the Issues");
    type_text(&mut rt, "pay \"card\"");
    server.asked();
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the search", |_| {
        server.was_asked("jql=text%20~%20%22pay%20card%22")
    });
    press(&mut rt, Key::Escape, Mods::NONE);

    execute(&mut rt, PREPARE, vec![Argument::new("issue", "SHOP-12")]);
    wait_for(&mut rt, "the tab", |rt| has(rt, BRANCH));
    let refusal = json!({"errorMessages": [], "errors": {"resolution": "Resolution is required"}});
    server.answer(&format!("POST {STEPS}"), 400, &refusal);
    let set = [("what", "step"), ("value", "31"), ("title", "Done")];
    let set = set.map(|(name, value)| Argument::new(name, value));
    execute(&mut rt, SET, set.to_vec());
    execute(&mut rt, OPEN_NOW, Vec::new());
    wait_for(&mut rt, "the refusal", |rt| has(rt, REFUSAL));
    let refusal = words(&rt, REFUSAL).unwrap();
    assert!(refusal.contains("Resolution is required"), "{refusal}");
    assert_eq!(branch_now(&project), "main");

    // A name that git does not take: the server is not asked at all.
    click(&mut rt, BRANCH);
    settle(&mut rt, 2);
    type_text(&mut rt, "..");
    server.asked();
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the wrong name", |rt| {
        words(rt, REFUSAL).is_some_and(|words| !words.contains("Resolution"))
    });
    assert!(server.asked().is_empty());
    let branches = git(project.root(), &["branch", "--format=%(refname:short)"]);
    assert_eq!(branches.trim(), "main");

    // Without a task there is no state to change.
    execute(&mut rt, CHANGE_STATE, Vec::new());
    assert!(!server.was_asked("transitions"));
}
