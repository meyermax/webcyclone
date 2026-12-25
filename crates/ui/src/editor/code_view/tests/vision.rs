//! Code Vision in the window (N31), against a provider that the test plays.

use std::sync::Arc;

use rune::Runtime;
use webcyclone_core::api::{
    languages::{Location, Target},
    text::{Position, Range},
};

use super::ran;
use crate::{
    editor::{
        code_view::{
            folding::view::arrow_key,
            settings,
            vision::{TOGGLE, VISION, vision_key},
        },
        language::sample::{Answers, SampleLanguage},
        tests::{open, window},
        view::{PAD_X, PAD_Y, text_key},
    },
    testing::{TestProject, click, element, rect, select, settle, type_text, wait_until},
    window::State,
};

const FILE: &str = "src/a.ts";
/// The function is on the line 1, the class on 5, its member on 6.
const TEXT: &str = "\
import x from 'x';
function used() {
  return x;
}

class Shop {
  open(): void {}
}
";

fn place(line: u32, character: u32) -> Location {
    Location {
        path: FILE.into(),
        range: Range::at(Position::new(line, character)),
    }
}

fn started(config: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new().file(FILE, TEXT).settings(config);
    let mut rt = window(&project);
    let language = SampleLanguage::new(Answers {
        places: vec![
            (Target::Usages, vec![place(2, 9), place(7, 0)]),
            (Target::Implementation, vec![place(7, 0)]),
        ],
        ..Answers::default()
    });
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open(&mut rt, FILE);
    (project, rt, language)
}

const ON: &str = "[editor]\ncode-vision = true\n";

fn counted(s: &State) -> Vec<(usize, Option<usize>, Option<usize>)> {
    let vision = &s.editor.front().unwrap().parts.code_view.vision;
    let shown = vision.shown().iter();
    shown
        .map(|of| (of.line, of.usages, of.implementations))
        .collect()
}

fn answered(rt: &mut Runtime<State>) {
    wait_until(rt, "the counts", |s| !counted(s).is_empty());
    settle(rt, 2);
}

/// N31, NV-36: the counts stand after the end of the line of the declaration, in its row; nothing is asked about what is in
/// no sight of others, and a function is not asked for its implementations.
#[test]
fn n31_nv36_the_counts_are_after_the_end_of_the_line() {
    let (_project, mut rt, language) = started(ON);
    answered(&mut rt);
    let expected = [
        (1, Some(2), None),
        (5, Some(2), Some(1)),
        (6, Some(2), Some(1)),
    ];
    assert_eq!(counted(&rt.state), expected);
    let asked = language.asked();
    let of = |target: &str| asked.iter().filter(|it| it.ends_with(target)).count();
    assert_eq!((of("Usages"), of("Implementation")), (3, 2), "{asked:?}");

    let usages = vision_key(5, Target::Usages);
    let implementations = vision_key(5, Target::Implementation);
    let label = |key: &str| element(&rt, key).label.clone();
    assert_eq!(label(&usages).as_deref(), Some("2 usages"));
    assert_eq!(label(&implementations).as_deref(), Some("1 implementation"));
    let style = rt.state.code_font.style();
    let id = rt.state.editor.front().unwrap().id;
    let [left, top, ..] = rect(&rt, &text_key(id));
    let [x, y, _, height] = rect(&rt, &usages);
    let end = left + PAD_X + rune::text::advance("class Shop {", style);
    assert!(x > end && x < end + 60., "{x} after {end}");
    assert!((y - (top + PAD_Y + 5. * style.line_px())).abs() < 0.51);
    assert_eq!(height, style.line_px());
    assert!(rect(&rt, &implementations)[0] > x);
}

/// N31: a fold keeps the counts, behind its sign; what is in the fold has none. An edit moves them at once.
#[test]
fn n31_the_counts_go_with_the_folds_and_the_edits() {
    let (_project, mut rt, _language) = started(ON);
    answered(&mut rt);
    let key = vision_key(5, Target::Usages);
    let before = rect(&rt, &key)[0];
    click(&mut rt, &arrow_key(5));
    settle(&mut rt, 2);
    assert!(rect(&rt, &key)[0] > before, "behind the sign of the fold");
    assert!(rt.find(&vision_key(6, Target::Usages)).is_none());
    select(&mut rt, 0..0);
    type_text(&mut rt, "\n");
    settle(&mut rt, 2);
    let lines: Vec<_> = counted(&rt.state).iter().map(|of| of.0).collect();
    assert_eq!(lines, [2, 6, 7]);
}

/// N31, LG-022: a press puts the caret on the name and lists the places.
#[test]
fn n31_lg022_a_press_lists_the_usages() {
    let (_project, mut rt, _language) = started(ON);
    answered(&mut rt);
    click(&mut rt, &vision_key(5, Target::Usages));
    wait_until(&mut rt, "the list", |s| {
        s.editor.language.tools.pick().is_some()
    });
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.focus, TEXT.find("Shop").unwrap());
    let pick = rt.state.editor.language.tools.pick().unwrap();
    assert_eq!(pick.rows.len(), 2);
}

/// N31: nothing is asked until a person turns it on; the command does and takes the counts away again, a setting leaves
/// one of the two out.
#[test]
fn n31_the_counts_are_off_until_they_are_wanted() {
    let (_project, mut rt, language) = started("[editor]\ncode-vision-implementations = false\n");
    settle(&mut rt, 10);
    let vision = |s: &State| s.editor.front().unwrap().parts.code_view.vision.is_asking();
    assert!(!vision(&rt.state));
    ran(&mut rt, TOGGLE, Vec::new());
    answered(&mut rt);
    let expected = [1, 5, 6].map(|line| (line, Some(2), None));
    assert_eq!(counted(&rt.state), expected);
    assert!(
        !language
            .asked()
            .iter()
            .any(|it| it.ends_with("Implementation"))
    );
    ran(&mut rt, TOGGLE, Vec::new());
    wait_until(&mut rt, "no counts", |s| counted(s).is_empty());
    let link = rt.state.editor.link.as_ref().unwrap();
    assert!(!settings::is_on(&link.settings, VISION));
}
