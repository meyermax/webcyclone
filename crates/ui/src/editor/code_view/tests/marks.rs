//! The marks of inheritance and Go to Super Method in the window (E15), against a provider that the test plays. The
//! behavior is the one of `main` (docs/decisions/0039); the real server is in the acceptance.

use std::sync::Arc;

use rune::Runtime;
use webcyclone_core::api::{
    languages::{
        DocumentSymbol, LineMark,
        LineMarkKind::{self, Implemented, Implements, Overridden, Overrides},
        Location, SymbolKind, Target,
    },
    text::{Position, Range},
    texts::Message,
};

use super::ran;
use crate::{
    editor::{
        code_view::{
            folding::view::{LANE as ARROWS, arrow_key},
            marks::{GO_TO_SUPER_METHOD, LANE, MARKS, SLOT, mark_key},
            settings,
        },
        language::sample::{Answers, SampleLanguage},
        tests::{front_text, id_of, open, window},
        view::{GAP_AFTER_NUMBERS, PAD_Y, text_key},
    },
    testing::{
        TestProject, click, element, press_keys, rect, select, settle, type_text, wait_until,
        words_under_pointer,
    },
    window::State,
};

const FILE: &str = "src/фигуры.ts";
const NOTES: &str = "notes.md";
/// The lines, from zero: 0 the interface, 1 its member; 4 a class that implements it, 5 its member; 8 a class with a
/// subclass, 9 its member; 12 the subclass, 13 its member, which overrides and is overridden.
const TEXT: &str = "\
interface Фигура {
  площадь(): number;
}

class Круг implements Фигура {
  площадь(): number { return 1; }
}

class Animal {
  speak(): void {}
}

class Dog extends Animal {
  speak(): void {}
}
";
/// The lines of the marks of [`marks`], in their order.
const LINES: [usize; 7] = [0, 1, 5, 8, 9, 13, 13];

fn at(line: u32, character: u32) -> Position {
    Position::new(line, character)
}

fn place(line: u32, character: u32) -> Location {
    Location {
        path: FILE.into(),
        range: Range::at(at(line, character)),
    }
}

fn mark(place: (u32, u32), kind: LineMarkKind, text: &str, targets: Vec<Location>) -> LineMark {
    LineMark {
        name: Range::at(at(place.0, place.1)),
        kind,
        tooltip: Message::new("mark").with("text", text),
        targets,
    }
}

fn marks() -> Vec<LineMark> {
    let of_a_member = mark(
        (13, 2),
        Overrides,
        "Overrides speak in Animal",
        vec![place(9, 2)],
    );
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
        of_a_member,
        mark((13, 2), Overridden, "Is overridden in Puppy", Vec::new()),
    ]
}

/// The members, for Go to Super Method; one is around another.
fn symbols() -> Vec<DocumentSymbol> {
    let member = |name: &str, line: u32, end: u32| DocumentSymbol {
        name: name.into(),
        detail: None,
        kind: SymbolKind::Method,
        depth: 1,
        range: Range::new(at(line, 2), at(line, end)),
        selection: Range::new(at(line, 2), at(line, 2 + name.chars().count() as u32)),
    };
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

struct Started {
    _project: TestProject,
    rt: Runtime<State>,
    language: Arc<SampleLanguage>,
}

fn started_with(text: &str, config: &str) -> Started {
    let project = TestProject::new()
        .file(FILE, text)
        .file(NOTES, "# Notes\n")
        .settings(config);
    let mut rt = window(&project);
    let language = SampleLanguage::new(Answers {
        marks: marks(),
        symbols: [(FILE.to_owned(), symbols())].into(),
        ..Answers::default()
    });
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open(&mut rt, FILE);
    Started {
        _project: project,
        rt,
        language,
    }
}

/// Waits for the marks of the text.
fn answered(rt: &mut Runtime<State>) {
    wait_until(rt, "the marks", |s| !shown_by(s).is_empty());
    settle(rt, 1);
}

fn with_marks() -> Started {
    let mut started = started_with(TEXT, "");
    answered(&mut started.rt);
    started
}

fn shown_by(s: &State) -> Vec<usize> {
    let marks = s.editor.front().unwrap().parts.code_view.marks.shown();
    marks.iter().map(|mark| mark.line).collect()
}

/// The left edge of the text.
fn text_left(rt: &Runtime<State>) -> f32 {
    let id = rt.state.editor.front().unwrap().id;
    rect(rt, &text_key(id))[0]
}

/// Each mark is a square in the middle of the row of its line.
fn assert_in_the_middle(rt: &Runtime<State>, line: usize, column: usize) {
    let tab = rt.state.editor.front().unwrap();
    let height = rt.state.code_font.style().line_px();
    let [_, top, ..] = rect(rt, &text_key(tab.id));
    let row = tab.rows().of(line) as f32;
    let [_, y, width, mark] = rect(rt, &mark_key(line, column));
    assert_eq!([width, mark], [SLOT; 2]);
    let off = y + mark / 2. - (top + PAD_Y + (row + 0.5) * height);
    assert!(off.abs() < 0.51, "{off} off the middle of the line {line}");
}

fn wait_for_the_caret(rt: &mut Runtime<State>, line: usize) {
    wait_until(rt, &format!("the caret on the line {line}"), move |s| {
        s.editor.front().unwrap().caret_line == line
    });
    settle(rt, 2);
}

/// E15, NV-01: each kind after the number of its line in its column, what is above first; the place is kept before the
/// marks come, so that the text does not move; the pointer over one shows what it says.
#[test]
fn e15_nv01_each_kind_is_marked_after_the_number_of_its_line() {
    let Started {
        _project,
        mut rt,
        language,
    } = started_with(TEXT, "");
    settle(&mut rt, 2);
    let before = text_left(&rt);
    assert!(language.asked_for_marks().is_empty(), "the pause first");
    answered(&mut rt);
    let asked = language.asked_for_marks();
    assert_eq!(asked, [format!("line-marks {FILE} 0:0-16:0")]);
    assert_eq!(text_left(&rt), before, "the text stays");
    assert_eq!(shown_by(&rt.state), LINES);
    let expected = [
        (0, 1, "Is implemented by Круг"),
        (1, 1, "Is implemented in Круг"),
        (5, 0, "Implements площадь in Фигура"),
        (8, 1, "Is subclassed by Dog"),
        (9, 1, "Is overridden in Dog"),
        (13, 0, "Overrides speak in Animal"),
        (13, 1, "Is overridden in Puppy"),
    ];
    let first = rect(&rt, &mark_key(5, 0))[0];
    // Between the numbers, which have room for three digits, and the arrows that fold.
    let numbers = rect(&rt, &format!("editor-gutter-{}", id_of(&rt, FILE)));
    let digits = (3. * rune::text::advance("0", rt.state.code_font.style())).ceil();
    assert_eq!(first, numbers[0] + digits + GAP_AFTER_NUMBERS);
    assert_eq!(first + LANE + ARROWS, numbers[0] + numbers[2]);
    for (line, column, text) in expected {
        assert_in_the_middle(&rt, line, column);
        let key = mark_key(line, column);
        assert_eq!(rect(&rt, &key)[0], first + column as f32 * SLOT);
        let element = element(&rt, &key);
        assert_eq!(element.role, "button");
        assert_eq!(element.label.as_deref(), Some(text));
        assert!(rt.find(&mark_key(line, 1 - column)).is_none() || line == 13);
    }
    let words = words_under_pointer(&mut rt, &mark_key(13, 0));
    assert!(
        words.iter().any(|word| word == "Overrides speak in Animal"),
        "{words:?}"
    );
}

/// E15, UI-5, UI-15: the marks are in the middle of their lines with any size of the font and any spacing of the lines.
#[test]
fn e15_ui5_the_marks_are_in_the_middle_of_their_lines_at_any_size() {
    let mut heights = Vec::new();
    for config in [
        "[editor]\nfont-size = 9\n",
        "",
        "[editor]\nfont-size = 20\nline-spacing = 2.0\n",
    ] {
        let mut started = started_with(TEXT, config);
        answered(&mut started.rt);
        heights.push(started.rt.state.code_font.style().line_px());
        for (line, column) in [(0, 1), (5, 0), (13, 0), (13, 1)] {
            assert_in_the_middle(&started.rt, line, column);
        }
    }
    assert!(heights[0] < heights[1] && heights[1] < heights[2]);
}

/// E15, NV-01, NV-02: a press puts the caret on the name and runs the command of its direction, which its key does too:
/// one place opens at once, more are a list, none is said with the name.
#[test]
fn e15_nv02_a_press_is_the_command_of_its_direction() {
    let Started {
        _project,
        mut rt,
        language,
    } = with_marks();
    let located = |language: &SampleLanguage| -> Vec<String> {
        let asked = language.asked();
        language.forget_the_questions();
        asked
    };
    located(&language);
    // Below: one implementation, there at once.
    language.says(|answers| {
        answers.places = vec![(Target::Implementation, vec![place(4, 6)])];
    });
    click(&mut rt, &mark_key(0, 1));
    wait_for_the_caret(&mut rt, 4);
    let asked = located(&language);
    assert_eq!(asked, [format!("locate {FILE} 0:10 Implementation")]);
    // Two: a list.
    language.says(|answers| {
        let places = vec![place(5, 2), place(13, 2)];
        answers.places = vec![(Target::Implementation, places)];
    });
    click(&mut rt, &mark_key(9, 1));
    wait_until(&mut rt, "the list", |s| {
        s.editor.language.tools.pick().is_some()
    });
    let pick = rt.state.editor.language.tools.pick().unwrap();
    let rows: Vec<_> = pick.rows.iter().map(|(row, _)| row.as_str()).collect();
    assert_eq!(rows, [format!("{FILE}:6"), format!("{FILE}:14")]);
    press_keys(&mut rt, "escape");
    // Above: the symbols say which member the caret is in, its marks where it leads.
    language.forget_the_questions();
    click(&mut rt, &mark_key(5, 0));
    wait_for_the_caret(&mut rt, 1);
    assert_eq!(language.asked(), [format!("symbols {FILE}@1")]);
    let asked = language.asked_for_marks();
    assert_eq!(asked, [format!("line-marks {FILE} 5:0-6:0")]);
    // The key does the same, from inside of the member: the innermost one counts.
    let inside = TEXT.rfind("void {").unwrap() + "void {".len();
    select(&mut rt, inside..inside);
    press_keys(&mut rt, "cmd-u");
    wait_for_the_caret(&mut rt, 9);
    // Nothing above.
    ran(&mut rt, GO_TO_SUPER_METHOD, Vec::new());
    wait_until(&mut rt, "the note", |s| {
        s.editor.language.tools.note() == Some("No super method of speak found")
    });
    // More above are a list with a title of its own.
    language.says(|answers| {
        let targets = vec![place(1, 2), place(9, 2)];
        answers.marks = vec![mark((13, 2), Overrides, "Overrides two", targets)];
    });
    select(&mut rt, inside..inside);
    ran(&mut rt, GO_TO_SUPER_METHOD, Vec::new());
    wait_until(&mut rt, "the list", |s| {
        let pick = s.editor.language.tools.pick();
        pick.is_some_and(|pick| pick.title == "Super Methods" && pick.rows.len() == 2)
    });
}

/// E15: a fold hides the marks of its lines, and the ones below go up with their lines; lines a scroll shows are asked for
/// at once, the text is the same, and the marks of the lines before stay.
#[test]
fn e15_the_marks_follow_the_folds_and_the_scroll() {
    let filler: String = (0..300).map(|line| format!("// {line}\n")).collect();
    let text = format!("{TEXT}{filler}class Later extends Animal {{}}\n");
    let later = TEXT.lines().count() + 300;
    let mut started = started_with(&text, "");
    started.language.says(|answers| {
        let name = (later as u32, 6);
        let later = mark(name, Overrides, "Overrides it", vec![place(8, 6)]);
        answers.marks.push(later);
    });
    let Started { rt, language, .. } = &mut started;
    answered(rt);
    assert_eq!(shown_by(&rt.state), LINES, "only what was asked for");
    click(rt, &arrow_key(8));
    settle(rt, 2);
    assert!(rt.find(&mark_key(9, 1)).is_none(), "inside of the fold");
    for (line, column) in [(8, 1), (13, 0), (13, 1)] {
        assert_in_the_middle(rt, line, column);
    }
    click(rt, &arrow_key(8));
    settle(rt, 2);
    assert_in_the_middle(rt, 9, 1);

    language.forget_the_questions();
    ran(rt, "editor.fold-all", Vec::new());
    ran(rt, "editor.unfold-all", Vec::new());
    language.forget_the_questions();
    let [x, y, ..] = rect(rt, &text_key(id_of(rt, FILE)));
    rt.wheel(x + 100., y + 100., -100_000.);
    wait_until(rt, "the marks of the end", move |s| {
        shown_by(s).contains(&later)
    });
    settle(rt, 1);
    assert_eq!(language.asked_for_marks().len(), 1);
    assert_in_the_middle(rt, later, 0);
    assert!(rt.find(&mark_key(9, 1)).is_none(), "out of sight");
}

/// E15: an edit above a mark moves it with its line until the answer about the new text comes, which is asked for after
/// the pause; a mark of a name that is replaced goes.
#[test]
fn e15_an_edit_moves_the_marks_with_their_lines() {
    let Started {
        _project,
        mut rt,
        language,
    } = with_marks();
    language.forget_the_questions();
    select(&mut rt, 0..0);
    type_text(&mut rt, "// a");
    press_keys(&mut rt, "enter");
    assert_eq!(shown_by(&rt.state), LINES.map(|line| line + 1));
    assert_in_the_middle(&rt, 14, 0);
    assert!(
        language.asked_for_marks().is_empty(),
        "not before the pause"
    );
    let speak = front_text(&rt).rfind("speak").unwrap();
    select(&mut rt, speak..speak + 5);
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    assert_eq!(shown_by(&rt.state), [1, 2, 6, 9, 10]);
    // The provider answers about the new text: its marks are the ones that are shown.
    wait_until(&mut rt, "the answer", |s| shown_by(s) == LINES);
    assert_eq!(language.asked_for_marks().len(), 1);
}

/// E15: a change of another document asks again about the same text: what is above and below may be another thing now.
#[test]
fn e15_a_change_of_another_document_asks_again() {
    let Started {
        _project,
        mut rt,
        language,
    } = with_marks();
    open(&mut rt, NOTES);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    language.forget_the_questions();
    language.says(|answers| answers.marks.truncate(2));
    open(&mut rt, FILE);
    assert_eq!(shown_by(&rt.state), LINES, "the ones before stay meanwhile");
    wait_until(&mut rt, "the answer", |s| shown_by(s) == [0, 1]);
    assert_eq!(language.asked_for_marks().len(), 1);
}

/// E15, AR-4: a provider that does not answer holds neither typing nor the scroll; its question about a text that is gone
/// is cancelled, and nothing is said.
#[test]
fn e15_ar4_a_question_about_an_old_text_is_cancelled() {
    let Started {
        _project,
        mut rt,
        language,
    } = started_with(TEXT, "");
    language.hold();
    let asked = |language: &Arc<SampleLanguage>, count: usize| {
        let language = language.clone();
        move |_: &State| language.asked_for_marks().len() == count
    };
    wait_until(&mut rt, "the question", asked(&language, 1));
    let name = TEXT.find("площадь").unwrap();
    select(&mut rt, name..name);
    type_text(&mut rt, "x");
    assert!(front_text(&rt).contains("xплощадь"), "at once");
    wait_until(&mut rt, "the end of the question", asked(&language, 2));
    let first = format!("line-marks {FILE} 0:0-16:0");
    let cancelled = [first.clone(), format!("cancelled {first}")];
    assert_eq!(language.asked_for_marks(), cancelled);
    assert_eq!(shown_by(&rt.state), [0; 0]);
    language.release();
    answered(&mut rt);
    assert_eq!(shown_by(&rt.state), LINES);
    assert_eq!(rt.state.editor.language.tools.note(), None);
}

/// E15: the setting turns the marks, their place and the questions off and on again; a language without a provider has
/// none of them.
#[test]
fn e15_the_setting_and_a_language_without_marks() {
    let Started {
        _project,
        mut rt,
        language,
    } = with_marks();
    let with = text_left(&rt);
    let set = |rt: &mut Runtime<State>, on: bool| {
        rt.update(move |s, _| settings::set(s, MARKS, on.into()));
        wait_until(rt, "the setting", move |s| {
            s.editor.front().unwrap().parts.code_view.marks.is_on() == on
        });
        settle(rt, 1);
    };
    set(&mut rt, false);
    assert_eq!(shown_by(&rt.state), [0; 0]);
    assert!(rt.find(&mark_key(0, 1)).is_none());
    assert_eq!(with - text_left(&rt), LANE + GAP_AFTER_NUMBERS);
    language.forget_the_questions();
    set(&mut rt, true);
    assert_eq!(text_left(&rt), with);
    answered(&mut rt);
    assert_eq!(language.asked_for_marks().len(), 1, "none while it was off");
    open(&mut rt, NOTES);
    settle(&mut rt, 2);
    let marks = &rt.state.editor.front().unwrap().parts.code_view.marks;
    assert!(!marks.is_on());
}
