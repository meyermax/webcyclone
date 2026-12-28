//! The numbers of the grammars of plugins in the host for the report of step 9 of stage 4 (docs/decisions/0080):
//! run with `cargo run --release -p webcyclone-plugin-host --example grammar_measures -- <scratch directory>`.
//!
//! The module of the grammar of JSON of the tests (`tests/grammars/json.wasm`) on a text of 10 000 lines: the first
//! compilation without and with the cache of wasmtime, a new instance with its query, the colours of the whole
//! text, a character typed in the middle (the edit and the whole text into the instance, the parse with the
//! tree before, the colours of what changed), the memory of the process for an instance, a grammar that never
//! returns stopped at its limit.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use webcyclone_core::api::languages;
use webcyclone_plugin_host::grammar::{
    Colours, GrammarEdit, GrammarHost, GrammarLimits, GrammarSession, GrammarSettings, GrammarSpec,
};

const QUERY: &str = "(string) @string\n(escape_sequence) @string.escape\n(number) @number\n\
    (pair key: (string) @property)\n[(true) (false)] @boolean\n(null) @constant.builtin\n\
    [\",\" \":\" \"{\" \"}\" \"[\" \"]\"] @punctuation\n";

fn main() {
    let scratch = PathBuf::from(std::env::args().nth(1).expect("a scratch directory"));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(scratch.join("plugin/grammar")).expect("the folder");
    let modules = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/grammars");
    for module in ["json", "hostile"] {
        std::fs::copy(
            modules.join(format!("{module}.wasm")),
            scratch.join(format!("plugin/grammar/{module}.wasm")),
        )
        .expect("the module");
    }
    std::fs::write(scratch.join("plugin/grammar/highlights.scm"), QUERY).expect("the query");
    let text = big_json(10_000);
    println!(
        "text: {} lines, {} KiB",
        text.lines().count(),
        text.len() / 1024
    );

    // The first use: no cache, then from the cache of the disk.
    for (name, cache) in [
        ("without the cache", None),
        ("cache, compiling", Some(scratch.join("cache"))),
        ("from the cache", Some(scratch.join("cache"))),
    ] {
        let host = host(cache);
        let grammar = grammar(&host, &scratch, "json");
        let started = Instant::now();
        let session = grammar.open();
        colour(&session, Vec::new(), "{}").expect("colours");
        println!(
            "first document {name}: {:.1?} (compiling, instance, query, a tiny text)",
            started.elapsed()
        );
    }

    let host = host(Some(scratch.join("cache")));
    let grammar = grammar(&host, &scratch, "json");
    let warm = grammar.open();
    colour(&warm, Vec::new(), "{}").expect("colours");
    let mut instances = Vec::new();
    for _ in 0..11 {
        let started = Instant::now();
        let session = grammar.open();
        colour(&session, Vec::new(), "{}").expect("colours");
        instances.push(started.elapsed());
    }
    report(
        "a new instance with its query, the module compiled",
        &instances,
    );

    let mut whole = Vec::new();
    let mut runs = 0;
    for _ in 0..11 {
        let session = grammar.open();
        colour(&session, Vec::new(), "{}").expect("colours");
        let started = Instant::now();
        let colours = colour(&session, Vec::new(), &text).expect("colours");
        whole.push(started.elapsed());
        runs = colours.runs.len();
    }
    report(
        &format!("the colours of the whole text, {runs} runs"),
        &whole,
    );

    // The text of the measures in the window: JSON Lines of 10 000 lines.
    let lines = json_lines(10_000);
    let mut whole_lines = Vec::new();
    for _ in 0..5 {
        let session = grammar.open();
        colour(&session, Vec::new(), "{}").expect("colours");
        let started = Instant::now();
        let colours = colour(&session, Vec::new(), &lines).expect("colours");
        whole_lines.push(started.elapsed());
        runs = colours.runs.len();
    }
    report(
        &format!(
            "the colours of JSON Lines of 10 000 lines, {} KiB, {runs} runs",
            lines.len() / 1024
        ),
        &whole_lines,
    );

    let before = resident_bytes();
    let mut sessions = Vec::new();
    for _ in 0..10 {
        let session = grammar.open();
        colour(&session, Vec::new(), &text).expect("colours");
        sessions.push(session);
    }
    let grown = resident_bytes().saturating_sub(before);
    println!(
        "memory of the process for one instance with the text coloured: {:.1} MiB",
        grown as f64 / 10. / 1048576.
    );
    drop(sessions);

    let session = grammar.open();
    colour(&session, Vec::new(), &text).expect("colours");
    let mut current = text.clone();
    let middle = current.len() / 2;
    let at = middle + current[middle..].find("value").expect("a word");
    let mut typed = Vec::new();
    for run in 0..101 {
        let edit = insertion(&current, at, "x");
        current.insert(at, 'x');
        let started = Instant::now();
        let colours = colour(&session, vec![edit], &current).expect("colours");
        typed.push(started.elapsed());
        assert!(!colours.regions.is_empty(), "run {run}");
    }
    report(
        "a character typed in the middle: edit, text, parse, colours of what changed",
        &typed,
    );

    let session = grammar.open();
    colour(&session, Vec::new(), &lines).expect("colours");
    let mut current = lines.clone();
    let middle = current.len() / 2;
    let at = middle + current[middle..].find("item").expect("a word");
    let mut typed = Vec::new();
    for run in 0..101 {
        let edit = insertion(&current, at, "x");
        current.insert(at, 'x');
        let started = Instant::now();
        let colours = colour(&session, vec![edit], &current).expect("colours");
        typed.push(started.elapsed());
        assert!(!colours.regions.is_empty(), "run {run}");
    }
    report("JSON Lines: a character typed in the middle", &typed);

    let hostile = grammar_with(&host, &scratch, "hostile");
    let session = hostile.open();
    colour(&session, Vec::new(), "{}").expect("colours");
    let started = Instant::now();
    let error = colour(&session, Vec::new(), "[\"\u{221E}\"]").expect_err("stopped");
    println!(
        "a grammar that never returns: {} after {:.1?} (limit {:?})",
        error.code,
        started.elapsed(),
        host.limits().call
    );
}

fn host(cache: Option<PathBuf>) -> GrammarHost {
    GrammarHost::new(GrammarSettings {
        cache,
        limits: GrammarLimits {
            call: Duration::from_millis(500),
            ..GrammarLimits::default()
        },
    })
}

fn grammar(
    host: &GrammarHost,
    scratch: &Path,
    module: &str,
) -> webcyclone_plugin_host::grammar::Grammar {
    grammar_with(host, scratch, module)
}

fn grammar_with(
    host: &GrammarHost,
    scratch: &Path,
    module: &str,
) -> webcyclone_plugin_host::grammar::Grammar {
    host.grammar(
        GrammarSpec {
            plugin: "acme.data".to_owned(),
            language: "data".to_owned(),
            folder: scratch.join("plugin"),
            files: languages::Grammar {
                module: format!("grammar/{module}.wasm"),
                highlights: "grammar/highlights.scm".to_owned(),
                folds: None,
                structure: None,
                injections: None,
            },
        },
        Arc::new(|error| eprintln!("told: {} {}", error.code, error.message)),
    )
}

fn colour(
    session: &GrammarSession,
    edits: Vec<GrammarEdit>,
    text: &str,
) -> Result<Colours, webcyclone_core::api::errors::ApiError> {
    futures_lite::future::block_on(session.colour(edits, text.to_owned()).recv())
        .expect("an answer")
}

fn insertion(text: &str, at: usize, inserted: &str) -> GrammarEdit {
    let row = text[..at].matches('\n').count();
    let column = at - text[..at].rfind('\n').map_or(0, |line| line + 1);
    GrammarEdit {
        start_byte: at,
        old_end_byte: at,
        new_end_byte: at + inserted.len(),
        start: (row, column),
        old_end: (row, column),
        new_end: (row, column + inserted.len()),
    }
}

fn big_json(lines: usize) -> String {
    let mut text = String::from("{\n");
    for n in 0..lines {
        text.push_str(&format!("  \"key{n}\": [{n}, true, \"value {n} \\u00e9\", null, -{n}.5e3, {{\"inner\": false}}],\n"));
    }
    text.push_str("  \"end\": 0\n}\n");
    text
}

fn json_lines(count: usize) -> String {
    let mut text = String::new();
    for n in 0..count {
        text.push_str(&format!(
            "{{\"id\": {n}, \"name\": \"item {n} \\u00e9\", \"tags\": [\"a\", \"b\"], \"price\": -{n}.5e2, \"ok\": true, \"none\": null}}\n"
        ));
    }
    text
}

fn resident_bytes() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let kib: u64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("KiB");
    kib * 1024
}

fn report(what: &str, times: &[Duration]) {
    let mut sorted = times.to_vec();
    sorted.sort();
    let median = sorted[sorted.len() / 2];
    let worst = sorted[sorted.len() - 1];
    println!(
        "{what}: median {median:.2?}, worst {worst:.2?} of {}",
        sorted.len()
    );
}
