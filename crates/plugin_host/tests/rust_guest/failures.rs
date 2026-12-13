//! A module in Rust that fails (`modules/faults`, docs/decisions/0124, decision 5; 0126): what becomes of the call and
//! of the instance, with the limits of the host — as for the TypeScript, with the codes of the TypeScript — and what the
//! error says: the place of a panic in the source of the plugin, the line of the panic and nothing else of its stderr.

use super::*;

/// The line and the column, from zero, where `text` is in the source of `faults`.
fn place_of(text: &str) -> (u32, u32) {
    let source = include_str!("modules/faults/src/lib.rs");
    let (line, found) = source
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(text))
        .expect("the text is in the source");
    let column = found.find("panic!").expect("a panic on the line");
    (line as u32, column as u32)
}

/// AG-6, AG-16 (docs/decisions/0126): a panic ends the call with `plugin.trap`, the place of the panic in the source of
/// the plugin in `source` — `rust/src/lib.rs` of its folder —, and its line in the message: what the plugin wrote, not
/// the engine. The instance and its memory are gone: the next call makes a new one, whose count starts again.
#[test]
fn ag6_ag16_a_panic_ends_the_instance_with_its_place_in_the_source() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    command(&plugin, "acme.faults.count").expect("counts");
    let error = command(&plugin, "acme.faults.panic").expect_err("it panics");
    assert_eq!(error.code, "plugin.trap", "{error:?}");
    let source = error.source.as_ref().expect("the place of the panic");
    assert_eq!(source.path, "rust/src/lib.rs");
    let (line, column) = place_of("\"acme.faults.panic\" => panic!");
    assert_eq!(
        (source.position.line, source.position.character),
        (line, column)
    );
    assert!(
        error.message.contains(&format!(
            "; the plugin wrote: panicked at src/lib.rs:{}:{}: acme.faults: a panic on purpose at the call 2",
            line + 1,
            column + 1
        )),
        "{error:?}"
    );
    assert!(!error.message.contains("the engine wrote"), "{error:?}");
    command(&plugin, "acme.faults.count").expect("a new instance");
    assert_eq!(plugin.instances(), 2);
    assert_eq!(
        log(&plugin),
        ["Info: count 1", "Info: count 1"],
        "the memory of the instance is gone"
    );
}

/// AG-6 (docs/decisions/0126): what a plugin wrote to its stderr before it panicked — a megabyte — is not in the error:
/// only the line of the panic, and its place.
#[test]
fn ag6_the_error_of_a_panic_has_its_line_and_not_the_stderr_of_the_plugin() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    let error = command(&plugin, "acme.faults.flood").expect_err("it panics");
    assert_eq!(error.code, "plugin.trap", "{error:?}");
    assert!(
        error
            .message
            .contains("the plugin wrote: panicked at src/lib.rs:")
            && error
                .message
                .ends_with(": acme.faults: a panic after a megabyte of stderr"),
        "{error:?}"
    );
    assert!(!error.message.contains("eee"), "{error:?}");
    assert!(error.message.len() < 1000, "{}", error.message.len());
    let (line, _) = place_of("a panic after a megabyte of stderr");
    assert_eq!(error.source.expect("its place").position.line, line);
}

/// AG-6 (docs/decisions/0126): a plugin that writes to its stderr all its life — `eprintln!` instead of the log — runs
/// on: the host keeps the end of the stderr of an instance and takes every write.
#[test]
fn ag6_a_module_that_writes_to_its_stderr_lives_on() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    for _ in 0..3 {
        command(&plugin, "acme.faults.chatter").expect("it says a lot to nobody");
    }
    assert_eq!(plugin.instances(), 1);
}

/// PL-16 (docs/decisions/0126): a module that computes past the limit of its call without an `.await` is stopped by the
/// epoch with a trap, `call.timeout`; the next call makes a new instance.
#[test]
fn pl16_a_module_that_computes_past_its_limit_is_stopped_with_a_trap() {
    let host = host_with(short());
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    let error = command(&plugin, "acme.faults.loop").expect_err("stopped");
    assert_eq!(error.code, "call.timeout", "{error:?}");
    command(&plugin, "acme.faults.count").expect("a new instance");
    assert_eq!(plugin.instances(), 2);
}

/// PL-16 (docs/decisions/0126): a module that waits past the limit of its call is stopped at its `.await` softly, as
/// the engine stops JavaScript: `call.timeout`, and the instance and its memory live on.
#[test]
fn pl16_a_module_that_waits_past_its_limit_is_stopped_softly() {
    let host = host_with(short());
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    let error = command(&plugin, "acme.faults.wait").expect_err("stopped");
    assert_eq!(error.code, "call.timeout", "{error:?}");
    assert!(
        error.message.contains("stopped at an `.await`"),
        "by the SDK at its `.await`, not dropped by the host: {error:?}"
    );
    command(&plugin, "acme.faults.count").expect("the same instance");
    assert_eq!(plugin.instances(), 1);
    assert_eq!(log(&plugin), ["Info: count 2"], "its memory is kept");
}

/// PL-18 (docs/decisions/0126): a module that takes memory past the limit of its instance ends with
/// `plugin.out-of-memory`, as JavaScript that takes all its heap; the next call makes a new instance.
#[test]
fn pl18_a_module_that_takes_memory_past_its_limit_ends_with_out_of_memory() {
    let host = host_with(Limits {
        memory_bytes: 64 << 20,
        ..short()
    });
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    let error = command(&plugin, "acme.faults.grow").expect_err("no more memory");
    assert_eq!(error.code, "plugin.out-of-memory", "{error:?}");
    assert!(
        error
            .message
            .contains("the plugin wrote: memory allocation of"),
        "{error:?}"
    );
    assert!(plugin.memory_bytes() <= 64 << 20);
    command(&plugin, "acme.faults.count").expect("a new instance");
    assert_eq!(plugin.instances(), 2);
}

/// PL-16 (docs/decisions/0126): a module that recurses without end ends with a trap — its stack is in its memory —, and
/// the next call makes a new instance.
#[test]
fn pl16_a_module_that_recurses_without_end_ends_with_a_trap() {
    let host = host_with(short());
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    let error = command(&plugin, "acme.faults.recurse").expect_err("too deep");
    assert!(
        ["plugin.trap", "plugin.stack-overflow"].contains(&error.code.as_str()),
        "{error:?}"
    );
    command(&plugin, "acme.faults.count").expect("a new instance");
    assert_eq!(plugin.instances(), 2);
}

/// PL-16 (docs/decisions/0126): what a module answers is counted by the host against `limits.response-bytes`, as the
/// engine counts what JavaScript answers: the limit passes, a byte more is `call.too-big`, and the instance lives on.
#[test]
fn pl16_the_host_counts_what_a_module_answers() {
    let limit = 4096;
    let host = host_with(Limits {
        response_bytes: limit,
        ..Limits::default()
    });
    let test = core();
    let plugin = running(&host, &test, "acme.faults", module(FAULTS));
    let windows = plugin
        .handlers()
        .tool_window_handler
        .expect("every handler");
    let text = block_on(windows.text("acme.faults.limit".into())).expect("at the limit");
    assert_eq!(text.len(), limit as usize);
    let error = block_on(windows.text("acme.faults.over".into())).expect_err("a byte more");
    assert_eq!(error.code, "call.too-big", "{error:?}");
    assert_eq!(
        error.place, "plugin acme.faults, tool-window-handler.text",
        "{error:?}"
    );
    assert_eq!(
        error.message,
        format!("the value is {} bytes or more", limit + 1)
    );
    assert_eq!(error.expected, format!("at most {limit} bytes"));
    command(&plugin, "acme.faults.count").expect("the same instance");
    assert_eq!(plugin.instances(), 1);
}
