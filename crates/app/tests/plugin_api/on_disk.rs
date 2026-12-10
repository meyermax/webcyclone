//! Scenarios of `contract.rs` on the real service `documents`: the editors of a window and files on the
//! disk instead of `MemoryDocuments` (`docs/decisions/0024`). The plugin is the same sample with a
//! language server; processes and downloads are still in memory (step 6).
//!
//! What a scenario checks here is what the real layer of documents promises: the snapshot before the event
//! and the event before the question, the units of positions, all or nothing, one step of undo, the line
//! breaks of a file, a document that follows its file.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, EntityInputHandler as _, TestAppContext, Window,
    component::input::{EditorState, Undo},
};
use tempfile::TempDir;
use webcyclone_core::{
    Calls, CoreServices, KeymapStore, LocalProject, NotConnected, NotificationStore, ProjectTrust,
    ProjectWatcher, Registry, SettingsFiles, SettingsLayer, SettingsStore, StatusItems, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        documents::{Document, DocumentEdits, Documents as _},
        errors::ApiError,
        languages::{RenameAnswer, RenameCheck},
        positions,
        text::{Position, Range, TextEdit},
    },
    current_platform,
    documents::DocumentService,
    testing::{self, MemoryDownloads, MemoryProcess, MemoryProcesses},
};
use webcyclone_editor::{COMPLETE_WHILE_TYPING, EditorTabs, OPEN_FILE};
use webcyclone_ui::{
    GpuiRuntime, MainWindowServices,
    commands::{self, CommandRunner},
    main_window_options, open_main_window,
};

use crate::language;

const SERVER: &str = "node_modules/mini/server";
const MAIN: &str = "src/главная.ts";
const OTHER: &str = "src/other.ts";
/// The same texts as `contract.rs`: no two units of positions agree.
const MAIN_TEXT: &str = "const 👋 = '👩‍👩‍👧'; let user = 1;\nuser.\n";
const OTHER_TEXT: &str = "// 🎉 праздник\r\nuse(user);\rй user\n";

struct OnDisk {
    _dir: TempDir,
    root: PathBuf,
    window: AnyWindowHandle,
    tabs: Entity<EditorTabs>,
    registry: Registry,
    calls: Calls,
    documents: DocumentService,
    trust: ProjectTrust,
    processes: MemoryProcesses,
    watcher: ProjectWatcher,
    server: Option<Server>,
    _config: TempDir,
}

/// `app.trust-project`, which the plugin names in a notification.
struct Trusting(ProjectTrust);

impl CommandHandler for Trusting {
    fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.set(true);
        Box::pin(std::future::ready(Ok(())))
    }
}

impl OnDisk {
    /// A trusted project with the files of `contract.rs` and a server; the main file is open.
    fn started(cx: &mut TestAppContext) -> Self {
        let mut on_disk = Self::new(cx);
        on_disk.trust.set(true);
        on_disk.open(MAIN, cx);
        on_disk.hello(cx);
        on_disk
    }

    fn new(cx: &mut TestAppContext) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for (path, text) in [
            (MAIN, MAIN_TEXT),
            (OTHER, OTHER_TEXT),
            ("README.md", "user\n"),
            (SERVER, ""),
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let config = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let runtime = Arc::new(GpuiRuntime::new(cx.executor()));
        let calls = Calls::new(registry.clone(), runtime.clone());
        let trust = ProjectTrust::new(calls.clone());
        let project = LocalProject::new(&root, runtime.clone()).unwrap();
        let project = Arc::new(project.with_trust(trust.clone()));
        let paths = project.paths().clone();
        let services = CoreServices::new(&calls, &(runtime.clone() as _), paths.clone());
        let processes =
            MemoryProcesses::new(registry.clone(), paths.clone(), trust.clone(), &*runtime);
        processes.add_program(SERVER);
        let files = SettingsFiles {
            user: Some(config.path().join("settings.toml")),
            project: None,
        };
        let settings = SettingsStore::new(calls.clone(), runtime.clone(), files);
        let (messages, message_requests) = webcyclone_ui::messages();
        let runner = CommandRunner::new(calls.clone(), runtime.clone(), messages.clone());
        let (tool_windows, tool_window_requests) = webcyclone_ui::tool_windows(registry.clone());
        let (ui, main_thread) = webcyclone_ui::plugin(registry.clone(), settings.clone());
        let editor = webcyclone_editor::plugin(
            project.clone(),
            calls.clone(),
            runtime.clone(),
            settings.clone(),
            messages,
        );
        let trusting = Command {
            id: "app.trust-project".into(),
            ..testing::command("app.trust-project")
        };
        let app = Plugin {
            handlers: Handlers {
                command_handler: Some(Arc::new(Trusting(trust.clone()))),
                ..Handlers::default()
            },
            ..testing::plugin("app", vec![trusting.into()])
        };
        for plugin in [ui, editor.plugin, app] {
            registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        }
        let host = Host {
            commands: Arc::new(calls.clone()),
            settings: Arc::new(settings.clone()),
            tool_windows,
            project,
            documents: Arc::new(editor.documents.clone()),
            diagnostics: Arc::new(services.diagnostics.clone()),
            search: Arc::new(services.search.clone()),
            status_bar: Arc::new(services.status_items.clone()),
            notifications: Arc::new(services.notifications.clone()),
            background: Arc::new(services.background.clone()),
            processes: Arc::new(processes.clone()),
            downloads: Arc::new(MemoryDownloads::new(registry.clone())),
            native_views: Arc::new(NotConnected),
            vcs: Arc::new(NotConnected),
            pick_lists: Arc::new(NotConnected),
            dialogs: Arc::new(NotConnected),
            terminals: Arc::new(NotConnected),
            system: Arc::new(NotConnected),
            storage: Arc::new(NotConnected),
            clipboard: Arc::new(NotConnected),
            secrets: Arc::new(NotConnected),
            leaving: Arc::new(NotConnected),
            decorations: Arc::new(NotConnected),
            plugins: Arc::new(NotConnected),
        };
        registry
            .register(language::plugin(host), TrustLevel::BuiltIn)
            .unwrap();
        // The tests ask themselves, as an editor does: the list of the editor would ask too.
        let while_typing = settings.set(SettingsLayer::User, COMPLETE_WHILE_TYPING, false);
        while_typing.expect("a setting of the editor").detach();
        let watcher = ProjectWatcher::without_system(paths, calls.clone(), runtime.clone());
        let keymap = KeymapStore::new(registry.clone(), runtime.clone(), current_platform(), None);
        let window_services = MainWindowServices {
            registry: registry.clone(),
            calls: calls.clone(),
            tool_windows: tool_window_requests,
            runner: runner.clone(),
            keymap: keymap.clone(),
            main_thread,
            messages: message_requests,
            status_items: StatusItems::new(registry.clone()),
            notifications: NotificationStore::new(registry.clone()),
            operations: webcyclone_core::Operations::new(runtime.clone()).of_project(&root),
        };
        let (window, main_window) = cx.update(|cx| {
            gpui_kit::init(cx);
            webcyclone_ui::init(cx);
            commands::init(runner, keymap, cx);
            open_main_window(root.clone(), window_services, main_window_options(cx), cx)
                .expect("the window opens")
        });
        let tabs = cx
            .update_window(window, |_, window, cx| {
                EditorTabs::serve(editor.window, Some(&watcher), &main_window, window, cx)
            })
            .unwrap();
        let on_disk = Self {
            _dir: dir,
            root,
            window,
            tabs,
            registry,
            calls,
            documents: editor.documents,
            trust,
            processes,
            watcher,
            server: None,
            _config: config,
        };
        cx.run_until_parked();
        on_disk
    }

    fn hello(&mut self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        let started = self.processes.started();
        let server = Server(started.into_iter().last().expect("a process"));
        assert_eq!(server.heard(), ["hello"]);
        server.say("hello 7.0.2\n");
        cx.run_until_parked();
        self.server = Some(server);
    }

    fn server(&self) -> &Server {
        self.server.as_ref().expect("the server runs")
    }

    fn update<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        cx.update_window(self.window, |_, window, cx| f(window, cx))
            .expect("the window is open")
    }

    /// The command of the editor, as a plugin runs it.
    fn open(&self, path: &str, cx: &mut TestAppContext) {
        let call = self
            .calls
            .run_command(OPEN_FILE, vec![Argument::new("path", path)]);
        self.result(call.unwrap(), cx).unwrap();
        cx.run_until_parked();
    }

    fn editor(&self, path: &str, cx: &TestAppContext) -> Entity<EditorState> {
        cx.read(|cx| {
            let document = self.tabs.read(cx).document(path).cloned();
            let document = document.unwrap_or_else(|| panic!("{path} is open"));
            document.read(cx).editor().clone()
        })
    }

    fn document(&self, path: &str) -> Document {
        let open = self.documents.open_documents().into_iter();
        let document = open.into_iter().find(|document| document.path == path);
        document.expect("the document is open")
    }

    /// What plugins read: the snapshot.
    fn text(&self, path: &str) -> String {
        let text = self.documents.text(path.into());
        text.expect("the document is open").text
    }

    fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap()
    }

    /// The position after `marker`, which the text of the document has once.
    fn after(&self, path: &str, marker: &str) -> Position {
        let text = self.text(path);
        let mut found = text.match_indices(marker);
        let (at, _) = found
            .next()
            .unwrap_or_else(|| panic!("no {marker:?} in {text:?}"));
        assert!(found.next().is_none(), "{marker:?} twice in {text:?}");
        positions::position(&text, at + marker.len())
    }

    /// Types after `marker` through the handler of the input of the editor, as the system does.
    fn type_after(
        &self,
        path: &str,
        marker: &str,
        typed: &str,
        cx: &mut TestAppContext,
    ) -> Document {
        let text = self.text(path);
        let at = text.find(marker).unwrap() + marker.len();
        let editor = self.editor(path, cx);
        self.update(cx, |window, cx| {
            editor.update(cx, |editor, cx| {
                editor.set_selected_range(at..at, cx);
                editor.replace_text_in_range(None, typed, window, cx);
            });
        });
        self.document(path)
    }

    fn undo(&self, path: &str, cx: &mut TestAppContext) {
        self.open(path, cx);
        self.update(cx, |window, cx| window.dispatch_action(Box::new(Undo), cx));
        cx.run_until_parked();
    }

    /// Another program renames or deletes a file, the watcher sees it.
    fn saw(&self, paths: &[(&str, bool)], cx: &mut TestAppContext) {
        for (path, is_new) in paths {
            self.watcher.saw(&self.root.join(path), *is_new);
        }
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }

    fn result<T: Send + 'static>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
        cx: &mut TestAppContext,
    ) -> T {
        let result = Arc::new(Mutex::new(None));
        let sent = result.clone();
        let task = cx.executor().spawn(async move {
            *sent.lock().unwrap() = Some(future.await);
        });
        cx.run_until_parked();
        drop(task);
        let result = result.lock().unwrap().take();
        result.expect("the call ended")
    }

    fn apply(&self, edits: Vec<DocumentEdits>, cx: &mut TestAppContext) -> Result<(), ApiError> {
        let documents = self.documents.clone();
        self.result(async move { documents.apply(edits).await }, cx)
    }

    fn stats(&self) -> (u64, Option<ApiError>) {
        let stats = self.registry.stats("mini").unwrap();
        (stats.errors, stats.last_error)
    }
}

struct Server(MemoryProcess);

impl Server {
    fn heard(&self) -> Vec<String> {
        let input = String::from_utf8(self.0.read_input()).unwrap();
        input.lines().map(str::to_owned).collect()
    }

    fn say(&self, text: &str) {
        self.0.write(text);
    }
}

fn index(lines: &[String], start: &str) -> usize {
    let mut found = lines.iter().enumerate();
    let found = found.find(|(_, line)| line.starts_with(start));
    let (index, _) = found.unwrap_or_else(|| panic!("no `{start}` in {lines:?}"));
    index
}

fn replace(path: &str, version: Option<u32>, range: Range, text: &str) -> DocumentEdits {
    DocumentEdits {
        path: path.into(),
        version,
        edits: vec![TextEdit::new(range, text)],
    }
}

/// Sequence 1 on the real editor: the snapshot is there before the event, the event before the question.
#[gpui_kit::test(iterations = 10)]
fn nav2_on_the_disk_a_question_comes_after_the_change_it_is_about(cx: &mut TestAppContext) {
    let on_disk = OnDisk::started(cx);
    let length = positions::utf16_len(MAIN_TEXT);
    assert_eq!(
        on_disk.server().heard(),
        [format!("open {MAIN} {length} 4")]
    );

    let document = on_disk.type_after(MAIN, "user.", "n", cx);
    let caret = on_disk.after(MAIN, "user.n");
    let first = on_disk.calls.complete(&document, caret, None).unwrap();
    cx.run_until_parked();
    assert_eq!(
        on_disk.server().heard(),
        [
            format!("change {MAIN} 1:5-1:5 n"),
            format!("complete {MAIN} 1:6 1")
        ],
        "the change, then the question about it, in the units of the server"
    );

    let document = on_disk.type_after(MAIN, "user.n", "a", cx);
    drop(first);
    let caret = on_disk.after(MAIN, "user.na");
    let second = on_disk.calls.complete(&document, caret, None).unwrap();
    cx.run_until_parked();
    let heard = on_disk.server().heard();
    index(&heard, "cancel 1");
    let change = index(&heard, &format!("change {MAIN} 1:6-1:6 a"));
    assert!(change < index(&heard, &format!("complete {MAIN} 1:7 2")));

    on_disk.server().say("2 имя nation\n");
    let answer = on_disk.result(second, cx).unwrap().unwrap();
    let item = &answer.value.items[1];
    let details = on_disk
        .calls
        .resolve_completion(&answer.provider, &document, &item.data);
    let details = on_disk.result(details.unwrap(), cx).unwrap();
    let edit = item.edit.clone().expect("the provider knows the word");
    let mut edits = details.additional_edits;
    edits.push(TextEdit::new(edit.insert, edit.new_text));
    let edits = DocumentEdits {
        path: MAIN.into(),
        version: Some(document.version),
        edits,
    };
    on_disk.apply(vec![edits], cx).unwrap();
    let expected = format!("import nation;\n{}", MAIN_TEXT.replace("r.", "r.nation"));
    assert_eq!(on_disk.text(MAIN), expected);
    let editor = on_disk.editor(MAIN, cx);
    assert_eq!(cx.read(|cx| editor.read(cx).text().to_string()), expected);
    assert_eq!(
        on_disk.server().heard(),
        [
            format!("change {MAIN} 1:5-1:7 nation"),
            format!("change {MAIN} 0:0-0:0 import nation;\\n"),
        ],
    );
    assert_eq!(on_disk.stats(), (0, None));
}

/// Fast typing on the real editor: the events are joined and nothing is lost.
#[gpui_kit::test(iterations = 10)]
fn ar4_on_the_disk_fast_typing_loses_nothing(cx: &mut TestAppContext) {
    let on_disk = OnDisk::started(cx);
    on_disk.server().heard();
    let mut typed = String::from("user.");
    for _ in 0..50 {
        on_disk.type_after(MAIN, &typed, "й", cx);
        typed.push('й');
    }
    let document = on_disk.document(MAIN);
    let request = on_disk
        .calls
        .complete(&document, on_disk.after(MAIN, &typed), None);
    cx.run_until_parked();
    let heard = on_disk.server().heard();
    let question = index(&heard, "complete");
    assert_eq!(question, heard.len() - 1);
    assert_eq!(heard[question], format!("complete {MAIN} 1:55 1"));
    let changes = &heard[..question];
    assert!(changes.len() <= 50, "{changes:?}");
    drop(request);
}

/// Sequence 2 on the disk: one file open and changed, others on the disk with other line breaks; one step
/// of undo; a stale edit changes nothing.
#[gpui_kit::test(iterations = 5)]
fn nav4_on_the_disk_a_name_is_changed_in_several_files_at_once(cx: &mut TestAppContext) {
    let on_disk = OnDisk::started(cx);
    let document = on_disk.type_after(MAIN, "user.", "имя", cx);
    let caret = on_disk.after(MAIN, "let us");
    cx.run_until_parked();
    on_disk.server().heard();

    let target = on_disk.calls.prepare_rename(&document, caret).unwrap();
    let target = on_disk.result(target, cx).unwrap().unwrap();
    let RenameCheck::Possible(_) = &target.value else {
        panic!("{target:?}");
    };
    let edits = on_disk
        .calls
        .rename(&target.provider, &document, caret, "пользователь");
    let answer = on_disk.result(edits.unwrap(), cx).unwrap();
    let RenameAnswer::Edits(edits) = answer else {
        panic!("{answer:?}");
    };
    let before = on_disk.text(MAIN);
    on_disk.apply(edits.clone(), cx).unwrap();
    let renamed = |text: &str| text.replace("user", "пользователь");
    assert_eq!(on_disk.text(MAIN), renamed(&before));
    assert_eq!(
        on_disk.file(OTHER),
        renamed(OTHER_TEXT),
        "the line breaks of the file"
    );
    assert_eq!(on_disk.file("README.md"), "пользователь\n");
    assert_eq!(
        on_disk.file(MAIN),
        MAIN_TEXT,
        "an open document stays unsaved"
    );
    let heard = on_disk.server().heard();
    index(&heard, &format!("change {MAIN} 1:0-1:4 пользователь"));
    let changed = heard.iter().filter_map(|line| line.strip_prefix("files "));
    let mut changed: Vec<_> = changed.flat_map(|paths| paths.split(' ')).collect();
    changed.sort();
    assert_eq!(changed, ["README.md", OTHER]);

    // One step of undo in all files.
    on_disk.undo(MAIN, cx);
    assert_eq!(on_disk.text(MAIN), before);
    assert_eq!(on_disk.file(OTHER), OTHER_TEXT);
    assert_eq!(on_disk.file("README.md"), "user\n");

    // The user typed on: the edits are about a text that is gone, and nothing is changed.
    let error = on_disk.apply(edits, cx).unwrap_err();
    assert_eq!(error.code, "documents.stale");
    assert_eq!(on_disk.text(MAIN), before);
    assert_eq!(on_disk.file(OTHER), OTHER_TEXT);
}

#[gpui_kit::test]
fn pl7_on_the_disk_edits_of_several_files_are_all_made_or_none(cx: &mut TestAppContext) {
    let on_disk = OnDisk::started(cx);
    let version = on_disk.document(MAIN).version;
    let edit = |path: &str, version, edits: &[(u32, u32)]| DocumentEdits {
        path: path.into(),
        version,
        edits: edits
            .iter()
            .map(|&(start, end)| {
                let range = Range::new(Position::new(0, start), Position::new(0, end));
                TextEdit::new(range, "x")
            })
            .collect(),
    };
    let good = || edit(MAIN, Some(version), &[(0, 1)]);
    let absolute = |path: &str| on_disk.root.join(path).to_string_lossy().into_owned();
    for (code, bad) in [
        (
            "documents.not-found",
            edit("src/absent.ts", None, &[(0, 1)]),
        ),
        ("documents.stale", edit(OTHER, Some(1), &[(0, 1)])),
        (
            "documents.overlapping-edits",
            edit(OTHER, None, &[(0, 3), (2, 4)]),
        ),
        ("project.outside-root", edit("../a.ts", None, &[(0, 1)])),
        (
            "documents.overlapping-edits",
            edit(&absolute(MAIN), None, &[(5, 6)]),
        ),
    ] {
        let error = on_disk.apply(vec![good(), bad], cx).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(on_disk.text(MAIN), MAIN_TEXT);
        assert_eq!(on_disk.document(MAIN).version, version);
        assert_eq!(on_disk.file(OTHER), OTHER_TEXT);
    }
    on_disk
        .apply(vec![good(), edit(&absolute(OTHER), None, &[(0, 2)])], cx)
        .unwrap();
    assert!(on_disk.file(OTHER).starts_with("x 🎉"));
    assert!(on_disk.text(MAIN).starts_with("xonst"));
}

/// The new text has the line breaks of the file: CRLF on the disk, `\n` in the editor.
#[gpui_kit::test]
fn pl7_on_the_disk_new_text_has_the_line_breaks_of_the_file(cx: &mut TestAppContext) {
    let on_disk = OnDisk::started(cx);
    let top = Range::at(Position::new(0, 0));
    let version = Some(on_disk.document(MAIN).version);
    let edits = vec![
        replace(OTHER, None, top, "import a;\nimport b;\r"),
        replace(MAIN, version, top, "import a;\r\n"),
    ];
    on_disk.apply(edits, cx).unwrap();
    // The first line break of the file is the one of the new text; the rest stays as it was.
    let expected = format!("import a;\r\nimport b;\r\n{OTHER_TEXT}");
    assert_eq!(on_disk.file(OTHER), expected);
    assert_eq!(on_disk.text(MAIN), format!("import a;\n{MAIN_TEXT}"));
}

/// What the plugin hears when the file of an open document gets another name on the disk, or is gone.
#[gpui_kit::test]
fn pl6_on_the_disk_a_document_follows_its_file(cx: &mut TestAppContext) {
    let on_disk = OnDisk::started(cx);
    on_disk.server().heard();
    std::fs::rename(on_disk.root.join(MAIN), on_disk.root.join("src/new.ts")).unwrap();
    on_disk.saw(&[(MAIN, false), ("src/new.ts", true)], cx);
    let heard = on_disk.server().heard();
    let closed = index(&heard, &format!("close {MAIN}"));
    let opened = index(&heard, "open src/new.ts");
    assert!(closed < opened, "{heard:?}");

    std::fs::remove_file(on_disk.root.join("src/new.ts")).unwrap();
    on_disk.saw(&[("src/new.ts", false)], cx);
    on_disk.type_after("src/new.ts", "user.", "n", cx);
    cx.run_until_parked();
    let heard = on_disk.server().heard();
    index(&heard, "change src/new.ts");
    assert!(
        heard.iter().all(|line| !line.starts_with("close")),
        "{heard:?}"
    );
    let version = on_disk.document("src/new.ts").version;
    let first = Range::new(Position::new(0, 0), Position::new(0, 1));
    let edits = vec![replace("src/new.ts", Some(version), first, "C")];
    on_disk.apply(edits, cx).unwrap();
    assert!(on_disk.text("src/new.ts").starts_with("Const"));
}
