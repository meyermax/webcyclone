//! Calls both ways: handlers of JavaScript called by the host, services of the core called by JavaScript.

use webcyclone_core::{
    TrustLevel,
    testing::{plugin as stub, setting},
};

use super::*;

/// PL-1, PL-17: a plugin of two modules is loaded from its source, its command reads a setting with a service and
/// shows it with another one, its tool window answers with a text after a service that waits.
#[test]
fn pl1_a_plugin_of_two_modules_calls_services_and_answers() {
    let host = new_host();
    let (test, plugin) = plugin(&host, "acme.hello", "hello");
    // Its own setting: the manifest of the plugin, which asks for no permission.
    let settings = stub("acme.hello", vec![setting("acme.hello.name", "Ada").into()]);
    test.registry
        .register(settings, TrustLevel::ThirdParty)
        .expect("the plugin of the setting");

    block_on(plugin.activate()).expect("the plugin loads");
    command(&plugin, "hello.greet").expect("the command runs");
    assert_eq!(
        test.take_log(),
        ["refresh hello.window"],
        "what the plugin did with the services"
    );
    assert_eq!(
        log(&plugin),
        [
            format!("Info: loaded {}", api::VERSION),
            "Info: greeted Ada 0".to_owned()
        ],
        "the log of the plugin"
    );
    let answer = text(&plugin, "hello.window").expect("the text of the window");
    assert_eq!(
        answer, "Hello, Ada! hello.window permissions.not-granted",
        "a file it was not allowed to read"
    );
    assert_eq!(plugin.instances(), 1);
}

/// AG-6: an `ApiError` that the plugin throws is the error of the call as it is, with the plugin in the place.
#[test]
fn pl16_an_api_error_thrown_by_the_plugin_is_the_error_of_the_call() {
    let host = new_host();
    let (_test, plugin) = plugin(&host, "acme.hello", "hello");
    let error = command(&plugin, "hello.fail").expect_err("the command fails");
    assert_eq!(error.code, "hello.failed");
    assert_eq!(error.message, "asked to fail");
    assert_eq!(error.fix, "do not ask");
    assert_eq!(error.place, "plugin acme.hello");
}
