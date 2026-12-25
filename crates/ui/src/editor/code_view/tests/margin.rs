//! The margin before the text in the window (E36): the numbers of the lines, the kinds of the marks, the menu.

use rune::Runtime;
use webcyclone_core::api::{
    languages::{LineMark, LineMarkKind, Location},
    text::{Position, Range},
    texts::Message,
};

use super::ran;
use crate::{
    editor::{
        code_view::{
            folding::view::arrow_key,
            margin::{
                ABSOLUTE, CONFIGURE_ICONS, HIDDEN, IMPLEMENTED, IMPLEMENTS, INDENT_GUIDES,
                LINE_NUMBERS, OVERRIDDEN, OVERRIDES, RELATIVE, TOGGLE_INDENT_GUIDES,
                TOGGLE_LINE_NUMBERS,
            },
            marks::{MARKS, mark_key},
            menu::{MENU, item_key},
            settings::{choice, is_on},
        },
        guides::guide_key,
        language::sample::{Answers, SampleLanguage},
        tests::{open, window},
        view::text_key,
    },
    testing::{TestProject, click, rect, select, settle, wait_until},
    window::State,
};

const FILE: &str = "a.ts";
const TEXT: &str = "a();\nfunction b() {\n    c();\n}\nd();\n";

fn started(settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file(FILE, TEXT).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, FILE);
    settle(&mut rt, 2);
    (project, rt)
}

/// The numbers before the lines as they are seen, from the top.
fn numbers(rt: &Runtime<State>) -> Vec<String> {
    let id = rt.state.editor.front().unwrap().id;
    let [left, _, width, _] = rect(rt, &format!("editor-gutter-{id}"));
    let in_the_gutter = |rect: [f32; 4]| rect[0] >= left && rect[0] + rect[2] <= left + width;
    let elements = rt.elements().into_iter();
    // A sticky line at its own place has its number and is not seen.
    let is_seen = |opacity: f32| opacity > 0.01;
    let texts = elements.filter(|element| {
        in_the_gutter(element.rect) && is_seen(element.opacity * element.layer_opacity)
    });
    let texts = texts.filter_map(|element| element.text);
    // The path to the caret is under the text, not beside it.
    texts.filter(|text| text.parse::<usize>().is_ok()).collect()
}

fn text_left(rt: &Runtime<State>) -> f32 {
    rect(rt, &text_key(rt.state.editor.front().unwrap().id))[0]
}

/// Waits until a setting has the value: it is written aside.
fn until(rt: &mut Runtime<State>, key: &str, value: &str) {
    wait_until(rt, &format!("{key} = {value}"), |s| {
        let settings = &s.editor.link.as_ref().unwrap().settings;
        match value {
            "true" | "false" => is_on(settings, key) == (value == "true"),
            _ => choice(settings, key) == value,
        }
    });
    settle(rt, 2);
}

/// The right button over the numbers.
fn open_the_menu(rt: &mut Runtime<State>) {
    let id = rt.state.editor.front().unwrap().id;
    let [x, y, width, _] = rect(rt, &format!("editor-gutter-{id}"));
    rt.secondary_down(x + width / 2., y + 40.);
    rt.secondary_up(x + width / 2., y + 40.);
    settle(rt, 2);
    assert!(rt.presented(MENU).is_some(), "the menu is open");
}

/// E36, ED-85: the setting numbers the lines by their place, by the distance from the caret or not at all; the ones by the
/// distance follow the caret.
#[test]
fn e36_ed85_the_lines_are_numbered_as_the_setting_says() {
    let on_the_third = |settings: &str| {
        let (_project, mut rt) = started(settings);
        let at = TEXT.find("c();").unwrap();
        select(&mut rt, at..at);
        (numbers(&rt), text_left(&rt))
    };
    let (absolute, left) = on_the_third("");
    assert_eq!(absolute, ["1", "2", "3", "4", "5", "6"]);
    let (relative, with) = on_the_third("[editor]\nline-numbers = \"relative\"\n");
    assert_eq!(relative, ["2", "1", "0", "1", "2", "3"]);
    assert_eq!(with, left);
    let (hybrid, _) = on_the_third("[editor]\nline-numbers = \"hybrid\"\n");
    assert_eq!(hybrid, ["2", "1", "3", "1", "2", "3"]);
    let (hidden, without) = on_the_third("[editor]\nline-numbers = \"hidden\"\n");
    assert!(hidden.is_empty(), "{hidden:?}");
    assert!(without < left, "the text has their place");
}

/// E36, ED-84: the menu of the right button over the margin shows and hides the numbers and the guides, numbers the lines
/// in another way and has a check beside what is so now; the arrows that fold stay.
#[test]
fn e36_ed84_the_menu_of_the_margin() {
    let (_project, mut rt) = started("");
    let checked = |rt: &Runtime<State>| -> Vec<String> {
        let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
        let items = menu.items().filter(|item| item.is_checked);
        items.map(|item| item.title.clone()).collect()
    };
    // The breakpoint of the line has its items before these (R8).
    let choose = |rt: &mut Runtime<State>, title: &str| {
        let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
        let at = menu.items().position(|item| item.title == title);
        click(rt, &item_key(at.unwrap_or_else(|| panic!("no {title}"))));
    };
    assert!(rt.find(&guide_key(2, 0)).is_some());
    open_the_menu(&mut rt);
    let expected = [
        "Show Line Numbers",
        "Show Indent Guides",
        "Sticky Lines",
        "Breadcrumbs",
        "Absolute",
    ];
    assert_eq!(checked(&rt), expected);
    choose(&mut rt, "Show Line Numbers");
    until(&mut rt, LINE_NUMBERS, HIDDEN);
    assert!(rt.state.editor.parts.code_view.menu.is_none());
    assert!(numbers(&rt).is_empty());
    assert!(rt.find(&arrow_key(1)).is_some());
    open_the_menu(&mut rt);
    assert_eq!(
        checked(&rt),
        ["Show Indent Guides", "Sticky Lines", "Breadcrumbs"]
    );
    choose(&mut rt, "Relative");
    until(&mut rt, LINE_NUMBERS, RELATIVE);
    assert_eq!(numbers(&rt)[..2], ["0", "1"], "by the distance");
    open_the_menu(&mut rt);
    choose(&mut rt, "Show Indent Guides");
    until(&mut rt, INDENT_GUIDES, "false");
    assert!(rt.find(&guide_key(2, 0)).is_none());
}

/// E36: the commands do the same, for the keys of a person and Find Action; Configure Gutter Icons opens the settings
/// with the ones of the margin.
#[test]
fn e36_the_commands_of_the_margin() {
    let (_project, mut rt) = started("[editor]\nline-numbers = \"hybrid\"\n");
    ran(&mut rt, TOGGLE_LINE_NUMBERS, Vec::new());
    until(&mut rt, LINE_NUMBERS, HIDDEN);
    assert!(numbers(&rt).is_empty());
    ran(&mut rt, TOGGLE_LINE_NUMBERS, Vec::new());
    until(&mut rt, LINE_NUMBERS, ABSOLUTE);
    assert_eq!(numbers(&rt)[..2], ["1", "2"]);
    ran(&mut rt, TOGGLE_INDENT_GUIDES, Vec::new());
    until(&mut rt, INDENT_GUIDES, "false");
    assert!(rt.find(&guide_key(2, 0)).is_none());
    ran(&mut rt, TOGGLE_INDENT_GUIDES, Vec::new());
    until(&mut rt, INDENT_GUIDES, "true");
    assert!(rt.find(&guide_key(2, 0)).is_some());
    ran(&mut rt, CONFIGURE_ICONS, Vec::new());
    let shown = rt.state.settings_window.shown();
    let marks = [MARKS, IMPLEMENTED, IMPLEMENTS, OVERRIDDEN, OVERRIDES];
    assert_eq!(shown, marks, "the page of the marks");
}

/// E36, ED-91: each kind of the marks of inheritance has a setting of its own; the place of the marks stays.
#[test]
fn e36_ed91_each_kind_of_marks_is_turned_off_by_itself() {
    let kinds = [
        ("implemented", LineMarkKind::Implemented, 1),
        ("implements", LineMarkKind::Implements, 0),
        ("overridden", LineMarkKind::Overridden, 1),
        ("overrides", LineMarkKind::Overrides, 0),
    ];
    for (off, ..) in kinds {
        let settings = format!("[editor]\ngutter-{off} = false\n");
        let project = TestProject::new().file(FILE, TEXT).settings(&settings);
        let mut rt = window(&project);
        let mark = |line: usize, kind| LineMark {
            name: Range::at(Position::new(line as u32, 0)),
            kind,
            tooltip: Message::new("mark").with("text", "a mark"),
            // One above that leads nowhere is left out.
            targets: vec![Location {
                path: FILE.into(),
                range: Range::at(Position::new(4, 0)),
            }],
        };
        let marks = kinds.iter().enumerate();
        let marks = marks.map(|(line, (_, kind, _))| mark(line, *kind));
        let language = SampleLanguage::new(Answers {
            marks: marks.collect(),
            ..Answers::default()
        });
        let registry = rt.state.project.as_ref().unwrap().registry.clone();
        language.register(&registry).expect("the provider");
        open(&mut rt, FILE);
        wait_until(&mut rt, "the marks", |s| {
            let marks = &s.editor.front().unwrap().parts.code_view.marks;
            marks.shown().len() == kinds.len()
        });
        settle(&mut rt, 1);
        for (line, (name, _, column)) in kinds.iter().enumerate() {
            let is_shown = rt.find(&mark_key(line, *column)).is_some();
            assert_eq!(is_shown, *name != off, "{name} without {off}");
        }
    }
}
