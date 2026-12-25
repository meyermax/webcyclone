//! The help in style sheets in the window (L21, docs/decisions/0208): what is marked and mended, what is offered, where a name
//! leads and what is said over a selector.

use rune::{Key, Runtime};
use webcyclone_core::api::diagnostics::{Diagnostic, Severity};

use crate::{
    editor::{
        language::{
            COMPLETE, GO_TO_DECLARATION,
            tests::{answered, labels, press, put_caret, text},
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
        .file("node_modules/b/c.css", ":root { --other: 1 }\n")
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

/// L21, LG-054: the names of the sheets of the project are offered, the ones of a library are not.
#[test]
fn l21_lg054_the_names_of_the_project_are_offered() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.scss");
    put_after(&mut rt, "width: $");
    asked(&mut rt, COMPLETE);
    assert_eq!(labels(&rt), ["$own", "$wide"]);
    press(&mut rt, Key::Escape);
    put_after(&mut rt, "var(--");
    asked(&mut rt, COMPLETE);
    assert_eq!(labels(&rt), ["--main"]);
    press(&mut rt, Key::Escape);
    // A name that comes later is there too.
    let project = project.file("_more.scss", "$wild: 1;\n");
    wait_until(&mut rt, "the new name", |s| {
        s.project.is_some() && project.root().join("_more.scss").is_file()
    });
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    loop {
        put_after(&mut rt, "width: $w");
        asked(&mut rt, COMPLETE);
        let labels = labels(&rt);
        press(&mut rt, Key::Escape);
        if labels == ["$wide", "$wild"] {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{labels:?}");
    }
}

/// L21, LG-054: a variable, a mixin and a property of the project lead to where they are declared.
#[test]
fn l21_lg054_a_name_leads_to_its_declaration() {
    let project = project();
    let mut rt = window(&project);
    let mut goes = |from: &str, file: &'static str, line: usize| {
        open_file(&mut rt, "a.scss");
        put_after(&mut rt, from);
        run(&rt, GO_TO_DECLARATION, Vec::new());
        wait_until(&mut rt, from, |s| {
            let front = s.editor.front();
            front.is_some_and(|tab| tab.name == file && tab.caret_line == line)
        });
    };
    goes("0px $o", "a.scss", 1);
    goes("width: $w", "_names.scss", 3);
    goes("names.lif", "_names.scss", 4);
    goes("var(--m", "_names.scss", 1);
}
