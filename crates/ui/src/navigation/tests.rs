//! File Structure and the tool window Structure (RS-1, NAV-7, UI-2): the tests of `main`
//! (`crates/app/tests/application/structure.rs`) on `rune::Runtime`, with a provider that says the symbols of a text
//! ([`outline`]). The names keep the requirement of `main` and add `rs1_`.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_channel::Sender;
use rune::Runtime;
use webcyclone_core::api::{
    BoxFuture,
    documents::Documents as _,
    icons::{ActionIcon, Icon},
    languages::SymbolKind,
    positions,
    text::Position,
    tool_windows::ToolWindow,
};

use super::{STRUCTURE, TOGGLE_STRUCTURE, structure::PAUSE};
use crate::{
    editor::{
        self,
        language::sample::{Answers, SampleLanguage, outline},
    },
    palettes::{self, Kind},
    testing::{
        TestProject, click, element_text, headless, open_file, press_keys, rect, settle, type_text,
        wait_until,
    },
    tool_windows::{content_key, row_key},
    window::State,
};

mod options;

const MAIN: &str = "src/main.ts";
const OTHER: &str = "src/other.ts";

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

const SHAPE: &str = "\
interface Shape {
}
const width = 2;
";

/// A project with `text` in `src/main.ts` and [`SHAPE`] in `src/other.ts`, and no provider yet.
fn window_with(text: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file(MAIN, text).file(OTHER, SHAPE);
    let rt = start(State::opening(project.startup(), None));
    (project, rt)
}

fn start(state: State) -> Runtime<State> {
    let mut rt = headless(state, false);
    wait_until(&mut rt, "the keymap of the person is read", |s| {
        let project = s.project.as_ref();
        project.is_some_and(|project| project.configuration_read.is_closed())
    });
    rt
}

/// The provider that says the symbols of `text` and of [`SHAPE`].
fn provide(rt: &Runtime<State>, text: &str) -> Arc<SampleLanguage> {
    let symbols = [
        (MAIN.to_owned(), outline(text)),
        (OTHER.to_owned(), outline(SHAPE)),
    ];
    let language = SampleLanguage::new(Answers {
        symbols: symbols.into(),
        ..Answers::default()
    });
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    language
}

/// The window with [`MENU`] in front and its provider.
fn window() -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let (project, mut rt) = window_with(MENU);
    let language = provide(&rt, MENU);
    open_file(&mut rt, MAIN);
    (project, rt, language)
}

fn click_at(rt: &mut Runtime<State>, line: u32, character: u32) {
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        let tab = s.editor.tab_mut(id).unwrap();
        let at = positions::offset(&tab.edit.text, Position::new(line, character));
        tab.edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

fn caret(rt: &Runtime<State>) -> (String, u32, u32) {
    let store = rt.state.project.as_ref().unwrap().documents.store();
    let active = store.active().expect("a document is open");
    (active.path, active.caret.line, active.caret.character)
}

/// The questions for symbols, the cancelled ones too.
fn asked(language: &SampleLanguage) -> Vec<String> {
    let asked = language.asked().into_iter();
    asked.filter(|asked| asked.contains("symbols ")).collect()
}

/// Opens File Structure with its keys and waits for the symbols.
fn file_structure(rt: &mut Runtime<State>) {
    press_keys(rt, "cmd-f12");
    wait_until(rt, "the symbols are in File Structure", |s| {
        !palettes::labels(s).is_empty()
    });
    settle(rt, 2);
}

/// The rows of the palette with how deep they are, and the name of the highlighted one.
fn rows(rt: &Runtime<State>) -> (Vec<(usize, String)>, Option<String>) {
    let palette = rt.state.palettes.open.as_ref().expect("a palette is open");
    assert_eq!(palette.kind, Kind::FileStructure);
    let rows = palette.rows.iter();
    let rows: Vec<(usize, String)> = rows
        .map(|row| (row.decor.depth, row.label.clone()))
        .collect();
    let selected = palette.selected.map(|index| rows[index].1.clone());
    (rows, selected)
}

fn note(rt: &Runtime<State>) -> Option<String> {
    rt.state.palettes.open.as_ref()?.note.clone()
}

fn nested(rows: &[(usize, &str)]) -> Vec<(usize, String)> {
    let rows = rows.iter();
    rows.map(|(depth, name)| (*depth, (*name).to_owned()))
        .collect()
}

/// Shows the window Structure with its keys and waits for these rows.
fn show_structure(rt: &mut Runtime<State>, rows: &[&str]) {
    press_keys(rt, "cmd-7");
    wait_for_rows(rt, rows);
}

fn wait_for_rows(rt: &mut Runtime<State>, rows: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let shown = rt.state.tool_windows.rows(STRUCTURE);
        if shown == rows {
            break;
        }
        assert!(Instant::now() < deadline, "{shown:?} are not {rows:?}");
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(3));
    }
    settle(rt, 2);
}

/// Gives the focus back to the document in front, as opening it again does.
fn to_the_editor(rt: &mut Runtime<State>) {
    open_file(rt, MAIN);
    wait_until(rt, "the editor has the focus", |s| {
        !s.shell.places.has_focus(STRUCTURE)
    });
    settle(rt, 2);
}

/// Gives the focus to the window Structure, which is shown, with its keys.
fn to_the_window(rt: &mut Runtime<State>) {
    press_keys(rt, "cmd-7");
    wait_until(rt, "the window has the focus", |s| {
        s.shell.places.has_focus(STRUCTURE)
    });
    settle(rt, 2);
}

fn wait_for_selected(rt: &mut Runtime<State>, id: &str) {
    wait_until(rt, &format!("{id} is selected"), |s| {
        let selected = s.tool_windows.selected_element(STRUCTURE);
        selected
            .as_deref()
            .and_then(|found| found.rsplit('\0').next())
            == Some(id)
    });
    settle(rt, 2);
}

fn wait_for_caret(rt: &mut Runtime<State>, line: u32, character: u32) {
    wait_until(rt, &format!("the caret is at {line}:{character}"), |s| {
        let store = s.project.as_ref().unwrap().documents.store();
        let caret = store.active().map(|active| active.caret);
        caret == Some(Position::new(line, character))
    });
    settle(rt, 2);
}

const MENU_ROWS: [&str; 5] = ["Меню", "  открыть", "    items", "  close", "main"];

/// NAV-7 (`main`: `nav7_file_structure_shows_the_symbols_indented_by_depth`): drawn indented too; a row has its icon
/// and its detail.
#[test]
fn rs1_nav7_file_structure_shows_the_symbols_indented_by_depth() {
    let (_project, mut rt, _language) = window();
    file_structure(&mut rt);
    assert_eq!(
        rows(&rt).0,
        nested(&[
            (0, "Меню"),
            (1, "открыть"),
            (2, "items"),
            (1, "close"),
            (0, "main")
        ])
    );
    let starts: Vec<f32> = (0..5)
        .map(|row| rect(&rt, &format!("palette-row-{row}-name"))[0])
        .collect();
    assert!(starts[0] < starts[1] && starts[1] < starts[2], "{starts:?}");
    assert_eq!(starts[1], starts[3], "{starts:?}");
    assert_eq!(starts[0], starts[4], "{starts:?}");
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(
        palette.rows[1].decor.icon,
        Some(Icon::Symbol(SymbolKind::Method).into())
    );
    let method = element_text(&rt, "palette-row-1").expect("the row");
    assert!(method.contains("(): void"), "{method}");
    assert_eq!(note(&rt), None);
}

/// NAV-7 (`main`: `nav7_file_structure_opens_on_the_symbol_with_the_caret`): the deepest one, in sight in a long file.
#[test]
fn rs1_nav7_file_structure_opens_on_the_symbol_with_the_caret() {
    let mut text = MENU.to_owned();
    for number in 0..200 {
        text.push_str(&format!("function f{number}() {{\n}}\n"));
    }
    let (_project, mut rt) = window_with(&text);
    provide(&rt, &text);
    open_file(&mut rt, MAIN);
    for (line, character, name) in [(4, 5, "close"), (2, 9, "items"), (309, 3, "f150")] {
        click_at(&mut rt, line, character);
        file_structure(&mut rt);
        assert_eq!(rows(&rt).1.as_deref(), Some(name));
        settle(&mut rt, 30);
        let selected = rt.state.palettes.open.as_ref().unwrap().selected.unwrap();
        let row = rect(&rt, &format!("palette-row-{selected}"));
        let list = rect(&rt, palettes::ROWS_ID);
        assert!(
            row[1] >= list[1] - 0.5 && row[1] + row[3] <= list[1] + list[3] + 0.5,
            "{name}: {row:?} is in sight of {list:?}"
        );
        press_keys(&mut rt, "escape");
        settle(&mut rt, 20);
    }
}

/// NAV-7 (`main`: `nav7_typing_filters_file_structure`): the match and what it is inside of, the match highlighted.
#[test]
fn rs1_nav7_typing_filters_file_structure() {
    let (_project, mut rt, _language) = window();
    file_structure(&mut rt);
    type_text(&mut rt, "ite");
    let around = nested(&[(0, "Меню"), (1, "открыть"), (2, "items")]);
    assert_eq!(rows(&rt), (around, Some("items".into())));
    let palette = rt.state.palettes.open.as_ref().unwrap();
    let faint: Vec<bool> = palette.rows.iter().map(|row| row.decor.faint).collect();
    assert_eq!(faint, [true, true, false], "what is around steps back");
    for _ in 0..3 {
        press_keys(&mut rt, "backspace");
    }
    type_text(&mut rt, "от");
    assert_eq!(rows(&rt).1.as_deref(), Some("открыть"));
    type_text(&mut rt, "zz");
    assert_eq!(rows(&rt), (Vec::new(), None));
    assert_eq!(note(&rt).as_deref(), Some("No symbol matches"));
}

/// NAV-7 (`main`: `nav7_enter_in_file_structure_puts_the_caret_on_the_symbol_and_back_returns`).
#[test]
fn rs1_nav7_enter_in_file_structure_puts_the_caret_on_the_symbol_and_back_returns() {
    let (_project, mut rt, _language) = window();
    click_at(&mut rt, 7, 3);
    file_structure(&mut rt);
    type_text(&mut rt, "close");
    press_keys(&mut rt, "enter");
    assert!(rt.state.palettes.open.is_none());
    wait_for_caret(&mut rt, 4, 2);
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    assert_eq!(caret(&rt), (MAIN.into(), 4, 3), "the editor has the focus");
    press_keys(&mut rt, "cmd-[");
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), (MAIN.into(), 7, 3));
}

/// AR-4 (`main`: `ar4_file_structure_without_a_provider_says_so`).
#[test]
fn rs1_ar4_file_structure_without_a_provider_says_so() {
    let (_project, mut rt) = window_with(MENU);
    open_file(&mut rt, MAIN);
    press_keys(&mut rt, "cmd-f12");
    let expected = "No language plugin gives the structure of typescript files";
    wait_until(&mut rt, "the note says why", |s| {
        let palette = s.palettes.open.as_ref();
        palette.is_some_and(|palette| palette.note.as_deref() == Some(expected))
    });
    assert_eq!(rows(&rt), (Vec::new(), None));
    press_keys(&mut rt, "escape");
    assert!(rt.state.palettes.open.is_none());
}

/// AR-4 (`main`: `ar4_a_slow_provider_keeps_nothing_waiting`): the palette opens at once, takes what is typed and shows
/// the symbols when they come; one that closes cancels its question; a provider that does not answer in the limit of
/// the core gets a clear note.
#[test]
fn rs1_ar4_a_slow_provider_keeps_nothing_waiting() {
    let (_project, mut rt, language) = window();
    language.hold();
    press_keys(&mut rt, "cmd-f12");
    assert_eq!(note(&rt).as_deref(), Some("Getting the structure…"));
    type_text(&mut rt, "ma");
    language.release();
    wait_until(&mut rt, "the symbols came", |s| {
        !palettes::labels(s).is_empty()
    });
    assert_eq!(rows(&rt).0, nested(&[(0, "main")]), "for what was typed");
    press_keys(&mut rt, "escape");

    language.hold();
    press_keys(&mut rt, "cmd-f12");
    wait_until(&mut rt, "the provider is asked", |_| {
        asked(&language).len() == 2
    });
    press_keys(&mut rt, "escape");
    wait_until(&mut rt, "the question is cancelled", |_| {
        asked(&language).last() == Some(&format!("cancelled symbols {MAIN}@1"))
    });

    press_keys(&mut rt, "cmd-f12");
    let expected = "The language server did not answer in time";
    wait_until(&mut rt, "the limit of the core passed", |s| {
        let palette = s.palettes.open.as_ref();
        palette.is_some_and(|palette| palette.note.as_deref() == Some(expected))
    });
}

/// UI-2 (`main`: `ui2_the_window_structure_has_its_icon_command_and_shortcut`).
#[test]
fn rs1_ui2_the_window_structure_has_its_icon_command_and_shortcut() {
    let (_project, mut rt) = window_with(MENU);
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    let window = registry.find::<ToolWindow>(STRUCTURE).unwrap();
    assert_eq!(window.plugin.as_str(), "navigation");
    assert_eq!(window.value.icon, Some(Icon::Action(ActionIcon::Structure)));
    assert_eq!(window.value.toggle_command, TOGGLE_STRUCTURE);
    assert!(
        !rt.state.shell.places.is_shown(STRUCTURE),
        "hidden at the start"
    );
    show_structure(&mut rt, &["Open a file to see its structure"]);
    assert!(rt.state.shell.places.has_focus(STRUCTURE));
    press_keys(&mut rt, "cmd-7");
    wait_until(&mut rt, "hidden again", |s| {
        !s.shell.places.is_shown(STRUCTURE)
    });
}

/// UI-2 (`main`: `ui2_structure_follows_the_active_tab`): nothing is asked before the window is shown; a symbol with
/// others inside it starts expanded; another tab is asked for once.
#[test]
fn rs1_ui2_structure_follows_the_active_tab() {
    let (_project, mut rt, language) = window();
    assert_eq!(asked(&language), [""; 0], "nobody looks yet");
    show_structure(&mut rt, &MENU_ROWS);
    open_file(&mut rt, OTHER);
    wait_for_rows(&mut rt, &["Shape", "width"]);
    let version = |path: &str| rt.state.editor.named(path).unwrap().version;
    let once = [MAIN, OTHER].map(|path| format!("symbols {path}@{}", version(path)));
    assert_eq!(asked(&language), once, "once each");
    // All closed: nothing to show.
    let ids: Vec<u64> = rt.state.editor.tabs.iter().map(|tab| tab.id).collect();
    rt.update(move |s, _| {
        for id in ids {
            editor::close(&mut s.editor, id);
        }
    });
    wait_for_rows(&mut rt, &["Open a file to see its structure"]);
}

/// UI-2 (`main`: `ui2_structure_marks_the_symbol_with_the_caret`, `ui2_structure_selects_the_symbol_with_the_caret_in_sight`):
/// the row of the symbol with the caret is selected and in sight, also far down a long list and inside a class the
/// person collapsed; Enter on it goes there.
#[test]
fn rs1_ui2_structure_selects_the_symbol_with_the_caret_in_sight() {
    let mut text = MENU.to_owned();
    for number in 0..120 {
        text.push_str(&format!("function f{number}() {{\n}}\n"));
    }
    let (_project, mut rt) = window_with(&text);
    provide(&rt, &text);
    open_file(&mut rt, MAIN);
    press_keys(&mut rt, "cmd-7");
    wait_until(&mut rt, "the symbols", |s| {
        s.tool_windows.rows(STRUCTURE).len() == 125
    });
    wait_for_selected(&mut rt, "Class:Меню");
    to_the_editor(&mut rt);
    for (line, id) in [
        (5, "Method:close"),
        (8, "Function:main"),
        (247, "Function:f119"),
    ] {
        click_at(&mut rt, line, 0);
        wait_for_selected(&mut rt, id);
    }
    // The level may be read again before the window goes to the row: a loaded machine takes more frames.
    let row = row_key(STRUCTURE, "Function:f119");
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.presented(&row).is_none() && Instant::now() < deadline {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(3));
    }
    settle(&mut rt, 30);
    let row = rect(&rt, &row);
    let window = rect(&rt, &content_key(STRUCTURE));
    assert!(
        row[1] >= window[1] && row[1] + row[3] <= window[1] + window[3] + 0.5,
        "{row:?} is in sight of {window:?}"
    );

    // The symbols are not read again now: the window follows the caret all the same, up and down.
    for (line, id) in [(8, "Function:main"), (247, "Function:f119")] {
        settle(&mut rt, 60);
        click_at(&mut rt, line, 0);
        wait_for_selected(&mut rt, id);
        settle(&mut rt, 30);
        let row = rect(&rt, &row_key(STRUCTURE, id));
        assert!(
            row[1] >= window[1] && row[1] + row[3] <= window[1] + window[3] + 0.5,
            "{id}: {row:?} is in sight of {window:?}"
        );
    }

    // Inside a class that the person collapsed: it is expanded again.
    click_at(&mut rt, 2, 6);
    wait_for_selected(&mut rt, "Constant:items");
    to_the_window(&mut rt);
    for _ in 0..4 {
        press_keys(&mut rt, "left");
    }
    let rows = rt.state.tool_windows.rows(STRUCTURE);
    assert_eq!(rows[..2], ["Меню", "main"], "collapsed");
    to_the_editor(&mut rt);
    click_at(&mut rt, 8, 1);
    wait_for_selected(&mut rt, "Function:main");
    click_at(&mut rt, 2, 6);
    wait_for_selected(&mut rt, "Constant:items");
    to_the_window(&mut rt);
    press_keys(&mut rt, "enter");
    wait_for_caret(&mut rt, 2, 10);
}

/// UI-2 (`main`: `ui2_enter_and_a_double_click_in_structure_go_to_the_symbol`).
#[test]
fn rs1_ui2_enter_and_a_double_click_in_structure_go_to_the_symbol() {
    let (_project, mut rt, _language) = window();
    click_at(&mut rt, 8, 1);
    show_structure(&mut rt, &MENU_ROWS);
    wait_for_selected(&mut rt, "Function:main");
    click(&mut rt, &row_key(STRUCTURE, "Class:Меню"));
    press_keys(&mut rt, "left");
    wait_for_rows(&mut rt, &["Меню", "main"]);
    press_keys(&mut rt, "right");
    wait_for_rows(&mut rt, &MENU_ROWS);
    for _ in 0..3 {
        press_keys(&mut rt, "down");
    }
    press_keys(&mut rt, "enter");
    wait_for_caret(&mut rt, 4, 2);
    assert!(
        !rt.state.shell.places.has_focus(STRUCTURE),
        "the editor has the focus"
    );
    press_keys(&mut rt, "cmd-[");
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), (MAIN.into(), 8, 1));

    let main = row_key(STRUCTURE, "Function:main");
    click(&mut rt, &main);
    assert_eq!(caret(&rt), (MAIN.into(), 8, 1), "one click only selects");
    click(&mut rt, &main);
    wait_for_caret(&mut rt, 7, 9);
    assert!(rt.state.shell.cards.commands.is_empty());
}

/// UI-2 (`main`: `ui2_structure_without_a_provider_says_why`): a double click on the note goes nowhere.
#[test]
fn rs1_ui2_structure_without_a_provider_says_why() {
    let (_project, mut rt) = window_with(MENU);
    open_file(&mut rt, MAIN);
    show_structure(
        &mut rt,
        &["No language plugin gives the structure of typescript files"],
    );
    let row = row_key(STRUCTURE, "note");
    click(&mut rt, &row);
    click(&mut rt, &row);
    settle(&mut rt, 5);
    assert_eq!(caret(&rt), (MAIN.into(), 0, 0));
    assert!(rt.state.shell.cards.commands.is_empty());
}

/// NAV-7 (`main`: `nav7_file_structure_takes_the_symbols_the_window_has`): what the window has for this version of the
/// document, File Structure shows in the keystroke.
#[test]
fn rs1_nav7_file_structure_takes_the_symbols_the_window_has() {
    let (_project, mut rt, language) = window();
    show_structure(&mut rt, &MENU_ROWS);
    to_the_editor(&mut rt);
    press_keys(&mut rt, "cmd-f12");
    assert_eq!(rows(&rt).0.len(), 5);
    assert_eq!(asked(&language).len(), 1, "not asked again");
}

/// The runtime of the core with the pause of the window Structure in the hands of the test: the other timers are real.
struct HeldPauses {
    real: Arc<dyn webcyclone_core::Runtime>,
    pauses: Mutex<Vec<Sender<()>>>,
}

impl webcyclone_core::Runtime for HeldPauses {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.real.spawn(task);
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        if duration != PAUSE {
            return self.real.timer(duration);
        }
        let (over, wait) = async_channel::bounded(1);
        self.pauses.lock().unwrap().push(over);
        Box::pin(async move {
            let _ = wait.recv().await;
        })
    }
}

impl HeldPauses {
    /// Waits until this many pauses were begun, and says how many still wait.
    fn begun(&self, rt: &mut Runtime<State>, count: usize) -> usize {
        wait_until(rt, &format!("{count} pauses began"), |_| {
            self.pauses.lock().unwrap().len() >= count
        });
        // A pause that was dropped has nobody who waits for it.
        settle(rt, 2);
        std::thread::sleep(Duration::from_millis(20));
        let pauses = self.pauses.lock().unwrap();
        assert_eq!(pauses.len(), count);
        pauses.iter().filter(|over| !over.is_closed()).count()
    }

    fn pass(&self) {
        for over in self.pauses.lock().unwrap().iter() {
            let _ = over.try_send(());
        }
    }
}

/// UI-2 (`main`: `ui2_structure_asks_again_after_a_pause_and_drops_the_request_before`): edits ask again after a pause;
/// a question that waits or is on its way when the text changes again is dropped, and the answer is the one of the last
/// text. What was there stays meanwhile.
#[test]
fn rs1_ui2_structure_asks_again_after_a_pause_and_drops_the_question_before() {
    let project = TestProject::new().file(MAIN, MENU);
    let pauses = Arc::new(HeldPauses {
        real: Arc::new(crate::runtime::ThreadPool::shared()),
        pauses: Mutex::default(),
    });
    let mut startup = project.startup();
    startup.runtime = Some(pauses.clone());
    let mut rt = start(State::opening(startup, None));
    let language = provide(&rt, MENU);
    open_file(&mut rt, MAIN);
    show_structure(&mut rt, &MENU_ROWS);
    assert_eq!(asked(&language), [format!("symbols {MAIN}@1")], "no pause");

    to_the_editor(&mut rt);
    click_at(&mut rt, 9, 0);
    type_text(&mut rt, "a");
    settle(&mut rt, 1);
    type_text(&mut rt, "b");
    assert_eq!(pauses.begun(&mut rt, 2), 1, "the first is dropped");
    assert_eq!(
        asked(&language).len(),
        1,
        "the text did not stay for a pause"
    );
    assert_eq!(
        rt.state.tool_windows.rows(STRUCTURE),
        MENU_ROWS,
        "what was there stays meanwhile"
    );
    language.hold();
    pauses.pass();
    wait_until(&mut rt, "asked for the last text", |_| {
        asked(&language).len() == 2
    });
    let documents = rt.state.project.as_ref().unwrap().documents.clone();
    let version = documents.text(MAIN.into()).unwrap().version;
    assert_eq!(asked(&language)[1], format!("symbols {MAIN}@{version}"));

    // While that one is on its way, the text changes once more.
    let text = format!("{MENU}function abc() {{\n}}\n");
    language.says(|answers| {
        answers.symbols.insert(MAIN.into(), outline(&text));
    });
    type_text(&mut rt, "c");
    assert_eq!(pauses.begun(&mut rt, 3), 1);
    wait_until(&mut rt, "the one before is dropped", |_| {
        asked(&language).contains(&format!("cancelled symbols {MAIN}@{version}"))
    });
    pauses.pass();
    wait_until(&mut rt, "asked again", |_| asked(&language).len() == 4);
    language.release();
    let expected = [&MENU_ROWS[..], &["abc"]].concat();
    wait_for_rows(&mut rt, &expected);
}

/// N27, NV-10, ED-67: the keys go to the name of the next and of the previous function, method or class; at the last one
/// the caret stays. The first time the provider is asked, a change of the text asks again.
#[test]
fn n27_nv10_the_caret_goes_from_method_to_method() {
    let (_project, mut rt, language) = window();
    rt.update(crate::shell::focus_editors);
    click_at(&mut rt, 0, 0);
    let goes = |rt: &mut Runtime<State>, keys: &str, line: u32, character: u32| {
        press_keys(rt, keys);
        wait_until(rt, "the caret is at the name", |s| {
            let store = s.project.as_ref().unwrap().documents.store();
            store.active().unwrap().caret == Position::new(line, character)
        });
    };
    goes(&mut rt, "ctrl-shift-down", 0, 6);
    assert_eq!(asked(&language).len(), 1);
    // The constant of the method is none; the methods and the function are.
    for (line, character) in [(1, 2), (4, 2), (7, 9)] {
        goes(&mut rt, "ctrl-shift-down", line, character);
    }
    press_keys(&mut rt, "ctrl-shift-down");
    std::thread::sleep(Duration::from_millis(50));
    settle(&mut rt, 3);
    assert_eq!(caret(&rt), (MAIN.into(), 7, 9), "it is the last one");
    goes(&mut rt, "ctrl-shift-up", 4, 2);
    goes(&mut rt, "ctrl-shift-up", 1, 2);
    click_at(&mut rt, 2, 8);
    goes(&mut rt, "ctrl-shift-up", 1, 2);
}

/// N27, NV-10: the person moved the caret before the provider answered: it stays where they put it.
#[test]
fn n27_nv10_a_late_answer_does_not_move_the_caret() {
    let (_project, mut rt, language) = window();
    rt.update(crate::shell::focus_editors);
    click_at(&mut rt, 0, 0);
    let before = asked(&language).len();
    rt.update(|s, tx| {
        let command = super::NEXT_METHOD;
        super::run(s, command, Vec::new(), tx);
        let id = s.editor.front.unwrap();
        let tab = s.editor.tab_mut(id).unwrap();
        let at = positions::offset(&tab.edit.text, Position::new(5, 0));
        tab.edit.set_caret(at);
        s.editor.touched();
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.navigation.method.is_some() {
        assert!(Instant::now() < deadline, "the answer comes");
        settle(&mut rt, 1);
    }
    settle(&mut rt, 2);
    assert_eq!(asked(&language).len(), before + 1);
    assert_eq!(caret(&rt), (MAIN.into(), 5, 0));
}
