//! The stripe at the right edge and the corner with the problems in the window (E17).

use rune::Runtime;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, Diagnostics as _, Severity},
    text::{Position, Range},
};

use super::{ran, searched};
use crate::{
    editor::{
        changes_view::mark_at_the_edge,
        code_view::{
            corner::{COUNTS, MORE, NEXT, PREVIOUS, widget_key},
            menu::{MENU, item_key},
            stripe::{Kind, SAID, STRIPE, marks},
        },
        find,
        kinds::level::Level,
        language::{
            problems,
            sample::{Answers, PROVIDER, SampleLanguage},
            windows::PROBLEMS_WINDOW,
        },
        tests::{open, window},
        view::PAD_Y,
    },
    testing::{
        TestProject, click, element, element_text, press_keys, rect, select, settle, tree_text,
        type_text, wait_until,
    },
    window::State,
};

const FILE: &str = "a.ts";
const OTHER: &str = "b.ts";
/// The lines of the two errors, of the warning and of the note.
const ERRORS: [u32; 2] = [2, 90];
const WARNING: u32 = 40;
const NOTE: usize = 60;
/// Without the usages of the name at the caret, which have marks too.
const QUIET: &str = "[editor]\nhighlight-usages = false\n";

/// A file longer than the window with a note, whose language somebody checks.
fn started(settings: &str) -> (TestProject, Runtime<State>) {
    let lines = (0..120).map(|line| match line {
        NOTE => "// TODO: later\n".to_owned(),
        line => format!("line{line};\n"),
    });
    let text: String = lines.collect();
    let project = TestProject::new()
        .file(FILE, &text)
        .file(OTHER, "other;\n")
        .settings(settings);
    let mut rt = window(&project);
    let language = SampleLanguage::new(Answers::default());
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open(&mut rt, FILE);
    settle(&mut rt, 3);
    (project, rt)
}

/// The version of the text in front.
fn version_of(rt: &Runtime<State>) -> u32 {
    rt.state.editor.front().unwrap().version
}

/// What the language says about a version of the file.
fn say(rt: &Runtime<State>, version: Option<u32>, all: Vec<Diagnostic>) {
    let diagnostics = &rt.state.project.as_ref().unwrap().services.diagnostics;
    diagnostics
        .publish(PROVIDER.into(), FILE.into(), version, all)
        .expect("published");
}

fn publish(rt: &mut Runtime<State>) {
    let found = |line: u32, severity, message: &str| Diagnostic {
        range: Range::new(Position::new(line, 0), Position::new(line, 4)),
        severity,
        message: message.into(),
        code: Some("2322".into()),
        source: Some("ts".into()),
        tags: Vec::new(),
        related: Vec::new(),
    };
    let all = vec![
        found(ERRORS[0], Severity::Error, "the first error"),
        found(WARNING, Severity::Warning, "the warning"),
        found(ERRORS[1], Severity::Error, "the second error"),
        found(5, Severity::Hint, "the hint"),
    ];
    say(rt, Some(version_of(rt)), all);
    wait_until(rt, "the problems", |s| {
        !s.editor.language.problems.is_empty()
    });
    settle(rt, 1);
}

/// The kinds of the marks and their first lines.
fn shown(rt: &Runtime<State>) -> Vec<(Kind, usize)> {
    let tab = rt.state.editor.front().unwrap();
    let marks = marks(&rt.state, tab).into_iter();
    marks.map(|mark| (mark.kind, mark.lines.start)).collect()
}

/// The middle of the mark of a line, in the points of the window.
fn point_of(rt: &Runtime<State>, line: usize) -> (f32, f32) {
    let [x, y, _, edge] = rect(rt, STRIPE);
    let height = rt.state.code_font.style().line_px();
    let rows = rt.state.editor.front().unwrap().rows().count();
    let content = 2. * PAD_Y + rows as f32 * height;
    let (top, mark) = mark_at_the_edge(&(line..line + 1), height, content, edge, 4.);
    (x + 3., y + top + mark / 2.)
}

fn press_the_mark(rt: &mut Runtime<State>, line: usize) {
    let (x, y) = point_of(rt, line);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

fn caret_line(rt: &Runtime<State>) -> usize {
    rt.state.editor.front().unwrap().caret_line
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let element = element(rt, key);
    element.label.unwrap_or_default()
}

/// E17, ED-108: the problems, the notes and the usages have marks, the hints none, the more important ones last; the stripe
/// is as high as the text it stands for, a text without a mark has none.
#[test]
fn e17_ed108_the_stripe_has_the_problems_the_notes_and_the_usages() {
    let (_project, mut rt) = started("");
    let usage = |s: &State| {
        let tab = s.editor.front().unwrap();
        s.editor.front_usages().lines(tab.version).first().copied()
    };
    wait_until(&mut rt, "the usage", move |s| usage(s) == Some(0));
    assert_eq!(shown(&rt), [(Kind::Usage, 0), (Kind::Todo, NOTE)]);
    publish(&mut rt);
    let mut expected = vec![
        (Kind::Usage, 0),
        (Kind::Todo, NOTE),
        (Kind::Warning, WARNING as usize),
        (Kind::Error, ERRORS[0] as usize),
        (Kind::Error, ERRORS[1] as usize),
    ];
    assert_eq!(shown(&rt), expected);
    let at = rt.state.editor.front().unwrap().start_of(7);
    select(&mut rt, at..at);
    wait_until(&mut rt, "the other usage", move |s| usage(s) == Some(7));
    expected[0] = (Kind::Usage, 7);
    assert_eq!(shown(&rt), expected);
    let id = rt.state.editor.front().unwrap().id;
    let text = rect(&rt, &crate::editor::view::scroll_key(id));
    let stripe = rect(&rt, STRIPE);
    assert_eq!((stripe[1], stripe[3]), (text[1], text[3]));
    assert_eq!(stripe[0] + stripe[2], text[0] + text[2]);

    let project = TestProject::new().file("b.ts", ";\n");
    let mut rt = window(&project);
    open(&mut rt, "b.ts");
    settle(&mut rt, 3);
    assert!(rt.presented(STRIPE).is_none());
}

/// E17, ED-108: a press on a mark goes to its place, one between the marks nowhere.
#[test]
fn e17_ed108_a_press_on_a_mark_goes_there() {
    let (_project, mut rt) = started(QUIET);
    publish(&mut rt);
    for line in [ERRORS[1] as usize, NOTE, WARNING as usize] {
        press_the_mark(&mut rt, line);
        assert_eq!(caret_line(&rt), line);
        assert!(rt.state.editor.front().unwrap().edit.focused);
    }
    press_the_mark(&mut rt, ERRORS[1] as usize + 4);
    assert_eq!(caret_line(&rt), WARNING as usize, "no mark there");
}

/// E17, ED-108: of the marks at one place a press goes to the most important one.
#[test]
fn e17_ed108_a_press_goes_to_the_most_important_mark() {
    let (_project, mut rt) = started(QUIET);
    publish(&mut rt);
    let line = ERRORS[1] as usize;
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, &format!("ne{line}"));
    searched(&mut rt);
    assert!(shown(&rt).contains(&(Kind::Found, line)));
    press_the_mark(&mut rt, line);
    let tab = rt.state.editor.front().unwrap();
    let start = tab.start_of(line);
    assert_eq!(tab.edit.range(), (start, start), "the error, not the match");
}

/// E17, ED-108: the pointer over a mark shows what it says, away from it nothing.
#[test]
fn e17_ed108_the_pointer_over_a_mark_shows_what_it_says() {
    let (_project, mut rt) = started(QUIET);
    publish(&mut rt);
    let said = |rt: &mut Runtime<State>, line: usize| {
        let (x, y) = point_of(rt, line);
        rt.pointer_move(x, y);
        // The popup before it goes out.
        settle(rt, 30);
        let is_there = rt.presented(SAID).is_some();
        is_there.then(|| tree_text(rt))
    };
    let of_the_error = said(&mut rt, ERRORS[1] as usize).expect("a popup");
    assert!(of_the_error.contains("the second error"), "{of_the_error}");
    assert!(!of_the_error.contains("the first error"), "{of_the_error}");
    let of_the_note = said(&mut rt, NOTE).expect("a popup");
    assert!(of_the_note.contains("TODO: later"), "{of_the_note}");
    assert_eq!(said(&mut rt, 110), None);
    said(&mut rt, NOTE).expect("a popup");
    rt.pointer_move(5., 5.);
    settle(&mut rt, 30);
    assert!(rt.presented(SAID).is_none());
}

/// E17: an edit moves the marks of the notes at once.
#[test]
fn e17_the_marks_move_with_the_text() {
    let (_project, mut rt) = started(QUIET);
    select(&mut rt, 0..0);
    press_keys(&mut rt, "enter");
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    assert!(
        shown(&rt).contains(&(Kind::Todo, NOTE + 1)),
        "{:?}",
        shown(&rt)
    );
}

/// E17, ED-109: the corner has the number of the errors and the warnings, or a check; the arrows go round the problems,
/// a press on the numbers opens the window Problems.
#[test]
fn e17_ed109_the_corner_counts_the_problems() {
    let (_project, mut rt) = started(QUIET);
    assert!(rt.presented(NEXT).is_none());
    publish(&mut rt);
    let expected = "Errors: 2, warnings: 1, weak warnings: 0";
    assert_eq!(label(&rt, COUNTS), expected);
    let lines = [ERRORS[0], WARNING, ERRORS[1], ERRORS[0]];
    for line in lines {
        click(&mut rt, NEXT);
        settle(&mut rt, 1);
        assert_eq!(caret_line(&rt), line as usize);
    }
    click(&mut rt, PREVIOUS);
    settle(&mut rt, 1);
    assert_eq!(caret_line(&rt), ERRORS[1] as usize);
    click(&mut rt, COUNTS);
    wait_until(&mut rt, "the window Problems", |s| {
        s.tool_windows.rows(PROBLEMS_WINDOW).len() > 1
    });
}

const NOT_ANALYZED: &str = "The file is not analyzed yet";
const NO_PROBLEMS: &str = "No problems found";

/// E17, ED-109: the corner says that there are no problems only when the language has answered about the text as it is now:
/// not before the first answer, not after an edit, not when the answer is taken back.
#[test]
fn e17_ed109_there_is_no_check_before_an_answer() {
    let (_project, mut rt) = started(QUIET);
    settle(&mut rt, 20);
    assert_eq!(label(&rt, COUNTS), NOT_ANALYZED, "nobody has answered");
    let says = |rt: &mut Runtime<State>, version: Option<u32>, expected: &str| {
        say(rt, version, Vec::new());
        for _ in 0..200 {
            settle(rt, 1);
            if label(rt, COUNTS) == expected {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{:?} in place of {expected:?}", label(rt, COUNTS));
    };
    let version = version_of(&rt);
    says(&mut rt, Some(version), NO_PROBLEMS);
    select(&mut rt, 0..0);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    assert!(version_of(&rt) > version);
    assert_eq!(label(&rt, COUNTS), NOT_ANALYZED, "it is another text");
    let version = version_of(&rt);
    says(&mut rt, Some(version), NO_PROBLEMS);
    says(&mut rt, None, NOT_ANALYZED);
}

/// E17, ED-109: an answer without a problem is news for the window, which shows the check then; the same one again is none.
#[test]
fn e17_ed109_an_answer_without_problems_is_news() {
    let (_project, mut rt) = started(QUIET);
    settle(&mut rt, 20);
    say(&rt, Some(version_of(&rt)), Vec::new());
    assert!(problems::mark(&mut rt.state.editor));
    assert!(!problems::mark(&mut rt.state.editor));
}

/// E17, ED-109: the corner has no ground of its own over the line of the caret and the sticky lines; with the pointer over it
/// it has one, and its menu is seen.
#[test]
fn e17_ed109_the_corner_has_a_ground_under_the_pointer_only() {
    let (_project, mut rt) = started(QUIET);
    publish(&mut rt);
    let key = widget_key(rt.state.editor.front().unwrap().id);
    let ground = |rt: &Runtime<State>| element(rt, &key).effective_fill;
    settle(&mut rt, 30);
    assert_eq!(ground(&rt), None);
    let [x, y, width, height] = rect(&rt, COUNTS);
    rt.pointer_move(x + width / 2., y + height / 2.);
    settle(&mut rt, 30);
    assert_eq!(ground(&rt), Some(rt.state.look.editor_card()));
    rt.pointer_move(5., 5.);
    settle(&mut rt, 30);
    assert_eq!(ground(&rt), None);
}

/// What the corner of a tab says, and the middle of one of its buttons.
fn in_the_corner(rt: &Runtime<State>, id: u64, key: &str) -> (String, (f32, f32)) {
    let corner = widget_key(id);
    let elements = rt.elements();
    let found = elements.iter().find(|element| {
        element.key.as_deref() == Some(key) && element.path.split('/').any(|part| part == corner)
    });
    let found = found.unwrap_or_else(|| panic!("no {key} of the tab {id}"));
    let [x, y, width, height] = found.rect;
    let label = found.label.clone().unwrap_or_default();
    (label, (x + width / 2., y + height / 2.))
}

/// E17, E26, ED-109: each half of a split has its corner, about its own file; its buttons work in it when the person is in the
/// other one.
#[test]
fn e17_e26_each_half_has_its_corner() {
    let (_project, mut rt) = started(QUIET);
    ran(&mut rt, "editor.split-right", Vec::new());
    settle(&mut rt, 3);
    publish(&mut rt);
    let [right, left] = rt.state.editor.texts_in_sight()[..] else {
        panic!("two texts");
    };
    let counts = "Errors: 2, warnings: 1, weak warnings: 0";
    for id in [left, right] {
        assert_eq!(in_the_corner(&rt, id, COUNTS).0, counts);
    }
    let press = |rt: &mut Runtime<State>, id: u64, key: &str| {
        let (_, (x, y)) = in_the_corner(rt, id, key);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt, 3);
    };
    press(&mut rt, left, NEXT);
    assert_eq!(rt.state.editor.front, Some(left));
    assert_eq!(caret_line(&rt), ERRORS[0] as usize);
    press(&mut rt, right, MORE);
    assert_eq!(rt.state.editor.front, Some(right));
    let ([x, ..], [corner, _, width, _]) = (rect(&rt, MENU), rect(&rt, &widget_key(right)));
    assert!(x > rect(&rt, &widget_key(left))[0] && x < corner + width);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 40);
    assert!(rt.presented(MENU).is_none());

    open(&mut rt, OTHER);
    settle(&mut rt, 3);
    let other = rt.state.editor.front.unwrap();
    assert_eq!(in_the_corner(&rt, other, COUNTS).0, NOT_ANALYZED);
    assert_eq!(in_the_corner(&rt, left, COUNTS).0, counts);
    press(&mut rt, left, PREVIOUS);
    assert_eq!(rt.state.editor.front, Some(left));
    assert_eq!(caret_line(&rt), ERRORS[1] as usize, "round the start");
}

/// E17: a file that nobody checks has no corner: the check would not be true.
#[test]
fn e17_a_file_nobody_checks_has_no_corner() {
    let project = TestProject::new()
        .file("a.txt", "TODO a\n")
        .file("a.ts", "process.env.A;\n");
    let mut rt = window(&project);
    // Without a server of the language, the way from a variable to its `.env` is no check (L24).
    for file in ["a.txt", "a.ts"] {
        open(&mut rt, file);
        settle(&mut rt, 3);
        let id = rt.state.editor.front().unwrap().id;
        assert!(rt.presented(&widget_key(id)).is_none(), "{file}");
        assert!(rt.presented(STRIPE).is_some(), "{file}");
    }
}

/// E17, ED-109: with the setting the next problem is the next of the most severe ones.
#[test]
fn e17_ed109_the_next_problem_is_one_of_the_most_severe() {
    let (_project, mut rt) = started("[editor]\nnext-problem = \"most-severe\"\n");
    publish(&mut rt);
    for line in [ERRORS[0], ERRORS[1], ERRORS[0]] {
        press_keys(&mut rt, "f2");
        settle(&mut rt, 1);
        assert_eq!(caret_line(&rt), line as usize);
    }
}

/// E17, E57, ED-109: the menu of the corner hides the problems of the file by its level and makes the corner small; Escape
/// closes it.
#[test]
fn e17_ed109_the_menu_says_how_much_is_shown() {
    let (_project, mut rt) = started(QUIET);
    publish(&mut rt);
    let opens = |rt: &mut Runtime<State>| {
        click(rt, MORE);
        settle(rt, 1);
        assert!(rt.presented(MENU).is_some());
    };
    opens(&mut rt);
    let checked = |rt: &Runtime<State>| -> Vec<usize> {
        let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
        let items = menu.items().enumerate();
        items
            .filter_map(|(at, item)| item.is_checked.then_some(at))
            .collect()
    };
    // All Problems; the errors and the warnings one after another.
    assert_eq!(checked(&rt), [3, 6]);
    press_keys(&mut rt, "escape");
    // It fades out.
    settle(&mut rt, 40);
    assert!(rt.presented(MENU).is_none());

    opens(&mut rt);
    press_keys(&mut rt, "down");
    press_keys(&mut rt, "enter");
    settle(&mut rt, 40);
    assert!(rt.presented(MENU).is_none());
    assert_eq!(label(&rt, COUNTS), "The problems of the file are not shown");
    assert_eq!(shown(&rt), [(Kind::Todo, NOTE)]);
    let text = rt.state.editor.front().unwrap().snapshot.clone();
    let look = rt.state.look.clone();
    let problems = &rt.state.editor.language.problems;
    assert!(problems.decorations(&text, &look).is_empty());

    // The level is the one of the list of the command Highlighting Level.
    let level = |rt: &Runtime<State>| rt.state.editor.parts.kinds.levels.of("a.ts");
    assert_eq!(level(&rt), Level::None);
    for (item, expected, marks) in [(2, Level::Essential, 3), (3, Level::All, 4)] {
        opens(&mut rt);
        click(&mut rt, &item_key(item));
        settle(&mut rt, 40);
        assert_eq!(level(&rt), expected);
        assert_eq!(shown(&rt).len(), marks, "{expected:?}");
    }

    // Compact View: one picture without the arrows.
    assert!(rt.presented(NEXT).is_some());
    opens(&mut rt);
    click(&mut rt, &item_key(4));
    settle(&mut rt, 2);
    assert!(rt.presented(NEXT).is_none());
    assert!(rt.presented(COUNTS).is_some());
}

/// E17, E13: the lines with something found have marks while the panel of the search is open, one for a line; a press goes
/// to the match, the pointer shows the line, and the marks follow the text.
#[test]
fn e17_e13_what_is_found_in_the_file_has_marks() {
    let (_project, mut rt) = started(QUIET);
    let found = |rt: &Runtime<State>| -> Vec<usize> {
        let shown = shown(rt).into_iter();
        let found = shown.filter(|(kind, _)| *kind == Kind::Found);
        found.map(|(_, line)| line).collect()
    };
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "e8");
    searched(&mut rt);
    let lines: Vec<usize> = [8].into_iter().chain(80..90).collect();
    assert_eq!(found(&rt), lines);
    press_the_mark(&mut rt, 85);
    let tab = rt.state.editor.front().unwrap();
    let at = tab.start_of(85) + "lin".len();
    assert_eq!(tab.edit.range(), (at, at));
    let (x, y) = point_of(&rt, 8);
    rt.pointer_move(x, y);
    settle(&mut rt, 30);
    let said = element_text(&rt, SAID).expect("a popup");
    assert!(said.contains("line8;"), "{said}");
    select(&mut rt, 0..0);
    press_keys(&mut rt, "enter");
    searched(&mut rt);
    let moved: Vec<usize> = lines.iter().map(|line| line + 1).collect();
    assert_eq!(found(&rt), moved);
    find::close(&mut rt.state.editor);
    settle(&mut rt, 2);
    assert!(found(&rt).is_empty());
}
