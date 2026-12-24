//! The indentation of what is typed and pasted, in the window (N53).

use std::sync::Arc;

use rune::Runtime;
use webcyclone_core::api::text::{Position, Range, TextEdit};

use crate::{
    editor::language::{
        sample::{Answers, SampleLanguage},
        tests::{answered, put_caret, text, typed, window_of},
    },
    testing::{TestProject, press_keys, select, settle},
    window::State,
};

fn window(settings: &str, text: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new().settings(&format!("[editor]\n{settings}\n"));
    let (project, mut rt, language) = window_of(project, text, Answers::default());
    rt.use_clipboard(&rune::clipboard::memory());
    (project, rt, language)
}

/// N53: `;` aligns its line, in one step of undo with it; not when the setting is off.
#[test]
fn n53_a_semicolon_aligns_its_line() {
    let before = "if (a) {\nb()\n}\n";
    let type_it = |settings: &str| {
        let (project, mut rt, _) = window(settings, before);
        put_caret(&mut rt, "if (a) {\nb()".len());
        typed(&mut rt, ";");
        settle(&mut rt, 2);
        (text(&rt).to_owned(), rt, project)
    };
    let (after, mut rt, _project) = type_it("indent-size = 2");
    assert_eq!(after, "if (a) {\n  b();\n}\n");
    typed(&mut rt, "c");
    assert_eq!(
        text(&rt),
        "if (a) {\n  b();c\n}\n",
        "the caret is behind it"
    );
    for _ in 0..2 {
        press_keys(&mut rt, "cmd-z");
        settle(&mut rt, 1);
    }
    assert_eq!(text(&rt), before);
    let (after, ..) = type_it("align-on-typing = false");
    assert_eq!(after, "if (a) {\nb();\n}\n");
}

const PASTED_INTO: &str =
    "class A {\n    a() {\n        if (b)\n            c();\n    }\n}\nif (d) {\n\n}\n";

/// Copies the `if` of the class and pastes it into the last braces.
fn copied_and_pasted(rt: &mut Runtime<State>) {
    let start = PASTED_INTO.find("if (b)").unwrap();
    let end = PASTED_INTO.find("c();").unwrap() + 4;
    select(rt, start..end);
    press_keys(rt, "cmd-c");
    settle(rt, 1);
    put_caret(rt, PASTED_INTO.len() - 3);
    press_keys(rt, "cmd-v");
    settle(rt, 3);
}

/// N53: a block takes the indentation of its place, and its lines stay as deep in it as they were where it was copied; the
/// setting `none` leaves the text as it was copied.
#[test]
fn n53_a_pasted_block_is_indented_for_its_place() {
    let after = |pasted: &str| PASTED_INTO.replace("{\n\n}", &format!("{{\n{pasted}\n}}"));
    let (_project, mut rt, language) = window("", PASTED_INTO);
    copied_and_pasted(&mut rt);
    assert_eq!(text(&rt), after("    if (b)\n        c();"));
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 1);
    assert_eq!(text(&rt), PASTED_INTO, "one step");
    let formats = |language: &SampleLanguage| {
        let asked = language.asked().into_iter();
        let asked = asked.filter(|question| question.starts_with("format"));
        asked.collect::<Vec<_>>()
    };
    assert_eq!(formats(&language), Vec::<String>::new());

    let (_project, mut rt, _) = window("reformat-on-paste = \"none\"", PASTED_INTO);
    copied_and_pasted(&mut rt);
    assert_eq!(text(&rt), after("if (b)\n            c();"));
}

/// N53: Reformat block has the formatter of the language format what was pasted, and only that; a language without one is
/// not a mistake to say.
#[test]
fn n53_a_pasted_block_is_reformatted() {
    let settings = "reformat-on-paste = \"reformat-block\"";
    let (_project, mut rt, language) = window(settings, PASTED_INTO);
    let edit = TextEdit {
        range: Range::new(Position::new(7, 6), Position::new(7, 7)),
        new_text: String::new(),
    };
    language.says(|answers| answers.formatted = Some(vec![edit]));
    copied_and_pasted(&mut rt);
    answered(&mut rt);
    let asked = language.asked();
    let format = asked.iter().find(|question| question.starts_with("format"));
    assert_eq!(format.map(String::as_str), Some("format src/a.ts 7:0-8:12"));
    let after = "if (d) {\n    if(b)\n        c();\n}\n";
    assert!(text(&rt).ends_with(after), "{}", text(&rt));

    let (_project, mut rt, language) = window(settings, PASTED_INTO);
    language.says(|answers| answers.formatted = None);
    copied_and_pasted(&mut rt);
    answered(&mut rt);
    assert_eq!(rt.state.editor.language.tools.note(), None);
}
