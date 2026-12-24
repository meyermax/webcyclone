//! The notes in the text of the window (N40, NV-97, NV-99, docs/decisions/0185). The tool window needs the sources of the
//! search: `crates/app/tests/palettes/todo.rs`.

use rune::{Color, Runtime};
use webcyclone_core::{SettingsLayer, api::values::Value};

use super::{DARK, LIGHT, highlights, patterns::PATTERNS};
use crate::{
    editor::{
        code_view::stripe::{Kind, marks},
        tests::{open, window},
    },
    testing::{TestProject, press_keys, settle, type_text, wait_until},
    window::{State, set_dark},
};

const TEXT: &str = "\
code(); // TODO: first
        //  goes on
        // plain
const text = \"TODO no\";
// HACK it
";

/// The words with a color of their own, and the color.
fn colored(rt: &Runtime<State>) -> Vec<(String, Color)> {
    let tab = rt.state.editor.front().unwrap();
    let highlights = highlights(&rt.state, tab).into_iter();
    let words = highlights.map(|it| {
        let words = &tab.snapshot[it.start as usize..it.end as usize];
        (words.to_owned(), it.fg.unwrap())
    });
    words.collect()
}

fn with(color: u32, words: &[&str]) -> Vec<(String, Color)> {
    let words = words.iter();
    words
        .map(|words| ((*words).to_owned(), Color::srgb(color)))
        .collect()
}

/// NV-97: a note in a comment has its color, with the lines that go on with it; the words of the code have not. The dark
/// theme has another color than the light one.
#[test]
fn n40_nv97_a_note_has_its_color() {
    let project = TestProject::new().file("a.ts", TEXT);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    wait_until(&mut rt, "the notes", |s| {
        s.editor
            .front()
            .is_some_and(|tab| !tab.parts.code_view.todos.is_empty())
    });
    for (dark, color) in [(false, LIGHT), (true, DARK)] {
        rt.update(move |s, _| set_dark(s, dark));
        settle(&mut rt, 2);
        assert_eq!(colored(&rt), with(color, &["TODO: first", "goes on"]));
    }
    press_keys(&mut rt, "enter up");
    type_text(&mut rt, "// fixme now");
    wait_until(&mut rt, "the new note", |s| {
        let tab = s.editor.front().unwrap();
        tab.parts.code_view.todos.len() == 2
    });
    let expected = with(DARK, &["fixme now", "TODO: first", "goes on"]);
    assert_eq!(colored(&rt), expected);
}

/// NV-99: the patterns of the settings say what a note is and which color it has; a new value is seen in the open text,
/// on the stripe too.
#[test]
fn n40_nv99_the_patterns_of_the_person() {
    let settings = "[todo]\npatterns = ['\\bHACK\\b.* ;; case #102030']\n";
    let project = TestProject::new().file("a.ts", TEXT).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    wait_until(&mut rt, "the note", |s| {
        s.editor
            .front()
            .is_some_and(|tab| !tab.parts.code_view.todos.is_empty())
    });
    assert_eq!(colored(&rt), with(0x10_20_30, &["HACK it"]));
    let on_the_stripe = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        let marks = marks(&rt.state, tab).into_iter();
        let notes = marks.filter(|mark| mark.kind == Kind::Todo);
        notes.map(|mark| mark.lines.start).collect::<Vec<_>>()
    };
    assert_eq!(on_the_stripe(&rt), [4]);
    let settings = &rt.state.project.as_ref().unwrap().settings;
    let own = Value::Texts(vec!["plain".into()]);
    drop(settings.set(SettingsLayer::User, PATTERNS, own).unwrap());
    wait_until(&mut rt, "the new pattern", |s| {
        let tab = s.editor.front().unwrap();
        tab.parts.code_view.todos.first().map(|todo| todo.line) == Some(2)
    });
    assert_eq!(on_the_stripe(&rt), [2]);
}
