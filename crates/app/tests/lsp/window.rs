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
    App, AppContext as _, Entity, Focusable as _, Modifiers, MouseButton, Pixels, Point, Role,
    TestAppContext, Window,
    component::input::EditorState,
    px,
    test::{ElementSnapshot, TestEventExt as _, TestWindowExt as _},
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
            HoverText, LanguageProvider, LineMark, Location, Place, RenameAnswer, RenameCheck,
            SignatureHelp, SignatureReason, Target,
        },
        text::{Position, Range, TextEdit},
        texts::Label,
    },
    testing,
};
use webcyclone_editor::{Assist, Document, LineMarks, assist_of};

/// What `register_plugins` of the next start registers: a function pointer cannot take anything along.
type Register = Box<dyn FnOnce(&Registry, &Host) -> Vec<ApiError>>;

thread_local! {
    static PLUGINS: RefCell<Option<Register>> = RefCell::default();
}

/// Every built-in plugin of the build, the ones with views of their own too; the views are not used here.
pub fn built_in(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    errors.extend(webcyclone_app::register_builtin_views(registry, host).errors);
    errors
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
            // The ones with views of their own too (`git`, docs/decisions/0052): `register` has them or not.
            register_plugins_with_views: |_, _| webcyclone_app::RegisteredViews::default(),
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

    /// The marks of inheritance of the tab of a document (NAV-8).
    pub fn line_marks(&self, path: &str) -> Entity<LineMarks> {
        let tab = self.read(|cx| self.app.tabs.read(cx).tab(path).cloned());
        let tab = tab.unwrap_or_else(|| panic!("{path} has a tab"));
        self.read(|cx| tab.read(cx).line_marks().clone())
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

    /// Where the text after the first `marker` of a document is drawn in the window: the middle of its line,
    /// a pixel into the next character. The caret goes there to be measured, then to the start of the text.
    pub fn point_after(&self, path: &str, marker: &str) -> Point<Pixels> {
        self.caret_after(path, marker);
        let editor = self.editor(path);
        let at = self.read(|cx| {
            let geometry = editor.read(cx).prepaint_caret_geometry().expect("drawn");
            let caret = geometry.cursor_bounds();
            let top = caret.origin.y + geometry.scroll_offset().y;
            Point::new(caret.origin.x + px(1.), top + geometry.line_height() / 2.)
        });
        self.update(|_, cx| {
            editor.update(cx, |editor, cx| editor.set_selected_range(0..0, cx));
        });
        self.settle();
        at
    }

    /// A click of the left button with the modifiers held, as the hand does it: the modifiers go down, the
    /// pointer comes (the editor asks what is under it while Cmd is held: `hover` waits for that), the
    /// button goes down and up, the modifiers go up.
    pub fn click_with(&self, at: Point<Pixels>, modifiers: Modifiers, hover: impl Fn(&Self)) {
        self.update(|window, cx| window.change_modifiers(modifiers, cx));
        self.update(|window, cx| window.pointer_move(at, None, cx));
        self.settle();
        hover(self);
        self.update(|window, cx| {
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
        self.update(|window, cx| window.change_modifiers(Modifiers::default(), cx));
        self.settle();
    }

    /// The carets of a document.
    pub fn carets(&self, path: &str) -> usize {
        let editor = self.editor(path);
        self.read(|cx| editor.read(cx).selected_ranges().len())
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

    /// Like [`Running::wait_until`] for what waits for a timer too, such as the pause before the
    /// diagnostics are asked: the clock of the test goes twice as fast as the real one.
    pub fn wait_with_the_clock(&self, what: &str, condition: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.advance(Duration::from_millis(20));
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

    /// The rows of a tool window that is shown, as they are drawn.
    pub fn rows(&self, id: &str) -> Option<Vec<String>> {
        let rows = self.row_elements(id)?;
        let labels = rows
            .iter()
            .map(|row| row.label().unwrap_or_default().to_owned());
        Some(labels.collect())
    }

    fn row_elements(&self, id: &str) -> Option<Vec<ElementSnapshot>> {
        let id = webcyclone_ui::tool_window_element_id(id);
        self.update(|window, _| {
            window
                .try_find(id.clone())
                .filter(|panel| panel.visible())?;
            Some(window.within(id).find_all_by_role(Role::TreeItem))
        })
    }

    /// The selected row of a tool window that is shown, if it is drawn and in sight.
    pub fn selected_row(&self, id: &str) -> Option<String> {
        let rows = self.row_elements(id)?;
        let row = rows.iter().find(|row| row.selected() == Some(true))?;
        row.visible()
            .then(|| row.label().unwrap_or_default().to_owned())
    }

    /// The children of a node of a tool window, as the core asks its plugin; `None` is the top level.
    pub fn tree(&self, window_id: &str, parent: Option<&str>) -> Vec<String> {
        let runtime =
            self.read(|cx| webcyclone_ui::GpuiRuntime::new(cx.background_executor().clone()));
        let calls = webcyclone_core::Calls::new(self.app.registry.clone(), Arc::new(runtime));
        let call = calls.tree_children(window_id, parent).unwrap();
        let slot = Arc::new(Mutex::new(None));
        let sent = slot.clone();
        let executor = self.cx.borrow().executor();
        executor
            .spawn(async move {
                *sent.lock().unwrap() = Some(call.await);
            })
            .detach();
        self.wait_until("the children", |_| slot.lock().unwrap().is_some());
        let nodes = slot.lock().unwrap().take().unwrap().unwrap();
        let data = nodes.into_iter().map(|node| match node.label {
            Label::Data(label) => label,
            Label::Message(message) => message.key,
        });
        data.collect()
    }

    /// A double tap of a modifier, `shift shift` (docs/decisions/0026): pressed and released twice.
    pub fn tap_twice(&self, modifier: &str) {
        let pressed = gpui_kit::Modifiers {
            shift: modifier == "shift",
            control: modifier == "ctrl",
            alt: modifier == "alt",
            platform: modifier == "cmd",
            function: false,
        };
        for _ in 0..2 {
            for modifiers in [pressed, gpui_kit::Modifiers::default()] {
                self.update(|window, cx| window.change_modifiers(modifiers, cx));
                self.settle();
                self.advance(Duration::from_millis(50));
            }
        }
    }

    /// The gray texts after the labels of the rows of a tool window, in their order.
    pub fn details(&self, window_id: &str) -> Vec<String> {
        let id = webcyclone_ui::tool_window_element_id(window_id);
        self.update(|window, _| {
            let details = window.within(id).find_all(webcyclone_ui::DETAIL_ID);
            let details = details.into_iter();
            details
                .map(|detail| detail.label().unwrap_or_default().to_owned())
                .collect()
        })
    }

    /// Clicks a row of a tool window `clicks` times: two open what it is.
    pub fn click_row(&self, window_id: &str, label: &str, clicks: usize) {
        let rows = self.row_elements(window_id).expect("the window is shown");
        let row = rows.into_iter().find(|row| row.label() == Some(label));
        let row = row.unwrap_or_else(|| panic!("{label}")).bounds().center();
        let id = webcyclone_ui::tool_window_element_id(window_id);
        self.update(|window, cx| {
            let at = row - window.find(id.clone()).bounds().origin;
            let options = gpui_kit::test::ClickOptions::new();
            let options = options.with_offset(at).with_count(clicks);
            window.click_with_options(id, options, cx);
        });
        self.settle();
    }

    /// Publishes diagnostics as the provider of the test.
    pub fn publish(
        &self,
        path: &str,
        version: Option<u32>,
        found: Vec<webcyclone_core::api::diagnostics::Diagnostic>,
    ) {
        use webcyclone_core::api::diagnostics::Diagnostics as _;
        let store = &self.app.services.diagnostics;
        store
            .publish(PROVIDER.into(), path.into(), version, found)
            .unwrap();
        self.settle();
    }

    /// The text of the line the caret is on, and the column of the caret in it in characters.
    /// The name of the document in front.
    pub fn active(&self) -> Option<String> {
        self.read(|cx| {
            let document = self.app.tabs.read(cx).active_document()?;
            Some(document.read(cx).name().to_owned())
        })
    }

    pub fn caret_line(&self, path: &str) -> (String, usize) {
        let editor = self.editor(path);
        self.read(|cx| {
            let editor = editor.read(cx);
            let text = editor.text().to_string();
            let caret = editor.cursor();
            let start = text[..caret].rfind('\n').map_or(0, |at| at + 1);
            let end = text[caret..].find('\n').map_or(text.len(), |at| caret + at);
            (
                text[start..end].to_owned(),
                text[start..caret].chars().count(),
            )
        })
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
    /// Step 7: the places of a name, the check and the edits of a new name, the code actions and their
    /// edits, the formatting or the error of it.
    pub locations: Mutex<Vec<Location>>,
    /// The places of one target, `declaration`, `implementation`, `typedefinition`, `usages`, instead of
    /// `locations`.
    pub located: Mutex<std::collections::HashMap<String, Vec<Location>>>,
    pub rename_check: Mutex<Option<RenameCheck>>,
    pub renamed: Mutex<Option<RenameAnswer>>,
    pub actions: Mutex<Vec<CodeAction>>,
    pub action_edits: Mutex<Vec<DocumentEdits>>,
    pub formatted: Mutex<Option<Result<Vec<TextEdit>, String>>>,
    /// The symbols of every document (Go to Super Method asks for them).
    pub symbols: Mutex<Vec<DocumentSymbol>>,
    /// NAV-8: the marks of the lines, `Some` when the provider has the feature (read when it is registered);
    /// the questions about them are written in `marks_log` (`line-marks 0-49 v1`, `cancelled line-marks`)
    /// and wait while `marks_hang` is set.
    pub marks: Mutex<Option<Vec<LineMark>>>,
    pub marks_log: Mutex<Vec<String>>,
    pub marks_hang: AtomicBool,
    /// The questions are not answered.
    pub hangs: AtomicBool,
    /// The questions wait for [`Fake::release`]; `Some` while held, with the ones that wait.
    held: Mutex<Option<Vec<std::task::Waker>>>,
}

impl Fake {
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    pub fn take_marks_log(&self) -> Vec<String> {
        std::mem::take(&mut self.marks_log.lock().unwrap())
    }

    fn note(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }

    /// The next questions wait until [`Fake::release`]: a provider that is slow, such as a server that
    /// starts or loads the project.
    pub fn hold(&self) {
        *self.held.lock().unwrap() = Some(Vec::new());
    }

    /// The questions that wait are answered.
    pub fn release(&self) {
        let waiting = self.held.lock().unwrap().take();
        waiting
            .into_iter()
            .flatten()
            .for_each(std::task::Waker::wake);
    }

    /// Answers, or hangs until the call is dropped, which is written down.
    async fn answer<T>(&self, kind: &str, answer: impl FnOnce() -> T) -> T {
        if self.hangs.load(Ordering::SeqCst) {
            let _guard = Noted(self, format!("cancelled {kind}"));
            std::future::pending::<()>().await;
        }
        std::future::poll_fn(|cx| match self.held.lock().unwrap().as_mut() {
            Some(waiting) => {
                waiting.push(cx.waker().clone());
                std::task::Poll::Pending
            }
            None => std::task::Poll::Ready(()),
        })
        .await;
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
    let marks = fake.marks.lock().unwrap().is_some();
    let mut provider = LanguageProvider {
        id: PROVIDER.into(),
        languages: vec!["typescript".into()],
        features: vec![
            Feature::Completion,
            Feature::Hover,
            Feature::Signatures,
            Feature::Declaration,
            Feature::Implementation,
            Feature::TypeDefinition,
            Feature::Usages,
            Feature::Rename,
            Feature::CodeActions,
            Feature::Formatting,
            Feature::DocumentSymbols,
        ],
        completion_triggers: vec![".".into()],
        signature_triggers: vec!["(".into(), ",".into()],
    };
    if marks {
        provider.features.push(Feature::LineMarks);
    }
    let mut plugin = Plugin {
        handlers: Handlers {
            language_handler: Some(Arc::new(FakeHandler(fake))),
            ..Handlers::default()
        },
        ..testing::plugin("fake", vec![provider.into()])
    };
    // The tooltips of the marks: `Message::new("mark").with("text", …)`.
    plugin.manifest.strings[0]
        .toml
        .push_str("\nmark = \"%{text}\"\n");
    plugin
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
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async move {
            let what = format!("{target:?}").to_lowercase();
            let version = place.document.version;
            self.0
                .note(format!("locate {what} {} v{version}", at(place.position)));
            let of_target = self.0.located.lock().unwrap().get(&what).cloned();
            let locations = of_target.unwrap_or_else(|| self.0.locations.lock().unwrap().clone());
            self.0.answer("locate", move || Ok(locations)).await
        })
    }

    fn prepare_rename(
        &self,
        _: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(async move {
            self.0
                .note(format!("prepare-rename {}", at(place.position)));
            let check = self.0.rename_check.lock().unwrap().clone();
            self.0.answer("prepare-rename", move || Ok(check)).await
        })
    }

    fn rename(
        &self,
        _: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async move {
            self.0
                .note(format!("rename {} to {new_name}", at(place.position)));
            let answer = self.0.renamed.lock().unwrap().clone();
            let answer = answer.unwrap_or(RenameAnswer::Edits(Vec::new()));
            self.0.answer("rename", move || Ok(answer)).await
        })
    }

    fn code_actions(
        &self,
        _: String,
        _: DocumentRecord,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            let kind = kind.map_or("any".to_owned(), |kind| format!("{kind:?}"));
            self.0.note(format!(
                "code-actions {}-{} {kind}",
                at(range.start),
                at(range.end)
            ));
            let actions = self.0.actions.lock().unwrap().clone();
            self.0.answer("code-actions", move || Ok(actions)).await
        })
    }

    fn resolve_code_action(
        &self,
        _: String,
        _: DocumentRecord,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            self.0.note(format!("resolve-action {data}"));
            let edits = self.0.action_edits.lock().unwrap().clone();
            self.0.answer("resolve-action", move || Ok(edits)).await
        })
    }

    fn format(
        &self,
        _: String,
        document: DocumentRecord,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async move {
            self.0.note(format!("format v{}", document.version));
            let formatted = self.0.formatted.lock().unwrap().clone();
            let answer = move || match formatted {
                Some(Ok(edits)) => Ok(Some(edits)),
                Some(Err(reason)) => Err(ApiError {
                    code: "fake.format-failed".into(),
                    place: "plugin fake".into(),
                    message: reason,
                    expected: "a document that formats".into(),
                    fix: "correct it".into(),
                    source: None,
                }),
                None => Ok(None),
            };
            self.0.answer("format", answer).await
        })
    }

    fn document_symbols(
        &self,
        _: String,
        _: DocumentRecord,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        let symbols = self.0.symbols.lock().unwrap().clone();
        Box::pin(async move { Ok(symbols) })
    }

    /// The marks of `marks` whose names start in the lines.
    fn line_marks(
        &self,
        _: String,
        document: DocumentRecord,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        Box::pin(async move {
            let asked = format!(
                "line-marks {}-{} v{}",
                lines.start.line, lines.end.line, document.version
            );
            self.0.marks_log.lock().unwrap().push(asked);
            if self.0.marks_hang.load(Ordering::SeqCst) {
                let _guard = MarksCancelled(&self.0);
                std::future::pending::<()>().await;
            }
            let marks = self.0.marks.lock().unwrap().clone().unwrap_or_default();
            let marks = marks
                .into_iter()
                .filter(|mark| lines.start <= mark.name.start && mark.name.start < lines.end);
            Ok(marks.collect())
        })
    }
}

struct MarksCancelled<'a>(&'a Fake);

impl Drop for MarksCancelled<'_> {
    fn drop(&mut self) {
        let cancelled = "cancelled line-marks".to_owned();
        self.0.marks_log.lock().unwrap().push(cancelled);
    }
}
