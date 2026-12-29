//! The language servers that third-party plugins describe (PL-11, SEC-2, SEC-3, REL-1, AR-1, AR-4,
//! docs/decisions/0077), against a server that the test plays: the application makes a client of the plugin
//! `lsp` for every contribution `language-server` (`webcyclone_app::language_servers`), the client starts the
//! program of the description at the first document of its languages, talks to it with the settings of the
//! description, shows what it says, starts it again after a failure until it fails too often, does not run a
//! program of a project that is not trusted, and goes with the plugin.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};
use webcyclone_app::language_servers::{self, FolderOf};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Registry, SettingsFiles, SettingsStore, TrustLevel,
    api::{
        Handlers, Plugin,
        documents::{Document, Documents as _},
        downloads::DownloadContent,
        errors::ApiError,
        language_servers::{
            LanguageServer, ProgramPlace, ServerCommand, ServerDownload, ServerProgram,
        },
        languages::{Feature, Language},
        manifest::{Manifest, Permissions, StringResource},
        status_bar::StatusLevel,
        text::{Position, Range},
    },
    testing::{ManualRuntime, MemoryProcess, TestHost},
};

use super::support::{Server, describe, pending, uri};

const CARGO: &str = "Cargo.toml";
const CARGO_TEXT: &str = "[package]\nname = \"a\"\n";
/// The client of the server of TOML: `lsp-` and the id of the contribution.
const TAPLO: &str = "lsp-4-acme-4-toml-5-taplo";

/// The project, the services of the core for the tests, and the clients of the servers of the plugins.
struct Plugged {
    host: TestHost,
    problems: Arc<Mutex<Vec<ApiError>>>,
}

impl Plugged {
    fn new(runtime: &Arc<ManualRuntime>) -> Self {
        // No plugin has a folder.
        Self::with_folders(Arc::new(|_| None), runtime)
    }

    fn with_folders(folders: FolderOf, runtime: &Arc<ManualRuntime>) -> Self {
        let runtime = runtime.clone();
        let host = TestHost::new(runtime.clone());
        // A third-party plugin runs no program in a project that is not trusted, its server neither
        // (docs/decisions/0084): the tests that are not about the trust have a trusted project.
        host.trust.set(true);
        host.documents.add_file(CARGO, CARGO_TEXT);
        host.documents.add_file("a.ts", "let a;\n");
        let problems = Arc::new(Mutex::new(Vec::new()));
        let told = problems.clone();
        let report = Arc::new(move |error| told.lock().unwrap().push(error));
        let files = SettingsFiles::default();
        let settings = SettingsStore::new(host.calls.clone(), runtime.clone(), files);
        let of = language_servers::Of {
            registry: &host.registry,
            host: &host.host(),
            trust: &host.trust,
            settings: &settings,
            runtime: &*runtime,
        };
        language_servers::follow(&of, folders, report, Default::default());
        Self { host, problems }
    }

    /// Registers the plugin as the host of plugins does: third-party, with what its manifest asks for allowed, as a
    /// person allows it, before its server is asked for (docs/decisions/0078).
    fn register(&self, plugin: Plugin, runtime: &Arc<ManualRuntime>) {
        let id = plugin.manifest.id.clone();
        let asked = plugin.manifest.permissions.clone().unwrap_or_default();
        self.host
            .registry
            .register(plugin, TrustLevel::ThirdParty)
            .unwrap();
        assert!(self.host.registry.set_granted(&id, asked));
        runtime.run();
    }

    /// Registers the plugin as the host of plugins does before a person answers: allowed nothing.
    fn register_asking(&self, plugin: Plugin, runtime: &Arc<ManualRuntime>) {
        self.host
            .registry
            .register(plugin, TrustLevel::ThirdParty)
            .unwrap();
        runtime.run();
    }

    fn processes(&self) -> Vec<MemoryProcess> {
        self.host.processes.started()
    }

    /// The last process, the client said `initialize`; it answers with what it can.
    fn hello(&self, capabilities: Value, runtime: &Arc<ManualRuntime>) -> (Server, Value) {
        runtime.run();
        let process = self.processes().into_iter().last().expect("a process");
        let server = Server::new(process);
        let initialize = server.take_request("initialize");
        server.answer(
            &initialize["id"],
            json!({
                "capabilities": capabilities,
                "serverInfo": {"name": "taplo", "version": "0.10.0"},
            }),
        );
        runtime.run();
        (server, initialize)
    }

    fn document(&self, path: &str) -> Document {
        let open = self.host.documents.open_documents().into_iter();
        let mut found = open.filter(|document| document.path == path);
        found.next().expect("the document is open")
    }

    /// The item of a client in the status bar.
    fn status(&self, plugin: &str) -> Option<(String, StatusLevel)> {
        let items = self.host.services.status_items.items("en").into_iter();
        let mut items = items.filter(|item| item.id == format!("{plugin}.status"));
        items.next().map(|item| (item.text, item.level))
    }

    fn notifications(&self) -> Vec<(String, String)> {
        let shown = self.host.services.notifications.shown("en").into_iter();
        shown.map(|shown| (shown.id, shown.text)).collect()
    }

    /// What a call made of it, which must have ended.
    fn result<T: Send + 'static>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
        runtime: &Arc<ManualRuntime>,
    ) -> T {
        pending(future, runtime).take(runtime)
    }

    fn run(&self, command: &str, runtime: &Arc<ManualRuntime>) -> Result<(), ApiError> {
        let call = self.host.calls.run_command(command, Vec::new()).unwrap();
        self.result(call, runtime)
    }

    fn clients(&self) -> Vec<String> {
        let plugins = self.host.registry.plugins().into_iter();
        let clients = plugins.filter(|plugin| plugin.id.as_str().starts_with("lsp-"));
        clients
            .map(|plugin| plugin.id.as_str().to_owned())
            .collect()
    }
}

fn taplo(program: ServerProgram) -> LanguageServer {
    LanguageServer {
        id: "acme.toml.taplo".into(),
        title_key: "server".into(),
        languages: vec!["toml".into()],
        program,
        initialization: Some(r#"{"configurationSection": "evenBetterToml"}"#.into()),
        settings: Some(r#"{"evenBetterToml": {"formatter": {"alignEntries": true}}}"#.into()),
        features: vec![
            Feature::Completion,
            Feature::Hover,
            Feature::Formatting,
            Feature::DocumentSymbols,
        ],
        completion_triggers: vec![".".into()],
        signature_triggers: Vec::new(),
    }
}

fn command(program: &str, place: ProgramPlace) -> ServerProgram {
    ServerProgram::Command(ServerCommand {
        program: program.into(),
        place,
        arguments: vec!["lsp".into(), "stdio".into()],
    })
}

/// What the plugin of a server asks for: its program, or the runner and the host of its download (PL-14).
fn asked_for(server: &LanguageServer) -> Permissions {
    match &server.program {
        ServerProgram::Command(command) => Permissions {
            processes: vec![command.program.clone()],
            ..Permissions::default()
        },
        ServerProgram::Download(download) => Permissions {
            processes: vec![
                download
                    .runner
                    .clone()
                    .unwrap_or_else(|| download.file.clone()),
            ],
            network: webcyclone_core::host_of(&download.url)
                .into_iter()
                .collect(),
            ..Permissions::default()
        },
    }
}

/// A third-party plugin without code: a language and its server, the server named `Taplo`.
fn plugin(id: &str, language: Language, server: LanguageServer) -> Plugin {
    let asked = asked_for(&server);
    Plugin {
        manifest: Manifest {
            id: id.into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![language.into(), server.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"TOML\"\nserver = \"Taplo\"\nlanguage = \"TOML\"\n".into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: Some(asked),
        },
        handlers: Handlers::default(),
    }
}

fn toml() -> Language {
    Language {
        name_key: "language".into(),
        file_names: vec!["Cargo.lock".into()],
        ..webcyclone_core::testing::language("toml")
    }
}

fn toml_plugin(program: ServerProgram) -> Plugin {
    plugin("acme.toml", toml(), taplo(program))
}

/// A server of the project that `PATH` finds, started.
fn started(runtime: &Arc<ManualRuntime>) -> (Plugged, Server) {
    let plugged = Plugged::new(runtime);
    plugged.host.processes.add_program("taplo");
    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    plugged.host.documents.open(CARGO);
    let capabilities = json!({
        "textDocumentSync": {"openClose": true, "change": 2},
        "completionProvider": {"triggerCharacters": ["."], "resolveProvider": false},
        "documentFormattingProvider": true,
    });
    let (server, _) = plugged.hello(capabilities, runtime);
    (plugged, server)
}

fn publish(server: &Server, version: Option<u32>, message: &str) {
    let mut params = json!({
        "uri": uri(CARGO),
        "diagnostics": [{
            "range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 4}},
            "severity": 1,
            "message": message,
            "source": "taplo",
        }],
    });
    if let Some(version) = version {
        params["version"] = json!(version);
    }
    server.notify("textDocument/publishDiagnostics", params);
}

/// PL-11: the server of a language of a plugin starts when the first document of the language opens, not when
/// the plugin is registered; it gets the program and the arguments, `initializationOptions` and the settings of
/// the description, the document in its language; its own diagnostics are shown with the version they name, and
/// it is not asked for them; `workspace/configuration` answers from the settings; the status bar names it.
#[test]
fn pl11_a_server_of_a_plugin_starts_with_its_first_document_and_says_its_diagnostics() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.processes.add_program("taplo");
    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    assert_eq!(plugged.clients(), [TAPLO]);
    plugged.host.documents.open("a.ts");
    runtime.run();
    assert!(plugged.processes().is_empty(), "no document of TOML yet");
    assert_eq!(plugged.status(TAPLO), None);

    plugged.host.documents.open(CARGO);
    runtime.run();
    let [process] = &plugged.processes()[..] else {
        panic!("one process");
    };
    assert_eq!(process.command.program, "taplo");
    assert_eq!(process.command.arguments, ["lsp", "stdio"]);
    // PL-12, PL-14: a process of a third-party plugin, with a clean environment.
    let removed = process.command.environment.iter();
    let removed: Vec<&str> = removed
        .filter(|variable| variable.value.is_none())
        .map(|variable| variable.name.as_str())
        .collect();
    let of_the_application = std::env::vars().map(|(name, _)| name);
    let mut of_the_application =
        of_the_application.filter(|name| !webcyclone_core::KEPT_VARIABLES.contains(&name.as_str()));
    let some = of_the_application
        .next()
        .expect("the tests run with variables of their own");
    assert!(
        removed.contains(&some.as_str()),
        "{some} is removed: {removed:?}"
    );
    assert!(!removed.contains(&"PATH"), "PATH stays");
    assert_eq!(
        plugged.status(TAPLO),
        Some(("Taplo: starting".into(), StatusLevel::Busy))
    );
    let capabilities = json!({"textDocumentSync": {"openClose": true, "change": 2}});
    let (server, initialize) = plugged.hello(capabilities, runtime);
    let params = &initialize["params"];
    assert_eq!(
        params["initializationOptions"],
        json!({"configurationSection": "evenBetterToml"})
    );
    let completion = &params["capabilities"]["textDocument"]["completion"];
    assert_eq!(completion["completionItem"]["snippetSupport"], json!(true));
    let heard = server.heard();
    assert_eq!(
        heard.iter().map(describe).collect::<Vec<_>>(),
        [
            "initialized",
            "workspace/didChangeConfiguration",
            "textDocument/didOpen"
        ]
    );
    let settings = json!({"evenBetterToml": {"formatter": {"alignEntries": true}}});
    assert_eq!(heard[1]["params"]["settings"], settings);
    let opened = &heard[2]["params"]["textDocument"];
    assert_eq!(opened["languageId"], "toml");
    assert_eq!(opened["uri"], uri(CARGO));
    assert_eq!(opened["text"], CARGO_TEXT);
    assert_eq!(
        plugged.status(TAPLO),
        Some(("Taplo 0.10.0".into(), StatusLevel::Normal))
    );

    // It says what is wrong when it wants; with a version, or for the one it has.
    let version = plugged.document(CARGO).version;
    publish(&server, Some(version), "Expected `=`");
    runtime.run();
    let published = plugged.host.services.diagnostics.of(CARGO);
    let [published] = &published[..] else {
        panic!("{published:?}");
    };
    assert_eq!(published.provider, format!("{TAPLO}.server"));
    assert_eq!(published.version, Some(version));
    assert_eq!(published.diagnostics[0].message, "Expected `=`");
    assert_eq!(
        published.diagnostics[0].range,
        Range::new(Position::new(1, 0), Position::new(1, 4))
    );
    let document = plugged.host.documents.type_after(CARGO, "name", "s");
    runtime.run();
    publish(&server, None, "Unknown key");
    runtime.run();
    let published = plugged.host.services.diagnostics.of(CARGO);
    assert_eq!(
        published[0].version,
        Some(document.version),
        "the version it has"
    );
    runtime.advance(Duration::from_secs(2));
    runtime.run();
    let asked = server.methods();
    assert!(
        !asked.contains(&"textDocument/diagnostic".to_owned()),
        "it does not say it can be asked: {asked:?}"
    );

    // The settings by section; what it does not have is null.
    server.ask(
        "c1",
        "workspace/configuration",
        json!({"items": [
            {"section": "evenBetterToml"},
            {"section": "evenBetterToml.formatter"},
            {"section": "http"},
        ]}),
    );
    runtime.run();
    let answer = server
        .heard()
        .into_iter()
        .find(|message| message["id"] == "c1");
    let answer = answer.expect("an answer");
    assert_eq!(
        answer["result"],
        json!([settings["evenBetterToml"], {"alignEntries": true}, null])
    );
    assert!(plugged.problems.lock().unwrap().is_empty());
}

/// PL-11: a server that asks for its diagnostics (`diagnosticProvider`) is asked for them, as TypeScript is.
#[test]
fn pl11_a_server_that_can_be_asked_for_diagnostics_is_asked() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.processes.add_program("taplo");
    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    plugged.host.documents.open(CARGO);
    let capabilities = json!({
        "textDocumentSync": 1,
        "diagnosticProvider": {"interFileDependencies": false, "workspaceDiagnostics": false},
    });
    let (server, _) = plugged.hello(capabilities, runtime);
    server.heard();
    runtime.advance(Duration::from_secs(1));
    runtime.run();
    let asked = server.take_request("textDocument/diagnostic");
    assert_eq!(asked["params"]["textDocument"]["uri"], uri(CARGO));
    server.answer(
        &asked["id"],
        json!({"kind": "full", "items": [{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
            "message": "pulled",
        }]}),
    );
    runtime.run();
    let published = plugged.host.services.diagnostics.of(CARGO);
    assert_eq!(published[0].diagnostics[0].message, "pulled");
}

/// PL-11: completion of a server of a plugin: a snippet is inserted as its text (tab stops are backlog); what
/// the server does not say it can do is not asked (hover); formatting is the one of the server.
#[test]
fn pl11_completion_with_snippets_as_text_and_only_what_the_server_can() {
    let runtime = &ManualRuntime::new();
    let (plugged, server) = started(runtime);
    server.heard();
    let documents = &plugged.host.documents;
    let document = documents.type_after(CARGO, "name = \"a\"\n", "ver");
    let caret = documents.after(CARGO, "ver");
    let request = plugged.host.calls.complete(&document, caret, None).unwrap();
    runtime.run();
    let asked = server.take_request("textDocument/completion");
    assert_eq!(
        asked["params"]["position"],
        json!({"line": 2, "character": 3})
    );
    server.answer(
        &asked["id"],
        json!({"isIncomplete": false, "items": [{
            "label": "version",
            "kind": 10,
            "insertTextFormat": 2,
            "textEdit": {
                "newText": "version = \"${1:0.1.0}\"$0",
                "range": {"start": {"line": 2, "character": 0}, "end": {"line": 2, "character": 3}},
            },
        }]}),
    );
    let answer = plugged.result(request, runtime).unwrap().unwrap();
    assert_eq!(answer.provider, format!("{TAPLO}.server"));
    let edit = answer.value.items[0].edit.clone().unwrap();
    assert_eq!(
        edit.new_text, "version = \"0.1.0\"",
        "the text of the snippet"
    );

    let hover = plugged.host.calls.hover(&document, caret).unwrap();
    assert_eq!(plugged.result(hover, runtime).unwrap(), None);
    let asked = server.methods();
    assert!(
        !asked.contains(&"textDocument/hover".to_owned()),
        "it did not say it can: {asked:?}"
    );

    let format = plugged.host.calls.format(&document, None).unwrap();
    runtime.run();
    let asked = server.take_request("textDocument/formatting");
    assert_eq!(asked["params"]["options"]["tabSize"], 4);
    server.answer(
        &asked["id"],
        json!([{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
            "newText": "# formatted\n",
        }]),
    );
    let formatted = plugged.result(format, runtime).unwrap();
    let formatted = formatted.expect("the server formats");
    assert_eq!(formatted.value[0].new_text, "# formatted\n");
}

/// REL-1, AR-4: a server of a plugin that fails is started again after a growing pause until it fails too
/// often, then stays stopped, named in the status bar and a notification, until the user starts it; typing
/// goes on meanwhile. A program that is not there is not tried again by itself.
#[test]
fn rel1_a_server_of_a_plugin_that_fails_is_started_again_until_it_fails_too_often() {
    let runtime = &ManualRuntime::new();
    let (plugged, server) = started(runtime);
    server.process.exit(Some(3));
    runtime.run();
    assert_eq!(
        plugged.status(TAPLO),
        Some(("Taplo: restarting".into(), StatusLevel::Warning))
    );
    for (failure, pause) in [500, 1_000, 2_000, 4_000, 8_000].into_iter().enumerate() {
        assert_eq!(plugged.processes().len(), failure + 1);
        runtime.advance(Duration::from_millis(pause));
        runtime.run();
        assert_eq!(plugged.processes().len(), failure + 2);
        let (server, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
        server.process.exit(Some(3));
        runtime.run();
    }
    runtime.advance(Duration::from_secs(60));
    runtime.run();
    assert_eq!(plugged.processes().len(), 6, "stopped for good");
    assert_eq!(
        plugged.status(TAPLO),
        Some(("Taplo: stopped".into(), StatusLevel::Error))
    );
    let notifications = plugged.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.crashed"));
    assert!(
        notifications[0]
            .1
            .contains("The language server Taplo stopped 6 times")
    );

    // Typing goes on without it.
    plugged.host.documents.type_after(CARGO, "[package]", "\n");
    runtime.run();

    plugged.run(&format!("{TAPLO}.restart"), runtime).unwrap();
    runtime.run();
    assert_eq!(plugged.processes().len(), 7, "the user starts it");
    let (server, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
    assert_eq!(
        server.methods(),
        [
            "initialized",
            "workspace/didChangeConfiguration",
            "textDocument/didOpen"
        ]
    );
    assert_eq!(plugged.notifications(), Vec::<(String, String)>::new());

    // A program that is not there does not come by itself.
    let other = Plugged::new(runtime);
    other.register(
        toml_plugin(command("taplo-missing", ProgramPlace::System)),
        runtime,
    );
    other.host.documents.open(CARGO);
    runtime.run();
    runtime.advance(Duration::from_secs(60));
    runtime.run();
    assert_eq!(
        other.status(TAPLO),
        Some(("Taplo: no language server".into(), StatusLevel::Warning))
    );
    let notifications = other.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.cannot-start"));
    assert!(
        notifications[0]
            .1
            .starts_with("The language server Taplo cannot be started: "),
        "{notifications:?}"
    );
}

/// AR-4: a server of a plugin that does not answer holds nothing: the events of the documents end at once, a
/// question waits for the answer on its own and is given up by the core, and the status bar says that the server
/// does not respond.
#[test]
fn ar4_a_server_of_a_plugin_that_does_not_answer_holds_no_typing() {
    let runtime = &ManualRuntime::new();
    let (plugged, server) = started(runtime);
    server.heard();
    let documents = &plugged.host.documents;
    let document = documents.type_after(CARGO, "[package]", "\n");
    let caret = documents.after(CARGO, "[package]\n");
    let request = plugged.host.calls.complete(&document, caret, None).unwrap();
    runtime.run();
    server.take_request("textDocument/completion");
    for _ in 0..20 {
        documents.type_after(CARGO, "[package]\n", "x");
    }
    runtime.run();
    let stats = plugged.host.registry.stats(TAPLO).unwrap();
    assert_eq!(stats.errors, 0, "{:?}", stats.last_error);
    let last = plugged.document(CARGO).version;
    let heard = server.heard().into_iter();
    let mut changes = heard.filter(|message| message["method"] == "textDocument/didChange");
    let told = changes
        .next_back()
        .expect("the changes went on to the server");
    assert_eq!(
        told["params"]["textDocument"]["version"],
        json!(last),
        "every key went on to the server at once, whatever it does"
    );
    runtime.advance(Duration::from_secs(4));
    runtime.run();
    assert_eq!(
        plugged.status(TAPLO),
        Some(("Taplo: not responding".into(), StatusLevel::Warning))
    );
    runtime.advance(Duration::from_secs(2));
    let answer = plugged.result(request, runtime);
    assert_eq!(
        answer.unwrap_err().code,
        "call.timeout",
        "the core gave it up"
    );
}

/// SEC-2: a server whose program is in the project does not start while the project is not trusted: the user is
/// told why; it starts when the project is trusted.
#[test]
fn sec2_a_server_of_the_project_starts_only_in_a_trusted_project() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.trust.set(false);
    let program = "tools/taplo";
    plugged.host.documents.add_file(program, "");
    plugged.host.processes.add_program(program);
    plugged.register(
        toml_plugin(command(program, ProgramPlace::Project)),
        runtime,
    );
    plugged.host.documents.open(CARGO);
    runtime.run();
    assert!(
        plugged.processes().is_empty(),
        "not in a project that is not trusted"
    );
    assert_eq!(
        plugged.status(TAPLO),
        Some(("Taplo: no language server".into(), StatusLevel::Warning))
    );
    let notifications = plugged.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.untrusted"));

    plugged.host.trust.set(true);
    runtime.run();
    let [process] = &plugged.processes()[..] else {
        panic!("it starts in a trusted project");
    };
    assert_eq!(process.command.program, program);
    let (_, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
    assert_eq!(plugged.notifications(), Vec::<(String, String)>::new());
}

/// PL-11: two plugins, two languages, two servers in one project: each gets the documents of its language only,
/// and has its own item in the status bar, its own diagnostics and its own commands.
#[test]
fn pl11_two_servers_of_two_languages_in_one_project() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.processes.add_program("taplo");
    plugged.host.processes.add_program("yaml-server");
    plugged.host.documents.add_file("a.yaml", "a: 1\n");
    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    let yaml = LanguageServer {
        id: "acme.yaml.server".into(),
        languages: vec!["yaml".into()],
        initialization: None,
        settings: None,
        ..taplo(command("yaml-server", ProgramPlace::System))
    };
    let language = Language {
        name_key: "language".into(),
        ..webcyclone_core::testing::language("yaml")
    };
    plugged.register(plugin("acme.yaml", language, yaml), runtime);
    assert_eq!(plugged.clients(), [TAPLO, "lsp-4-acme-4-yaml-6-server"]);

    plugged.host.documents.open("a.yaml");
    let (yaml, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
    assert_eq!(plugged.processes().len(), 1, "only the server of YAML");
    plugged.host.documents.open(CARGO);
    let (toml, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
    assert_eq!(plugged.processes().len(), 2);
    let opened = |server: &Server| {
        let heard = server.heard().into_iter();
        let opened = heard.filter(|message| message["method"] == "textDocument/didOpen");
        let opened = opened.map(|message| message["params"]["textDocument"]["languageId"].clone());
        opened.collect::<Vec<_>>()
    };
    assert_eq!(opened(&yaml), [json!("yaml")]);
    assert_eq!(opened(&toml), [json!("toml")]);
    let processes = plugged.processes();
    assert_eq!(processes[0].command.program, "yaml-server");
    assert!(plugged.status("lsp-4-acme-4-yaml-6-server").is_some());
    assert!(plugged.status(TAPLO).is_some());
    let commands = plugged
        .host
        .registry
        .all::<webcyclone_core::api::commands::Command>();
    let restarts: Vec<String> = commands
        .iter()
        .filter(|command| command.value.id.ends_with(".restart"))
        .map(|command| {
            plugged
                .host
                .registry
                .text(command.plugin.as_str(), &command.value.title_key, "en")
        })
        .collect();
    assert!(
        restarts.contains(&"Restart Language Server: Taplo".to_owned()),
        "{restarts:?}"
    );
}

/// PL-11, REL-1: when the plugin goes, its server ends and its client goes with its item in the status bar and
/// its diagnostics; when it comes back, the server starts again for the document that is open.
#[test]
fn pl11_the_server_goes_with_its_plugin() {
    let runtime = &ManualRuntime::new();
    let (plugged, server) = started(runtime);
    publish(&server, None, "Expected `=`");
    runtime.run();
    assert_eq!(plugged.host.services.diagnostics.of(CARGO).len(), 1);
    plugged.host.registry.unregister("acme.toml").unwrap();
    runtime.run();
    assert_eq!(plugged.clients(), Vec::<String>::new());
    runtime.advance(Duration::from_millis(100));
    runtime.run();
    assert!(
        server.process.has_exited(),
        "the server ends with its contribution"
    );
    assert_eq!(plugged.status(TAPLO), None);
    assert!(plugged.host.services.diagnostics.of(CARGO).is_empty());

    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    assert_eq!(
        plugged.processes().len(),
        2,
        "the open document starts it again"
    );
}

/// SEC-3, PL-11: a server from a pinned download is not fetched without the user: the client asks, the download
/// is fetched with its checksum by the service of the core, and the file is run by its runner with the
/// arguments of the description.
#[test]
fn sec3_a_server_from_a_pinned_download_is_fetched_when_the_user_says_so() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    let url = "https://registry.npmjs.org/taplo-lsp/-/taplo-lsp-1.0.0.tgz";
    let sha512 = "A".repeat(86) + "==";
    let download = ServerProgram::Download(ServerDownload {
        url: url.into(),
        sha512: sha512.clone(),
        content: DownloadContent::TarGz,
        file: "package/bin/server.js".into(),
        runner: Some("node".into()),
        arguments: vec!["--stdio".into()],
    });
    plugged.host.processes.add_program("node");
    plugged.register(toml_plugin(download), runtime);
    plugged.host.documents.open(CARGO);
    runtime.run();
    assert!(plugged.processes().is_empty(), "not downloaded");
    let notifications = plugged.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.missing"));
    assert!(
        notifications[0].1.contains("registry.npmjs.org"),
        "{notifications:?}"
    );

    plugged
        .host
        .downloads
        .offer(url, &sha512, "/downloads/taplo");
    plugged.run(&format!("{TAPLO}.download"), runtime).unwrap();
    runtime.run();
    let [process] = &plugged.processes()[..] else {
        panic!("started after the download");
    };
    assert_eq!(process.command.program, "node");
    assert_eq!(
        process.command.arguments,
        ["/downloads/taplo/package/bin/server.js", "--stdio"]
    );
}

/// PL-11: a program of the folder of the plugin is run from there; without a folder the user is told.
#[test]
fn pl11_a_program_of_the_folder_of_the_plugin() {
    let runtime = &ManualRuntime::new();
    let folder: FolderOf =
        Arc::new(|plugin| (plugin == "acme.toml").then(|| PathBuf::from("/plugins/acme.toml")));
    let plugged = Plugged::with_folders(folder, runtime);
    plugged
        .host
        .processes
        .add_program("/plugins/acme.toml/bin/taplo");
    plugged.register(
        toml_plugin(command("bin/taplo", ProgramPlace::Plugin)),
        runtime,
    );
    plugged.host.documents.open(CARGO);
    runtime.run();
    let [process] = &plugged.processes()[..] else {
        panic!("a process");
    };
    assert_eq!(process.command.program, "/plugins/acme.toml/bin/taplo");

    let without = Plugged::new(runtime);
    without.register(
        toml_plugin(command("bin/taplo", ProgramPlace::Plugin)),
        runtime,
    );
    without.host.documents.open(CARGO);
    runtime.run();
    assert!(without.processes().is_empty());
    let notifications = without.notifications();
    assert_eq!(notifications[0].0, format!("{TAPLO}.cannot-start"));
}

/// PL-11: a document of the language that is open when the plugin comes starts the server; a description with
/// JSON that is not an object makes no client, and the user is told.
#[test]
fn pl11_a_document_open_before_the_plugin_starts_the_server_and_bad_json_is_told() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.processes.add_program("taplo");
    plugged.host.documents.open(CARGO);
    runtime.run();
    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    assert_eq!(plugged.processes().len(), 1, "the open document wants it");

    let other = Plugged::new(runtime);
    let server = LanguageServer {
        settings: Some("[1, 2]".into()),
        ..taplo(command("taplo", ProgramPlace::System))
    };
    other.register(plugin("acme.toml", toml(), server), runtime);
    assert_eq!(other.clients(), Vec::<String>::new());
    let problems = other.problems.lock().unwrap();
    let [problem] = &problems[..] else {
        panic!("{problems:?}");
    };
    assert_eq!(problem.code, "language-servers.invalid-server");
    assert_eq!(
        problem.place,
        "plugin lsp-4-acme-4-toml-5-taplo, language server acme.toml.taplo, settings"
    );
}

/// The one place of the permissions (step 5 of stage 4): what it refuses does not start or download, and the
/// user reads why.
#[test]
fn pl14_the_place_of_the_permission_of_the_program_refuses_before_the_start() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.processes.add_program("taplo");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let described = lsp::Described {
        plugin: lsp::plugin_id("acme.toml.taplo"),
        title: "Taplo".into(),
        server: taplo(command("taplo", ProgramPlace::System)),
        folder: Arc::new(|| None),
        environment: Vec::new(),
        owner: "acme.toml".into(),
        left_out: Vec::new(),
        permit: Arc::new(move |asked: lsp::Asked<'_>| {
            seen.lock().unwrap().push(format!("{asked:?}"));
            Err(ApiError {
                code: "permissions.not-granted".into(),
                place: "plugin acme.toml".into(),
                message: "the program taplo is not allowed".into(),
                expected: String::new(),
                fix: String::new(),
                source: None,
            })
        }),
    };
    let language = Language {
        file_names: vec!["Cargo.lock".into()],
        ..webcyclone_core::testing::language("toml")
    };
    let language = webcyclone_core::testing::plugin("acme.toml", vec![language.into()]);
    plugged.register(language, runtime);
    let client = lsp::described(plugged.host.host(), described).unwrap();
    plugged
        .host
        .registry
        .register(client, TrustLevel::BuiltIn)
        .unwrap();
    runtime.run();
    plugged.host.documents.open(CARGO);
    runtime.run();
    assert!(plugged.processes().is_empty());
    assert_eq!(*asked.lock().unwrap(), ["Program(\"taplo\")"]);
    let notifications = plugged.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.refused"));
    assert_eq!(
        notifications[0].1,
        "The language server Taplo may not run: the program taplo is not allowed"
    );
}

/// PL-11, PL-14 (docs/decisions/0078): the program of a server of a third-party plugin runs only when a person allowed
/// it in `processes`, the download only from a host allowed in `network`; the user reads why not.
#[test]
fn pl14_a_server_of_a_plugin_runs_only_what_a_person_allowed() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.processes.add_program("taplo");
    plugged.register_asking(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    plugged.host.documents.open(CARGO);
    runtime.run();
    assert!(plugged.processes().is_empty(), "not allowed: not started");
    let notifications = plugged.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.refused"));
    assert!(
        notifications[0].1.contains("may not run the program taplo"),
        "{notifications:?}"
    );
    // It waits for nothing, and the item leads to the question about this plugin.
    let refused = Some(("Taplo: not allowed to run".into(), StatusLevel::Warning));
    assert_eq!(plugged.status(TAPLO), refused);
    let document = plugged.document(CARGO);
    let asked = plugged.host.calls.hover(&document, Position::new(0, 1));
    let _ = plugged.result(asked.unwrap(), runtime);
    assert_eq!(plugged.status(TAPLO), refused);
    assert_eq!(plugged.notifications().len(), 1, "it is said once");
    plugged.host.take_log();
    plugged.run(&format!("{TAPLO}.restart"), runtime).unwrap();
    runtime.run();
    let log = plugged.host.take_log();
    assert!(log.iter().any(|line| line.contains("acme.toml")), "{log:?}");
    assert!(plugged.processes().is_empty());

    // A download from a host that was not allowed is not fetched.
    let other = Plugged::new(runtime);
    let url = "https://registry.npmjs.org/taplo-lsp/-/taplo-lsp-1.0.0.tgz";
    let download = ServerProgram::Download(ServerDownload {
        url: url.into(),
        sha512: "A".repeat(86) + "==",
        content: DownloadContent::TarGz,
        file: "package/bin/server.js".into(),
        runner: Some("node".into()),
        arguments: Vec::new(),
    });
    other.host.processes.add_program("node");
    let mut asking = toml_plugin(download);
    let granted = Permissions {
        processes: vec!["node".into()],
        // The domain is not its subdomains: `registry.npmjs.org` is not allowed.
        network: vec!["npmjs.org".into()],
        ..Permissions::default()
    };
    asking.manifest.permissions = Some(granted.clone());
    other.register_asking(asking, runtime);
    assert!(other.host.registry.set_granted("acme.toml", granted));
    other.host.documents.open(CARGO);
    runtime.run();
    let refused = other.run(&format!("{TAPLO}.download"), runtime);
    runtime.run();
    assert!(other.processes().is_empty(), "not downloaded, not started");
    let told = format!("{refused:?} {:?}", other.notifications());
    assert!(told.contains("registry.npmjs.org"), "{told}");
}

/// SEC-1, PL-14 (docs/decisions/0214): the host takes the right back while the server starts, when it gives the folder: the
/// program there is not the one a person allowed. Nothing runs, the client that is made anew then says so once, and the
/// server runs when the person allowed it.
#[test]
fn s7_sec1_a_right_taken_back_while_the_server_starts_is_said_once() {
    let runtime = &ManualRuntime::new();
    let registry: Arc<OnceLock<Registry>> = Arc::default();
    let is_swapped = Arc::new(AtomicBool::new(true));
    let (known, swapped) = (registry.clone(), is_swapped.clone());
    let folder: FolderOf = Arc::new(move |plugin| {
        if swapped.swap(false, Ordering::SeqCst) {
            let registry = known.get().expect("the registry of the project");
            assert!(registry.set_granted(plugin, Permissions::default()));
        }
        Some(PathBuf::from("/plugins").join(plugin))
    });
    let plugged = Plugged::with_folders(folder, runtime);
    let _ = registry.set(plugged.host.registry.clone());
    let program = "/plugins/acme.toml/bin/acme-taplo";
    plugged.host.processes.add_program(program);
    let plugin = toml_plugin(command("bin/acme-taplo", ProgramPlace::Plugin));
    let asked = plugin.manifest.permissions.clone().unwrap();
    plugged.register(plugin, runtime);
    plugged.host.documents.open(CARGO);
    runtime.run();
    assert!(
        !is_swapped.load(Ordering::SeqCst),
        "it asked for the folder"
    );
    assert!(plugged.processes().is_empty(), "nothing runs");
    let refused = Some(("Taplo: not allowed to run".into(), StatusLevel::Warning));
    assert_eq!(plugged.status(TAPLO), refused);
    let notifications = plugged.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.refused"));

    assert!(plugged.host.registry.set_granted("acme.toml", asked));
    runtime.run();
    let [process] = &plugged.processes()[..] else {
        panic!("a process");
    };
    assert_eq!(process.command.program, program);
}

/// Review A, finding A-7 (SEC-2): in a project that is not trusted the server of a third-party plugin does not start,
/// whatever its program — one of the system reads the configuration of the project too; the user reads why.
#[test]
fn sec2_a_server_of_a_third_party_plugin_runs_nothing_in_an_untrusted_project() {
    let runtime = &ManualRuntime::new();
    let plugged = Plugged::new(runtime);
    plugged.host.trust.set(false);
    plugged.host.processes.add_program("taplo");
    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    plugged.host.documents.open(CARGO);
    runtime.run();
    assert!(
        plugged.processes().is_empty(),
        "not in a project that is not trusted"
    );
    let notifications = plugged.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    assert_eq!(notifications[0].0, format!("{TAPLO}.refused"));
    assert!(
        notifications[0].1.contains("not trusted"),
        "{notifications:?}"
    );
    let refused = Some(("Taplo: not allowed to run".into(), StatusLevel::Warning));
    assert_eq!(plugged.status(TAPLO), refused);
    // The item leads to the question about the trust, and the server runs with it.
    plugged.run(&format!("{TAPLO}.restart"), runtime).unwrap();
    runtime.run();
    assert_eq!(plugged.processes().len(), 1);
}

/// Review A, finding A-9 (PL-15): when a person takes back the program of the server of a plugin, the server ends,
/// and its client does not start it again.
#[test]
fn pl15_a_server_whose_program_is_taken_back_ends() {
    let runtime = &ManualRuntime::new();
    let (plugged, server) = started(runtime);
    plugged
        .host
        .registry
        .set_granted("acme.toml", Permissions::default());
    runtime.run();
    runtime.advance(Duration::from_millis(100));
    runtime.run();
    assert!(
        server.process.has_exited(),
        "the server ends with its permission"
    );
    assert_eq!(plugged.processes().len(), 1, "and is not started again");
}

/// PL-11, REL-1: a server of a plugin that says hello and no diagnostics at all, as one that only knows completions, does not
/// keep the next one waiting; one that says it works does.
#[test]
fn pl11_rel1_a_server_without_diagnostics_gives_its_turn_back() {
    let runtime = &ManualRuntime::new();
    for is_at_work in [false, true] {
        let turns = webcyclone_core::Turns::new(runtime.clone());
        let plugged = Plugged::new(runtime);
        let background = &plugged.host.services.background;
        background.connect_turns(turns.of_project(true));
        plugged.host.processes.add_program("taplo");
        plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
        plugged.host.documents.open(CARGO);
        let (server, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
        if is_at_work {
            let value = json!({"kind": "begin", "title": "Reading"});
            server.notify("$/progress", json!({"token": 1, "value": value}));
            runtime.run();
        }
        assert!(turns.is_held(), "its diagnostics may come");
        for _ in 0..5 {
            runtime.advance(Duration::from_secs(1));
            runtime.run();
        }
        assert_eq!(turns.is_held(), is_at_work);
    }
}

/// PL-11, NAV-1 (docs/decisions/0119): the servers that plugins describe start by the rules of the one of TypeScript —
/// two servers of one project one after the other, the second when the start of the first is over (its first
/// diagnostics); none for a project that is not on the screen until it is shown.
#[test]
fn pl11_nav1_servers_of_plugins_start_one_at_a_time_and_only_on_the_screen() {
    let runtime = &ManualRuntime::new();
    let turns = webcyclone_core::Turns::new(runtime.clone());
    let plugged = Plugged::new(runtime);
    plugged
        .host
        .services
        .background
        .connect_turns(turns.of_project(true));
    plugged.host.processes.add_program("taplo");
    plugged.host.processes.add_program("yaml-server");
    plugged.host.documents.add_file("a.yaml", "a: 1\n");
    plugged.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    let yaml = LanguageServer {
        id: "acme.yaml.server".into(),
        languages: vec!["yaml".into()],
        initialization: None,
        settings: None,
        ..taplo(command("yaml-server", ProgramPlace::System))
    };
    let language = Language {
        name_key: "language".into(),
        ..webcyclone_core::testing::language("yaml")
    };
    plugged.register(plugin("acme.yaml", language, yaml), runtime);
    plugged.host.documents.open("a.yaml");
    runtime.run();
    plugged.host.documents.open(CARGO);
    runtime.run();
    assert_eq!(
        plugged.processes().len(),
        1,
        "the second server of the project waits"
    );
    let waiting = ("Taplo: waiting to start".to_owned(), StatusLevel::Normal);
    assert_eq!(plugged.status(TAPLO), Some(waiting));
    let (yaml, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
    assert_eq!(
        plugged.processes().len(),
        1,
        "it answered: its diagnostics are not said yet"
    );
    yaml.notify(
        "textDocument/publishDiagnostics",
        json!({"uri": uri("a.yaml"), "diagnostics": []}),
    );
    runtime.run();
    assert_eq!(
        plugged.processes().len(),
        2,
        "the start of the first one is over"
    );
    assert_eq!(plugged.processes()[1].command.program, "taplo");

    // Another project of the process, not on the screen: its server of TOML waits until it is shown.
    let behind = Plugged::new(runtime);
    let of_behind = turns.of_project(false);
    behind
        .host
        .services
        .background
        .connect_turns(of_behind.clone());
    behind.host.processes.add_program("taplo");
    behind.register(toml_plugin(command("taplo", ProgramPlace::System)), runtime);
    behind.host.documents.open(CARGO);
    runtime.run();
    let (taplo, _) = plugged.hello(json!({"textDocumentSync": 1}), runtime);
    taplo.notify(
        "textDocument/publishDiagnostics",
        json!({"uri": uri(CARGO), "diagnostics": []}),
    );
    runtime.run();
    assert!(!turns.is_held(), "nobody starts");
    assert!(behind.processes().is_empty(), "off the screen: no server");
    of_behind.set_shown(true);
    runtime.run();
    assert_eq!(behind.processes().len(), 1, "shown: it starts");
}
