//! PL-16, PL-17, REL-1, AR-4: what a plugin may take, and what happens when it takes more.

use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use webcyclone_core::api::tool_windows::ToolWindowEvent;

use super::*;

fn host_with(change: impl FnOnce(&mut Limits), threads: usize) -> PluginHost {
    let mut limits = Limits::default();
    change(&mut limits);
    PluginHost::new(settings(limits, threads))
}

fn event(plugin: &RunningPlugin, window: &str) -> Result<(), ApiError> {
    let handler = plugin
        .handlers()
        .tool_window_handler
        .expect("every handler");
    block_on(handler.event(window.to_owned(), ToolWindowEvent::Selected("x".into())))
}

fn code(result: Result<(), ApiError>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(error) => error.code,
    }
}

/// Waits until the plugin has written a line that starts with `line`: its call has begun.
fn wait_for_line(plugin: &RunningPlugin, line: &str) {
    let began = Instant::now();
    while !plugin
        .log()
        .iter()
        .any(|written| written.text.starts_with(line))
    {
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "no line `{line}`: {:?}",
            log(plugin)
        );
        thread::sleep(Duration::from_millis(2));
    }
}

/// PL-16: an endless loop in an event ends with its limit of 50 ms, the plugin cannot catch that, and the same
/// instance answers the next call.
#[test]
fn pl16_an_endless_loop_in_an_event_is_stopped_at_its_limit_and_the_plugin_lives_on() {
    let host = new_host();
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    let error = event(&plugin, "limits.window").expect_err("the loop is stopped");
    assert_eq!(error.code, "call.timeout", "{error:?}");
    // Where the loop ran, as the stack of QuickJS says it (AG-6, review B, finding 14).
    assert!(
        error
            .place
            .starts_with("plugin acme.limits, toolWindowHandler.event, main.js:"),
        "{error:?}"
    );
    assert_eq!(
        error.source.as_ref().map(|at| at.path.as_str()),
        Some("main.js")
    );
    assert!(error.fix.contains("an event has 50 ms"), "{}", error.fix);
    command(&plugin, "limits.count").expect("the next call");
    assert_eq!(
        log(&plugin),
        ["Info: event limits.window selected", "Info: count 1"]
    );
    assert_eq!(plugin.instances(), 1, "the soft limit keeps the instance");
}

/// PL-16: the same in a command, whose limit is longer; a `catch` around the loop does not catch the interrupt.
#[test]
fn pl16_an_endless_loop_in_a_command_is_stopped_and_cannot_be_caught() {
    let host = host_with(|limits| limits.command = Duration::from_millis(200), 2);
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    assert_eq!(code(command(&plugin, "limits.loop-catch")), "call.timeout");
    assert_eq!(code(command(&plugin, "limits.loop")), "call.timeout");
    assert_eq!(code(command(&plugin, "limits.count")), "ok");
    assert_eq!(
        log(&plugin),
        ["Info: looping", "Info: count 1"],
        "nothing was caught"
    );
    assert_eq!(plugin.instances(), 1);
}

/// PL-16: the interrupt cannot be caught through a promise either: the async function that loops ends, the call
/// ends at its limit, the instance stays.
#[test]
fn pl16_the_interrupt_cannot_be_caught_through_a_promise() {
    let host = host_with(|limits| limits.command = Duration::from_millis(200), 2);
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    assert_eq!(code(command(&plugin, "limits.spin")), "call.timeout");
    assert_eq!(code(command(&plugin, "limits.count")), "ok");
    assert_eq!(
        log(&plugin),
        ["Info: spinning", "Info: count 1"],
        "the interrupt is not an error of the plugin"
    );
    assert_eq!(plugin.instances(), 1);
}

/// PL-16, REL-1: code that does not reach the interrupt handler of QuickJS — the engine converts a long array of
/// numbers for a service — is stopped by the epoch of wasmtime with a trap `grace` after the limit; the instance is
/// thrown away and the next call loads the plugin into a new one.
#[test]
fn pl16_rel1_code_out_of_reach_of_the_interrupt_is_stopped_by_the_epoch_and_the_instance_is_made_again()
 {
    let host = host_with(
        |limits| {
            // The conversion takes about 90 ms on the machine of the owner: well past the limit and `grace`.
            limits.command = Duration::from_millis(20);
            limits.response_bytes = 32 << 20;
        },
        2,
    );
    let (_test, plugin) = plugin(&host, "acme.convert", "convert");
    command(&plugin, "convert.count").expect("the first call");
    let error = command(&plugin, "convert.write").expect_err("stopped");
    assert_eq!(error.code, "call.timeout", "{error:?}");
    assert!(
        error.message.contains("interrupt"),
        "a trap of the epoch: {error:?}"
    );
    command(&plugin, "convert.count").expect("a new instance answers");
    assert_eq!(
        log(&plugin),
        ["Info: count 1", "Info: count 1"],
        "the new instance starts afresh"
    );
    assert_eq!(plugin.instances(), 2);
}

/// PL-16: memory that grows without end ends the call with an error the plugin cannot catch; the memory is
/// freed and the instance answers the next call.
#[test]
fn pl16_memory_that_grows_ends_the_call_and_the_plugin_lives_on() {
    let host = host_with(
        |limits| {
            limits.memory_bytes = 64 << 20;
            limits.heap_bytes = 32 << 20;
        },
        2,
    );
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    assert_eq!(
        code(command(&plugin, "limits.memory")),
        "plugin.out-of-memory"
    );
    assert_eq!(code(command(&plugin, "limits.count")), "ok");
    assert_eq!(plugin.instances(), 1);
}

/// PL-16: deep recursion throws `RangeError`, which the plugin may catch; uncaught, it ends the call with the
/// place of the exception. WASM has stack left for it: the instance answers on.
#[test]
fn pl16_deep_recursion_throws_a_range_error_that_the_plugin_may_catch() {
    let host = new_host();
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    assert_eq!(code(command(&plugin, "limits.recursion-catch")), "ok");
    let error = command(&plugin, "limits.recursion").expect_err("uncaught");
    assert_eq!(error.code, "plugin.exception", "{error:?}");
    assert!(
        error
            .message
            .starts_with("RangeError: Maximum call stack size exceeded"),
        "{error:?}"
    );
    assert!(error.place.contains("main.js:"), "{error:?}");
    assert_eq!(code(command(&plugin, "limits.count")), "ok");
    assert_eq!(log(&plugin)[0], "Info: caught RangeError");
    assert_eq!(plugin.instances(), 1);
}

/// PL-16: an answer longer than the limit is refused before it is copied out of JavaScript, and so is an
/// argument of a service.
#[test]
fn pl16_an_answer_larger_than_the_limit_is_refused() {
    let host = host_with(|limits| limits.response_bytes = 1024, 2);
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    let error = text(&plugin, "limits.big").expect_err("too big");
    assert_eq!(error.code, "call.too-big", "{error:?}");
    assert_eq!(text(&plugin, "limits.small").expect("small"), "small");
    let error = command(&plugin, "limits.big-argument").expect_err("too big for the service");
    assert_eq!(error.code, "plugin.exception", "{error:?}");
    assert!(
        error
            .message
            .starts_with("RangeError: toolWindows.refresh: argument window: "),
        "{error:?}"
    );
    assert_eq!(plugin.instances(), 1);
}

/// REL-1: the Rust code of the engine runs out of the memory of the instance and aborts (a panic of the engine
/// ends the same way, with `unreachable`): the call ends with a trap and what the engine wrote, the next call
/// makes a new instance, the process lives on.
#[test]
fn rel1_an_abort_inside_the_engine_is_a_trap_and_the_next_call_makes_a_new_instance() {
    let host = host_with(
        |limits| {
            limits.memory_bytes = 56 << 20;
            limits.heap_bytes = 0;
            limits.response_bytes = 64 << 20;
        },
        2,
    );
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    let error = command(&plugin, "limits.engine-memory").expect_err("a trap");
    assert_eq!(error.code, "plugin.trap", "{error:?}");
    assert!(
        error.message.contains("memory allocation"),
        "what the engine wrote: {error:?}"
    );
    command(&plugin, "limits.count").expect("a new instance");
    assert_eq!(plugin.instances(), 2);
}

/// PL-17: two plugins are two instances of one module: what one changes in its globals the other does not see.
#[test]
fn pl17_two_plugins_do_not_see_the_globals_of_each_other() {
    let host = new_host();
    let (_a_test, a) = plugin(&host, "acme.a", "isolation-a");
    let (_b_test, b) = plugin(&host, "acme.b", "isolation-b");
    command(&a, "run").expect("a changes its globals");
    command(&b, "run").expect("b looks");
    assert_eq!(
        log(&b),
        ["Info: secret undefined leak undefined polluted undefined"]
    );
}

/// AR-4, PL-16: on one thread, a plugin that computes gives the thread to its neighbour at every tick of the
/// epoch: the neighbour answers while the first one still runs.
#[test]
fn ar4_a_plugin_that_computes_does_not_keep_the_thread_of_its_neighbour() {
    let host = host_with(|limits| limits.event = Duration::from_secs(5), 1);
    let (_a_test, a) = plugin(&host, "acme.busy", "limits");
    let (_b_test, b) = plugin(&host, "acme.neighbour", "limits");
    command(&b, "limits.count").expect("b is loaded");
    let (sender, receiver) = mpsc::channel();
    let looping = a.clone();
    let _thread = thread::spawn(move || sender.send(code(event(&looping, "limits.window"))));
    wait_for_line(&a, "event");
    command(&b, "limits.count").expect("b answers");
    assert_eq!(
        receiver.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "a still runs when b has answered"
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(60)),
        Ok("call.timeout".to_owned())
    );
    assert_eq!(log(&b), ["Info: count 1", "Info: count 2"]);
}

/// PL-16: several calls in one instance have each their own limit. While a command waits for a service, an
/// event that loops is stopped at the limit of an event, not at the one of the command: the next call answers
/// before the command wakes up; the command then ends as it should.
#[test]
fn pl16_each_of_two_calls_in_one_instance_has_its_own_limit() {
    let host = new_host();
    let (_test, plugin) = plugin(&host, "acme.concurrent", "concurrent");
    block_on(plugin.activate()).expect("loaded");
    let (sender, receiver) = mpsc::channel();
    let waiting = plugin.clone();
    let _thread = thread::spawn(move || sender.send(code(command(&waiting, "sleep.2000"))));
    wait_for_line(&plugin, "sleeping");
    let error = event(&plugin, "concurrent.window").expect_err("the event loops");
    assert_eq!(error.code, "call.timeout", "{error:?}");
    command(&plugin, "count").expect("the next call");
    assert_eq!(
        receiver.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "the command still waits"
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(60)),
        Ok("ok".to_owned())
    );
    assert_eq!(
        log(&plugin),
        [
            "Info: sleeping",
            "Info: looping",
            "Info: count",
            "Info: woke"
        ]
    );
    assert_eq!(plugin.instances(), 1);
}
