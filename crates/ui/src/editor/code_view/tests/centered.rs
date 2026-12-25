//! The text in the middle of the window in Distraction-Free Mode (U58).

use rune::Runtime;

use super::ran;
use crate::{
    editor::{
        code_view::stripe,
        tests::{open, window},
        view::{PAD_X, scroll_key, text_key},
    },
    testing::{TestProject, rect, settle},
    view_modes::DISTRACTION_FREE,
    window::State,
};

fn started(name: &str, text: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file(name, text);
    let mut rt = window(&project);
    open(&mut rt, name);
    settle(&mut rt, 3);
    (project, rt)
}

/// How wide `columns` letters are.
fn letters(rt: &Runtime<State>, columns: usize) -> f32 {
    columns as f32 * rune::text::advance("0", rt.state.code_font.style())
}

#[test]
fn u58_ui103_the_text_stands_in_the_middle_without_the_numbers() {
    let (_project, mut rt) = started("a.ts", "one();\ntwo();\n");
    let id = rt.state.editor.front().unwrap().id;
    let margin = |rt: &Runtime<State>| rect(rt, &format!("editor-margin-{id}"))[2];
    let numbers = |rt: &Runtime<State>| rect(rt, &format!("editor-gutter-{id}"))[2];
    let (margin_before, numbers_before) = (margin(&rt), numbers(&rt));
    ran(&mut rt, DISTRACTION_FREE, Vec::new());
    settle(&mut rt, 40);
    assert!(numbers(&rt) < numbers_before - letters(&rt, 2));
    let across = rect(&rt, &scroll_key(id))[2];
    let text = letters(&rt, 120) + 2. * PAD_X;
    let after = across - margin(&rt) - text - stripe::WIDTH;
    assert!(after > 50., "{after}");
    // The marks that stand before the text are a little of the left side.
    let marks = margin(&rt) - after;
    assert!((0. ..60.).contains(&marks), "{marks} {after}");
    let field = rect(&rt, &text_key(id))[0] - rect(&rt, &scroll_key(id))[0];
    assert!((field - margin(&rt)).abs() < 1., "{field}");
    ran(&mut rt, DISTRACTION_FREE, Vec::new());
    settle(&mut rt, 40);
    assert_eq!(margin(&rt), margin_before);
    assert_eq!(numbers(&rt), numbers_before);
}

/// The lines may be as wide as the person says; one that wraps is not wider than the others.
#[test]
fn u58_ui103_the_text_is_as_wide_as_the_lines_may_be() {
    let project = TestProject::new()
        .file("a.txt", &"word ".repeat(200))
        .settings("[editor]\nhard-wrap-at = 60\n");
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    settle(&mut rt, 3);
    let id = rt.state.editor.front().unwrap().id;
    let field = |rt: &Runtime<State>| rect(rt, &text_key(id))[2];
    let wide = field(&rt);
    ran(&mut rt, DISTRACTION_FREE, Vec::new());
    settle(&mut rt, 40);
    let narrow = field(&rt);
    assert!(narrow < wide - 100., "{narrow} {wide}");
    let expected = letters(&rt, 60) + 2. * PAD_X;
    assert!((narrow - expected).abs() < 2., "{narrow} {expected}");
}
