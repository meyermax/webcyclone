//! NAV-7 and UI-2: File Structure and the tool window Structure in the application put together, with a
//! language provider of the test that reads the symbols out of the text. A real one is the plugin LSP of
//! step 7; how to check the two with it: `docs/plans/stage-2/report-step-9.md`.

use std::{
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        documents::{Document, DocumentEdits, Documents},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
            HoverText, LanguageProvider, LineMark, Location, Place, RenameAnswer, RenameCheck,
            SignatureHelp, SignatureReason, SymbolKind, Target,
        },
        manifest::{Manifest, StringResource},
        positions,
        text::{Position, Range, TextEdit},
        tool_windows::ToolWindow,
    },
};
use webcyclone_ui::navigation::{
    BACK, FILE_STRUCTURE, FILE_STRUCTURE_ID, FILE_STRUCTURE_NOTE_ID, STRUCTURE, SYMBOL_NAME_ID,
    TOGGLE_STRUCTURE, inspect::StructureState,
};

use crate::support::{FILE, HAS_LSP, OTHER_FILE, Profile, Running};

const MENU: &str = "\
class Меню {
  открыть() {
    const items = 1;
  }
  close() {
  }
}
function main() {
}
";

const OTHER: &str = "\
interface Shape {
}
const width = 2;
";

fn project() -> Rc<Profile> {
    let profile = Profile::new();
    std::fs::write(profile.project().join(FILE), MENU).unwrap();
    std::fs::write(profile.project().join(OTHER_FILE), OTHER).unwrap();
    profile
}

/// What the provider of the test was asked and what became of it.
#[derive(Clone, Default)]
struct Asked {
    /// The path and the version of each request.
    requests: Arc<Mutex<Vec<(String, u32)>>>,
    /// Requests that were dropped before they answered.
    dropped: Arc<AtomicUsize>,
}

impl Asked {
    fn requests(&self) -> Vec<(String, u32)> {
        self.requests.lock().unwrap().clone()
    }

    fn dropped(&self) -> usize {
        self.dropped.load(Ordering::SeqCst)
    }
}

/// A language provider that finds `class`, `interface`, `function`, `const` and methods by the start of a
/// line; two spaces are a level. With `held`, an answer waits until the test sends something.
struct Symbols {
    documents: Arc<dyn Documents>,
    asked: Asked,
    held: Option<async_channel::Receiver<()>>,
}

/// Counts the requests that end without an answer.
struct Answering {
    dropped: Arc<AtomicUsize>,
    answered: bool,
}

impl Drop for Answering {
    fn drop(&mut self) {
        if !self.answered {
            self.dropped.fetch_add(1, Ordering::SeqCst);
        }
    }
}

fn symbols_of(text: &str) -> Vec<DocumentSymbol> {
    let lines: Vec<&str> = text.lines().collect();
    let mut symbols = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let (kind, rest) = match trimmed.split_once(' ') {
            Some(("class", rest)) => (SymbolKind::Class, rest),
            Some(("interface", rest)) => (SymbolKind::Interface, rest),
            Some(("function", rest)) => (SymbolKind::Function, rest),
            Some(("const", rest)) => (SymbolKind::Constant, rest),
            _ if indent > 0 && trimmed.contains("() {") => (SymbolKind::Method, trimmed),
            _ => continue,
        };
        let name: String = rest
            .chars()
            .take_while(|character| character.is_alphanumeric() || *character == '_')
            .collect();
        let start = positions::utf16_len(&line[..line.len() - rest.len()]);
        let end_line = lines[number + 1..]
            .iter()
            .position(|later| {
                later.len() - later.trim_start().len() == indent
                    && later.trim_start().starts_with('}')
            })
            .map_or(number, |found| number + 1 + found);
        let line_number = number as u32;
        let end = Position::new(end_line as u32, positions::utf16_len(lines[end_line]));
        let selection = Position::new(line_number, start);
        symbols.push(DocumentSymbol {
            detail: (kind == SymbolKind::Method).then(|| "(): void".to_owned()),
            depth: (indent / 2) as u32,
            range: Range::new(Position::new(line_number, indent as u32), end),
            selection: Range::new(
                selection,
                Position::new(line_number, start + positions::utf16_len(&name)),
            ),
            name,
            kind,
        });
    }
    symbols
}

fn refused<T: Send + 'static>() -> BoxFuture<'static, Result<T, ApiError>> {
    Box::pin(std::future::ready(Err(ApiError {
        code: "test.unexpected".into(),
        place: "test".into(),
        message: "the provider has only symbols".into(),
        expected: String::new(),
        fix: String::new(),
        source: None,
    })))
}

impl LanguageHandler for Symbols {
    fn complete(
        &self,
        _: String,
        _: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        refused()
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        refused()
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        refused()
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        refused()
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        refused()
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        refused()
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        refused()
    }

    fn code_actions(
        &self,
        _: String,
        _: Document,
        _: Range,
        _: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        refused()
    }

    fn resolve_code_action(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        refused()
    }

    fn format(
        &self,
        _: String,
        _: Document,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        refused()
    }

    fn document_symbols(
        &self,
        _: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        let asked = (document.path.clone(), document.version);
        self.asked.requests.lock().unwrap().push(asked);
        let text = self.documents.text(document.path).map(|text| text.text);
        let held = self.held.clone();
        let answering = Answering {
            dropped: self.asked.dropped.clone(),
            answered: false,
        };
        Box::pin(async move {
            // The whole of it, so that it is dropped with the future.
            let mut answering = answering;
            if let Some(held) = held {
                let _ = held.recv().await;
            }
            answering.answered = true;
            Ok(symbols_of(&text.unwrap_or_default()))
        })
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        refused()
    }
}

impl Running {
    /// Registers the provider of the test; with `held`, its answers wait for the test.
    fn provide_symbols(&self, held: Option<async_channel::Receiver<()>>) -> Asked {
        let asked = Asked::default();
        let handler = Symbols {
            documents: Arc::new(self.app.documents.clone()),
            asked: asked.clone(),
            held,
        };
        let plugin = Plugin {
            manifest: Manifest {
                id: "symbols".into(),
                name_key: "title".into(),
                version: "0.1.0".into(),
                api_version: "0.4.0".into(),
                strings: vec![StringResource {
                    locale: "en".into(),
                    toml: "title = \"Symbols\"\n".into(),
                }],
                contributions: vec![
                    LanguageProvider {
                        id: "symbols.typescript".into(),
                        languages: vec!["typescript".into()],
                        features: vec![Feature::DocumentSymbols],
                        completion_triggers: Vec::new(),
                        signature_triggers: Vec::new(),
                    }
                    .into(),
                ],
                implementation: None,
                main: None,
                activation: Vec::new(),
                permissions: None,
            },
            handlers: Handlers {
                language_handler: Some(Arc::new(handler)),
                ..Handlers::default()
            },
        };
        self.app
            .registry
            .register(plugin, TrustLevel::BuiltIn)
            .unwrap();
        self.settle();
        asked
    }

    fn structure(&self) -> StructureState {
        let cx = self.cx.borrow();
        let state = cx.read(webcyclone_ui::navigation::inspect::structure);
        state.expect("the plugin navigation is there")
    }

    /// The rows of File Structure with how deep they are.
    fn file_structure(&self) -> Option<Vec<(usize, String)>> {
        let palette = self.navigation_palette()?;
        let rows = palette.rows.into_iter();
        Some(rows.map(|row| (row.depth, row.label)).collect())
    }

    fn advance(&self, duration: Duration) {
        self.cx.borrow().executor().advance_clock(duration);
        self.settle();
    }

    /// Types in the document in front at a place, as the user does.
    fn type_at(&self, line: u32, character: u32, text: &str) {
        let (path, _) = self.caret().expect("a document is open");
        // The focus goes back to the editor.
        self.open_file(&path);
        self.click_at(line, character);
        self.type_text(text);
    }
}

fn nested(depth: usize, name: &str) -> (usize, String) {
    (depth, name.to_owned())
}

#[gpui_kit::test]
fn nav7_file_structure_shows_the_symbols_indented_by_depth(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.provide_symbols(None);
    running.open_file(FILE);
    running.press_shortcut(FILE_STRUCTURE);
    assert_eq!(
        running.file_structure().expect("the palette is open"),
        [
            nested(0, "Меню"),
            nested(1, "открыть"),
            nested(2, "items"),
            nested(1, "close"),
            nested(0, "main"),
        ]
    );
    let (rows, _) = running.palette_of(FILE_STRUCTURE_ID).unwrap();
    assert_eq!(rows, ["Меню", "открыть", "items", "close", "main"]);
    // Drawn indented: the names of the deeper ones start further right.
    let starts: Vec<f32> = running.update(|window, _| {
        let palette = window.within(FILE_STRUCTURE_ID);
        let names = (0..5usize).map(|row| palette.find((SYMBOL_NAME_ID, row)));
        names
            .map(|name| f32::from(name.bounds().origin.x))
            .collect()
    });
    assert_eq!(starts.len(), 5);
    assert!(starts[0] < starts[1] && starts[1] < starts[2], "{starts:?}");
    assert_eq!(starts[1], starts[3], "{starts:?}");
    assert_eq!(starts[0], starts[4], "{starts:?}");
    assert_eq!(running.note_of(FILE_STRUCTURE_NOTE_ID), None);
}

#[gpui_kit::test]
fn nav7_file_structure_opens_on_the_symbol_with_the_caret(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.provide_symbols(None);
    running.open_file(FILE);
    running.click_at(4, 5);
    running.press_shortcut(FILE_STRUCTURE);
    let (_, highlighted) = running.palette_of(FILE_STRUCTURE_ID).unwrap();
    assert_eq!(highlighted.as_deref(), Some("close"));
    running.press("escape");
    running.click_at(2, 9);
    running.press_shortcut(FILE_STRUCTURE);
    let (_, highlighted) = running.palette_of(FILE_STRUCTURE_ID).unwrap();
    assert_eq!(highlighted.as_deref(), Some("items"), "the deepest one");
}

#[gpui_kit::test]
fn nav7_typing_filters_file_structure(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.provide_symbols(None);
    running.open_file(FILE);
    running.press_shortcut(FILE_STRUCTURE);
    running.type_text("ite");
    assert_eq!(
        running.file_structure().unwrap(),
        [nested(0, "Меню"), nested(1, "открыть"), nested(2, "items")],
        "the match and what it is inside of"
    );
    let (_, highlighted) = running.palette_of(FILE_STRUCTURE_ID).unwrap();
    assert_eq!(
        highlighted.as_deref(),
        Some("items"),
        "the match, not what is around it"
    );
    running.press("backspace backspace backspace");
    running.type_text("от");
    let (_, highlighted) = running.palette_of(FILE_STRUCTURE_ID).unwrap();
    assert_eq!(highlighted.as_deref(), Some("открыть"));
    running.type_text("zz");
    assert_eq!(running.file_structure().unwrap(), []);
    assert_eq!(
        running.note_of(FILE_STRUCTURE_NOTE_ID).as_deref(),
        Some("No symbol matches")
    );
}

#[gpui_kit::test]
fn nav7_enter_in_file_structure_puts_the_caret_on_the_symbol_and_back_returns(
    cx: &mut TestAppContext,
) {
    let running = project().start(cx);
    running.provide_symbols(None);
    running.open_file(FILE);
    running.click_at(7, 3);
    running.press_shortcut(FILE_STRUCTURE);
    running.type_text("close");
    running.press("enter");
    assert!(running.navigation_palette().is_none());
    assert_eq!(
        running.caret(),
        Some((FILE.to_owned(), Position::new(4, 2)))
    );
    assert!(running.context().contains("editor"));
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        Some((FILE.to_owned(), Position::new(7, 3)))
    );
}

#[gpui_kit::test]
fn ar4_file_structure_without_a_provider_says_so(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.open_file(FILE);
    if HAS_LSP {
        // The plugin of step 7 gives the structure of TypeScript; here it has no server to ask.
        running.press_shortcut(FILE_STRUCTURE);
        assert_eq!(
            running.note_of(FILE_STRUCTURE_NOTE_ID).as_deref(),
            Some("Cannot get the structure: the TypeScript language server is not running")
        );
        running.press("escape");
        running.app.registry.unregister("lsp").unwrap();
        running.settle();
    }
    running.press_shortcut(FILE_STRUCTURE);
    assert_eq!(running.file_structure(), Some(Vec::new()));
    assert_eq!(
        running.note_of(FILE_STRUCTURE_NOTE_ID).as_deref(),
        Some("No language plugin gives the structure of typescript files")
    );
    running.press("escape");
    assert!(running.navigation_palette().is_none());
}

/// The palette opens at once, takes what is typed and shows the symbols when they come; a provider that
/// does not answer in the limit of the core gets a clear note.
#[gpui_kit::test]
fn ar4_a_slow_provider_keeps_nothing_waiting(cx: &mut TestAppContext) {
    let running = project().start(cx);
    if HAS_LSP {
        // The provider of the test is the only one: the plugin of step 7 would answer first.
        running.app.registry.unregister("lsp").unwrap();
    }
    let (answer, held) = async_channel::unbounded();
    let asked = running.provide_symbols(Some(held));
    running.open_file(FILE);
    running.press_shortcut(FILE_STRUCTURE);
    assert_eq!(
        running.note_of(FILE_STRUCTURE_NOTE_ID).as_deref(),
        Some("Getting the structure…")
    );
    running.type_text("ma");
    answer.try_send(()).unwrap();
    running.settle();
    assert_eq!(running.file_structure().unwrap(), [nested(0, "main")]);
    running.press("escape");

    running.type_at(8, 0, "// a change\n");
    running.press_shortcut(FILE_STRUCTURE);
    assert!(asked.requests().len() >= 2);
    running.advance(Duration::from_secs(6));
    assert_eq!(
        running.note_of(FILE_STRUCTURE_NOTE_ID).as_deref(),
        Some("The language server did not answer in time")
    );
    assert!(
        asked.dropped() >= 1,
        "the request that timed out is dropped"
    );
    running.press("escape");
    assert!(running.navigation_palette().is_none());
}

#[gpui_kit::test]
fn ui2_the_window_structure_has_its_icon_command_and_shortcut(cx: &mut TestAppContext) {
    let running = project().start(cx);
    let window = running.app.registry.find::<ToolWindow>(STRUCTURE).unwrap();
    assert_eq!(window.plugin.as_str(), "navigation", "a plugin of the core");
    assert_eq!(window.value.icon, Some(Icon::Action(ActionIcon::Structure)));
    assert_eq!(window.value.toggle_command, TOGGLE_STRUCTURE);
    assert!(!window.value.open_at_start);
    assert_eq!(running.shortcut(TOGGLE_STRUCTURE).to_string(), "cmd-7");
    assert_eq!(running.rows(STRUCTURE), None, "hidden at the start");
    running.press_shortcut(TOGGLE_STRUCTURE);
    assert_eq!(
        running.rows(STRUCTURE).unwrap(),
        ["Open a file to see its structure"]
    );
    assert!(running.context().has_value("tool-window", STRUCTURE));
    running.press_shortcut(TOGGLE_STRUCTURE);
    assert_eq!(running.rows(STRUCTURE), None, "hidden again");
}

#[gpui_kit::test]
fn ui2_structure_follows_the_active_tab(cx: &mut TestAppContext) {
    let running = project().start(cx);
    let asked = running.provide_symbols(None);
    running.open_file(FILE);
    running.press_shortcut(TOGGLE_STRUCTURE);
    // A symbol with others inside it starts expanded.
    assert_eq!(
        running.rows(STRUCTURE).unwrap(),
        ["Меню", "открыть", "items", "close", "main"]
    );
    let structure = running.structure();
    assert_eq!(structure.path.as_deref(), Some(FILE));
    assert_eq!(
        structure.symbols,
        ["Меню", " открыть", "  items", " close", "main"]
    );
    running.open_file(OTHER_FILE);
    assert_eq!(running.structure().symbols, ["Shape", "width"]);
    running.focus_tool_window(STRUCTURE);
    assert_eq!(running.rows(STRUCTURE).unwrap(), ["Shape", "width"]);
    let paths: Vec<_> = asked.requests().into_iter().map(|(path, _)| path).collect();
    assert_eq!(
        paths,
        [FILE, OTHER_FILE],
        "once each: the window does not ask again"
    );
    // All closed: nothing to show.
    running.update(|window, cx| {
        let tabs = running.app.tabs.clone();
        for path in [FILE, OTHER_FILE] {
            let document = tabs.read(cx).document(path).unwrap().clone();
            tabs.update(cx, |tabs, cx| tabs.close(document, window, cx));
        }
    });
    running.settle();
    assert_eq!(
        running.structure().note.as_deref(),
        Some("Open a file to see its structure")
    );
}

#[gpui_kit::test]
fn ui2_structure_marks_the_symbol_with_the_caret(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.provide_symbols(None);
    running.open_file(FILE);
    assert_eq!(
        running.structure().symbols,
        [""; 0],
        "nothing is asked before the window is shown"
    );
    running.press_shortcut(TOGGLE_STRUCTURE);
    running.click_at(2, 6);
    assert_eq!(running.structure().with_caret.as_deref(), Some("items"));
    running.click_at(5, 0);
    assert_eq!(running.structure().with_caret.as_deref(), Some("close"));
    running.click_at(8, 0);
    assert_eq!(running.structure().with_caret.as_deref(), Some("main"));
}

/// Edits ask again after a pause; a request that waits or is on its way when the text changes again is
/// dropped, and the answer is the one of the last text.
#[gpui_kit::test]
fn ui2_structure_asks_again_after_a_pause_and_drops_the_request_before(cx: &mut TestAppContext) {
    let running = project().start(cx);
    let (answer, held) = async_channel::unbounded();
    let asked = running.provide_symbols(Some(held));
    running.open_file(FILE);
    running.press_shortcut(TOGGLE_STRUCTURE);
    assert_eq!(running.rows(STRUCTURE).unwrap(), ["Getting the structure…"]);
    answer.try_send(()).unwrap();
    running.settle();
    assert_eq!(asked.requests().len(), 1);
    assert_eq!(running.structure().symbols.len(), 5);
    assert_eq!(running.rows(STRUCTURE).unwrap().len(), 5);

    running.type_at(9, 0, "function a() {\n}\n");
    running.advance(Duration::from_millis(200));
    running.type_text("function b() {\n}\n");
    running.advance(Duration::from_millis(200));
    assert_eq!(
        asked.requests().len(),
        1,
        "the text did not stay as it is for a pause"
    );
    assert_eq!(
        running.structure().symbols.len(),
        5,
        "what was there stays meanwhile"
    );
    running.advance(Duration::from_millis(150));
    let requests = asked.requests();
    assert_eq!(requests.len(), 2, "one for the two edits");
    let version = running.app.documents.text(FILE.into()).unwrap().version;
    assert_eq!(requests[1], (FILE.to_owned(), version), "the last text");

    // While that one is on its way, the text changes once more.
    running.type_text("function c() {\n}\n");
    running.advance(Duration::from_millis(350));
    assert_eq!(asked.requests().len(), 3);
    assert_eq!(asked.dropped(), 1, "the request before is dropped");
    answer.try_send(()).unwrap();
    running.settle();
    assert_eq!(
        running.structure().symbols,
        [
            "Меню",
            " открыть",
            "  items",
            " close",
            "main",
            "a",
            "b",
            "c"
        ]
    );
}

#[gpui_kit::test]
fn ui2_enter_and_a_double_click_in_structure_go_to_the_symbol(cx: &mut TestAppContext) {
    let running = project().start(cx);
    running.provide_symbols(None);
    running.open_file(FILE);
    running.click_at(8, 1);
    running.press_shortcut(TOGGLE_STRUCTURE);
    running.click_row(STRUCTURE, "Меню", 1);
    running.press("left");
    assert_eq!(
        running.rows(STRUCTURE).unwrap(),
        ["Меню", "main"],
        "collapsed"
    );
    running.press("right");
    assert_eq!(
        running.rows(STRUCTURE).unwrap(),
        ["Меню", "открыть", "items", "close", "main"]
    );
    running.press("down down down enter");
    assert_eq!(
        running.caret(),
        Some((FILE.to_owned(), Position::new(4, 2)))
    );
    assert!(
        running.context().contains("editor"),
        "the editor has the focus"
    );
    running.press_shortcut(BACK);
    assert_eq!(
        running.caret(),
        Some((FILE.to_owned(), Position::new(8, 1)))
    );

    running.focus_tool_window(STRUCTURE);
    running.click_row(STRUCTURE, "main", 2);
    assert_eq!(
        running.caret(),
        Some((FILE.to_owned(), Position::new(7, 9)))
    );
    assert_eq!(running.messages(), [""; 0]);
}

#[gpui_kit::test]
fn ui2_structure_without_a_provider_says_why(cx: &mut TestAppContext) {
    let running = project().start(cx);
    if HAS_LSP {
        // The plugin of step 7 gives the structure of TypeScript.
        running.app.registry.unregister("lsp").unwrap();
    }
    running.open_file(FILE);
    running.press_shortcut(TOGGLE_STRUCTURE);
    assert_eq!(
        running.rows(STRUCTURE).unwrap(),
        ["No language plugin gives the structure of typescript files"]
    );
    // A double click on the note goes nowhere.
    running.click_row(
        STRUCTURE,
        "No language plugin gives the structure of typescript files",
        2,
    );
    assert_eq!(running.messages(), [""; 0]);
}

/// What the window has for this version of the document, File Structure shows at once.
#[gpui_kit::test]
fn nav7_file_structure_takes_the_symbols_the_window_has(cx: &mut TestAppContext) {
    let running = project().start(cx);
    let (answer, held) = async_channel::unbounded();
    let asked = running.provide_symbols(Some(held));
    running.open_file(FILE);
    running.press_shortcut(TOGGLE_STRUCTURE);
    answer.try_send(()).unwrap();
    running.settle();
    assert_eq!(asked.requests().len(), 1);
    // Back in the editor.
    running.open_file(FILE);
    running.press_shortcut(FILE_STRUCTURE);
    assert_eq!(running.file_structure().unwrap().len(), 5);
    assert_eq!(asked.requests().len(), 1, "not asked again");
}

/// The row of the symbol with the caret is selected and in sight, also far down a long list and inside a
/// class the user collapsed; Enter on it goes there (UI-2, NAV-7; finding 4 of the review of stage 2).
#[gpui_kit::test]
fn ui2_structure_selects_the_symbol_with_the_caret_in_sight(cx: &mut TestAppContext) {
    let profile = project();
    let mut text = MENU.to_owned();
    for number in 0..120 {
        text.push_str(&format!("function f{number}() {{\n}}\n"));
    }
    std::fs::write(profile.project().join(FILE), &text).unwrap();
    let running = profile.start(cx);
    running.provide_symbols(None);
    running.open_file(FILE);
    running.press_shortcut(TOGGLE_STRUCTURE);
    let last_line = 9 + 2 * 119;
    running.open_file(FILE);
    running.click_at(last_line, 10);
    assert_eq!(running.structure().with_caret.as_deref(), Some("f119"));
    assert_eq!(running.selected_row(STRUCTURE).as_deref(), Some("f119"));

    // Inside a class that the user collapsed: it is expanded again.
    running.click_at(2, 6);
    assert_eq!(running.selected_row(STRUCTURE).as_deref(), Some("items"));
    running.focus_tool_window(STRUCTURE);
    running.press("left left left left");
    assert_eq!(running.rows(STRUCTURE).unwrap()[..2], ["Меню", "main"]);
    running.open_file(FILE);
    // The window is asked again meanwhile: the core has nothing of the class but its row.
    running.click_at(8, 1);
    running.click_at(2, 6);
    assert_eq!(running.selected_row(STRUCTURE).as_deref(), Some("items"));
    running.focus_tool_window(STRUCTURE);
    running.press("enter");
    assert_eq!(
        running.caret(),
        Some((FILE.to_owned(), Position::new(2, 10)))
    );
}
