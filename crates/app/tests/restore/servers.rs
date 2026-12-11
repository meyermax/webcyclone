//! NAV-1 with REL-3, UI-8 and AG-2 (docs/decisions/0119): the language servers of the projects of one process start one
//! at a time, and only for a project on the screen. On the screen is what the window of a project says of itself, as
//! GPUI tells it — the window is drawn (`simulate_window_visibility_change`: a tab behind another one is not) or active —,
//! the same path as in the product (`on_screen`). The plugin `lsp` runs its servers as processes the test plays
//! (`MemoryProcesses`), the pinned package downloaded in memory; the processes are counted per project.

use std::{cell::RefCell, path::Path, sync::Arc};

use gpui_kit::{AnyWindowHandle, WindowVisibility};
use serde_json::{Value, json};
use webcyclone_app::Application;
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Calls, ProjectPaths, ProjectTrust, Registry, Runtime, TrustLevel,
    api::{Host, commands::Argument, downloads::Downloads as _, errors::ApiError},
    testing::{MemoryDownloads, MemoryProcess, MemoryProcesses, ThreadRuntime},
};

use crate::support::{Project, Run, User};

use crate::control::control_calls;

const FILE: &str = "src/main.ts";
const DOWNLOADED: &str = "/downloads/typescript";
const WAITING: &str = "TypeScript: waiting to start";

thread_local! {
    /// The played processes of each project, in the order the projects were put together.
    static PLAYED: RefCell<Vec<MemoryProcesses>> = RefCell::default();
}

/// `lsp` alone, its processes played and its pinned package downloaded: the editor and the core are there anyway.
fn register(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
    let paths = Arc::new(ProjectPaths::new(Path::new("/nowhere")).unwrap());
    let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
    let processes = MemoryProcesses::new(registry.clone(), paths, trust, &*runtime);
    processes.add_program(&format!("{DOWNLOADED}/package/lib/{}", lsp::EXECUTABLE));
    let downloads = MemoryDownloads::new(registry.clone());
    downloads.offer(
        &lsp::package_url().unwrap(),
        lsp::package_sha512().unwrap(),
        DOWNLOADED,
    );
    let host = Host {
        processes: Arc::new(processes.clone()),
        downloads: Arc::new(downloads.clone()),
        ..host.clone()
    };
    let problems = registry
        .register(lsp::plugin(host), TrustLevel::BuiltIn)
        .err();
    // Downloaded before this run: the client finds it at once.
    futures_lite::future::block_on(downloads.fetch("lsp.package".into())).unwrap();
    PLAYED.with(|played| played.borrow_mut().push(processes));
    problems.into_iter().collect()
}

fn user() -> User {
    PLAYED.with(|played| played.borrow_mut().clear());
    let mut user = User::new();
    user.register_plugins = register;
    user
}

/// The processes of the servers of the project put together `at`-th in this run.
fn servers(at: usize) -> Vec<MemoryProcess> {
    PLAYED.with(|played| played.borrow()[at].started())
}

/// The processes of the servers of every project, counted.
fn counts() -> Vec<usize> {
    PLAYED.with(|played| {
        let played = played.borrow();
        played.iter().map(|one| one.started().len()).collect()
    })
}

fn open(run: &Run, app: &Application, path: &str) {
    let arguments = vec![Argument::new("path", path)];
    run.execute(app, "editor.open-file", arguments);
}

/// What the window says of itself: drawn or not.
fn seen(run: &Run, window: AnyWindowHandle, visible: bool) {
    let visibility = match visible {
        true => WindowVisibility::Visible,
        false => WindowVisibility::Hidden,
    };
    run.cx.simulate_window_visibility_change(window, visibility);
    run.settle();
}

/// The person brings the window of `root` to the front: it is drawn and active, the one before is behind it.
fn switch(run: &Run, from: &Path, to: &Path) {
    seen(run, run.window_of(to), true);
    run.show(to);
    seen(run, run.window_of(from), false);
}

/// The item of the language server of a project in its status bar.
fn status(app: &Application) -> String {
    let items = app.services.status_items.items("en").into_iter();
    let mut items = items.filter(|item| item.id == "lsp.status");
    items.next().map(|item| item.text).unwrap_or_default()
}

/// The messages the client wrote to a played server.
fn heard(process: &MemoryProcess, unread: &mut Vec<u8>) -> Vec<Value> {
    unread.extend(process.read_input());
    let mut messages = Vec::new();
    while let Some(end) = unread.windows(4).position(|four| four == b"\r\n\r\n") {
        let headers = std::str::from_utf8(&unread[..end]).unwrap();
        let length: usize = headers["Content-Length: ".len()..].parse().unwrap();
        let start = end + 4;
        if unread.len() < start + length {
            break;
        }
        messages.push(serde_json::from_slice(&unread[start..start + length]).unwrap());
        unread.drain(..start + length);
    }
    messages
}

fn answer(process: &MemoryProcess, id: &Value, result: Value) {
    let body = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
    process.write(format!("Content-Length: {}\r\n\r\n{body}", body.len()));
}

/// The played server says hello, and its first diagnostics once it is asked for them (`items`): its start is over.
fn start_ends(run: &Run, process: &MemoryProcess, items: Value) {
    let mut unread = Vec::new();
    let initialize = heard(process, &mut unread)
        .into_iter()
        .find(|message| message["method"] == "initialize")
        .expect("the client said initialize");
    answer(
        process,
        &initialize["id"],
        json!({"capabilities": {"textDocumentSync": 2}, "serverInfo": {"version": "7.0.2"}}),
    );
    run.settle();
    // After the pause of typing the client asks.
    run.wait(1);
    let asked = heard(process, &mut unread)
        .into_iter()
        .find(|message| message["method"] == "textDocument/diagnostic")
        .expect("the client asked for the diagnostics");
    answer(
        process,
        &asked["id"],
        json!({"kind": "full", "items": items}),
    );
    run.settle();
}

/// Three projects with TypeScript open, the last one in front.
fn three_projects(user: &User, cx: &gpui_kit::TestAppContext) -> [Project; 3] {
    let projects =
        ["a", "b", "c"].map(|name| Project::new(&[(FILE, &format!("export const {name} = 1;\n"))]));
    let first = user.launch(Some(&projects[0].root), cx);
    let a = first.app(&projects[0].root);
    let b = first.open_project(user, &projects[1].root);
    let c = first.open_project(user, &projects[2].root);
    for app in [&a, &b, &c] {
        open(&first, app, FILE);
    }
    first.show(&projects[2].root);
    first.quit(&c);
    projects
}

/// NAV-1, REL-3, UI-8: the next run restores three projects with TypeScript open: the one in front starts its server.
/// The other two, put together off the screen — an agent reads them, as tabs behind the one in front —, start none,
/// though the turn is free; shown, one starts its server.
#[gpui_kit::test]
fn nav1_rel3_a_restored_set_starts_the_server_of_the_project_on_the_screen_only(
    cx: &mut gpui_kit::TestAppContext,
) {
    let user = user();
    let [a, b, c] = three_projects(&user, cx);
    PLAYED.with(|played| played.borrow_mut().clear());
    let run = user.launch(None, cx);
    assert_eq!(
        run.built(),
        [false, false, true],
        "the one in front is put together"
    );
    assert_eq!(counts(), [1], "its server starts");
    start_ends(&run, &servers(0)[0], json!([]));
    // A and B are tabs behind C: not drawn. The control API puts them together without bringing them to the front.
    seen(&run, run.window_of(&a.root), false);
    seen(&run, run.window_of(&b.root), false);
    let api = control_calls::Api::start(&run.cx, user.config(), || run.settle(), |_| {});
    // The diagnostics of a project being put together: its tabs have not told its servers yet, which is no «no errors».
    let of_a = json!({"project": a.root.display().to_string()});
    let opening = api.call("diagnostics.list", of_a).unwrap_err();
    assert_eq!(opening.code, "project.opening", "{opening:?}");
    for root in [&a.root, &b.root] {
        let project = json!({"project": root.display().to_string()});
        let _ = api.call("documents.list", project.clone());
        run.settle();
        let listed = api.call("documents.list", project).unwrap();
        assert_eq!(
            listed["documents"][0]["path"],
            json!(FILE),
            "its tab is open"
        );
    }
    assert_eq!(run.built(), [true, true, true]);
    run.wait(1);
    assert_eq!(
        counts(),
        [1, 0, 0],
        "off the screen: no server, the turn free"
    );
    assert_eq!(status(&run.app(&a.root)), WAITING);
    switch(&run, &c.root, &a.root);
    assert_eq!(counts(), [1, 1, 0], "shown: its server starts");
    assert!(
        !servers(0)[0].has_exited(),
        "the server of C goes on behind"
    );
}

/// NAV-1, UI-8: the person switches to another project: its server starts; back, nothing stops and nothing starts again.
#[gpui_kit::test]
fn nav1_ui8_switching_to_a_project_starts_its_server_and_coming_back_starts_nothing(
    cx: &mut gpui_kit::TestAppContext,
) {
    let user = user();
    let (a, b) = (
        Project::new(&[(FILE, "export const a = 1;\n")]),
        Project::new(&[(FILE, "export const b = 1;\n")]),
    );
    let run = user.launch(Some(&a.root), cx);
    let in_a = run.app(&a.root);
    let in_b = run.open_project(&user, &b.root);
    // B became a tab behind A.
    switch(&run, &b.root, &a.root);
    open(&run, &in_a, FILE);
    open(&run, &in_b, FILE);
    assert_eq!(counts(), [1, 0]);
    start_ends(&run, &servers(0)[0], json!([]));
    run.wait(1);
    assert_eq!(counts(), [1, 0], "B behind: nothing");
    assert_eq!(status(&in_b), WAITING);
    switch(&run, &a.root, &b.root);
    assert_eq!(counts(), [1, 1], "B shown: its server");
    start_ends(&run, &servers(1)[0], json!([]));
    switch(&run, &b.root, &a.root);
    run.wait(1);
    assert_eq!(counts(), [1, 1], "back to A: nothing starts again");
    assert!(
        !servers(0)[0].has_exited() && !servers(1)[0].has_exited(),
        "nothing stops"
    );
    assert_ne!(status(&in_a), WAITING, "A does not wait for anything");
}

/// NAV-1, UI-8: two windows drawn side by side open TypeScript almost at once: the server of the second starts when the
/// start of the first is over, or when its limit passes.
#[gpui_kit::test]
fn nav1_ui8_two_projects_shown_at_once_start_one_after_the_other(
    cx: &mut gpui_kit::TestAppContext,
) {
    let user = user();
    let projects =
        ["a", "b", "c"].map(|name| Project::new(&[(FILE, &format!("export const {name} = 1;\n"))]));
    let run = user.launch(Some(&projects[0].root), cx);
    let apps = [
        run.app(&projects[0].root),
        run.open_project(&user, &projects[1].root),
        run.open_project(&user, &projects[2].root),
    ];
    for app in &apps {
        open(&run, app, FILE);
    }
    let first = counts().iter().position(|count| *count == 1);
    assert_eq!(
        counts().iter().sum::<usize>(),
        1,
        "one starts: {:?}",
        counts()
    );
    let first = first.unwrap();
    start_ends(&run, &servers(first)[0], json!([]));
    assert_eq!(
        counts().iter().sum::<usize>(),
        2,
        "then the next: {:?}",
        counts()
    );
    // The next one does not answer: the third starts when its limit passes.
    run.wait(webcyclone_core::TURN_LIMIT.as_secs() - 2);
    assert_eq!(counts().iter().sum::<usize>(), 2, "not before the limit");
    run.wait(2);
    assert_eq!(counts(), [1, 1, 1], "after it");
}

/// AG-2, NAV-1: an agent asks for the diagnostics of a project that is not on the screen: the call starts its server,
/// and while it starts the agent is told to call again (`project.opening`, not an empty list that reads as «no
/// errors»); once its start is over, the call gives what the server said.
#[gpui_kit::test]
fn ag2_nav1_the_diagnostics_of_a_project_off_the_screen_start_its_server_and_then_are_given(
    cx: &mut gpui_kit::TestAppContext,
) {
    let user = user();
    let (a, b) = (
        Project::new(&[(FILE, "export const a = 1;\n")]),
        Project::new(&[(FILE, "export const b: number = '';\n")]),
    );
    let run = user.launch(Some(&a.root), cx);
    let in_a = run.app(&a.root);
    let in_b = run.open_project(&user, &b.root);
    switch(&run, &b.root, &a.root);
    open(&run, &in_a, FILE);
    open(&run, &in_b, FILE);
    start_ends(&run, &servers(0)[0], json!([]));
    assert_eq!(counts(), [1, 0]);
    let api = control_calls::Api::start(&run.cx, user.config(), || run.settle(), |_| {});
    let of_b = json!({"project": b.root.display().to_string()});
    let wait = webcyclone_app::control::DIAGNOSTICS_WAIT;
    let refused = api
        .by_then(
            control_calls::Face::Socket,
            "diagnostics.list",
            of_b.clone(),
            || {
                run.cx.executor().advance_clock(wait);
            },
        )
        .unwrap_err();
    assert_eq!(refused.code, "project.opening", "{refused:?}");
    assert!(refused.message.contains("language servers"), "{refused:?}");
    assert_eq!(
        counts(),
        [1, 1],
        "the call started the server of B off the screen"
    );
    let problem = json!({
        "range": {"start": {"line": 0, "character": 13}, "end": {"line": 0, "character": 14}},
        "severity": 1, "code": 2322, "source": "ts", "message": "Type 'string' is not assignable to type 'number'.",
    });
    start_ends(&run, &servers(1)[0], json!([problem]));
    let answered = api.faces("diagnostics.list", of_b).unwrap();
    let files = answered["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{answered}");
    assert_eq!(files[0]["path"], json!(FILE));
    assert_eq!(files[0]["diagnostics"][0]["code"], json!("2322"));
    // A project whose server runs answers at once.
    let of_a = json!({"project": a.root.display().to_string()});
    assert_eq!(
        api.faces("diagnostics.list", of_a).unwrap()["files"],
        json!([])
    );
}
