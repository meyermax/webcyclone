//! What a plugin in Rust gets from the WASI of the host when it calls the standard library directly, past the services
//! of the contract (SEC-1, docs/decisions/0124, decision 8; 0126). JavaScript in QuickJS never reached WASI; the code of
//! a Rust guest does. WASI is the host's, not its defaults: no variable, no argument, no stream of the process, no
//! program or thread; files and sockets are not linked at all (`refusals.rs`). `acme.wasi` (`modules/wasi-probe`) tries
//! each and logs what it got.

use super::*;

/// What `acme.wasi` logged for one command.
fn tried(command_name: &str) -> Vec<String> {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.wasi", module(WASI));
    command(&plugin, command_name).unwrap_or_else(|error| panic!("{command_name}: {error:?}"));
    log(&plugin)
}

fn line<'a>(lines: &'a [String], what: &str) -> &'a str {
    lines
        .iter()
        .find(|line| line.starts_with(&format!("Info: {what}: ")))
        .unwrap_or_else(|| panic!("no line for {what}: {lines:?}"))
}

/// SEC-1: the environment and the arguments of the application are not the plugin's: none, whatever the process has.
#[test]
fn sec1_a_rust_guest_sees_no_environment_and_no_arguments() {
    assert!(std::env::var_os("HOME").is_some() || std::env::var_os("PATH").is_some());
    let lines = tried("acme.wasi.environment");
    assert_eq!(line(&lines, "vars"), "Info: vars: 0");
    assert_eq!(line(&lines, "var HOME"), "Info: var HOME: Err(NotPresent)");
    assert_eq!(line(&lines, "var PATH"), "Info: var PATH: Err(NotPresent)");
    assert_eq!(line(&lines, "args"), "Info: args: []");
}

/// SEC-1: no program starts and no thread: the standard library refuses them on WASI 0.2.
#[test]
fn sec1_a_rust_guest_starts_no_program_and_no_thread() {
    let lines = tried("acme.wasi.programs");
    assert!(
        line(&lines, "process /bin/ls").contains(": Err("),
        "{lines:?}"
    );
    assert!(line(&lines, "process sh").contains(": Err("), "{lines:?}");
    let lines = tried("acme.wasi.threads");
    assert!(line(&lines, "thread spawn").contains(": Err("), "{lines:?}");
}

/// SEC-1: stdin is closed and empty; what goes to stdout is dropped; stderr is the end the instance keeps for the
/// error of a panic — every write is taken, a megabyte too. Nothing of it reaches the streams of the application.
#[test]
fn sec1_the_standard_streams_of_a_rust_guest_lead_nowhere() {
    let lines = tried("acme.wasi.streams");
    assert_eq!(
        line(&lines, "stdin read_to_end"),
        "Info: stdin read_to_end: Ok(0)"
    );
    assert_eq!(
        line(&lines, "stdout write 1 MiB"),
        "Info: stdout write 1 MiB: Ok(())"
    );
    assert_eq!(line(&lines, "stdout flush"), "Info: stdout flush: Ok(())");
    let lines = tried("acme.wasi.stderr");
    assert_eq!(
        line(&lines, "stderr write 1 KiB"),
        "Info: stderr write 1 KiB: Ok(())"
    );
    assert_eq!(
        line(&lines, "stderr write 1 MiB"),
        "Info: stderr write 1 MiB: Ok(())"
    );
}

/// SEC-1: the clocks are there — the time of the wall and the monotonic one —, as for JavaScript.
#[test]
fn sec1_a_rust_guest_has_the_clocks() {
    let lines = tried("acme.wasi.clocks");
    assert_eq!(line(&lines, "system time"), "Info: system time: Ok(true)");
    assert_eq!(line(&lines, "instant"), "Info: instant: true");
}

/// AG-16: some functions of the standard library panic on WASI rather than fail: `std::env::temp_dir` — a trap, the
/// instance is lost, and the place is in the standard library, not in the plugin. The task of a port names them.
#[test]
fn ag16_temp_dir_of_the_standard_library_panics_in_a_rust_guest() {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.wasi", module(WASI));
    let error = command(&plugin, "acme.wasi.temp-dir").expect_err("it panics");
    assert_eq!(error.code, "plugin.trap", "{error:?}");
    assert!(
        error.message.contains("the plugin wrote: panicked at")
            && error.message.contains("not supported by WASI yet"),
        "{error:?}"
    );
    assert_eq!(error.source, None, "not a place of the plugin: {error:?}");
}
