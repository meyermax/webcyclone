//! PL-11: the copy of the built-in client runs the JSON language server of VS Code (vscode-json-languageserver
//! 1.3.4, from registry.npmjs.org with the sums of `json-server.lock`, `fetch-json-server.py`) by a description:
//! the program and its arguments, the languages, the settings. The real services of the core: processes, the
//! project on the disk, documents in memory.
//!
//! `JSON_SERVER=<dir of fetch-json-server.py> cargo test --release -- --nocapture`

use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::json;
use webcyclone_core::{
    LocalProject, Runtime, SystemProcesses, TrustLevel,
    api::{
        Host,
        diagnostics::Severity,
        languages::Feature,
        text::Position,
    },
    testing::{MemoryDocuments, Pool, TestHost, eventually, wait},
};
use webcyclone_stage4_lsp_described::{Description, ServerProgram, described};

const FILE: &str = "config.probe.json";
/// A property of the wrong type and a property without a colon.
const TEXT: &str = "{\n  \"name\": 1,\n  \"version\": \"1.0.0\",\n  \"broken\" 2\n}\n";

fn node() -> String {
    let output = std::process::Command::new("sh").args(["-c", "command -v node"]).output().unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn description(server: &str) -> Description {
    Description {
        title: "JSON".into(),
        languages: vec!["json".into(), "jsonc".into()],
        program: ServerProgram::Command(node()),
        arguments: vec![server.into(), "--stdio".into()],
        initialization: json!({"provideFormatter": true}),
        settings: json!({"json": {
            "schemas": [{
                "fileMatch": ["*.probe.json"],
                "schema": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "The name of the package."},
                        "version": {"type": "string"},
                        "license": {"enum": ["MIT", "Apache-2.0"]}
                    }
                }
            }]
        }}),
        features: vec![Feature::Completion, Feature::Hover, Feature::Formatting, Feature::DocumentSymbols],
        completion_triggers: vec!["\"".into(), ":".into()],
        signature_triggers: Vec::new(),
    }
}

#[test]
fn pl11_a_described_server_gives_diagnostics_and_completions() {
    let Some(directory) = std::env::var_os("JSON_SERVER") else {
        eprintln!("SKIPPED: JSON_SERVER is not set (python3 -I fetch-json-server.py <dir>)");
        return;
    };
    let server = PathBuf::from(directory)
        .join("node_modules/vscode-json-languageserver/bin/vscode-json-languageserver");
    assert!(server.is_file(), "{server:?}");

    let runtime: Arc<dyn Runtime> = Pool::new(4);
    let test = TestHost::new(runtime.clone());
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("проект");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let project = LocalProject::new(&root, runtime.clone()).unwrap().with_trust(test.trust.clone());
    let paths = project.paths().clone();
    paths.find_real_root();
    let documents = MemoryDocuments::new(test.calls.clone(), paths.clone(), runtime.clone());
    let processes = SystemProcesses::new(test.registry.clone(), paths, test.trust.clone(), &*runtime);
    let host = Host {
        documents: Arc::new(documents.clone()),
        project: Arc::new(project),
        processes: Arc::new(processes.clone()),
        ..test.host()
    };
    let description = description(server.to_str().unwrap());
    test.registry.register(described(host, description), TrustLevel::BuiltIn).unwrap();

    fs::write(root.join(FILE), TEXT).unwrap();
    documents.add_file(FILE, TEXT);
    let opened = Instant::now();
    let document = documents.open(FILE);
    assert_eq!(document.language, "json");

    // Diagnostics: pushed by the server, published by the client with the version of the document.
    eventually(|| test.services.diagnostics.of(FILE).iter().any(|published| !published.diagnostics.is_empty()));
    let first_diagnostics = opened.elapsed();
    // The schema of the settings is applied by a second validation.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let published = test.services.diagnostics.of(FILE);
        if published.iter().any(|published| published.diagnostics.len() >= 2) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let both_diagnostics = opened.elapsed();
    let published = test.services.diagnostics.of(FILE);
    let diagnostics = &published[0].diagnostics;
    for diagnostic in diagnostics.iter() {
        println!(
            "diagnostic {}:{} {:?} {:?}: {}",
            diagnostic.range.start.line, diagnostic.range.start.character, diagnostic.severity, diagnostic.source, diagnostic.message
        );
    }
    assert_eq!(published[0].version, Some(document.version));
    assert!(diagnostics.iter().any(|d| d.range.start.line == 1 && d.message.contains("string")), "{diagnostics:?}");
    assert!(diagnostics.iter().any(|d| d.range.start.line == 3 && d.severity == Severity::Error), "{diagnostics:?}");

    // Completion: the properties of the schema of the settings.
    let document = documents.type_after(FILE, "\"1.0.0\",\n", "  \"\n");
    let caret = Position::new(3, 3);
    let mut times = Vec::new();
    let mut labels = Vec::new();
    let mut inserted = String::new();
    for _ in 0..5 {
        let asked = Instant::now();
        let answer = wait(test.calls.complete(&document, caret, None).unwrap()).unwrap();
        times.push(asked.elapsed());
        let list = answer.expect("a completion list");
        labels = list.value.items.iter().map(|item| item.label.clone()).collect::<Vec<_>>();
        let license = list.value.items.iter().find(|item| item.label == "license");
        inserted = license.and_then(|item| item.edit.as_ref()).map(|edit| edit.new_text.clone()).unwrap_or_default();
    }
    // The snippet `"license": $1,` of the server is inserted without its tab stop.
    assert_eq!(inserted, "\"license\": ,");
    println!("completion at {caret:?}: {labels:?}");
    assert!(labels.iter().any(|label| label == "license"), "{labels:?}");
    times.sort();
    println!(
        "PL-11: first diagnostics {first_diagnostics:?} after the document was opened (start of node and the \
         server included); completion median {:?}, worst {:?} ({} runs)",
        times[times.len() / 2],
        times[times.len() - 1],
        times.len()
    );

    // The project is not trusted: the absolute program still runs (it is not of the project); the core refuses
    // programs inside an untrusted project itself (`processes.untrusted`).
    assert!(!test.trust.is_trusted());
    println!("PL-11: the diagnostics of the schema {both_diagnostics:?} after the document was opened");
    wait(processes.quit());
}
