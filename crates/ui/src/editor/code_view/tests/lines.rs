//! The blanks, the lines at the columns and between the methods, and the braces of the block in the window (E39).

use rune::Runtime;

use super::ran;
use crate::{
    editor::{
        code_view::{
            lines::{guide_key, separator_key},
            settings::is_on,
            whitespaces::{TOGGLE, WHITESPACES, blanks_key},
        },
        tests::{open, window},
        view::{PAD_X, PAD_Y, scroll_key, text_key},
    },
    testing::{TestProject, element, rect, select, settle, type_text, wait_until},
    window::State,
};

const FILE: &str = "a.ts";
const TEXT: &str = "class A {\n  b() { c(1, 2); }\n\n  d() {}\n}\n";

fn started(settings: &str, text: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file(FILE, text).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, FILE);
    settle(&mut rt, 3);
    (project, rt)
}

/// The signs over the blanks of the first rows, as they are painted: where each piece begins and what it is.
fn signs(rt: &mut Runtime<State>) -> Vec<String> {
    let painted = rt.frame_snapshot(1. / 60.).snapshot;
    let texts = painted.commands.iter().filter_map(|command| match command {
        rune::PaintCommand::Text(run) => Some(run.display.to_string()),
        _ => None,
    });
    let is_of_signs = |text: &String| text.contains(['·', '→']);
    texts.filter(is_of_signs).collect()
}

/// E39, ED-103: the command draws the blanks and takes them away; the settings say which.
#[test]
fn e39_ed103_the_blanks_are_drawn() {
    let (_project, mut rt) = started("", "a b;\n\tc;  \n");
    assert_eq!(signs(&mut rt), [""; 0]);
    let until = |rt: &mut Runtime<State>, on: bool| {
        wait_until(rt, "the setting", |s| {
            is_on(&s.editor.link.as_ref().unwrap().settings, WHITESPACES) == on
        });
        settle(rt, 2);
    };
    ran(&mut rt, TOGGLE, Vec::new());
    until(&mut rt, true);
    let of_the_second = signs(&mut rt).pop().unwrap();
    assert_eq!(signs(&mut rt)[0], " ·");
    assert!(of_the_second.starts_with('→') && of_the_second.ends_with("··"));
    let id = rt.state.editor.front().unwrap().id;
    let [_, y, ..] = rect(&rt, &blanks_key(1));
    let line = rt.state.code_font.style().line_px();
    let top = rect(&rt, &text_key(id))[1];
    assert!((y - top - PAD_Y - line).abs() < 1., "beside its line");
    ran(&mut rt, TOGGLE, Vec::new());
    until(&mut rt, false);
    assert_eq!(signs(&mut rt), [""; 0]);

    let only_selected = "\
[editor]
show-whitespaces = true
whitespaces-leading = false
whitespaces-inner = false
whitespaces-trailing = false
";
    let (_project, mut rt) = started(only_selected, "a b c;\n");
    assert_eq!(signs(&mut rt), [""; 0]);
    select(&mut rt, 2..5);
    settle(&mut rt, 2);
    assert_eq!(signs(&mut rt), ["   ·"]);
}

/// E39, ED-104: a vertical line stands behind the column of the hard wrap and at each column of the list, as high as the
/// place of the text; they do not make the text wider.
#[test]
fn e39_ed104_the_lines_at_the_columns() {
    let (_project, mut rt) = started("", TEXT);
    let digit = rune::text::advance("0", rt.state.code_font.style());
    let id = rt.state.editor.front().unwrap().id;
    let column = |rt: &Runtime<State>, column: usize| {
        let [x, _, width, height] = rect(rt, &guide_key(column));
        let of_the_text = rect(rt, &text_key(id))[0] + PAD_X;
        assert!(width <= 1.5);
        assert!((x - of_the_text - column as f32 * digit).abs() < 1.);
        height
    };
    let height = rect(&rt, &scroll_key(id))[3];
    assert!((column(&rt, 120) - height).abs() < 1., "to the bottom");
    drop(rt);

    let settings = "[editor]\nhard-wrap-at = 0\nvisual-guides = [\"8\", \"20\", \"x\", \"9000\"]\n";
    let (_project, rt) = started(settings, TEXT);
    column(&rt, 8);
    column(&rt, 20);
    for none in [0, 120, 9000] {
        assert!(rt.find(&guide_key(none)).is_none(), "{none}");
    }
    let widest = "[editor]\nhard-wrap-at = 900\n";
    let (_project, rt) = started(widest, TEXT);
    let of_the_text = element(&rt, &text_key(id)).rect;
    let [x, _, width, _] = rect(&rt, &scroll_key(id));
    assert!(of_the_text[0] + of_the_text[2] <= x + width + 1.);

    let (_project, rt) = started("[editor]\nshow-visual-guides = false\n", TEXT);
    assert!(rt.find(&guide_key(120)).is_none());
}

/// E39, ED-105, ED-106: a line over the second method, which goes with an edit above it; the braces around the caret.
#[test]
fn e39_ed105_ed106_the_methods_and_the_block() {
    let settings = "[editor]\nmethod-separators = true\nhighlight-current-scope = true\n";
    let (_project, mut rt) = started(settings, TEXT);
    let y = |rt: &Runtime<State>, line: usize| rect(rt, &separator_key(line))[1];
    let before = y(&rt, 3);
    assert!(rt.find(&separator_key(1)).is_none(), "the first method");
    let at = TEXT.find("\n\n").unwrap() + 1;
    select(&mut rt, at..at);
    type_text(&mut rt, "\n");
    settle(&mut rt, 2);
    let line = rt.state.code_font.style().line_px();
    assert!((y(&rt, 4) - before - line).abs() < 1.);

    let braces = |rt: &Runtime<State>| -> Vec<String> {
        let marks = rt.elements().into_iter();
        let marks = marks.filter(|element| element.role == "mark");
        marks.filter_map(|mark| mark.label.or(mark.text)).collect()
    };
    let inside = rt
        .state
        .editor
        .front()
        .unwrap()
        .snapshot
        .find("c(1")
        .unwrap();
    select(&mut rt, inside..inside);
    settle(&mut rt, 3);
    assert_eq!(
        braces(&rt)
            .iter()
            .filter(|text| ["{", "}"].contains(&text.as_str()))
            .count(),
        2
    );
    let plain = "[editor]\nhighlight-current-scope = false\n";
    let (_project, mut rt) = started(plain, TEXT);
    let inside = TEXT.find("c(1").unwrap();
    select(&mut rt, inside..inside);
    settle(&mut rt, 3);
    assert!(!braces(&rt).iter().any(|text| text == "{"));
    assert!(rt.find(&separator_key(3)).is_none());
}
