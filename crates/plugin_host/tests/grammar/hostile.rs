//! A grammar that does what a defective or hostile one may do ends with an error and a state, never with a hang,
//! a crash or a process that grows (PL-16, REL-1, SEC-1): the module `hostile.wasm` (the grammar of JSON with
//! `tests/grammars/hostile.c` in its lexer), modules that are no grammars.

use webcyclone_plugin_host::grammar::GrammarState;

use super::{colours::JSON, *};

/// The resident memory of this process.
pub(crate) fn resident_bytes() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let kib: u64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("a number of KiB");
    kib * 1024
}

/// What a hostile text ends with; the same instance is gone, a new one of the same grammar colours a text that
/// is not hostile, and the user is told once.
fn stopped(host: &GrammarHost, character: char) -> ApiError {
    let fixture = fixture(host, "hostile.wasm", JSON, None);
    let session = fixture.grammar.open();
    let fine = colour(&session, Vec::new(), "{\"a\": [1, 2]}").expect("a text that is not hostile");
    assert!(!fine.runs.is_empty());
    let text = format!("{{\"a\": \"{character}\"}}");
    let started = Instant::now();
    let error = colour(&session, Vec::new(), &text).expect_err("an error");
    let took = started.elapsed();
    let state = fixture.grammar.state();
    assert!(
        matches!(&state, GrammarState::Failed { error: failed, broken: false } if *failed == error),
        "{state:?}"
    );
    assert_eq!(
        session.failure().as_ref(),
        Some(&error),
        "the session ended with it"
    );
    let next =
        colour(&session, Vec::new(), "{}").expect_err("the session that failed answers its error");
    assert_eq!(next, error);

    let other = fixture.grammar.open();
    let colours =
        colour(&other, Vec::new(), "{\"b\": true}").expect("a new instance of the grammar colours");
    assert!(!colours.runs.is_empty());
    // The same text in another document fails the same way: the user is not told again.
    let third = fixture.grammar.open();
    let again = colour(&third, Vec::new(), &text).expect_err("the same error");
    assert_eq!(again.code, error.code);
    assert_eq!(
        fixture.told.lock().unwrap().as_slice(),
        std::slice::from_ref(&error),
        "told once"
    );
    drop((session, other, third));
    let until = Instant::now() + Duration::from_secs(30);
    while host.instances() > 0 {
        assert!(
            Instant::now() < until,
            "the instances end with their sessions"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!("{character}: {} after {took:?}", error.code);
    error
}

/// PL-16, REL-1, AR-4: a grammar that never returns is stopped at the limit of a request.
#[test]
fn pl16_rel1_a_grammar_that_never_returns_is_stopped_at_its_limit() {
    let host = host(limits());
    let started = Instant::now();
    let error = stopped(&host, '\u{221E}');
    assert_eq!(error.code, "grammar.too-slow");
    assert_eq!(error.place, "plugin acme.data, language data");
    assert!(error.message.contains("1500 ms"), "{}", error.message);
    assert!(started.elapsed() >= limits().call, "not before its limit");
}

/// PL-16, REL-1: a grammar that takes memory without end is refused it at the limit of an instance and
/// stopped; the process does not take that memory.
#[test]
fn pl16_rel1_a_grammar_that_takes_memory_is_stopped_at_its_limit() {
    let limits = GrammarLimits {
        memory_bytes: 96 << 20,
        ..limits()
    };
    let host = host(limits);
    let before = resident_bytes();
    let error = stopped(&host, '\u{21D1}');
    assert_eq!(error.code, "grammar.too-big");
    assert!(error.message.contains("96 MiB"), "{}", error.message);
    let grown = resident_bytes().saturating_sub(before);
    assert!(grown < 160 << 20, "the process grew by {} MiB", grown >> 20);
}

/// PL-16, REL-1: a grammar that recurses without end is stopped at the end of its stack.
#[test]
fn pl16_rel1_a_grammar_that_recurses_without_end_is_stopped() {
    let host = host(limits());
    let error = stopped(&host, '\u{2193}');
    assert_eq!(error.code, "grammar.too-deep");
}

/// SEC-1: a grammar has no files: one that opens a file is stopped, and the error names what it called.
#[test]
fn sec1_a_grammar_that_opens_a_file_is_stopped() {
    let host = host(limits());
    let error = stopped(&host, '\u{2318}');
    assert_eq!(error.code, "grammar.failed");
    assert!(
        error
            .message
            .contains("of WASI, which a grammar is not given"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("`fd_prestat_get`") || error.message.contains("`path_open`"),
        "{}",
        error.message
    );
}

/// A module of these bytes in a folder of a plugin, and the error of its first document; no instance is made
/// for the next one.
fn refused(module: &[u8]) -> ApiError {
    let host = host(limits());
    let folder = tempfile::tempdir().expect("a folder");
    std::fs::create_dir_all(folder.path().join("grammar")).expect("a folder of the grammar");
    std::fs::write(folder.path().join("grammar/module.wasm"), module).expect("the module");
    std::fs::write(folder.path().join("grammar/highlights.scm"), JSON).expect("the query");
    let fixture = fixture_in(&host, folder, false);
    let session = fixture.grammar.open();
    let error = colour(&session, Vec::new(), "{}").expect_err("an error");
    assert!(
        matches!(
            fixture.grammar.state(),
            GrammarState::Failed { broken: true, .. }
        ),
        "{:?}",
        fixture.grammar.state()
    );
    let again = fixture.grammar.open();
    assert_eq!(colour(&again, Vec::new(), "{}").expect_err("again"), error);
    assert_eq!(host.made(), 0, "no instance of a module that is no grammar");
    assert_eq!(fixture.told.lock().unwrap().len(), 1, "told once");
    error
}

const MAGIC: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/// PL-16, REL-1: bytes that are no module are an error of the grammar.
#[test]
fn pl16_rel1_garbage_instead_of_a_module_is_an_error() {
    let garbage: Vec<u8> = (0..50_000u32)
        .map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let error = refused(&garbage);
    assert_eq!(error.code, "grammar.invalid-module");
    assert!(
        error.message.contains("grammar/module.wasm"),
        "{}",
        error.message
    );

    let mut cut = MAGIC.to_vec();
    cut.extend_from_slice(&[0x01, 0x04, 0x01, 0x60]);
    assert_eq!(refused(&cut).code, "grammar.invalid-module");
}

/// SEC-1: a module that imports anything but the functions of WASI is refused before an instance is made.
#[test]
fn sec1_a_module_that_imports_what_a_grammar_is_not_given_is_refused() {
    let mut module = MAGIC.to_vec();
    // A type `func () -> ()`, and an import `env::launch` of it.
    module.extend_from_slice(&[0x01, 0x04, 0x01, 0x60, 0x00, 0x00]);
    module.extend_from_slice(&[0x02, 0x0e, 0x01, 0x03, b'e', b'n', b'v', 0x06]);
    module.extend_from_slice(b"launch");
    module.extend_from_slice(&[0x00, 0x00]);
    let error = refused(&module);
    assert_eq!(error.code, "grammar.imports");
    assert!(error.message.contains("env::launch"), "{}", error.message);
}

/// PL-16: a module that is no WASI command is no grammar.
#[test]
fn pl16_a_module_without_a_start_is_no_grammar() {
    let mut module = MAGIC.to_vec();
    // A memory and its export.
    module.extend_from_slice(&[0x05, 0x03, 0x01, 0x00, 0x01]);
    module.extend_from_slice(&[0x07, 0x0a, 0x01, 0x06]);
    module.extend_from_slice(b"memory");
    module.extend_from_slice(&[0x02, 0x00]);
    let error = refused(&module);
    assert_eq!(error.code, "grammar.invalid-module");
    assert!(error.message.contains("`_start`"), "{}", error.message);
}

/// PL-16: a module that is not there, or a link out of the folder of the plugin, is an error.
#[test]
fn pl16_a_module_that_is_not_in_the_folder_is_an_error() {
    let host = host(limits());
    let fixture = fixture(&host, "none.wasm", JSON, None);
    let session = fixture.grammar.open();
    let error = colour(&session, Vec::new(), "{}").expect_err("an error");
    assert_eq!(error.code, "grammar.unreadable");
    assert!(
        error.message.contains("grammar/module.wasm"),
        "{}",
        error.message
    );
}
