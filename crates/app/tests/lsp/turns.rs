//! One language server of the process starts at a time, and only for a project on the screen (NAV-1, REL-1, PL-11,
//! UI-10, AR-4; docs/decisions/0119), against servers the test plays: the clients of several projects share the queue
//! of turns of the process as the projects of the application do, and the test says which project is on the screen
//! (`ProjectTurns::set_shown`), as the window of each says it in the application (`on_screen`). The processes are
//! counted by the played service of processes of each project.

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_core::{
    ProjectTurns, SHOWN_AFTER, SHOWN_AT_LEAST, TOLD_EVERY, Turns, api::status_bar::StatusLevel,
};

use crate::{
    gpui_runtime::GpuiRuntime,
    support::{Client, MAIN, Server},
};

/// The limit of a turn in these tests: the one of the product.
const LIMIT: Duration = webcyclone_core::TURN_LIMIT;
/// Longer than the pauses after the changes before the client asks for the diagnostics (`diagnostics::PAUSE`, 300 ms
/// after the last one).
const PAUSE: Duration = Duration::from_secs(1);
const WAITING: &str = "TypeScript: waiting to start";

/// The queue of turns of the process.
fn process(cx: &mut TestAppContext) -> Turns {
    Turns::with_limit(Arc::new(GpuiRuntime(cx.executor())), LIMIT)
}

/// A trusted project with TypeScript 7 whose client is in the queue of `turns`; `shown`: on the screen.
fn project(turns: &Turns, shown: bool, cx: &mut TestAppContext) -> (Client, ProjectTurns) {
    let client = Client::trusted(cx);
    let of_project = turns.of_project(shown);
    client
        .host
        .services
        .background
        .connect_turns(of_project.clone());
    (client, of_project)
}

/// Opens the main file of each project in this order, one turn of the executor after another: so they come to wait.
fn open_in_order(clients: &[&Client], cx: &mut TestAppContext) {
    for client in clients {
        client.host.documents.open(MAIN);
        cx.run_until_parked();
    }
}

/// The server of `client` says hello, and its first diagnostics once it is asked for them: its start is over.
fn start_ends(client: &Client, cx: &mut TestAppContext) -> Server {
    let server = client.hello(cx);
    cx.executor().advance_clock(PAUSE);
    cx.run_until_parked();
    let asked = server.take_request("textDocument/diagnostic");
    server.answer(&asked["id"], json!({"kind": "full", "items": []}));
    cx.run_until_parked();
    server
}

/// NAV-1, REL-1: two projects on the screen open TypeScript at once: the server of the second one starts when the start
/// of the first is over — it answered and said its first diagnostics —, not before.
#[gpui_kit::test]
fn nav1_rel1_two_projects_on_the_screen_start_their_servers_one_at_a_time(cx: &mut TestAppContext) {
    let turns = process(cx);
    let (first, _) = project(&turns, true, cx);
    let (second, _) = project(&turns, true, cx);
    open_in_order(&[&first, &second], cx);
    assert_eq!(first.processes(), 1, "the first one starts");
    assert_eq!(second.processes(), 0, "the second one waits");
    assert_eq!(second.status(), (WAITING.into(), StatusLevel::Normal));
    let server = first.hello(cx);
    assert_eq!(
        second.processes(),
        0,
        "it answered, but has not loaded its project"
    );
    cx.executor().advance_clock(PAUSE);
    cx.run_until_parked();
    let asked = server.take_request("textDocument/diagnostic");
    assert_eq!(second.processes(), 0, "asked, not answered");
    server.answer(&asked["id"], json!({"kind": "full", "items": []}));
    cx.run_until_parked();
    assert_eq!(second.processes(), 1, "the start of the first one is over");
    assert_eq!(first.processes(), 1);
    assert_eq!(
        second.status().0,
        "TypeScript: starting",
        "its turn came: as before"
    );
}

/// NAV-1, UI-10: a project that is not on the screen starts no server — its item says it waits, the indicator of
/// operations shows nothing —, also when no other server starts; shown, it starts at once.
#[gpui_kit::test]
fn nav1_ui10_a_project_off_the_screen_starts_its_server_only_when_it_is_shown(
    cx: &mut TestAppContext,
) {
    let turns = process(cx);
    let (behind, of_behind) = project(&turns, false, cx);
    behind.host.documents.open(MAIN);
    cx.run_until_parked();
    cx.executor().advance_clock(SHOWN_AFTER + TOLD_EVERY);
    cx.run_until_parked();
    assert_eq!(behind.processes(), 0);
    assert!(!turns.is_held(), "nobody starts");
    let (text, level) = behind.status();
    assert_eq!((text.as_str(), level), (WAITING, StatusLevel::Normal));
    let shown = behind.operations.shown("en", Some(Path::new("/project")));
    assert!(shown.is_empty(), "nothing goes on: {shown:?}");
    of_behind.set_shown(true);
    cx.run_until_parked();
    assert_eq!(behind.processes(), 1, "shown: its server starts");
    cx.executor().advance_clock(SHOWN_AFTER + TOLD_EVERY);
    cx.run_until_parked();
    let shown = behind.operations.shown("en", Some(Path::new("/project")));
    assert_eq!(
        shown.len(),
        1,
        "its start is an operation as before: {shown:?}"
    );
}

/// NAV-1: a server that runs goes on when its project leaves the screen; back on the screen, nothing starts again.
#[gpui_kit::test]
fn nav1_a_running_server_goes_on_when_its_project_leaves_the_screen(cx: &mut TestAppContext) {
    let turns = process(cx);
    let (client, of_project) = project(&turns, true, cx);
    client.host.documents.open(MAIN);
    let server = start_ends(&client, cx);
    of_project.set_shown(false);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(120));
    cx.run_until_parked();
    assert!(!server.process.has_exited(), "it is not stopped");
    assert!(!server.process.input_is_closed());
    of_project.set_shown(true);
    cx.run_until_parked();
    assert_eq!(client.processes(), 1, "nor started again");
    assert_eq!(client.status().0, "TypeScript 7.0.2");
}

/// REL-1: a server that does not answer `initialize` holds the turn for the limit and no longer.
#[gpui_kit::test]
fn rel1_a_server_that_does_not_answer_holds_the_turn_for_the_limit_only(cx: &mut TestAppContext) {
    let turns = process(cx);
    let (silent, _) = project(&turns, true, cx);
    let (next, _) = project(&turns, true, cx);
    open_in_order(&[&silent, &next], cx);
    assert_eq!((silent.processes(), next.processes()), (1, 0));
    cx.executor()
        .advance_clock(LIMIT - Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(next.processes(), 0, "before the limit");
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(
        next.processes(),
        1,
        "the limit gave the turn to the next one"
    );
}

/// REL-1: a server that fails at its start gives the turn back at once; started again after its pause, it waits for its
/// turn like any other.
#[gpui_kit::test]
fn rel1_a_server_that_fails_at_its_start_gives_the_turn_back_and_starts_again_through_the_queue(
    cx: &mut TestAppContext,
) {
    let turns = process(cx);
    let (failing, _) = project(&turns, true, cx);
    let (other, _) = project(&turns, true, cx);
    open_in_order(&[&failing, &other], cx);
    failing.server().process.exit(Some(2));
    cx.run_until_parked();
    assert_eq!(other.processes(), 1, "the failure gave the turn back");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(
        failing.processes(),
        1,
        "after its pause it waits for its turn"
    );
    assert_eq!(failing.status().0, WAITING);
    // The start before the failure, once shown, stays its second (docs/decisions/0115); then nothing.
    cx.executor().advance_clock(SHOWN_AT_LEAST + TOLD_EVERY);
    cx.run_until_parked();
    let shown = failing.operations.shown("en", Some(Path::new("/project")));
    assert!(
        shown.is_empty(),
        "while it waits nothing goes on: {shown:?}"
    );
    start_ends(&other, cx);
    assert_eq!(failing.processes(), 2, "then it starts again");
}

/// REL-1: a project closed while its server waits leaves the queue, and its server never starts; so does a client
/// whose plugin is removed while it waits — registered again, it waits again.
#[gpui_kit::test]
fn rel1_a_closed_project_and_a_removed_plugin_leave_the_queue(cx: &mut TestAppContext) {
    let turns = process(cx);
    let (first, _) = project(&turns, true, cx);
    let (closing, of_closing) = project(&turns, true, cx);
    let (removed, _) = project(&turns, true, cx);
    let (last, _) = project(&turns, true, cx);
    open_in_order(&[&first, &closing, &removed, &last], cx);
    assert_eq!(first.processes(), 1);
    of_closing.close();
    closing.host.registry.unregister("lsp").unwrap();
    removed.host.registry.unregister("lsp").unwrap();
    cx.run_until_parked();
    start_ends(&first, cx);
    assert_eq!(closing.processes(), 0, "the closed project starts nothing");
    assert_eq!(removed.processes(), 0, "nor the removed plugin");
    assert_eq!(last.processes(), 1, "the queue goes on to the last one");
    // The plugin comes back while the last one starts: it waits for its turn again.
    let plugin = webcyclone_builtin_lsp::plugin(removed.host.host());
    removed
        .host
        .registry
        .register(plugin, webcyclone_core::TrustLevel::BuiltIn)
        .unwrap();
    cx.run_until_parked();
    // The document is open: the client hears it again when the editor tells it; here the test does.
    removed.run("lsp.restart", cx).unwrap();
    assert_eq!(removed.processes(), 0, "it waits");
    start_ends(&last, cx);
    assert_eq!(removed.processes(), 1);
}

/// NAV-1, AG-2: Restart Language Server — a person or an agent asks — starts the server of a project that is not on the
/// screen, through the queue: after the start that goes on.
#[gpui_kit::test]
fn nav1_a_restart_that_somebody_asks_for_starts_a_project_off_the_screen_in_its_turn(
    cx: &mut TestAppContext,
) {
    let turns = process(cx);
    let (front, _) = project(&turns, true, cx);
    let (behind, _) = project(&turns, false, cx);
    open_in_order(&[&front, &behind], cx);
    behind.run("lsp.restart", cx).unwrap();
    assert_eq!(behind.processes(), 0, "the turn is the front one's");
    start_ends(&front, cx);
    assert_eq!(behind.processes(), 1, "asked for: it starts off the screen");
    // Its own start holds the turn as any other.
    assert!(turns.is_held());
    start_ends(&behind, cx);
    assert!(!turns.is_held(), "nothing starts: nothing holds the turn");
}

/// NAV-1: the project of the active window goes first; the others in the order they came on the screen.
#[gpui_kit::test]
fn nav1_the_active_project_starts_first(cx: &mut TestAppContext) {
    let turns = process(cx);
    let (holding, _) = project(&turns, true, cx);
    let (first, _) = project(&turns, true, cx);
    let (active, of_active) = project(&turns, true, cx);
    holding.host.documents.open(MAIN);
    cx.run_until_parked();
    first.host.documents.open(MAIN);
    cx.run_until_parked();
    active.host.documents.open(MAIN);
    of_active.set_active(true);
    cx.run_until_parked();
    start_ends(&holding, cx);
    assert_eq!(
        (first.processes(), active.processes()),
        (0, 1),
        "the active one, though it came last"
    );
    start_ends(&active, cx);
    assert_eq!(first.processes(), 1);
}

/// AR-4: the queue holds no typing: a document of a project whose server waits takes edits, and the client answers at
/// once that there is no server yet.
#[gpui_kit::test]
fn ar4_typing_in_a_project_whose_server_waits_does_not_wait(cx: &mut TestAppContext) {
    let turns = process(cx);
    let (front, _) = project(&turns, true, cx);
    let (waiting, _) = project(&turns, true, cx);
    open_in_order(&[&front, &waiting], cx);
    let document = waiting.host.documents.type_after(MAIN, "user.", "и");
    let hover = waiting
        .host
        .calls
        .hover(&document, webcyclone_core::api::text::Position::new(0, 0))
        .unwrap();
    let error = waiting.result(hover, cx).unwrap_err();
    assert_eq!(error.code, "lsp.not-running");
    assert_eq!(waiting.processes(), 0);
}
