//! PL-11 with a real server: a third-party plugin describes the JSON language server of VS Code
//! (`vscode-json-languageserver` 1.3.4, `node <server> --stdio`, the schema of its settings), the application makes
//! the client, and the server gives diagnostics and completion through the real services of the core —
//! processes, the project on the disk — with documents in memory (docs/decisions/0077).
//!
//! The server is not downloaded by the test, so `scripts/ci.sh` needs no network: the test runs where it is
//! downloaded already, else it says SKIPPED. The packages come straight from registry.npmjs.org, each checked
//! against its sha512 in the lock of the probe of step 1:
//!
//! `python3 -I prototype/stage4/languages/lsp-described/fetch-json-server.py target/tmp/json-server`
//!
//! `JSON_SERVER=<directory>` names another directory.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use webcyclone_app::language_servers;
use webcyclone_core::{
    LocalProject, Runtime, SystemProcesses, TrustLevel,
    api::{
        Handlers, Host, Plugin,
        diagnostics::Severity,
        language_servers::{LanguageServer, ProgramPlace, ServerCommand, ServerProgram},
        languages::Feature,
        manifest::{Manifest, Permissions, StringResource},
        text::Position,
    },
    testing::{MemoryDocuments, Pool, TestHost, eventually, wait},
};

const FILE: &str = "config.probe.json";
/// A property of the wrong type and a property without a colon.
const TEXT: &str = "{\n  \"name\": 1,\n  \"version\": \"1.0.0\",\n  \"broken\" 2\n}\n";
const CLIENT: &str = "lsp-4-acme-4-json-6-server";

/// The program of the server, if it is downloaded.
fn json_server() -> Option<PathBuf> {
    let directory = std::env::var_os("JSON_SERVER").map(PathBuf::from);
    let directory =
        directory.unwrap_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("json-server"));
    let server =
        directory.join("node_modules/vscode-json-languageserver/bin/vscode-json-languageserver");
    server.is_file().then_some(server)
}

fn node() -> Option<String> {
    let output = std::process::Command::new("sh")
        .args(["-c", "command -v node"])
        .output()
        .ok()?;
    let node = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!node.is_empty()).then_some(node)
}

/// What the plugin describes: the program, its arguments, the languages, the settings with a schema.
fn plugin(server: &str) -> Plugin {
    let settings = serde_json::json!({"json": {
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
    }});
    let server = LanguageServer {
        id: "acme.json.server".into(),
        title_key: "server".into(),
        languages: vec!["json".into(), "jsonc".into()],
        program: ServerProgram::Command(ServerCommand {
            program: "node".into(),
            place: ProgramPlace::System,
            arguments: vec![server.into(), "--stdio".into()],
        }),
        initialization: Some(r#"{"provideFormatter": true}"#.into()),
        settings: Some(settings.to_string()),
        features: vec![
            Feature::Completion,
            Feature::Hover,
            Feature::Formatting,
            Feature::DocumentSymbols,
        ],
        completion_triggers: vec!["\"".into(), ":".into()],
        signature_triggers: Vec::new(),
    };
    Plugin {
        manifest: Manifest {
            id: "acme.json".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![server.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"JSON\"\nserver = \"JSON\"\n".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: Some(Permissions {
                processes: vec!["node".into()],
                ..Permissions::default()
            }),
        },
        handlers: Handlers::default(),
    }
}

#[test]
fn pl11_the_real_json_server_described_by_a_plugin_gives_diagnostics_and_completion() {
    let (Some(server), Some(_)) = (json_server(), node()) else {
        eprintln!(
            "SKIPPED: the JSON language server is not downloaded or node is not in PATH \
             (python3 -I prototype/stage4/languages/lsp-described/fetch-json-server.py target/tmp/json-server)"
        );
        return;
    };
    let runtime: Arc<dyn Runtime> = Pool::new(4);
    let test = TestHost::new(runtime.clone());
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("проект");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let project = LocalProject::new(&root, runtime.clone())
        .unwrap()
        .with_trust(test.trust.clone());
    let paths = project.paths().clone();
    paths.find_real_root();
    let documents = MemoryDocuments::new(test.calls.clone(), paths.clone(), runtime.clone());
    let processes =
        SystemProcesses::new(test.registry.clone(), paths, test.trust.clone(), &*runtime);
    let host = Host {
        documents: Arc::new(documents.clone()),
        project: Arc::new(project),
        processes: Arc::new(processes.clone()),
        ..test.host()
    };
    let problems = Arc::new(Mutex::new(Vec::new()));
    let told = problems.clone();
    let report = Arc::new(move |error| told.lock().unwrap().push(error));
    let folders = language_servers::no_folders();
    language_servers::follow(
        &test.registry,
        &host,
        folders,
        report,
        Default::default(),
        &*runtime,
    );
    let plugin = plugin(server.to_str().unwrap());
    test.registry
        .register(plugin, TrustLevel::ThirdParty)
        .unwrap();
    eventually(|| test.registry.plugin(CLIENT).is_some());

    fs::write(root.join(FILE), TEXT).unwrap();
    documents.add_file(FILE, TEXT);
    let opened = Instant::now();
    let document = documents.open(FILE);
    assert_eq!(document.language, "json");

    // What the server says itself, with the version of the document; the schema comes with a second look.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let published = test.services.diagnostics.of(FILE);
        if published
            .iter()
            .any(|published| published.diagnostics.len() >= 2)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no diagnostics in 30 s: {published:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let diagnosed = opened.elapsed();
    let published = test.services.diagnostics.of(FILE);
    assert_eq!(published[0].provider, format!("{CLIENT}.server"));
    assert_eq!(published[0].version, Some(document.version));
    let diagnostics = &published[0].diagnostics;
    let on = |line: u32| {
        diagnostics
            .iter()
            .filter(move |d| d.range.start.line == line)
    };
    assert!(
        on(1).any(|d| d.message.contains("string")),
        "the schema: {diagnostics:?}"
    );
    assert!(
        on(3).any(|d| d.severity == Severity::Error),
        "the colon: {diagnostics:?}"
    );

    // Completion from the schema; the snippet of the server is inserted as its text.
    let document = documents.type_after(FILE, "\"1.0.0\",\n", "  \"\n");
    let caret = Position::new(3, 3);
    let mut times = Vec::new();
    let mut inserted = String::new();
    for _ in 0..5 {
        let asked = Instant::now();
        let answer = wait(test.calls.complete(&document, caret, None).unwrap()).unwrap();
        times.push(asked.elapsed());
        let list = answer.expect("a completion list").value;
        let license = list.items.iter().find(|item| item.label == "license");
        let license = license.unwrap_or_else(|| panic!("{:?}", list.items));
        inserted = license
            .edit
            .as_ref()
            .map(|edit| edit.new_text.clone())
            .unwrap_or_default();
    }
    assert_eq!(inserted, "\"license\": ,", "without its tab stop");
    times.sort();
    eprintln!(
        "PL-11: the diagnostics {diagnosed:?} after the document was opened (node and the server started); \
         completion median {:?}, worst {:?} of {}",
        times[times.len() / 2],
        times[times.len() - 1],
        times.len()
    );
    assert!(problems.lock().unwrap().is_empty());

    // The plugin goes: its client and its process go.
    test.registry.unregister("acme.json").unwrap();
    eventually(|| test.registry.plugin(CLIENT).is_none());
    wait(processes.quit());
}
