//! NAV-1 on the real service `documents`: the editors of the application window and the files on the disk
//! instead of `MemoryDocuments`. The server is the one the test plays, the package of it is offered in
//! memory: the real processes and downloads are in `real.rs` and `scenario.rs`.

use std::{sync::Arc, time::Duration};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Calls, ProjectPaths, ProjectTrust, TrustLevel,
    api::{Host, documents::DocumentEvent, status_bar::StatusLevel},
    testing::{MemoryDownloads, MemoryProcesses, ThreadRuntime},
};
use webcyclone_ui::GpuiRuntime;

use webcyclone_editor::COMPLETE;

use crate::{
    support::{DOWNLOADED, Server, describe, program_downloaded},
    window::Running,
};

const MAIN: &str = "src/главная.ts";
const OTHER: &str = "src/other.tsx";
const MAIN_TEXT: &str = "const 👋 = 'привет';\nlet user = { имя: 1 };\nuser.\n";

struct OnDisk {
    running: Running,
    processes: MemoryProcesses,
}

impl OnDisk {
    /// The plugin `lsp` with processes and downloads in memory; the pinned package is offered.
    fn start(cx: &TestAppContext) -> Self {
        let processes = Arc::new(std::sync::Mutex::new(None));
        let kept = processes.clone();
        let register = move |registry: &webcyclone_core::Registry, host: &Host| {
            let runtime: Arc<dyn webcyclone_core::Runtime> = Arc::new(ThreadRuntime);
            let paths = Arc::new(ProjectPaths::new(std::path::Path::new("/nowhere")).unwrap());
            let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
            let memory = MemoryProcesses::new(registry.clone(), paths, trust, &*runtime);
            memory.add_program(&program_downloaded());
            let downloads = MemoryDownloads::new(registry.clone());
            let url = lsp::package_url().unwrap();
            downloads.offer(&url, lsp::package_sha512().unwrap(), DOWNLOADED);
            *kept.lock().unwrap() = Some(memory.clone());
            let host = Host {
                processes: Arc::new(memory),
                downloads: Arc::new(downloads),
                ..host.clone()
            };
            let plugin = lsp::plugin(host);
            registry
                .register(plugin, TrustLevel::BuiltIn)
                .err()
                .into_iter()
                .collect()
        };
        let files = [
            (MAIN, MAIN_TEXT),
            (OTHER, "export const x = <div/>;\n"),
            ("README.md", "user\n"),
        ];
        let running = Running::start(&files, |_, _| {}, register, cx);
        let processes = processes.lock().unwrap().take().expect("registered");
        Self { running, processes }
    }

    fn server(&self) -> Server {
        let started = self.processes.started();
        Server::new(started.into_iter().last().expect("a process"))
    }

    /// The first file asks for a server; the user downloads it; it says hello.
    fn started(cx: &TestAppContext) -> (Self, Server) {
        let on_disk = Self::start(cx);
        on_disk.running.open_file(MAIN);
        assert_eq!(on_disk.running.notifications(), ["lsp.missing"]);
        on_disk.running.execute("lsp.download", Vec::new());
        let server = on_disk.server();
        let initialize = server.take_request("initialize");
        assert_eq!(
            initialize["params"]["rootUri"],
            lsp_uri(&on_disk.running.root, "")
        );
        server.answer(
            &initialize["id"],
            json!({
                "capabilities": {"textDocumentSync": {"change": 2, "save": true}},
                "serverInfo": {"name": "typescript-go", "version": "7.0.2"},
            }),
        );
        on_disk.running.settle();
        (on_disk, server)
    }
}

fn lsp_uri(root: &std::path::Path, path: &str) -> String {
    let path = match path {
        "" => root.display().to_string(),
        path => root.join(path).display().to_string(),
    };
    let mut uri = "file://".to_owned();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

#[gpui_kit::test]
fn nav1_the_documents_of_the_editor_reach_the_server(cx: &mut TestAppContext) {
    let (on_disk, server) = OnDisk::started(cx);
    let running = &on_disk.running;
    let heard = server.heard();
    let methods: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(methods, ["initialized", "textDocument/didOpen"]);
    let opened = &heard[1]["params"]["textDocument"];
    assert_eq!(opened["uri"], lsp_uri(&running.root, MAIN));
    assert_eq!(opened["text"], MAIN_TEXT);
    assert_eq!(opened["version"], running.record(MAIN).version);
    assert_eq!(running.status(), ["TypeScript 7.0.2"]);

    // Typed in the editor: the edit in UTF-16, after the emoji and the Cyrillic.
    running.caret_after(MAIN, "user.");
    running.type_text("и");
    let heard = server.heard();
    let change = heard
        .iter()
        .find(|message| message["method"] == "textDocument/didChange")
        .expect("a change");
    assert_eq!(
        change["params"]["textDocument"]["version"],
        running.record(MAIN).version
    );
    assert_eq!(
        change["params"]["contentChanges"],
        json!([{"range": {"start": {"line": 2, "character": 5}, "end": {"line": 2, "character": 5}}, "text": "и"}])
    );

    // Saved, another file opened, the first one closed.
    running.execute("editor.save", Vec::new());
    assert_eq!(running.file(MAIN), MAIN_TEXT.replace("user.\n", "user.и\n"));
    running.open_file(OTHER);
    running.open_file(MAIN);
    running.execute("editor.close-tab", Vec::new());
    let methods: Vec<String> = server.heard().iter().map(describe).collect();
    let methods: Vec<&str> = methods
        .iter()
        .map(String::as_str)
        .filter(|method| {
            *method != "workspace/didChangeConfiguration"
                && !method.starts_with("textDocument/completion")
                && *method != "$/cancelRequest"
                && !method.starts_with("answer")
                && *method != "completionItem/resolve"
        })
        .collect();
    assert_eq!(
        methods,
        [
            "textDocument/didSave",
            "textDocument/didOpen",
            "textDocument/didClose"
        ]
    );
}

#[gpui_kit::test]
fn nav1_a_file_renamed_on_the_disk_is_closed_and_opened_with_its_name(cx: &mut TestAppContext) {
    let (on_disk, server) = OnDisk::started(cx);
    let running = &on_disk.running;
    server.heard();
    let (from, to) = (
        running.root.join(MAIN),
        running.root.join("src/новое имя.ts"),
    );
    std::fs::rename(&from, &to).unwrap();
    running.app.watcher.saw(&from, false);
    running.app.watcher.saw(&to, true);
    running.settle();
    running.advance(Duration::from_millis(100));
    let heard = server.heard();
    let documents: Vec<(String, Value)> = heard
        .iter()
        .filter(|message| {
            message["method"]
                .as_str()
                .is_some_and(|method| method.starts_with("textDocument/did"))
        })
        .map(|message| {
            (
                describe(message),
                message["params"]["textDocument"]["uri"].clone(),
            )
        })
        .collect();
    assert_eq!(
        documents,
        [
            (
                "textDocument/didClose".into(),
                json!(lsp_uri(&running.root, MAIN))
            ),
            (
                "textDocument/didOpen".into(),
                json!(lsp_uri(&running.root, "src/новое имя.ts"))
            ),
        ]
    );

    // Deleted: the document stays open with its text, the server keeps it.
    std::fs::remove_file(&to).unwrap();
    running.app.watcher.saw(&to, false);
    running.settle();
    running.advance(Duration::from_millis(100));
    let closed = server
        .heard()
        .iter()
        .any(|message| message["method"] == "textDocument/didClose");
    assert!(!closed, "a deleted file stays open");
    assert_eq!(running.status(), ["TypeScript 7.0.2"]);
    assert!(running.status_level_is_normal());
}

#[gpui_kit::test]
fn nav1_the_indentation_of_editorconfig_reaches_the_server(cx: &mut TestAppContext) {
    let (on_disk, server) = OnDisk::started(cx);
    let running = &on_disk.running;
    server.heard();
    let config = running.root.join(".editorconfig");
    std::fs::write(
        &config,
        "root = true\n[*.ts]\nindent_style = tab\nindent_size = 2\n",
    )
    .unwrap();
    running.app.watcher.saw(&config, true);
    running.settle();
    running.advance(Duration::from_millis(100));
    assert!(
        running.record(MAIN).indentation.tabs,
        "the layer of documents read it"
    );
    // The next question about the document comes after the settings with tabs.
    running.caret_after(MAIN, "user.");
    running.type_text("и");
    let heard = server.heard();
    let settings = heard
        .iter()
        .find(|message| message["method"] == "workspace/didChangeConfiguration");
    let settings = settings.expect("the server is told");
    assert_eq!(
        settings["params"]["settings"]["editor"]["insertSpaces"],
        false
    );
    assert_eq!(settings["params"]["settings"]["editor"]["tabSize"], 2);
}

/// An item accepted in the editor with the import of its details reaches the server as one change.
#[gpui_kit::test]
fn nav2_an_item_accepted_in_the_editor_reaches_the_server(cx: &mut TestAppContext) {
    let (on_disk, server) = OnDisk::started(cx);
    let running = &on_disk.running;
    running.caret_after(MAIN, "user.");
    server.heard();
    running.press(&running.shortcut(COMPLETE));
    let asked = server.take_request("textDocument/completion");
    assert_eq!(
        asked["params"]["position"],
        json!({"line": 2, "character": 5})
    );
    let item = json!({"label": "имя", "kind": 5, "sortText": "0"});
    server.answer(
        &asked["id"],
        json!({"isIncomplete": false, "items": [item]}),
    );
    running.settle();
    let resolve = server.take_request("completionItem/resolve");
    let import = json!({
        "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
        "newText": "// 👋\n",
    });
    server.answer(
        &resolve["id"],
        json!({"label": "имя", "additionalTextEdits": [import]}),
    );
    running.settle();
    running.press("enter");
    let expected = format!("// 👋\n{}", MAIN_TEXT.replace("user.\n", "user.имя\n"));
    assert_eq!(running.text(MAIN), expected);
    let heard = server.heard();
    let changes: Vec<&Value> = heard
        .iter()
        .filter(|message| message["method"] == "textDocument/didChange")
        .collect();
    assert_eq!(changes.len(), 1, "{heard:?}");
    let change = &changes[0]["params"];
    assert_eq!(
        change["textDocument"]["version"],
        running.record(MAIN).version
    );
    let texts: Vec<&Value> = change["contentChanges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edit| &edit["text"])
        .collect();
    assert_eq!(texts, [&json!("имя"), &json!("// 👋\n")], "{change}");
}

/// `lost` comes from the core when events of a plugin were refused: the plugin takes the documents again
/// from the real service. What the server has is the same, so nothing is sent twice; the next edit goes
/// on from it.
#[gpui_kit::test]
fn nav1_after_lost_the_documents_of_the_editor_are_taken_again(cx: &mut TestAppContext) {
    let (on_disk, server) = OnDisk::started(cx);
    let running = &on_disk.running;
    running.open_file(OTHER);
    server.heard();
    let runtime = running.read(|cx| GpuiRuntime::new(cx.background_executor().clone()));
    let calls = Calls::new(running.app.registry.clone(), Arc::new(runtime));
    calls.document_event("typescript", DocumentEvent::Lost);
    running.settle();
    assert_eq!(
        server.heard(),
        Vec::<Value>::new(),
        "the server has every text"
    );

    running.open_file(MAIN);
    running.caret_after(MAIN, "user.");
    running.type_text("x");
    let heard = server.heard();
    let changes: Vec<&Value> = heard
        .iter()
        .filter(|message| message["method"] == "textDocument/didChange")
        .collect();
    assert_eq!(changes.len(), 1, "{heard:?}");
    let change = &changes[0]["params"];
    assert_eq!(
        change["textDocument"]["version"],
        running.record(MAIN).version
    );
    assert!(
        change["contentChanges"][0].get("range").is_some(),
        "an edit, not the text"
    );

    // A closed one is not in the service any more: `lost` neither opens nor closes it again.
    running.execute("editor.close-tab", Vec::new());
    let closed: Vec<String> = server.heard().iter().map(describe).collect();
    assert!(
        closed.contains(&"textDocument/didClose".to_owned()),
        "{closed:?}"
    );
    calls.document_event("typescript", DocumentEvent::Lost);
    running.settle();
    assert_eq!(server.heard(), Vec::<Value>::new());
}

impl Running {
    fn status_level_is_normal(&self) -> bool {
        let items = self.app.services.status_items.items("en").into_iter();
        items
            .into_iter()
            .all(|item| item.level == StatusLevel::Normal)
    }
}
