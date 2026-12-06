//! What a plugin may name and start (docs/decisions/0084, the findings of the independent review A of stage 4).

use super::*;
use crate::{api::manifest::Permissions, testing::confirmation};

/// The plugin `b` with a command `b.ask`, its confirmation `b.confirm` and the answer `b.done`.
fn asking_calls(log: Log) -> Calls {
    let logging = log.clone();
    let plugin = Plugin {
        handlers: handlers(move |command| {
            logging.lock().unwrap().push(command);
            async { Ok(()) }
        }),
        ..plugin(
            "b",
            vec![
                command("b.ask").into(),
                command("b.done").into(),
                confirmation("b.confirm", "b.done").into(),
            ],
        )
    };
    let registry = Registry::new();
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    Calls::with_limits(registry, Arc::new(ThreadRuntime), LONG)
}

/// Review A, findings A-5 and A-20 (AG-5): the answer of a confirmation runs only when a person presses the button of
/// its question — by its id it is refused for everyone, a built-in plugin too (`commands.confirmation-only`), through
/// the catalog of Find Action and keys too; `run_confirmed` runs it.
#[test]
fn ag5_the_answer_of_a_confirmation_runs_only_from_its_question() {
    let log = Log::default();
    let calls = asking_calls(log.clone());
    let refused = calls.run_command("b.done", Vec::new()).map(|_| ());
    assert_eq!(
        refused.map_err(|error| error.code),
        Err("commands.confirmation-only".to_owned())
    );
    let catalog = crate::CommandCatalog::new(calls.clone());
    let refused = catalog
        .run("b.done", Vec::new(), &crate::ContextKeys::default())
        .map(|_| ());
    assert_eq!(
        refused.map_err(|error| error.code),
        Err("commands.confirmation-only".to_owned())
    );
    wait(calls.run_command("b.ask", Vec::new()).unwrap()).unwrap();
    wait(calls.run_confirmed("b.confirm", Vec::new()).unwrap()).unwrap();
    assert_eq!(*log.lock().unwrap(), ["run b.ask", "run b.done"]);
    let unknown = calls.run_confirmed("b.nothing", Vec::new()).map(|_| ());
    assert_eq!(
        unknown.map_err(|error| error.code),
        Err("contribution.unknown".to_owned())
    );
}

/// Review A, finding A-4 (PL-15): a plugin may ask a person only while a person waits — after a person started its
/// command, for `within`; a command that another plugin or the plugin itself started does not count.
#[test]
fn pl15_a_plugin_is_asked_by_a_person_only_for_a_while() {
    let log = Log::default();
    let calls = asking_calls(log);
    let registry = calls.registry().clone();
    let within = Duration::from_millis(200);
    wait(calls.run_command("b.ask", Vec::new()).unwrap()).unwrap();
    assert!(!registry.asked_by_person("b", within), "not by a person");
    wait(calls.run_command_by_person("b.ask", Vec::new()).unwrap()).unwrap();
    assert!(registry.asked_by_person("b", within));
    std::thread::sleep(within + Duration::from_millis(50));
    assert!(
        !registry.asked_by_person("b", within),
        "the person no longer waits"
    );
    assert!(!registry.asked_by_person("nobody", within));
}

/// Review A, findings A-5, A-10, A-19, A-20 (PL-14, AG-5): what a third-party plugin may name — run, or put behind
/// something a person presses: its own commands, `editor.open-file` and what a person allowed in `commands`; never a
/// command that only a person runs, nor the answer of a confirmation, whatever it is allowed; a built-in plugin any.
#[test]
fn pl14_ag5_a_third_party_plugin_names_its_own_and_allowed_commands() {
    let calls = asking_calls(Log::default());
    let registry = calls.registry();
    let other = Plugin {
        handlers: handlers(|_| async { Ok(()) }),
        ..plugin(
            "acme.other",
            vec![
                command("acme.other.go").into(),
                command("acme.other.too").into(),
            ],
        )
    };
    registry.register(other, TrustLevel::ThirdParty).unwrap();
    let granted = Permissions {
        commands: vec![
            "b.ask".into(),
            "b.done".into(),
            "plugins.enable".into(),
            "app.trust-project".into(),
        ],
        ..Permissions::default()
    };
    registry.set_granted("acme.other", granted);
    let named = |command: &str| {
        registry
            .may_name_command("acme.other", command, "commands.execute")
            .map_err(|error| error.code)
    };
    assert_eq!(named("acme.other.go"), Ok(()), "its own");
    assert_eq!(named("editor.open-file"), Ok(()), "it only shows something");
    assert_eq!(named("b.ask"), Ok(()), "allowed");
    // The answer of a confirmation runs from its question, which is what the error says (review C, C-11).
    assert_eq!(
        named("b.done"),
        Err("commands.confirmation-only".to_owned()),
        "the answer of a confirmation"
    );
    let refused = Err("permissions.not-granted".to_owned());
    for never in [
        "plugins.enable",
        "app.trust-project",
        "ui.select-theme",
        "plugins.revoke-confirmed",
        "app.revoke-plugin-permissions",
    ] {
        assert_eq!(named(never), refused, "{never}");
    }
    assert_eq!(
        registry.may_name_command("b", "b.done", "commands.execute"),
        Ok(()),
        "a built-in plugin names any; its run is refused by `Calls`"
    );
}

/// AG-5 (docs/decisions/0097): a command an agent of the control API starts is the agent's down its chain — its
/// handler is made with the origin of an agent, nobody waits for the plugin (a command a person started a moment
/// before does not count), and what the plugin starts from it is the agent's too: the rule the application sets
/// refuses there what is closed to the agent, and nowhere else.
#[test]
fn ag5_a_command_an_agent_starts_is_the_agents_down_its_chain() {
    let origins: Arc<Mutex<Vec<(String, CallOrigin)>>> = Arc::default();
    let seen = origins.clone();
    let plugin = Plugin {
        handlers: handlers(move |command| {
            seen.lock().unwrap().push((command, crate::call_origin()));
            async { Ok(()) }
        }),
        ..plugin(
            "b",
            vec![command("b.ask").into(), command("b.closed").into()],
        )
    };
    let registry = Registry::new();
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let calls = Calls::with_limits(registry.clone(), Arc::new(ThreadRuntime), LONG);
    registry.set_agent_rule(Arc::new(|command: &str| match command {
        "b.closed" => Err(ErrorCode::ControlPersonOnly.error("rule", command, "-", "-")),
        _ => Ok(()),
    }));
    let within = Duration::from_secs(60);

    wait(calls.run_command_by_person("b.ask", Vec::new()).unwrap()).unwrap();
    assert!(registry.asked_by_person("b", within));
    wait(calls.run_command_by_agent("b.ask", Vec::new()).unwrap()).unwrap();
    assert!(
        !registry.asked_by_person("b", within),
        "an agent started it: nobody waits"
    );
    // What the plugin starts from a call of the agent: one deeper, the agent's.
    crate::set_next_call_origin(CallOrigin {
        depth: 1,
        by_agent: true,
    });
    wait(calls.run_command("b.ask", Vec::new()).unwrap()).unwrap();
    crate::set_next_call_origin(CallOrigin {
        depth: 1,
        by_agent: true,
    });
    let refused = calls.run_command("b.closed", Vec::new()).map(|_| ());
    assert_eq!(
        refused.map_err(|error| error.code),
        Err("control.person-only".to_owned())
    );
    let refused = calls
        .run_command_by_agent("b.closed", Vec::new())
        .map(|_| ());
    assert_eq!(
        refused.map_err(|error| error.code),
        Err("control.person-only".to_owned())
    );
    // The same command, of nobody's agent, runs: the rule is the agent's only.
    wait(calls.run_command("b.closed", Vec::new()).unwrap()).unwrap();
    let origins = origins.lock().unwrap().clone();
    assert_eq!(
        origins,
        [
            ("run b.ask".to_owned(), CallOrigin::default()),
            (
                "run b.ask".to_owned(),
                CallOrigin {
                    depth: 0,
                    by_agent: true
                }
            ),
            (
                "run b.ask".to_owned(),
                CallOrigin {
                    depth: 1,
                    by_agent: true
                }
            ),
            ("run b.closed".to_owned(), CallOrigin::default()),
        ]
    );
}
