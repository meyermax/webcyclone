//! The help in style sheets in the window (L21, docs/decisions/0208): what is marked and mended, what is offered, where a name
//! leads and what is said over a selector.

use rune::{Key, Runtime};
use webcyclone_core::api::diagnostics::{Diagnostic, Severity};

use crate::{
    editor::{
        language::{
            COMPLETE, GO_TO_DECLARATION,
            tests::{answered, labels, press, put_caret, text, typed},
        },
        tests::{run, window},
    },
    testing::{TestProject, open_file, press_keys, settle, wait_until},
    window::State,
};

const SHEET: &str = "\
@use \"names\";
$own: 1px;

.card {
  colr: red;
  margin: 0px $own;
  &:hover {
    @include names.lifted;
    color: var(--main);
    width: $wide;
  }
}
";
const NAMES: &str = "\
:root {
  --main: teal;
}
$wide: 40rem;
@mixin lifted($by: 2px) {
  top: -$by;
}
";

fn project() -> TestProject {
    TestProject::new()
        .file("a.scss", SHEET)
        .file("_names.scss", NAMES)
}

fn found(s: &State) -> Vec<Diagnostic> {
    let services = &s.project.as_ref().expect("a project").services;
    let published = services.diagnostics.of("a.scss").into_iter();
    let all = published.flat_map(|published| published.diagnostics.to_vec());
    all.collect()
}

fn asked(rt: &mut Runtime<State>, command: &str) {
    run(rt, command, Vec::new());
    settle(rt, 2);
    answered(rt);
}

fn put_after(rt: &mut Runtime<State>, words: &str) {
    let at = text(rt).find(words).expect("the words") + words.len();
    put_caret(rt, at);
}

/// L21, LG-054: a property nobody knows and a unit after zero are marked, a fix mends them.
#[test]
fn l21_lg054_what_is_wrong_is_marked_and_mended() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.scss");
    wait_until(&mut rt, "the marks", |s| found(s).len() == 2);
    let said: Vec<(Severity, String)> = found(&rt.state)
        .into_iter()
        .map(|problem| (problem.severity, problem.message))
        .collect();
    assert_eq!(
        said,
        [
            (Severity::Warning, "Unknown CSS property colr".to_owned()),
            (Severity::Information, "A zero needs no unit: px".to_owned()),
        ]
    );
    put_after(&mut rt, "  col");
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(text(&rt), SHEET.replace("colr", "color"));
    wait_until(&mut rt, "one mark", |s| found(s).len() == 1);
}

/// L21, LG-054: without a search of the project the names of the sheet itself are offered and lead to their places. With one:
/// `crates/app/tests/palettes/styles.rs`.
#[test]
fn l21_lg054_the_names_of_a_sheet_alone() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.scss");
    put_after(&mut rt, "width: $");
    asked(&mut rt, COMPLETE);
    assert_eq!(labels(&rt), ["$own"]);
    press(&mut rt, Key::Escape);
    put_after(&mut rt, "0px $o");
    run(&rt, GO_TO_DECLARATION, Vec::new());
    wait_until(&mut rt, "the variable", |s| {
        s.editor.front().is_some_and(|tab| tab.caret_line == 1)
    });
}

/// L21, LG-054: the list goes on through the dashes of a name, and what is chosen is written once. A new line and a number
/// open no list, so Enter stays Enter.
#[test]
fn l21_lg054_a_name_with_dashes_is_typed() {
    let project = TestProject::new().file("a.scss", "a {\n    \n}\n");
    let mut rt = window(&project);
    open_file(&mut rt, "a.scss");
    put_after(&mut rt, "a {\n    ");
    typed(&mut rt, "background-c");
    answered(&mut rt);
    assert_eq!(
        labels(&rt)[..2],
        ["background-clip", "background-color"],
        "{:?}",
        labels(&rt)
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(text(&rt), "a {\n    background-color: \n}\n");
    typed(&mut rt, "red;");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(labels(&rt), <[String; 0]>::default(), "a new line");
    press(&mut rt, Key::Enter);
    typed(&mut rt, "width: 50%");
    answered(&mut rt);
    assert_eq!(labels(&rt), <[String; 0]>::default(), "a number");
    let lines = "    background-color: red;\n    \n    width: 50%\n";
    assert_eq!(text(&rt), format!("a {{\n{lines}}}\n"));
}
