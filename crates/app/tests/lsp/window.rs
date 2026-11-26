//! The whole application in a headless window, with the plugins a test chooses: a provider of a language
//! that the test plays, or the plugin `lsp` with a server in memory or a real one.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, TestAppContext, Window,
    component::input::EditorState, test::TestWindowExt as _,
};
use tempfile::TempDir;
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        commands::{Argument, Commands as _},
        documents::{Document as DocumentRecord, DocumentEdits},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
            HoverText, LanguageProvider, Location, Place, RenameAnswer, RenameCheck, SignatureHelp,
            SignatureReason, Target,
        },
        text::{Position, Range, TextEdit},
    },
    testing,
};
use webcyclone_editor::{Assist, Document, assist_of};

/// What `register_plugins` of the next start registers: a function pointer cannot take anything along.
type Register = Box<dyn FnOnce(&Registry, &Host) -> Vec<ApiError>>;

thread_local! {
    static PLUGINS: RefCell<Option<Register>> = RefCell::default();
}

fn registered(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let register = PLUGINS.with(|plugins| plugins.borrow_mut().take());
    register
        .map(|register| register(registry, host))
        .unwrap_or_default()
}

/// The tests do not use the network, except the ones that say so.
pub struct NoNetwork;

impl webcyclone_core::Fetch for NoNetwork {
    fn fetch(&self, url: &str, _: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
        Err(format!("the test does not download {url}"))
    }

    fn refuses(&self, url: &str) -> Option<String> {
        Some(format!("the test does not download {url}"))
    }
}

pub struct Running {
    pub app: Application,
    pub cx: RefCell<TestAppContext>,
    pub root: PathBuf,
    _project: TempDir,
    _config: TempDir,
    quits: Rc<Cell<usize>>,
}

impl Running {
    /// The project has the files; `register` registers the plugins instead of the built-in ones.
    pub fn start(
        files: &[(&str, &str)],
        before: impl FnOnce(&Path, &Path),
        register: impl FnOnce(&Registry, &Host) -> Vec<ApiError> + 'static,
        cx: &TestAppContext,
    ) -> Self {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let config = tempfile::tempdir().unwrap();
        before(&root, config.path());
        PLUGINS.with(|plugins| *plugins.borrow_mut() = Some(Box::new(register)));
        let startup = Startup {
            paths: Ok(Paths::new(config.path())),
            fetch: Arc::new(NoNetwork),
            watch_the_disk: false,
            open_file: Rc::new(|_, _, _| {}),
            register_plugins: registered,
            ..Startup::new(root.clone())
        };
        let cx = cx.new_app();
        let quits = Rc::new(Cell::new(0));
        let counted = quits.clone();
        let app = cx.update(|cx| start(startup, move |_| counted.set(counted.get() + 1), cx));
        let running = Self {
            app: app.expect("the application starts"),
            cx: RefCell::new(cx),
            root,
            _project: project,
            _config: config,
            quits,
        };
        running.settle();
        running
    }

    pub fn settle(&self) {
        for _ in 0..2 {
            self.cx.borrow().run_until_parked();
            self.update(|window, cx| window.render_frame(cx));
        }
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let mut cx = self.cx.borrow_mut();
        cx.update_window(self.app.window, |_, window, cx| update(window, cx))
            .expect("the window is open")
    }

    pub fn read<R>(&self, read: impl FnOnce(&App) -> R) -> R {
        self.cx.borrow().read(read)
    }

    pub fn press(&self, keys: &str) {
        for key in keys.split(' ') {
            self.update(|window, cx| window.press(key, cx));
        }
        self.settle();
    }

    pub fn shortcut(&self, command: &str) -> String {
        let keymap = self.app.keymap.keymap();
        let keys = keymap.shortcuts(command);
        keys.first()
            .unwrap_or_else(|| panic!("{command} has no shortcut"))
            .to_string()
    }

    pub fn type_text(&self, text: &str) {
        self.update(|window, cx| window.input(text, cx));
        self.settle();
    }

    pub fn execute(&self, command: &str, args: Vec<Argument>) {
        self.app.runner.execute(command.into(), args).unwrap();
        self.settle();
    }

    pub fn open_file(&self, path: &str) {
        self.execute("editor.open-file", vec![Argument::new("path", path)]);
    }

    pub fn document(&self, path: &str) -> Entity<Document> {
        let document = self.read(|cx| self.app.tabs.read(cx).document(path).cloned());
        document.unwrap_or_else(|| panic!("{path} is open"))
    }

    pub fn editor(&self, path: &str) -> Entity<EditorState> {
        let document = self.document(path);
        self.read(|cx| document.read(cx).editor().clone())
    }

    pub fn assist(&self, path: &str) -> Entity<Assist> {
        let document = self.document(path);
        let assist = self.read(|cx| assist_of(&document, cx));
        assist.expect("the tab made its assistant")
    }

    pub fn text(&self, path: &str) -> String {
        let editor = self.editor(path);
        self.read(|cx| editor.read(cx).text().to_string())
    }

    pub fn record(&self, path: &str) -> DocumentRecord {
        let open = self.app.documents_record(path);
        open.unwrap_or_else(|| panic!("{path} is open"))
    }

    /// Puts the caret after the first `marker` of the text of the editor.
    pub fn caret_after(&self, path: &str, marker: &str) {
        let text = self.text(path);
        let at = text
            .find(marker)
            .unwrap_or_else(|| panic!("{marker:?} in {text:?}"))
            + marker.len();
        let editor = self.editor(path);
        self.update(|window, cx| {
            editor.update(cx, |editor, cx| editor.set_selected_range(at..at, cx));
            window.focus(&editor.read(cx).focus_handle(cx), cx);
        });
        self.settle();
    }

    pub fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap()
    }

    /// Waits on the real clock: for the tests with real processes.
    pub fn wait_until(&self, what: &str, condition: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.settle();
            if condition(self) {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: not in 30 s");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn advance(&self, duration: Duration) {
        self.cx.borrow().executor().advance_clock(duration);
        self.settle();
    }

    pub fn status(&self) -> Vec<String> {
        let items = self.app.services.status_items.items("en").into_iter();
        items.map(|item| item.text).collect()
    }

    pub fn notifications(&self) -> Vec<String> {
        let shown = self.app.services.notifications.shown("en").into_iter();
        shown.map(|shown| shown.id).collect()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.cx.borrow().quit();
        }
        let _ = self.quits.get();
    }
}

/// What the application gives the tests that is not a part of its own interface.
pub trait DocumentsOfApplication {
    fn documents_record(&self, path: &str) -> Option<DocumentRecord>;
}

impl DocumentsOfApplication for Application {
    fn documents_record(&self, path: &str) -> Option<DocumentRecord> {
        use webcyclone_core::api::documents::Documents as _;
        let open = self.documents.open_documents().into_iter();
        open.into_iter().find(|document| document.path == path)
    }
}

// A provider of TypeScript that the test plays.

pub const PROVIDER: &str = "fake.typescript";

#[derive(Default)]
pub struct Fake {
    /// The questions, as `complete 2:5 . v7`, `resolve data`, `hover 1:6`, `signatures 1:6 typed (`, and
    /// `cancelled complete` when the core dropped one.
    pub log: Mutex<Vec<String>>,
    pub completion: Mutex<Option<CompletionList>>,
    pub details: Mutex<Option<CompletionDetails>>,
    pub hover: Mutex<Option<HoverText>>,
    pub signature: Mutex<Option<SignatureHelp>>,
    /// The questions are not answered.
    pub hangs: AtomicBool,
}

impl Fake {
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    fn note(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }

    /// Answers, or hangs until the call is dropped, which is written down.
    async fn answer<T>(&self, kind: &str, answer: impl FnOnce() -> T) -> T {
        if self.hangs.load(Ordering::SeqCst) {
            let _guard = Noted(self, format!("cancelled {kind}"));
            std::future::pending::<()>().await;
        }
        answer()
    }
}

struct Noted<'a>(&'a Fake, String);

impl Drop for Noted<'_> {
    fn drop(&mut self) {
        self.0.note(std::mem::take(&mut self.1));
    }
}

/// The plugin of the provider: TypeScript, with `.` for completions and `(` and `,` for signatures.
pub fn fake_plugin(fake: Arc<Fake>) -> Plugin {
    let provider = LanguageProvider {
        id: PROVIDER.into(),
        languages: vec!["typescript".into()],
        features: vec![Feature::Completion, Feature::Hover, Feature::Signatures],
        completion_triggers: vec![".".into()],
        signature_triggers: vec!["(".into(), ",".into()],
    };
    Plugin {
        handlers: Handlers {
            language_handler: Some(Arc::new(FakeHandler(fake))),
            ..Handlers::default()
        },
        ..testing::plugin("fake", vec![provider.into()])
    }
}

/// Registers the provider of the test, nothing else.
pub fn with_fake(fake: Arc<Fake>) -> impl FnOnce(&Registry, &Host) -> Vec<ApiError> {
    move |registry, _| {
        registry
            .register(fake_plugin(fake), TrustLevel::BuiltIn)
            .err()
            .into_iter()
            .collect()
    }
}

struct FakeHandler(Arc<Fake>);

fn at(position: Position) -> String {
    format!("{}:{}", position.line, position.character)
}

impl LanguageHandler for FakeHandler {
    fn complete(
        &self,
        _: String,
        place: Place,
        trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async move {
            let trigger = trigger.unwrap_or_else(|| "-".into());
            self.0.note(format!(
                "complete {} {trigger} v{}",
                at(place.position),
                place.document.version
            ));
            let list = self.0.completion.lock().unwrap().clone();
            self.0
                .answer("complete", move || {
                    Ok(list.unwrap_or(CompletionList {
                        items: Vec::new(),
                        incomplete: false,
                    }))
                })
                .await
        })
    }

    fn resolve_completion(
        &self,
        _: String,
        document: DocumentRecord,
        data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        Box::pin(async move {
            self.0.note(format!("resolve {data} v{}", document.version));
            let details = self.0.details.lock().unwrap().clone();
            let empty = CompletionDetails {
                detail: None,
                documentation: None,
                additional_edits: Vec::new(),
            };
            self.0
                .answer("resolve", move || Ok(details.unwrap_or(empty)))
                .await
        })
    }

    fn hover(&self, _: String, place: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(async move {
            self.0.note(format!("hover {}", at(place.position)));
            let hover = self.0.hover.lock().unwrap().clone();
            self.0.answer("hover", move || Ok(hover)).await
        })
    }

    fn signatures(
        &self,
        _: String,
        place: Place,
        reason: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        Box::pin(async move {
            let reason = match reason {
                SignatureReason::Asked => "asked".to_owned(),
                SignatureReason::Typed(character) => format!("typed {character}"),
                SignatureReason::Moved => "moved".to_owned(),
            };
            self.0
                .note(format!("signatures {} {reason}", at(place.position)));
            let help = self.0.signature.lock().unwrap().clone();
            self.0.answer("signatures", move || Ok(help)).await
        })
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(async { Ok(None) })
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async { Ok(RenameAnswer::Edits(Vec::new())) })
    }

    fn code_actions(
        &self,
        _: String,
        _: DocumentRecord,
        _: Range,
        _: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn resolve_code_action(
        &self,
        _: String,
        _: DocumentRecord,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn format(
        &self,
        _: String,
        _: DocumentRecord,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async { Ok(None) })
    }

    fn document_symbols(
        &self,
        _: String,
        _: DocumentRecord,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}
