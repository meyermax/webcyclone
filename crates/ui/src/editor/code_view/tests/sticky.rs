//! The sticky lines in the window (E37): what stays at the top, what pushes it out, the click, the menu and the settings.

use rune::Runtime;

use super::ran;
use crate::{
    editor::{
        code_view::{
            menu::{MENU, item_key},
            settings::{is_among, is_on},
            sticky::{EXCEPT, STICKY_LINES, TOGGLE, sticky_key},
        },
        tests::{open, window},
        view::{PAD_Y, scroll_key},
    },
    seen::Seen,
    testing::{TestProject, click, element, press_keys, rect, select, settle, wait_until},
    window::State,
};

const FILE: &str = "a.ts";
/// The lines, from zero: the class and its method with a nested function, which end together with 40 lines after.
const CLASS: usize = 1;
const METHOD: usize = 2;
const CALLBACK: usize = 4;
const CALLBACK_END: usize = 35;
const METHOD_END: usize = 67;

fn text_of_the_file() -> String {
    let calls = |count: usize, indent: &str| format!("{indent}call();\n").repeat(count);
    [
        "const first = 1;\n",
        "class Animal {\n",
        "  speak(): void {\n",
        "    before();\n",
        "    each((one) => {\n",
        &calls(30, "      "),
        "    });\n",
        &calls(31, "    "),
        "  }\n",
        "}\n",
        &calls(200, ""),
    ]
    .concat()
}

fn started(settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .file(FILE, &text_of_the_file())
        .settings(settings);
    let mut rt = window(&project);
    open(&mut rt, FILE);
    settle(&mut rt, 3);
    (project, rt)
}

fn line_px(rt: &Runtime<State>) -> f32 {
    rt.state.code_font.style().line_px()
}

/// Scrolls so that the top of the viewport is `row` rows down, a part of a row too.
fn scroll_to(rt: &mut Runtime<State>, row: f32) {
    let y = PAD_Y + row * line_px(rt);
    rt.update(move |s, _| {
        let editor = &mut s.editor;
        editor.front().unwrap().scroll.set([0., y]);
        editor.seen = None;
        editor.touched();
    });
    settle(rt, 3);
    let now = rt.state.editor.front().unwrap().scroll.get()[1];
    assert!((now - y).abs() < 1., "scrolled to {now}, not to {y}");
}

/// The sticky lines that are seen: the line of the text and where it is, in rows under the top of the viewport.
fn seen(rt: &Runtime<State>) -> Vec<(usize, f32)> {
    let id = rt.state.editor.front().unwrap().id;
    let top = rect(rt, &scroll_key(id))[1];
    let headers = rt.state.editor.front().unwrap();
    let headers = headers.parts.code_view.sticky.headers().iter();
    let places = headers.filter_map(|header| {
        let [_, y, _, _] = rt.presented(&sticky_key(header.first))?.0;
        let is_seen = element(rt, &sticky_key(header.first)).opacity > 0.01;
        let row = (y - top) / line_px(rt);
        (is_seen && row > -0.99).then_some((header.first, (row * 100.).round() / 100.))
    });
    places.collect()
}

fn caret_line(rt: &Runtime<State>) -> usize {
    rt.state.editor.front().unwrap().caret_line
}

/// E37, ED-92: at their places the lines are only the text; scrolled over they stay at the top, the outer one above; the
/// end of a part pushes its line out from under the ones that stay.
#[test]
fn e37_ed92_the_first_lines_of_the_parts_stay_at_the_top() {
    let (_project, mut rt) = started("");
    assert_eq!(seen(&rt), []);
    scroll_to(&mut rt, 20.);
    let expected = [(CLASS, 0.), (METHOD, 1.), (CALLBACK, 2.)];
    assert_eq!(seen(&rt), expected);
    let drawn = |rt: &Runtime<State>, line: usize| {
        let [_, y, _, height] = rect(rt, &sticky_key(line));
        let elements = rt.elements().into_iter();
        let texts = elements.filter(|element| (element.rect[1] - y).abs() < height / 2.);
        let texts = texts.filter_map(|element| element.text);
        texts.collect::<Vec<_>>()
    };
    let elements = rt.elements();
    let seen_by_an_agent = format!("{:?}", Seen::of(&elements, true));
    assert!(!seen_by_an_agent.contains("speak"), "SEC-1");
    let withheld = Seen::of(&elements, true).withheld;
    assert!(withheld.is_empty(), "the picture is whole: {withheld:?}");
    let of_the_method = drawn(&rt, METHOD);
    for words in ["  speak(): void {", "3"] {
        let is_there = of_the_method.iter().any(|text| text == words);
        assert!(is_there, "{words}: {of_the_method:?}");
    }
    // The last row of the function is the second one of the viewport: its line has gone up by one row.
    scroll_to(&mut rt, CALLBACK_END as f32 - 1.);
    let expected = [(CLASS, 0.), (METHOD, 1.), (CALLBACK, 1.)];
    assert_eq!(seen(&rt), expected);
    scroll_to(&mut rt, CALLBACK_END as f32 + 5.);
    assert_eq!(seen(&rt), [(CLASS, 0.), (METHOD, 1.)]);
    scroll_to(&mut rt, METHOD_END as f32 + 10.);
    assert_eq!(seen(&rt), []);
}

/// E37: a click on a sticky line leads to the name in it; the same line at its own place is the text, where a click puts
/// the caret.
#[test]
fn e37_a_click_leads_to_the_line() {
    let (_project, mut rt) = started("");
    let [x, y, _, height] = rect(&rt, &sticky_key(METHOD));
    let far = x + 600.;
    rt.pointer_down(far, y + height / 2.);
    rt.pointer_up(far, y + height / 2.);
    settle(&mut rt, 2);
    let tab = rt.state.editor.front().unwrap();
    let end = tab.start_of(METHOD + 1) - 1;
    assert_eq!(
        tab.edit.focus, end,
        "the caret is where the text was pressed"
    );
    scroll_to(&mut rt, 20.);
    click(&mut rt, &sticky_key(METHOD));
    settle(&mut rt, 3);
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.focus, tab.snapshot.find("speak").unwrap());
    let top = (tab.scroll.get()[1] - PAD_Y) / line_px(&rt);
    assert!(top <= METHOD as f32, "the line is in sight: {top}");
}

/// E37: a caret that goes up does not go under the sticky lines.
#[test]
fn e37_the_caret_is_not_covered() {
    let (_project, mut rt) = started("");
    scroll_to(&mut rt, 20.);
    let at = rt.state.editor.front().unwrap().start_of(24);
    select(&mut rt, at..at);
    settle(&mut rt, 2);
    for _ in 0..6 {
        press_keys(&mut rt, "up");
        settle(&mut rt, 3);
        let row = (rt.state.editor.front().unwrap().scroll.get()[1] - PAD_Y) / line_px(&rt);
        let under = caret_line(&rt) as f32 - row;
        assert!(under > 2.99, "line {} is {under} down", caret_line(&rt));
    }
    assert_eq!(caret_line(&rt), 18);
}

/// E37: only so many lines stay as the setting says; the command and the menu of the right button turn them off, for all
/// languages or for the one of the file.
#[test]
fn e37_the_sticky_lines_are_limited_and_turned_off() {
    let (_project, mut rt) = started("[editor]\nsticky-lines-limit = 2\n");
    let is = |s: &State, key: &str| is_on(&s.editor.link.as_ref().unwrap().settings, key);
    scroll_to(&mut rt, 20.);
    let two = [(CLASS, 0.), (METHOD, 1.)];
    assert_eq!(seen(&rt), two);
    ran(&mut rt, TOGGLE, Vec::new());
    wait_until(&mut rt, "off", |s| !is(s, STICKY_LINES));
    settle(&mut rt, 3);
    assert_eq!(seen(&rt), []);
    ran(&mut rt, TOGGLE, Vec::new());
    wait_until(&mut rt, "on", |s| is(s, STICKY_LINES));
    settle(&mut rt, 3);
    assert_eq!(seen(&rt), two);
    let [x, y, _, height] = rect(&rt, &sticky_key(METHOD));
    rt.secondary_down(x + 200., y + height / 2.);
    rt.secondary_up(x + 200., y + height / 2.);
    settle(&mut rt, 2);
    assert!(rt.presented(MENU).is_some());
    click(&mut rt, &item_key(2));
    wait_until(&mut rt, "off for the language", |s| {
        let settings = &s.editor.link.as_ref().unwrap().settings;
        is_among(settings, EXCEPT, "typescript")
    });
    settle(&mut rt, 3);
    assert_eq!(seen(&rt), []);
    assert!(is(&rt.state, STICKY_LINES), "the other languages have them");
}
