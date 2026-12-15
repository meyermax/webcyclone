//! NAV-8 in the editor of the application, against a provider that the test plays: the marks of
//! inheritance before the line numbers, each kind in its column, with its tooltip; a click that runs the
//! command of its direction, as its keys do (docs/decisions/0016); two marks on a line; folded lines and
//! the scroll; an edit above a mark; a question for an old text that is cancelled; the setting; a document
//! without a provider; a provider that hangs (AR-4). The real server: `acceptance::nav8_…`.

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use gpui_kit::{
    Modifiers, Pixels, TestAppContext,
    component::{Theme as KitTheme, input::RopeExt as _},
    px, size,
    test::TestEventExt as _,
};
use webcyclone_core::{
    SettingsLayer,
    api::{
        languages::{DocumentSymbol, LineMark, LineMarkKind, Location, SymbolKind},
        text::{Position, Range},
        texts::Message,
    },
};
use webcyclone_editor::{Drawn, GO_TO_SUPER_METHOD, INHERITANCE_MARKS, PAUSE, SLOT};

use crate::window::{Fake, Running, with_fake};

const FILE: &str = "src/фигуры.ts";
/// The lines, from zero: 0 the interface, 1 its member; 4 a class that implements it, 5 its member; 8 a
/// class with a subclass, 9 its member; 12 the subclass, 13 its member, which overrides and is overridden.
const TEXT: &str = "interface Фигура {\n  площадь(): number;\n}\n\nclass Круг implements Фигура {\n  площадь(): number { return 1; }\n}\n\nclass Animal {\n  speak(): void {}\n}\n\nclass Dog extends Animal {\n  speak(): void {}\n}\n";
/// A document of a language without a provider.
const NOTES: &str = "notes.md";

use LineMarkKind::{Implemented, Implements, Overridden, Overrides};

fn at(line: u32, character: u32) -> Position {
    Position::new(line, character)
}

fn place(line: u32, character: u32) -> Location {
    Location {
        path: FILE.into(),
        range: Range::at(at(line, character)),
    }
}

fn mark(
    (line, character): (u32, u32),
    kind: LineMarkKind,
    text: &str,
    targets: Vec<Location>,
) -> LineMark {
    LineMark {
        name: Range::at(at(line, character)),
        kind,
        tooltip: Message::new("mark").with("text", text),
        targets,
    }
}

fn marks() -> Vec<LineMark> {
    vec![
        mark((0, 10), Implemented, "Is implemented by Круг", Vec::new()),
        mark((1, 2), Implemented, "Is implemented in Круг", Vec::new()),
        mark(
            (5, 2),
            Implements,
            "Implements площадь in Фигура",
            vec![place(1, 2)],
        ),
        mark((8, 6), Overridden, "Is subclassed by Dog", Vec::new()),
        mark((9, 2), Overridden, "Is overridden in Dog", Vec::new()),
        mark(
            (13, 2),
            Overrides,
            "Overrides speak in Animal",
            vec![place(9, 2)],
        ),
        mark((13, 2), Overridden, "Is overridden in Puppy", Vec::new()),
    ]
}

/// The members, for Go to Super Method.
fn symbols() -> Vec<DocumentSymbol> {
    let member = |name: &str, line: u32, end: u32| DocumentSymbol {
        name: name.into(),
        detail: None,
        kind: SymbolKind::Method,
        depth: 1,
        range: Range::new(at(line, 2), at(line, end)),
        selection: Range::new(at(line, 2), at(line, 2 + name.chars().count() as u32)),
    };
    // A member around a member: Go to Super Method takes the innermost one.
    let outer = DocumentSymbol {
        depth: 0,
        kind: SymbolKind::Property,
        range: Range::new(at(12, 0), at(14, 1)),
        ..member("outer", 12, 1)
    };
    vec![
        member("площадь", 1, 20),
        member("площадь", 5, 33),
        member("speak", 9, 18),
        outer,
        member("speak", 13, 18),
    ]
}

fn started_with(text: &str, cx: &TestAppContext) -> (Running, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    *fake.marks.lock().unwrap() = Some(marks());
    *fake.symbols.lock().unwrap() = symbols();
    let files = [(FILE, text), (NOTES, "# Notes\n")];
    let running = Running::start(&files, |_, _| {}, with_fake(fake.clone()), cx);
    running.open_file(FILE);
    (running, fake)
}

fn started(cx: &TestAppContext) -> (Running, Arc<Fake>) {
    started_with(TEXT, cx)
}

/// After the pause the marks are asked, and the answer comes.
fn answered(running: &Running) {
    running.advance(PAUSE + Duration::from_millis(10));
}

fn shown(running: &Running) -> Vec<(u32, LineMarkKind, String)> {
    let marks = running.line_marks(FILE);
    running.read(|cx| marks.read(cx).shown(cx))
}

fn drawn(running: &Running) -> Vec<Drawn> {
    let marks = running.line_marks(FILE);
    running.read(|cx| marks.read(cx).drawn())
}

fn rows(running: &Running) -> Vec<(usize, LineMarkKind)> {
    let drawn = drawn(running).into_iter();
    drawn.map(|drawn| (drawn.row, drawn.kind)).collect()
}

fn is_on(running: &Running, path: &str) -> bool {
    let marks = running.line_marks(path);
    running.read(|cx| marks.read(cx).is_on())
}

/// Where the editor draws the start of a line: its top, and the left of its text.
fn line_start(running: &Running, row: usize) -> (Pixels, Pixels) {
    let editor = running.editor(FILE);
    running.read(|cx| {
        let editor = editor.read(cx);
        let start = editor.text().line_start_offset(row);
        let bounds = editor
            .range_to_bounds(&(start..start))
            .expect("the line is laid out");
        (bounds.origin.y, bounds.origin.x)
    })
}

/// The middle of a line from its top to its bottom, where the editor puts the number and its folding mark.
fn line_middle(running: &Running, row: usize) -> Pixels {
    let editor = running.editor(FILE);
    let height = running.read(|cx| editor.read(cx).line_height().expect("laid out"));
    line_start(running, row).0 + height / 2.
}

/// Each mark is a square in the middle of its line (UI-5): on a line with the number and the text.
fn assert_in_the_middle(running: &Running, drawn: &Drawn) {
    assert_eq!(drawn.bounds.size, size(SLOT, SLOT), "{drawn:?}");
    let off = drawn.bounds.center().y - line_middle(running, drawn.row);
    assert!(off.abs() < px(0.01), "{off:?} off the middle: {drawn:?}");
}

/// The left of the strip before the line numbers.
fn strip_left(running: &Running) -> Pixels {
    let editor = running.editor(FILE);
    running.read(|cx| editor.read(cx).input_bounds().origin.x)
}

fn press(running: &Running, command: &str) {
    running.press(&running.shortcut(command));
}

fn located(fake: &Fake) -> Vec<String> {
    let log = fake.take_log().into_iter();
    log.filter(|line| line.starts_with("locate")).collect()
}

fn answer(fake: &Fake, target: &str, places: Vec<Location>) {
    let mut located = fake.located.lock().unwrap();
    located.insert(target.into(), places);
}

/// A click of the left button on the drawn mark of a line.
fn click(running: &Running, row: usize, kind: LineMarkKind) {
    let drawn = drawn(running).into_iter();
    let mut drawn = drawn.filter(|drawn| drawn.row == row && drawn.kind == kind);
    let mark = drawn
        .next()
        .unwrap_or_else(|| panic!("a mark {kind:?} on line {row}"));
    running.click_with(mark.bounds.center(), Modifiers::default(), |_| {});
}

/// The caret at a byte of the text, and the view with it.
fn caret_at(running: &Running, offset: usize) {
    let editor = running.editor(FILE);
    running.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(offset..offset, cx)
        });
        window.focus(&gpui_kit::Focusable::focus_handle(editor.read(cx), cx), cx);
    });
    running.settle();
}

fn pick(running: &Running) -> Vec<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).pick_rows())
}

fn note(running: &Running) -> Option<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).note())
}

/// Each kind before the number of its line, in its column of the strip: above first, below next to the
/// numbers; two marks of a line side by side. The strip is there before the marks: the text does not move
/// when they come. The pointer over a mark shows what it says.
#[gpui_kit::test]
fn nav8_each_kind_is_marked_before_the_number_of_its_line_with_its_tooltip(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    assert!(is_on(&running, FILE), "the strip is kept at once");
    let (_, text_before) = line_start(&running, 0);
    assert_eq!(
        fake.take_marks_log(),
        Vec::<String>::new(),
        "the pause first"
    );
    answered(&running);
    let asked = fake.take_marks_log();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        asked[0].starts_with("line-marks 0-") && asked[0].ends_with(" v1"),
        "{asked:?}"
    );
    assert_eq!(line_start(&running, 0).1, text_before, "the text stays");
    let shown: Vec<(u32, LineMarkKind, String)> = shown(&running);
    let expected = [
        (0, Implemented, "Is implemented by Круг"),
        (1, Implemented, "Is implemented in Круг"),
        (5, Implements, "Implements площадь in Фигура"),
        (8, Overridden, "Is subclassed by Dog"),
        (9, Overridden, "Is overridden in Dog"),
        (13, Overridden, "Is overridden in Puppy"),
        (13, Overrides, "Overrides speak in Animal"),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|(line, kind, text)| (*line, *kind, (*text).to_owned()))
        .collect();
    assert_eq!(shown, expected);
    let drawn = drawn(&running);
    let rows: Vec<_> = drawn.iter().map(|drawn| (drawn.row, drawn.kind)).collect();
    assert_eq!(
        rows,
        [
            (0, Implemented),
            (1, Implemented),
            (5, Implements),
            (8, Overridden),
            (9, Overridden),
            (13, Overridden),
            (13, Overrides),
        ]
    );
    let left = strip_left(&running);
    for drawn in &drawn {
        let column = match drawn.kind {
            Implements | Overrides => 0.,
            Implemented | Overridden => 1.,
        };
        assert_eq!(drawn.bounds.origin.x, left + SLOT * column, "{drawn:?}");
        assert_in_the_middle(&running, drawn);
        // Over the strip, not over the numbers and the folding after it, nor the text.
        assert!(drawn.bounds.right() <= left + SLOT * 2., "{drawn:?}");
        assert!(drawn.bounds.right() < text_before, "{drawn:?}");
    }

    let marks = running.line_marks(FILE);
    let tooltip = || running.read(|cx| marks.read(cx).last_tooltip());
    assert_eq!(tooltip(), None);
    let over = drawn[0].bounds.center();
    running.update(|window, cx| window.pointer_move(over, None, cx));
    running.advance(Duration::from_secs(1));
    assert_eq!(tooltip().as_deref(), Some("Is implemented by Круг"));
    let over = drawn[6].bounds.center();
    running.update(|window, cx| window.pointer_move(over, None, cx));
    running.advance(Duration::from_secs(1));
    assert_eq!(tooltip().as_deref(), Some("Overrides speak in Animal"));
}

/// The marks stay in the middle of their lines when the code is smaller or bigger and its lines lower or
/// higher (UI-5), two marks of a line too. The editor of gpui-kit takes its size from the theme.
#[gpui_kit::test]
fn ui5_nav8_the_marks_are_in_the_middle_of_their_lines_at_any_size_of_the_text(
    cx: &mut TestAppContext,
) {
    let (running, _fake) = started(cx);
    answered(&running);
    let editor = running.editor(FILE);
    let mut heights = Vec::new();
    for code in [9., 13., 23.] {
        running.update(|window, cx| {
            KitTheme::global_mut(cx).mono_font_size = px(code);
            window.refresh();
        });
        running.settle();
        heights.push(running.read(|cx| editor.read(cx).line_height().expect("laid out")));
        let drawn = drawn(&running);
        assert_eq!(drawn.len(), 7, "{drawn:?}");
        for drawn in &drawn {
            assert_in_the_middle(&running, drawn);
        }
    }
    assert!(
        heights.is_sorted() && heights[0] < heights[2],
        "{heights:?}"
    );
}

/// UI-15: the marks stay in the middle of their lines with the size and the spacing of the lines of the settings of the
/// editor; the test platform gives a font of 13 a height of 16.9, rounded up 17, and one of 20 a height of 26.
#[gpui_kit::test]
fn ui15_nav8_the_marks_are_in_the_middle_of_their_lines_with_the_spacing_of_the_settings(
    cx: &mut TestAppContext,
) {
    let (running, _fake) = started(cx);
    answered(&running);
    let editor = running.editor(FILE);
    for (size, spacing, height) in [(13., 1.1, 19.), (20., 2., 52.)] {
        for (key, value) in [("editor.font-size", size), ("editor.line-spacing", spacing)] {
            let set = running.app.settings.set(SettingsLayer::User, key, value);
            set.unwrap().detach();
        }
        running.settle();
        let shown = running.read(|cx| editor.read(cx).line_height().expect("laid out"));
        assert_eq!(shown, px(height), "{size} {spacing}");
        let drawn = drawn(&running);
        assert_eq!(drawn.len(), 7, "{drawn:?}");
        for drawn in &drawn {
            assert_in_the_middle(&running, drawn);
        }
    }
}

/// A click puts the caret at the start of the name and runs the command of its direction: below Go to
/// Implementation, above Go to Super Method, which do the same from their keys; one place opens at once,
/// more are a list; Back returns to the name.
#[gpui_kit::test]
fn nav8_a_click_on_a_mark_is_the_command_of_its_direction(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    answered(&running);
    fake.take_log();
    fake.take_marks_log();

    // Below: one implementation, there at once.
    answer(&fake, "implementation", vec![place(4, 6)]);
    click(&running, 0, Implemented);
    assert_eq!(located(&fake), ["locate implementation 0:10 v1"]);
    assert_eq!(
        running.caret_line(FILE),
        ("class Круг implements Фигура {".to_owned(), 6)
    );
    press(&running, "navigation.back");
    assert_eq!(
        running.caret_line(FILE),
        ("interface Фигура {".to_owned(), 10),
        "back to the name of the mark"
    );
    // Two: a list.
    answer(&fake, "implementation", vec![place(5, 2), place(13, 2)]);
    click(&running, 9, Overridden);
    assert_eq!(located(&fake), ["locate implementation 9:2 v1"]);
    assert_eq!(pick(&running), ["> src/фигуры.ts:6", "src/фигуры.ts:14"]);
    running.press("escape");

    // Above: the symbols say which member the caret is in, its marks where it leads.
    click(&running, 5, Implements);
    assert_eq!(fake.take_marks_log(), ["line-marks 5-6 v1"]);
    assert_eq!(
        running.caret_line(FILE),
        ("  площадь(): number;".to_owned(), 2)
    );
    // The keys do the same, from inside the member too: in the body of the second `speak`.
    caret_at(
        &running,
        running.text(FILE).rfind("void {").unwrap() + "void {".len(),
    );
    press(&running, GO_TO_SUPER_METHOD);
    assert_eq!(fake.take_marks_log(), ["line-marks 13-14 v1"]);
    assert_eq!(
        running.caret_line(FILE),
        ("  speak(): void {}".to_owned(), 2)
    );
    // Nothing above: said with the name.
    press(&running, GO_TO_SUPER_METHOD);
    assert_eq!(
        note(&running).as_deref(),
        Some("No super method of speak found")
    );
}

/// The marks of the lines inside a fold are not drawn, the one of the line of the fold is; after a scroll
/// the marks are where their lines are drawn, and lines that were not asked are asked at once, without the
/// pause: the text is the same.
#[gpui_kit::test]
fn nav8_the_marks_follow_the_folds_and_the_scroll(cx: &mut TestAppContext) {
    let filler: String = (0..300).map(|line| format!("// {line}\n")).collect();
    let text = format!("{TEXT}{filler}class Later extends Animal {{\n  speak(): void {{}}\n}}\n");
    let later = TEXT.lines().count() as u32 + 300;
    let (running, fake) = started_with(&text, cx);
    let mut all = marks();
    all.push(mark(
        (later, 6),
        Overrides,
        "Overrides it",
        vec![place(8, 6)],
    ));
    *fake.marks.lock().unwrap() = Some(all);
    answered(&running);
    let asked = fake.take_marks_log();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(!rows(&running).iter().any(|(row, _)| *row == later as usize));

    running.caret_after(FILE, "class Anim");
    press(&running, "editor.fold");
    assert!(
        !rows(&running).iter().any(|(row, _)| *row == 9),
        "inside the fold: {:?}",
        rows(&running)
    );
    assert!(
        rows(&running).contains(&(8, Overridden)),
        "{:?}",
        rows(&running)
    );
    for drawn in drawn(&running) {
        assert_in_the_middle(&running, &drawn);
    }
    press(&running, "editor.unfold");
    assert!(rows(&running).contains(&(9, Overridden)));

    // To the end of the text: the lines there are asked at once.
    caret_at(&running, running.text(FILE).len());
    let asked = fake.take_marks_log();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].ends_with(" v1"), "the same text: {asked:?}");
    assert!(
        rows(&running).contains(&(later as usize, Overrides)),
        "{:?}",
        rows(&running)
    );
    assert!(
        !rows(&running).iter().any(|(row, _)| *row < 9),
        "scrolled away"
    );
    for drawn in drawn(&running) {
        assert_in_the_middle(&running, &drawn);
    }
}

/// NAV-8, ED-4: in a text shorter than the window, the marks below a fold are drawn: the editor has more
/// visible rows than the folded text, and the row after the last one is not the first line.
#[gpui_kit::test]
fn nav8_ed4_the_marks_below_a_fold_of_a_short_text_are_drawn(cx: &mut TestAppContext) {
    let (running, _fake) = started(cx);
    answered(&running);
    running.caret_after(FILE, "class Кр");
    press(&running, "editor.fold");
    let rows = rows(&running);
    for row in [0, 1, 8, 9, 13] {
        assert!(
            rows.iter().any(|(drawn, _)| *drawn == row),
            "line {row}: {rows:?}"
        );
    }
    assert!(
        !rows.iter().any(|(drawn, _)| *drawn == 5),
        "inside the fold: {rows:?}"
    );
}

/// An edit above a mark moves it with its line until the next answer; the marks of the new text are asked
/// after the pause.
#[gpui_kit::test]
fn nav8_an_edit_above_a_mark_moves_it_with_its_line(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    answered(&running);
    fake.take_marks_log();
    running.caret_after(FILE, "");
    running.type_text("// a\n\n");
    let lines: Vec<u32> = shown(&running).iter().map(|(line, _, _)| *line).collect();
    assert_eq!(lines, [2, 3, 7, 10, 11, 15, 15]);
    assert!(
        rows(&running).contains(&(15, Overrides)),
        "{:?}",
        rows(&running)
    );
    assert_eq!(
        fake.take_marks_log(),
        Vec::<String>::new(),
        "not before the pause"
    );
    let version = running.record(FILE).version;
    answered(&running);
    let asked = fake.take_marks_log();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].ends_with(&format!(" v{version}")), "{asked:?}");
    // The provider answers for the new text: its marks are the ones shown.
    let lines: Vec<u32> = shown(&running).iter().map(|(line, _, _)| *line).collect();
    assert_eq!(lines, [0, 1, 5, 8, 9, 13, 13]);
}

/// A change of another document of the project asks again, for the same text: the types below and above
/// may be other ones now.
#[gpui_kit::test]
fn nav8_a_change_of_another_document_asks_again(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    answered(&running);
    assert_eq!(fake.take_marks_log().len(), 1);
    running.open_file(NOTES);
    running.type_text("x");
    running.open_file(FILE);
    answered(&running);
    let asked = fake.take_marks_log();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].ends_with(" v1"), "the text is the same: {asked:?}");
}

/// A question about a text that is gone is cancelled; the next one is about the new text.
#[gpui_kit::test]
fn nav8_a_question_for_an_old_text_is_cancelled(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    fake.marks_hang.store(true, Ordering::SeqCst);
    answered(&running);
    assert_eq!(fake.take_marks_log().len(), 1);
    let marks = running.line_marks(FILE);
    assert!(running.read(|cx| marks.read(cx).is_asking()));
    running.caret_after(FILE, "площадь");
    running.type_text("x");
    assert_eq!(fake.take_marks_log(), ["cancelled line-marks"]);
    fake.marks_hang.store(false, Ordering::SeqCst);
    let version = running.record(FILE).version;
    answered(&running);
    let asked = fake.take_marks_log();
    assert!(
        asked.len() == 1 && asked[0].ends_with(&format!(" v{version}")),
        "{asked:?}"
    );
    assert_eq!(shown(&running).len(), 7);
}

/// The setting turns the strip and the questions off and on again; a document of a language without a
/// provider of marks, and a provider without them, have no strip and ask nothing.
#[gpui_kit::test]
fn nav8_the_setting_and_a_document_without_a_provider(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    answered(&running);
    let (_, with_strip) = line_start(&running, 0);
    fake.take_marks_log();
    let set = |value: bool| {
        let set = running
            .app
            .settings
            .set(SettingsLayer::User, INHERITANCE_MARKS, value);
        set.unwrap().detach();
        running.settle();
    };
    set(false);
    assert!(!is_on(&running, FILE));
    assert_eq!(shown(&running), []);
    assert_eq!(drawn(&running), []);
    let (_, without) = line_start(&running, 0);
    // Within a rounding of f32: the lines begin at a fraction of a pixel.
    let strip = with_strip - without - (SLOT * 2. + gpui_kit::px(4.));
    assert!(
        strip.abs() < gpui_kit::px(0.01),
        "the strip and its gap: {strip:?}"
    );
    running.type_text("x");
    answered(&running);
    assert_eq!(fake.take_marks_log(), Vec::<String>::new());
    set(true);
    assert!(is_on(&running, FILE));
    answered(&running);
    assert_eq!(fake.take_marks_log().len(), 1);
    assert_eq!(shown(&running).len(), 7);

    running.open_file(NOTES);
    assert!(!is_on(&running, NOTES), "no provider of the language");
    answered(&running);
    assert_eq!(fake.take_marks_log(), Vec::<String>::new());
}

#[gpui_kit::test]
fn nav8_a_provider_without_marks_has_no_strip(cx: &mut TestAppContext) {
    let fake = Arc::new(Fake::default());
    let files = [(FILE, TEXT)];
    let running = Running::start(&files, |_, _| {}, with_fake(fake.clone()), cx);
    running.open_file(FILE);
    assert!(!is_on(&running, FILE));
    answered(&running);
    assert_eq!(fake.take_marks_log(), Vec::<String>::new());
}

/// AR-4: a provider that does not answer holds neither typing nor the scroll; its question ends with the
/// limit of the core, and the user is told nothing.
#[gpui_kit::test]
fn ar4_nav8_a_provider_of_marks_that_hangs_holds_nothing(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    fake.marks_hang.store(true, Ordering::SeqCst);
    answered(&running);
    assert_eq!(fake.take_marks_log().len(), 1);
    running.caret_after(FILE, "площадь");
    let mut typed = String::new();
    for letter in ["a", "b", "c"] {
        running.type_text(letter);
        typed.push_str(letter);
        assert!(
            running.text(FILE).contains(&format!("площадь{typed}")),
            "at once"
        );
    }
    caret_at(&running, running.text(FILE).len());
    assert_eq!(running.caret_line(FILE).0, "", "scrolled to the end");
    // The last question waits for its limit.
    answered(&running);
    running.advance(Duration::from_secs(31));
    let marks = running.line_marks(FILE);
    assert!(!running.read(|cx| marks.read(cx).is_asking()));
    assert_eq!(note(&running), None, "nothing is said");
}
