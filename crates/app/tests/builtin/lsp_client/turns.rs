//! One language server of the process starts at a time, and only for a project on the screen (NAV-1, REL-1, PL-11,
//! UI-10, AR-4; docs/decisions/0119), against servers the test plays: the clients of several projects share the queue
//! of turns of the process as the projects of the application do, and the test says which project is on the screen
//! (`ProjectTurns::set_shown`), as the window of each says it in the application (`on_screen`). The processes are
//! counted by the played service of processes of each project.

use std::{path::Path, sync::Arc, time::Duration};

use serde_json::json;
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    ProjectTurns, SHOWN_AFTER, SHOWN_AT_LEAST, TOLD_EVERY, Turns,
    api::{commands::Argument, status_bar::StatusLevel, text::Position},
    testing::ManualRuntime,
};

use super::support::{Client, MAIN, Server, pending};

/// The limit of a turn in these tests: the one of the product.
const LIMIT: Duration = webcyclone_core::TURN_LIMIT;
/// Longer than the pauses after the changes before the client asks for the diagnostics (`diagnostics::PAUSE`, 300 ms
/// after the last one).
const PAUSE: Duration = Duration::from_secs(1);
const WAITING: &str = "TypeScript: waiting to start";

/// The queue of turns of the process.
fn process(runtime: &Arc<ManualRuntime>) -> Turns {
    Turns::with_limit(runtime.clone(), LIMIT)
}

/// A trusted project with TypeScript 7 whose client is in the queue of `turns`; `shown`: on the screen.
fn project(turns: &Turns, shown: bool, runtime: &Arc<ManualRuntime>) -> (Client, ProjectTurns) {
    let client = Client::trusted(runtime);
    let of_project = turns.of_project(shown);
    client
        .host
        .services
        .background
        .connect_turns(of_project.clone());
    (client, of_project)
}

/// Opens the main file of each project in this order, one turn of the executor after another: so they come to wait.
fn open_in_order(clients: &[&Client], runtime: &Arc<ManualRuntime>) {
    for client in clients {
        client.host.documents.open(MAIN);
        runtime.run();
    }
}

/// The server of `client` says hello, and its first diagnostics once it is asked for them: its start is over.
fn start_ends(client: &Client, runtime: &Arc<ManualRuntime>) -> Server {
    let server = client.hello(runtime);
    runtime.advance(PAUSE);
    runtime.run();
    let asked = server.take_request("textDocument/diagnostic");
    server.answer(&asked["id"], json!({"kind": "full", "items": []}));
    runtime.run();
    server
}

/// NAV-1, REL-1: two projects on the screen open TypeScript at once: the server of the second one starts when the start
/// of the first is over — it answered and said its first diagnostics —, not before.
#[test]
fn nav1_rel1_two_projects_on_the_screen_start_their_servers_one_at_a_time() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (first, _) = project(&turns, true, runtime);
    let (second, _) = project(&turns, true, runtime);
    open_in_order(&[&first, &second], runtime);
    assert_eq!(first.processes(), 1, "the first one starts");
    assert_eq!(second.processes(), 0, "the second one waits");
    assert_eq!(second.status(), (WAITING.into(), StatusLevel::Normal));
    let server = first.hello(runtime);
    assert_eq!(
        second.processes(),
        0,
        "it answered, but has not loaded its project"
    );
    runtime.advance(PAUSE);
    runtime.run();
    let asked = server.take_request("textDocument/diagnostic");
    assert_eq!(second.processes(), 0, "asked, not answered");
    server.answer(&asked["id"], json!({"kind": "full", "items": []}));
    runtime.run();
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
#[test]
fn nav1_ui10_a_project_off_the_screen_starts_its_server_only_when_it_is_shown() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (behind, of_behind) = project(&turns, false, runtime);
    behind.host.documents.open(MAIN);
    runtime.run();
    runtime.advance(SHOWN_AFTER + TOLD_EVERY);
    runtime.run();
    assert_eq!(behind.processes(), 0);
    assert!(!turns.is_held(), "nobody starts");
    let (text, level) = behind.status();
    assert_eq!((text.as_str(), level), (WAITING, StatusLevel::Normal));
    let shown = behind.operations.shown("en", Some(Path::new("/project")));
    assert!(shown.is_empty(), "nothing goes on: {shown:?}");
    of_behind.set_shown(true);
    runtime.run();
    assert_eq!(behind.processes(), 1, "shown: its server starts");
    runtime.advance(SHOWN_AFTER + TOLD_EVERY);
    runtime.run();
    let shown = behind.operations.shown("en", Some(Path::new("/project")));
    assert_eq!(
        shown.len(),
        1,
        "its start is an operation as before: {shown:?}"
    );
}

/// NAV-1: a server that runs goes on when its project leaves the screen; back on the screen, nothing starts again.
#[test]
fn nav1_a_running_server_goes_on_when_its_project_leaves_the_screen() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (client, of_project) = project(&turns, true, runtime);
    client.host.documents.open(MAIN);
    let server = start_ends(&client, runtime);
    of_project.set_shown(false);
    runtime.run();
    runtime.advance(Duration::from_secs(120));
    runtime.run();
    assert!(!server.process.has_exited(), "it is not stopped");
    assert!(!server.process.input_is_closed());
    of_project.set_shown(true);
    runtime.run();
    assert_eq!(client.processes(), 1, "nor started again");
    assert_eq!(client.status().0, "TypeScript 7.0.2");
}

/// REL-1: a server that does not answer `initialize` holds the turn for the limit and no longer.
#[test]
fn rel1_a_server_that_does_not_answer_holds_the_turn_for_the_limit_only() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (silent, _) = project(&turns, true, runtime);
    let (next, _) = project(&turns, true, runtime);
    open_in_order(&[&silent, &next], runtime);
    assert_eq!((silent.processes(), next.processes()), (1, 0));
    runtime.advance(LIMIT - Duration::from_millis(1));
    runtime.run();
    assert_eq!(next.processes(), 0, "before the limit");
    runtime.advance(Duration::from_millis(1));
    runtime.run();
    assert_eq!(
        next.processes(),
        1,
        "the limit gave the turn to the next one"
    );
}

/// REL-1: a server that fails at its start gives the turn back at once; started again after its pause, it waits for its
/// turn like any other.
#[test]
fn rel1_a_server_that_fails_at_its_start_gives_the_turn_back_and_starts_again_through_the_queue() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (failing, _) = project(&turns, true, runtime);
    let (other, _) = project(&turns, true, runtime);
    open_in_order(&[&failing, &other], runtime);
    failing.server().process.exit(Some(2));
    runtime.run();
    assert_eq!(other.processes(), 1, "the failure gave the turn back");
    runtime.advance(Duration::from_millis(500));
    runtime.run();
    assert_eq!(
        failing.processes(),
        1,
        "after its pause it waits for its turn"
    );
    assert_eq!(failing.status().0, WAITING);
    // The start before the failure, once shown, stays its second (docs/decisions/0115); then nothing.
    runtime.advance(SHOWN_AT_LEAST + TOLD_EVERY);
    runtime.run();
    let shown = failing.operations.shown("en", Some(Path::new("/project")));
    assert!(
        shown.is_empty(),
        "while it waits nothing goes on: {shown:?}"
    );
    start_ends(&other, runtime);
    assert_eq!(failing.processes(), 2, "then it starts again");
}

/// REL-1: a project closed while its server waits leaves the queue, and its server never starts; so does a client
/// whose plugin is removed while it waits — registered again, it waits again.
#[test]
fn rel1_a_closed_project_and_a_removed_plugin_leave_the_queue() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (first, _) = project(&turns, true, runtime);
    let (closing, of_closing) = project(&turns, true, runtime);
    let (removed, _) = project(&turns, true, runtime);
    let (last, _) = project(&turns, true, runtime);
    open_in_order(&[&first, &closing, &removed, &last], runtime);
    assert_eq!(first.processes(), 1);
    of_closing.close();
    closing.host.registry.unregister("lsp").unwrap();
    removed.host.registry.unregister("lsp").unwrap();
    runtime.run();
    start_ends(&first, runtime);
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
    runtime.run();
    // The document is open: the client hears it again when the editor tells it; here the test does.
    removed.run("lsp.restart", runtime).unwrap();
    assert_eq!(removed.processes(), 0, "it waits");
    start_ends(&last, runtime);
    assert_eq!(removed.processes(), 1);
}

/// NAV-1, AG-2: Restart Language Server — a person or an agent asks — starts the server of a project that is not on the
/// screen, through the queue: after the start that goes on.
#[test]
fn nav1_a_restart_that_somebody_asks_for_starts_a_project_off_the_screen_in_its_turn() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (front, _) = project(&turns, true, runtime);
    let (behind, _) = project(&turns, false, runtime);
    open_in_order(&[&front, &behind], runtime);
    behind.run("lsp.restart", runtime).unwrap();
    assert_eq!(behind.processes(), 0, "the turn is the front one's");
    start_ends(&front, runtime);
    assert_eq!(behind.processes(), 1, "asked for: it starts off the screen");
    // Its own start holds the turn as any other.
    assert!(turns.is_held());
    start_ends(&behind, runtime);
    assert!(!turns.is_held(), "nothing starts: nothing holds the turn");
}

/// NAV-1: the project of the active window goes first; the others in the order they came on the screen.
#[test]
fn nav1_the_active_project_starts_first() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (holding, _) = project(&turns, true, runtime);
    let (first, _) = project(&turns, true, runtime);
    let (active, of_active) = project(&turns, true, runtime);
    holding.host.documents.open(MAIN);
    runtime.run();
    first.host.documents.open(MAIN);
    runtime.run();
    active.host.documents.open(MAIN);
    of_active.set_active(true);
    runtime.run();
    start_ends(&holding, runtime);
    assert_eq!(
        (first.processes(), active.processes()),
        (0, 1),
        "the active one, though it came last"
    );
    start_ends(&active, runtime);
    assert_eq!(first.processes(), 1);
}

/// AR-4: the queue holds no typing: a document of a project whose server waits takes edits, and the client answers at
/// once that there is no server yet.
#[test]
fn ar4_typing_in_a_project_whose_server_waits_does_not_wait() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (front, _) = project(&turns, true, runtime);
    let (waiting, _) = project(&turns, true, runtime);
    open_in_order(&[&front, &waiting], runtime);
    let document = waiting.host.documents.type_after(MAIN, "user.", "и");
    let hover = waiting
        .host
        .calls
        .hover(&document, Position::new(0, 0))
        .unwrap();
    let error = waiting.result(hover, runtime).unwrap_err();
    assert_eq!(error.code, "lsp.not-running");
    assert_eq!(waiting.processes(), 0);
}

/// L2, PL-11 (docs/decisions/0215): the person gives the files to the server of a plugin while TypeScript waits for its turn: its
/// item goes at once, and the turn starts nothing; taken back, it waits or starts as before.
#[test]
fn l2_pl11_a_choice_reaches_a_server_that_waits_for_its_turn() {
    let runtime = &ManualRuntime::new();
    let turns = process(runtime);
    let (silent, _) = project(&turns, true, runtime);
    let (waits, _) = project(&turns, true, runtime);
    open_in_order(&[&silent, &waits], runtime);
    let shown = || {
        let items = waits.host.services.status_items.items("en").into_iter();
        items.map(|item| item.text).collect::<Vec<_>>()
    };
    let answering = |instead: &str| {
        let args = vec![
            Argument::new(lsp::INSTEAD, instead),
            Argument::new(lsp::BESIDE, true),
        ];
        let call = waits.host.calls.run_command(lsp::ANSWERING, args);
        pending(call.unwrap(), runtime).take(runtime).unwrap();
        runtime.run();
    };
    assert_eq!(shown(), [WAITING]);
    answering("Acme");
    assert_eq!(shown(), [""; 0]);
    // A new name that was typed before the choice is for this server: it is refused at once, and does not wait for a turn
    // that starts nothing.
    let document = waits.document(MAIN);
    let renamed = waits
        .host
        .calls
        .rename("lsp.typescript", &document, Position::new(0, 7), "person")
        .unwrap();
    let refused = waits.result(renamed, runtime).unwrap_err();
    assert_eq!(refused.code, "lsp.not-running");
    answering("");
    assert_eq!(shown(), [WAITING], "it waits as before");
    answering("Acme");
    runtime.advance(LIMIT);
    runtime.run();
    assert_eq!(waits.processes(), 0, "its turn came, and nobody asks it");
    assert!(!turns.is_held());
    assert_eq!(shown(), [""; 0]);
    answering("");
    assert_eq!(waits.processes(), 1);
}
