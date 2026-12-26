//! The names of style sheets through the real program (L21, LG-054, docs/decisions/0208): the sheets of the project as the
//! source of the search finds them, what changes in them, the way to a declaration.

use std::time::{Duration, Instant};

use super::{bookmarks::run, *};
use webcyclone_ui::testing::{open_file, select};

const SHEET: &str = "\
@use \"names\";
$own: 1px;

.card {
  margin: 0 $own;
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
const COMPLETE: &str = "editor.complete";
const GO_TO_DECLARATION: &str = "editor.go-to-declaration";

fn project() -> TestProject {
    support::project()
        .file("a.scss", SHEET)
        .file("styles/_names.scss", NAMES)
        .file(".gitignore", "dist/\n")
        .file("dist/built.css", ":root { --main: red; --built: 1 }\n")
}

fn put_after(rt: &mut Runtime<State>, words: &str) {
    let text = &rt.state.editor.front().expect("a sheet").edit.text;
    let at = text.find(words).expect("the words") + words.len();
    select(rt, at..at);
}

/// Asks for the list at the caret until it has these labels: the project is read when somebody asks the first time.
fn until_offered(rt: &mut Runtime<State>, after: &str, expected: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        put_after(rt, after);
        run(rt, COMPLETE);
        // Escape drops the question: it has the time for an answer first.
        let patience = Instant::now() + Duration::from_secs(2);
        let labels = loop {
            settle(rt, 5);
            let labels = rt.state.editor.language.completion_labels();
            if !labels.is_empty() || Instant::now() > patience {
                break labels;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        press(rt, Key::Escape);
        if labels == *expected {
            return;
        }
        assert!(Instant::now() < deadline, "{expected:?}: {labels:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// L21, LG-054: the names of the sheets of the project are offered, the ones of a build that git ignores are not; a sheet
/// that comes later has its names there too.
#[test]
fn l21_lg054_the_names_of_the_project_are_offered() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "a.scss");
    until_offered(&mut rt, "width: $", &["$own", "$wide"]);
    until_offered(&mut rt, "var(--", &["--main"]);
    until_offered(&mut rt, "@include names.", &["lifted"]);
    let _project = project.file("styles/_more.scss", "$wild: 1;\n");
    // The names that begin so, then the one that only has the letters.
    until_offered(&mut rt, "width: $w", &["$wild", "$wide", "$own"]);
}

/// L21, LG-054: a variable, a mixin and a property lead to where another sheet declares them.
#[test]
fn l21_lg054_a_name_leads_to_its_declaration() {
    let project = project();
    let mut rt = window(&project);
    for (from, line) in [("width: $w", 3), ("names.lif", 4), ("var(--m", 1)] {
        open_file(&mut rt, "a.scss");
        put_after(&mut rt, from);
        run(&mut rt, GO_TO_DECLARATION);
        wait_until(&mut rt, from, |s| {
            place(s) == Some(("styles/_names.scss".into(), line))
        });
    }
}
