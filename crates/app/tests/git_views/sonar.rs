//! L30 (docs/decisions/0209): what the server of SonarQube says about the branch, in the window of the project, with a
//! server of the test on this machine and a real repository: the login, the quality gate, the issues at their lines.

use rune::{Key, Mods, Runtime};
use serde_json::{Value, json};
use webcyclone_builtin_git::{
    sonar::commands::{LOG_OUT, ONLY_NEW, REFRESH, TAKE, TOGGLE},
    views::sonar::{REFUSAL, SERVER, TOKEN},
};
use webcyclone_core::api::{commands::Argument, diagnostics::Severity};
use webcyclone_ui::{
    State,
    shell::stripes::button_key,
    testing::{TestProject, click, open_file, settle},
    tool_windows::{row_key, rows_key},
};

use crate::git_views::{
    kit::{
        FILE, HEAD, execute, git, has, lines, press, repository, trusted, type_text, wait_for,
        window, words, write,
    },
    server::Server,
};

const SECRET: &str = "token-of-the-test";
const WINDOW: &str = "git.sonarqube";
const PROPERTIES: &str = "sonar-project.properties";

fn issue(key: &str, line: u32, severity: &str) -> Value {
    json!({
        "key": key, "rule": format!("typescript:{key}"), "component": format!("shop:{FILE}"), "type": "CODE_SMELL",
        "severity": severity, "message": format!("Say it better: {key}."), "line": line,
        "textRange": {"startLine": line, "endLine": line, "startOffset": 4, "endOffset": 5},
    })
}

/// A server that has looked at the merge request of the branch `card`.
fn sonar(commit: &str) -> Server {
    let server = Server::start();
    let get = |path: &str, value: &Value| {
        server.answer(&format!("GET /api/{path}"), 200, value);
    };
    get(
        "users/current",
        &json!({"isLoggedIn": true, "login": "anna", "name": "Anna"}),
    );
    get(
        "project_pull_requests/list",
        &json!({"pullRequests": [{
            "key": "12", "branch": "card", "commit": {"sha": commit}, "analysisDate": "2026-12-20T10:00:00+0000",
        }]}),
    );
    get(
        "project_branches/list",
        &json!({"branches": [
            {"name": "main", "isMain": true, "commit": {"sha": commit}},
        ]}),
    );
    get(
        "qualitygates/project_status",
        &json!({"projectStatus": {"status": "ERROR", "conditions": [{
            "status": "ERROR", "metricKey": "new_coverage", "comparator": "LT", "errorThreshold": "80", "actualValue": "61.25",
        }]}}),
    );
    let issues = [issue("S1", 2, "CRITICAL"), issue("S2", 5, "INFO")];
    get(
        "issues/search",
        &json!({"paging": {"total": 2}, "issues": issues}),
    );
    let mut review = issue("S3", 6, "");
    review["ruleKey"] = review["rule"].take();
    review["vulnerabilityProbability"] = "HIGH".into();
    get(
        "hotspots/search",
        &json!({"paging": {"total": 1}, "hotspots": [review]}),
    );
    server
}

/// A repository on the branch `card`, which names its project of the server.
fn project() -> TestProject {
    let project = repository();
    trusted(&project);
    write(&project, PROPERTIES, "sonar.projectKey=shop\n");
    let root = project.root();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "Sonar"]);
    git(root, &["checkout", "-qb", "card"]);
    project
}

fn commit(project: &TestProject) -> String {
    git(project.root(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned()
}

fn log_in(rt: &mut Runtime<State>, server: &Server) {
    execute(rt, REFRESH, Vec::new());
    wait_for(rt, "the login", |rt| has(rt, SERVER));
    type_text(rt, &server.address());
    press(rt, Key::Enter, Mods::NONE);
    click(rt, TOKEN);
    settle(rt, 2);
    type_text(rt, SECRET);
    press(rt, Key::Enter, Mods::NONE);
}

/// The issues in the editor: the line, the column, the rule and how bad it is.
fn issues(rt: &Runtime<State>) -> Vec<(u32, u32, String, Severity)> {
    let project = rt.state.project.as_ref().expect("a project");
    let published = project.services.diagnostics.of(FILE).into_iter();
    let published = published.filter(|published| published.provider == "git.sonar");
    let all = published.flat_map(|published| published.diagnostics.to_vec());
    let all = all.map(|one| {
        let start = one.range.start;
        (
            start.line,
            start.character,
            one.code.unwrap_or_default(),
            one.severity,
        )
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|(line, ..)| *line);
    all
}

fn one(line: u32, rule: &str, severity: Severity) -> (u32, u32, String, Severity) {
    (line, 4, format!("typescript:{rule}"), severity)
}

/// LG-103, LG-104, NV-113: the person logs in; the window has the quality gate of the merge request of the branch and the
/// issues; in the editor they stand where their code is now, and one whose line was changed is gone.
#[test]
fn l30_lg104_the_issues_of_the_merge_request() {
    let project = project();
    let server = sonar(&commit(&project));
    let mut rt = window(&project);
    execute(&mut rt, TOGGLE, Vec::new());
    wait_for(&mut rt, "nobody is logged in", |rt| {
        has(rt, &row_key(WINDOW, "log-in"))
    });
    log_in(&mut rt, &server);
    let (worst, weak, review) = (
        one(1, "S1", Severity::Warning),
        one(4, "S2", Severity::Information),
        one(5, "S3", Severity::Information),
    );
    wait_for(&mut rt, "the issues", |rt| {
        issues(rt) == [worst.clone(), weak.clone(), review.clone()]
    });
    assert!(!has(&rt, SERVER), "the tab is closed");
    let shown = |rt: &Runtime<State>| lines(rt, &rows_key(WINDOW)).join("\n");
    // The conditions come after the row that they are under.
    for words in [
        "Quality gate: failed",
        "PR 12 · shop · 2026-12-20",
        "Coverage on new code",
        "61.2% < 80%",
        FILE,
    ] {
        wait_for(&mut rt, words, |rt| shown(rt).contains(words));
    }
    let asked = server.asked();
    assert!(asked.iter().all(|asked| asked.token == SECRET));
    let of_the_issues = asked
        .iter()
        .find(|asked| asked.what.contains("issues/search"));
    let what = &of_the_issues.expect("the issues").what;
    assert!(
        what.contains("componentKeys=shop") && what.contains("&pullRequest=12"),
        "{what}"
    );

    // Two lines come before the first one, and the line of the second one is changed.
    open_file(&mut rt, FILE);
    write(
        &project,
        FILE,
        &format!("// new\n// new\n{}", HEAD.replace("let e;", "let other;")),
    );
    let moved = [
        one(3, "S1", Severity::Warning),
        one(7, "S3", Severity::Information),
    ];
    wait_for(&mut rt, "they go with their lines", |rt| {
        issues(rt) == moved
    });

    execute(&mut rt, LOG_OUT, Vec::new());
    wait_for(&mut rt, "nothing is left", |rt| issues(rt).is_empty());
    assert!(has(&rt, &row_key(WINDOW, "log-in")));
}

/// L30, UI-2: the window has its button at the edge where SonarQube says something: after the login, and in a project that a
/// file puts on a server. Elsewhere the command opens the window all the same.
#[test]
fn l30_ui2_the_button_comes_with_the_server() {
    let project = repository();
    trusted(&project);
    let server = sonar(&commit(&project));
    let mut rt = window(&project);
    let button = button_key(WINDOW);
    execute(&mut rt, TOGGLE, Vec::new());
    wait_for(&mut rt, "nobody is logged in", |rt| {
        has(rt, &row_key(WINDOW, "log-in"))
    });
    assert!(!has(&rt, &button), "nobody uses SonarQube here");

    log_in(&mut rt, &server);
    wait_for(&mut rt, "the button after the login", |rt| has(rt, &button));
    execute(&mut rt, LOG_OUT, Vec::new());
    wait_for(&mut rt, "it goes with the account", |rt| !has(rt, &button));

    write(&project, PROPERTIES, "sonar.projectKey=shop\n");
    wait_for(&mut rt, "the project is on a server", |rt| has(rt, &button));
    std::fs::remove_file(project.root().join(PROPERTIES)).expect("removed");
    wait_for(&mut rt, "it is not any more", |rt| !has(rt, &button));

    // The file that a team shares, and the project that the person chose.
    std::fs::create_dir(project.root().join(".sonarlint")).expect("a directory");
    let shared = ".sonarlint/connectedMode.json";
    write(&project, shared, r#"{"projectKey": "shop"}"#);
    wait_for(&mut rt, "the file of the team", |rt| has(rt, &button));
    std::fs::remove_file(project.root().join(shared)).expect("removed");
    wait_for(&mut rt, "without the file", |rt| !has(rt, &button));
    execute(&mut rt, TAKE, vec![Argument::new("key", "another:one")]);
    wait_for(&mut rt, "the chosen project", |rt| has(rt, &button));
    execute(&mut rt, TAKE, Vec::new());
    wait_for(&mut rt, "none is chosen", |rt| !has(rt, &button));
}

/// L30, UI-2: a package of the repository that is on a server is enough, also with a key that only its build knows.
#[test]
fn l30_ui2_a_package_that_is_on_a_server() {
    let project = repository();
    trusted(&project);
    let root = project.root();
    let package = format!("packages/site/{PROPERTIES}");
    std::fs::create_dir_all(root.join("packages/site")).expect("a directory");
    write(&project, &package, "sonar.projectKey=${CI_NAME}\n");
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "Sonar"]);
    let mut rt = window(&project);
    wait_for(&mut rt, "the button", |rt| has(rt, &button_key(WINDOW)));
}

/// L30: only the new code, another project of the server, a branch that was not analysed, and a server that does not answer.
#[test]
fn l30_lg104_what_the_window_says_of_the_server() {
    let project = project();
    git(project.root(), &["checkout", "-qb", "other"]);
    let server = sonar(&commit(&project));
    let mut rt = window(&project);
    log_in(&mut rt, &server);
    execute(&mut rt, TOGGLE, Vec::new());
    let shown = |rt: &Runtime<State>| lines(rt, &rows_key(WINDOW)).join("\n");
    let no_analysis = "The server has no analysis of your branch";
    wait_for(&mut rt, "the main branch", |rt| {
        shown(rt).contains(no_analysis)
    });
    assert!(shown(&rt).contains("main · shop"));
    assert!(!server.was_asked("inNewCodePeriod"));
    server.asked();
    execute(&mut rt, ONLY_NEW, Vec::new());
    wait_for(&mut rt, "the new code", |_| {
        server.was_asked("inNewCodePeriod=true")
    });

    server.asked();
    execute(&mut rt, TAKE, vec![Argument::new("key", "another:one")]);
    wait_for(&mut rt, "the chosen project", |_| {
        server.was_asked("componentKeys=another%3Aone")
    });
    execute(&mut rt, TAKE, Vec::new());
    wait_for(&mut rt, "the one of the file", |_| {
        server.was_asked("componentKeys=shop")
    });

    let refused = json!({"errors": [{"msg": "Insufficient privileges"}]});
    server.answer("GET /api/issues/search", 403, &refused);
    execute(&mut rt, REFRESH, Vec::new());
    wait_for(&mut rt, "the refusal", |rt| {
        shown(rt).contains("Insufficient privileges")
    });
    assert!(issues(&rt).is_empty());
}

/// L30: a server that does not take the token as a new one does is asked in the old way; one that takes it in neither says so.
#[test]
fn l30_lg104_a_token_that_is_not_taken() {
    let project = project();
    let server = sonar(&commit(&project));
    server.answer("GET /api/users/current", 200, &json!({"isLoggedIn": false}));
    let mut rt = window(&project);
    log_in(&mut rt, &server);
    wait_for(&mut rt, "the refusal", |rt| has(rt, REFUSAL));
    let refusal = words(&rt, REFUSAL).unwrap_or_default();
    assert!(
        refusal.starts_with("The server does not accept the token."),
        "{refusal}"
    );
    let asked = server.asked();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].token, SECRET);
    // `token-of-the-test:` in base64.
    assert_eq!(asked[1].token, "Basic dG9rZW4tb2YtdGhlLXRlc3Q6");
}
