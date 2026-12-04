//! A plugin of the host in the registry of the core: registered like any plugin, as `TrustLevel::ThirdParty`,
//! called through `Calls`, given the services of the core.

use std::time::Duration;

use webcyclone_core::{
    TrustLevel,
    api::{Plugin, tool_windows::ContentKind},
    testing::{command as command_contribution, plugin as stub, setting, tool_window},
};

use super::*;

/// PL-1, SEC-1, AR-5: the registry takes a plugin of the host as a third-party one with its manifest and the
/// handlers of the host. A command of the plugin on JavaScript, run by `Calls` of the core, reads a setting with
/// a service of the host and changes a tool window; the text of its window comes back through `Calls`.
#[test]
fn pl1_sec1_a_plugin_of_the_host_is_a_third_party_plugin_of_the_registry() {
    let host = new_host();
    let (test, services) = core();
    let settings = stub("hello", vec![setting("hello.name", "Ada").into()]);
    test.registry
        .register(settings, TrustLevel::BuiltIn)
        .expect("the plugin of the setting");

    let running = host.plugin("acme.hello", source("hello"), services);
    let mut plugin: Plugin = stub(
        "acme.hello",
        vec![
            command_contribution("acme.hello.greet").into(),
            command_contribution("acme.hello.command").into(),
            tool_window("acme.hello.window", ContentKind::Text).into(),
        ],
    );
    plugin.handlers = running.handlers();
    let id = test
        .registry
        .register(plugin, TrustLevel::ThirdParty)
        .expect("registered");
    let info = test.registry.plugin(id.as_str()).expect("its record");
    assert_eq!(info.trust, TrustLevel::ThirdParty);

    let call = test
        .calls
        .run_command("acme.hello.greet", Vec::new())
        .expect("started");
    block_on(call).expect("the command of JavaScript ran");
    assert_eq!(test.take_log(), ["refresh hello.window"]);
    let text = test.calls.text("acme.hello.window").expect("asked");
    assert_eq!(
        block_on(text).expect("answered"),
        "Hello, Ada! acme.hello.window documents.not-found"
    );
    assert_eq!(
        log(&running),
        [
            format!("Info: loaded {}", api::VERSION),
            "Info: greeted Ada 0".to_owned()
        ]
    );
    let stats = test.registry.stats(id.as_str()).expect("counted");
    assert_eq!((stats.calls, stats.errors), (2, 0), "{stats:?}");
}

/// PL-16, REL-1: a command of JavaScript that loops, called by the core, ends with the limit of the call; the
/// plugin answers the next call, and the core counts the error.
#[test]
fn pl16_a_plugin_of_the_host_that_loops_ends_with_the_limit_of_the_call() {
    // Long enough for the next call on a busy machine: the core ends it at the same limit.
    let limit = Duration::from_secs(1);
    let limits = Limits {
        command: limit,
        ..Limits::default()
    };
    let host = PluginHost::new(settings(limits, 2));
    let runtime: Arc<dyn webcyclone_core::Runtime> = Arc::new(ThreadRuntime);
    let core_limits = webcyclone_core::Limits {
        command: limit,
        ..webcyclone_core::Limits::default()
    };
    let calls = webcyclone_core::Calls::with_limits(
        webcyclone_core::Registry::new(),
        runtime.clone(),
        core_limits,
    );
    let test = TestHost::with_calls(calls, runtime);
    let running = host.plugin("acme.limits", source("limits"), test.host());
    let mut plugin = stub(
        "acme.limits",
        vec![
            command_contribution("acme.limits.loop").into(),
            command_contribution("acme.limits.count").into(),
        ],
    );
    plugin.handlers = running.handlers();
    let id = test
        .registry
        .register(plugin, TrustLevel::ThirdParty)
        .expect("registered");

    let error = block_on(
        test.calls
            .run_command("acme.limits.loop", Vec::new())
            .expect("started"),
    )
    .expect_err("the loop ends");
    assert_eq!(error.code, "call.timeout", "{error:?}");
    block_on(
        test.calls
            .run_command("acme.limits.count", Vec::new())
            .expect("started"),
    )
    .expect("the next call");
    assert_eq!(log(&running), ["Info: looping", "Info: count 1"]);
    let stats = test.registry.stats(id.as_str()).expect("counted");
    assert_eq!((stats.calls, stats.errors), (2, 1), "{stats:?}");
    assert!(stats.total_time >= limit, "{stats:?}");
}
