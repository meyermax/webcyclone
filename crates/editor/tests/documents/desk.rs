//! A window with editor tabs on a project in a temporary directory, the real service `documents`, and a
//! plugin that writes down what it hears. The watcher of the disk hears only the test: a thread of the
//! system would break the order of the tasks of GPUI.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, SharedString, TestAppContext, Window,
    component::input::EditorState, test::TestWindowExt as _,
};
use tempfile::TempDir;
use webcyclone_core::{
    Calls, DecorationsStore, KeymapStore, LocalProject, NotificationStore, ProjectWatcher,
    Registry, SettingsFiles, SettingsStore, StatusItems, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        commands::Argument,
        document_handler::DocumentHandler,
        documents::{DocumentEvent, Documents as _},
        errors::ApiError,
        listeners::{DocumentListener, ProjectListener},
        project::ProjectEvent,
        project_handler::ProjectHandler,
        settings::Settings as _,
        text::{Position, Range},
        values::Value,
    },
    current_platform,
    documents::DocumentService,
    testing,
};
use webcyclone_editor::{Document, EditorTab, EditorTabs};
use webcyclone_ui::{
    GpuiRuntime, MainWindow, MainWindowServices,
    commands::{self, CommandRunner},
    main_window_options, open_main_window,
};

/// What the plugin heard.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Document(DocumentEvent),
    Project(ProjectEvent),
}

#[derive(Clone, Default)]
struct Listener(Arc<Mutex<Vec<Heard>>>);

impl DocumentHandler for Listener {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().push(Heard::Document(event));
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Listener {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().push(Heard::Project(event));
        Box::pin(std::future::ready(Ok(())))
    }
}

pub struct Desk {
    _dir: TempDir,
    /// The root without symbolic links.
    pub root: PathBuf,
    pub window: AnyWindowHandle,
    pub main_window: Entity<MainWindow>,
    pub tabs: Entity<EditorTabs>,
    pub calls: Calls,
    pub settings: SettingsStore,
    pub documents: DocumentService,
    /// What plugins mark in the text (PL-8).
    pub decorations: DecorationsStore,
    pub watcher: ProjectWatcher,
    heard: Listener,
    /// Sends cards to the window, as any part of the application does.
    pub cards: webcyclone_ui::Messages,
    _config: TempDir,
}

/// The project has these files.
pub fn open(files: &[(&str, &[u8])], cx: &mut TestAppContext) -> Desk {
    open_with(files, None, cx)
}

/// The same with the grammars of the languages of plugins (PL-11).
pub fn open_with(
    files: &[(&str, &[u8])],
    grammars: Option<Arc<dyn webcyclone_editor::Grammars>>,
    cx: &mut TestAppContext,
) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for (path, bytes) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let config = tempfile::tempdir().unwrap();
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime::new(cx.executor()));
    // The writes the system refused are tried again on the clock of the test, as the application does
    // (docs/decisions/0114).
    webcyclone_core::writes::begin(runtime.clone());
    let calls = Calls::new(registry.clone(), runtime.clone());
    let files = SettingsFiles {
        user: Some(config.path().join("settings.toml")),
        project: None,
    };
    let settings = SettingsStore::new(calls.clone(), runtime.clone(), files);
    let (messages, message_requests) = webcyclone_ui::messages();
    let runner = CommandRunner::new(calls.clone(), runtime.clone(), messages.clone());
    let (_, tool_window_requests) = webcyclone_ui::tool_windows(registry.clone());
    let (ui, main_thread) = webcyclone_ui::plugin(registry.clone(), settings.clone());
    let project = Arc::new(LocalProject::new(&root, runtime.clone()).unwrap());
    let paths = project.paths().clone();
    let mut editor = webcyclone_editor::plugin(
        project,
        calls.clone(),
        runtime.clone(),
        settings.clone(),
        messages.clone(),
    );
    let decorations = DecorationsStore::new(registry.clone(), paths.clone(), &*runtime);
    webcyclone_editor::connect_decorations(&mut editor, decorations.clone());
    if let Some(grammars) = grammars {
        webcyclone_editor::connect_grammars(&mut editor, grammars);
    }
    let heard = Listener::default();
    let listener = testing::plugin(
        "listener",
        vec![
            DocumentListener {
                languages: Vec::new(),
                selections: false,
            }
            .into(),
            ProjectListener { file_changes: true }.into(),
        ],
    );
    let listener = Plugin {
        handlers: Handlers {
            document_handler: Some(Arc::new(heard.clone())),
            project_handler: Some(Arc::new(heard.clone())),
            ..Handlers::default()
        },
        ..listener
    };
    for plugin in [ui, editor.plugin, listener] {
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }
    let watcher = ProjectWatcher::without_system(paths, calls.clone(), runtime.clone());
    let keymap = KeymapStore::new(registry.clone(), runtime.clone(), current_platform(), None);
    let services = MainWindowServices {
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
        open_main_window(root.clone(), services, main_window_options(cx), cx)
            .expect("the window opens")
    });
    let tabs = cx
        .update_window(window, |_, window, cx| {
            window.activate_window();
            EditorTabs::serve(editor.window, Some(&watcher), &main_window, window, cx)
        })
        .unwrap();
    let desk = Desk {
        _dir: dir,
        root,
        window,
        main_window,
        tabs,
        calls,
        settings,
        documents: editor.documents,
        decorations,
        watcher,
        heard,
        cards: messages,
        _config: config,
    };
    desk.settle(cx);
    desk.take();
    desk
}

impl Desk {
    /// Runs everything that can run and draws a frame; the parse that waits 150 ms ends too.
    pub fn settle(&self, cx: &mut TestAppContext) {
        for _ in 0..2 {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(200));
            cx.run_until_parked();
            self.update(cx, |window, cx| window.render_frame(cx));
        }
    }

    pub fn update<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        cx.update_window(self.window, |_, window, cx| f(window, cx))
            .expect("the window is open")
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// What the disk has.
    pub fn disk(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.path(name)).unwrap()
    }

    /// What the disk has, as a text for the messages of the tests: other bytes are `\u{fffd}`.
    pub fn disk_text(&self, name: &str) -> String {
        String::from_utf8_lossy(&self.disk(name)).into_owned()
    }

    /// Another program writes a file; the watcher sees it.
    pub fn write(&self, name: &str, bytes: &[u8], cx: &mut TestAppContext) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        self.saw(&[(name, false)], cx);
    }

    /// The watcher sees these paths; `true` for a new one.
    pub fn saw(&self, names: &[(&str, bool)], cx: &mut TestAppContext) {
        for (name, is_new) in names {
            self.watcher.saw(&self.path(name), *is_new);
        }
        self.settle(cx);
    }

    /// Runs a command with arguments and returns how it ended.
    pub fn run(
        &self,
        command: &str,
        args: Vec<Argument>,
        cx: &mut TestAppContext,
    ) -> Result<(), ApiError> {
        let call = self.calls.run_command(command, args)?;
        let result = result(call, cx);
        self.settle(cx);
        result
    }

    pub fn open_file(&self, name: &str, cx: &mut TestAppContext) {
        let args = vec![Argument::new("path", name)];
        self.run(webcyclone_editor::OPEN_FILE, args, cx).unwrap();
    }

    pub fn document(&self, name: &str, cx: &TestAppContext) -> Entity<Document> {
        let document = cx.read(|cx| self.tabs.read(cx).document(name).cloned());
        document.unwrap_or_else(|| panic!("{name} is open"))
    }

    pub fn tab(&self, name: &str, cx: &TestAppContext) -> Option<Entity<EditorTab>> {
        cx.read(|cx| self.tabs.read(cx).tab(name).cloned())
    }

    pub fn editor(&self, name: &str, cx: &TestAppContext) -> Entity<EditorState> {
        let document = self.document(name, cx);
        cx.read(|cx| document.read(cx).editor().clone())
    }

    /// The text of the editor.
    pub fn text(&self, name: &str, cx: &TestAppContext) -> String {
        let editor = self.editor(name, cx);
        cx.read(|cx| editor.read(cx).text().to_string())
    }

    pub fn is_modified(&self, name: &str, cx: &TestAppContext) -> bool {
        let document = self.document(name, cx);
        cx.read(|cx| document.read(cx).is_modified())
    }

    /// Edits an editor as the user does, through its handler of the input.
    pub fn edit(
        &self,
        name: &str,
        f: impl FnOnce(&mut EditorState, &mut Window, &mut gpui_kit::Context<EditorState>),
        cx: &mut TestAppContext,
    ) {
        let editor = self.editor(name, cx);
        self.update(cx, |window, cx| {
            editor.update(cx, |editor, cx| f(editor, window, cx))
        });
        self.settle(cx);
    }

    /// Brings the document to the front, puts the caret after `marker`, which the text has once, and types
    /// there.
    pub fn type_after(&self, name: &str, marker: &str, text: &str, cx: &mut TestAppContext) {
        self.open_file(name, cx);
        let at = self.offset_after(name, marker, cx);
        self.edit(
            name,
            |editor, _, cx| editor.set_selected_range(at..at, cx),
            cx,
        );
        self.type_text(text, cx);
    }

    pub fn offset_after(&self, name: &str, marker: &str, cx: &TestAppContext) -> usize {
        let text = self.text(name, cx);
        let mut found = text.match_indices(marker);
        let (at, _) = found
            .next()
            .unwrap_or_else(|| panic!("no {marker:?} in {text:?}"));
        assert!(found.next().is_none(), "{marker:?} twice in {text:?}");
        at + marker.len()
    }

    /// Types into the editor that has the focus.
    pub fn type_text(&self, text: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.input(text, cx));
        self.settle(cx);
    }

    pub fn press(&self, keys: &str, cx: &mut TestAppContext) {
        for key in keys.split(' ') {
            self.update(cx, |window, cx| window.press(key, cx));
            self.settle(cx);
        }
    }

    /// Runs a command of the editor without arguments, as a key would.
    pub fn command(&self, command: &str, cx: &mut TestAppContext) {
        self.run(command, Vec::new(), cx).unwrap();
    }

    /// What the plugin heard since the last time.
    pub fn take(&self) -> Vec<Heard> {
        std::mem::take(&mut self.heard.0.lock().unwrap())
    }

    /// Only the events of documents.
    pub fn take_documents(&self) -> Vec<DocumentEvent> {
        let heard = self.take().into_iter();
        let documents = heard.filter_map(|heard| match heard {
            Heard::Document(event) => Some(event),
            Heard::Project(_) => None,
        });
        documents.collect()
    }

    pub fn set_autosave(&self, autosave: bool, cx: &mut TestAppContext) {
        let call = self
            .settings
            .set(
                webcyclone_core::SettingsLayer::User,
                "editor.autosave",
                autosave,
            )
            .unwrap();
        result(call, cx).unwrap();
        assert_eq!(
            self.settings.get("editor.autosave".into()),
            Ok(Value::Boolean(autosave))
        );
    }

    /// The text of an open document as plugins see it.
    pub fn snapshot(&self, name: &str) -> String {
        self.documents.text(name.into()).expect("it is open").text
    }

    pub fn has_element(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
        self.update(cx, |window, _| {
            window.try_find(SharedString::from(id)).is_some()
        })
    }

    /// The label of an element, if it is there.
    pub fn label(&self, id: &'static str, cx: &mut TestAppContext) -> Option<String> {
        self.update(cx, |window, _| {
            let element = window.try_find(SharedString::from(id))?;
            Some(element.label().unwrap_or_default().to_owned())
        })
    }

    pub fn click(&self, id: &'static str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.click(SharedString::from(id), cx));
        self.settle(cx);
    }

    /// The selection of the editor of a document as positions of the contract.
    pub fn active_selection(&self) -> Option<(String, Range, Position)> {
        let active = self.documents.active()?;
        Some((active.path, active.selection, active.caret))
    }

    pub fn messages(&self, cx: &mut TestAppContext) -> Vec<String> {
        let messages = self.update(cx, |window, _| window.find_all(webcyclone_ui::MESSAGE_ID));
        let texts = messages.iter().map(|message| message.label().unwrap());
        texts.map(str::to_owned).collect()
    }
}

/// What a future that runs elsewhere made of it, after everything ran.
pub fn result<T: Send + 'static>(
    future: impl Future<Output = T> + Send + 'static,
    cx: &mut TestAppContext,
) -> T {
    let result = Arc::new(Mutex::new(None));
    let sent = result.clone();
    let task = cx.executor().spawn(async move {
        *sent.lock().unwrap() = Some(future.await);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    drop(task);
    let result = result.lock().unwrap().take();
    result.expect("the call ended")
}
