//! The person turns the language server of TypeScript off (NAV-1, REL-1; docs/decisions/0120): with the setting
//! `lsp.typescript-server` false nothing starts the server — not a document, not the command of a restart —, the
//! item says so, and a server that runs ends at the restart the person asks for. Against a server the test plays.

use webcyclone_core::{api::status_bar::StatusLevel, testing::ManualRuntime};

use super::support::{Client, MAIN};

const SWITCH: &str = webcyclone_builtin_lsp::SWITCH;
const OFF: &str = "TypeScript: off";

/// NAV-1, REL-1: turned off, the server starts for no document and for no restart; turned on again, the restart the
/// person asks for starts it.
#[test]
fn nav1_rel1_a_language_server_that_is_turned_off_is_started_by_nothing() {
    let runtime = &ManualRuntime::new();
    let client = Client::trusted(runtime);
    client.host.settings.set(SWITCH, false);
    client.host.documents.open(MAIN);
    runtime.run();
    assert_eq!(
        client.processes(),
        0,
        "a document of TypeScript starts nothing"
    );
    assert_eq!(client.status(), (OFF.into(), StatusLevel::Normal));
    assert_eq!(
        client.status_command().as_deref(),
        Some("lsp.services"),
        "a press on the item shows the services and starts nothing"
    );
    assert_eq!(client.notifications(), Vec::<(String, String)>::new());

    client.run("lsp.restart", runtime).unwrap();
    runtime.run();
    assert_eq!(
        client.processes(),
        0,
        "the command of a restart starts nothing"
    );
    assert_eq!(client.status().0, OFF);

    client.host.settings.set(SWITCH, true);
    client.run("lsp.restart", runtime).unwrap();
    runtime.run();
    assert_eq!(client.processes(), 1, "turned on: the restart starts it");
    client.hello(runtime);
    assert_eq!(client.status().0, "TypeScript 7.0.2");
}

/// NAV-1, REL-1: a server that runs ends at the restart the person asks for after turning it off, and is not started
/// again.
#[test]
fn nav1_rel1_a_running_language_server_ends_at_the_restart_after_it_is_turned_off() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    assert_eq!(client.status().0, "TypeScript 7.0.2");
    client.host.settings.set(SWITCH, false);
    runtime.run();
    assert!(
        !server.process.has_exited(),
        "the setting alone stops nothing that runs"
    );

    client.run("lsp.restart", runtime).unwrap();
    runtime.run();
    assert!(server.process.has_exited(), "the restart ends it");
    assert_eq!(client.processes(), 1, "and nothing starts in its place");
    assert_eq!(client.status(), (OFF.into(), StatusLevel::Normal));
}
