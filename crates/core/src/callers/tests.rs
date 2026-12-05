use std::sync::Arc;

use super::*;
use crate::{
    api::{processes::ProcessCommand, status_bar::StatusLevel, tool_windows::ContentKind},
    point::TrustLevel,
    testing::{
        TestHost, ThreadRuntime, handlers, notification, plugin, process, status_item, tool_window,
        wait, with_toggle,
    },
};

fn command(program: &str) -> ProcessCommand {
    ProcessCommand {
        program: program.into(),
        arguments: Vec::new(),
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    }
}

fn status() -> Status {
    Status {
        text: Message::new("title"),
        tooltip: None,
        level: StatusLevel::Normal,
        command: None,
        icon: None,
    }
}

/// PL-14, docs/decisions/0078: a contribution that a call names is the caller's, a number of a process is one its
/// own call got; a built-in plugin is checked too (it catches mistakes), with the same error a third-party one
/// gets. What the registry does not know is left to the service.
#[test]
fn pl14_a_plugin_names_its_own_contributions_and_numbers_built_in_ones_too() {
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let mut a: Vec<_> = with_toggle(tool_window("a.window", ContentKind::Text)).into();
    a.extend([
        status_item("a.item").into(),
        notification("a.said", "a.go").into(),
        process("a.lint").into(),
        crate::testing::command("a.go").into(),
    ]);
    let mut a = plugin("a", a);
    a.handlers = handlers(|_| async { Ok(()) });
    test.registry.register(a, TrustLevel::BuiltIn).unwrap();
    test.registry
        .register(
            plugin("acme.b", vec![status_item("acme.b.item").into()]),
            TrustLevel::ThirdParty,
        )
        .unwrap();
    let host = test.host();
    let a = test.registry.host_of(&host, "a");
    let b = test.registry.host_of(&host, "acme.b");
    test.processes.add_program("lint");

    a.status_bar
        .update("a.item".into(), Some(status()))
        .unwrap();
    let error = b
        .status_bar
        .update("a.item".into(), Some(status()))
        .unwrap_err();
    assert_eq!(error.code, "permissions.foreign-contribution", "{error:?}");
    assert!(error.message.contains("the plugin a"), "{}", error.message);
    b.status_bar
        .update("acme.b.item".into(), Some(status()))
        .unwrap();

    let foreign = [
        b.tool_windows.refresh("a.window".into(), None).unwrap_err(),
        b.tool_windows.show("a.window".into(), false).unwrap_err(),
        b.notifications
            .show("a.said".into(), Vec::new())
            .unwrap_err(),
        b.notifications.hide("a.said".into()).unwrap_err(),
        wait(b.processes.start("a.lint".into(), command("lint"))).unwrap_err(),
    ];
    for error in foreign {
        assert_eq!(error.code, "permissions.foreign-contribution", "{error:?}");
    }
    // A built-in plugin is checked the same way.
    let error = a
        .status_bar
        .update("acme.b.item".into(), Some(status()))
        .unwrap_err();
    assert_eq!(error.code, "permissions.foreign-contribution");

    let number = wait(a.processes.start("a.lint".into(), command("lint"))).unwrap();
    let error = b.processes.kill(number).unwrap_err();
    assert_eq!(error.code, "permissions.foreign-contribution", "{error:?}");
    assert_eq!(
        b.processes.write(number, b"x".to_vec()).unwrap_err().code,
        "permissions.foreign-contribution"
    );
    a.processes.kill(number).unwrap();

    // Unknown to the registry: the service answers.
    let error = b
        .status_bar
        .update("nobody.item".into(), Some(status()))
        .unwrap_err();
    assert_eq!(error.code, "status-bar.unknown", "{error:?}");
}
