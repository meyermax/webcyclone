//! The parameters of a function with its calls in the project (N48, NV-154).

use webcyclone_core::api::{
    languages::{Location, Target},
    text::Range,
};

use super::object::convert;
use crate::{
    editor::{
        language::{
            sample::Answers,
            tests::{put_caret, text, window_of},
        },
        text::position,
    },
    testing::{TestProject, press_keys, settle, wait_until},
};

/// The file of [`window_of`].
const FILE: &str = "src/a.ts";

/// NV-154: the calls of all the files give an object, open or not; one Undo takes it back.
#[test]
fn n48_nv154_the_calls_of_the_project_give_an_object() {
    let code = "export function sum(a: number, b: number) {}\nsum(1, 2);\n";
    let other = "import { sum } from './a';\nsum(3, 4);\n";
    let project = TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("src/b.ts", other);
    let place = |path: &str, text: &str, number: usize| {
        let (at, word) = text.match_indices("sum").nth(number).unwrap();
        Location {
            path: path.into(),
            range: Range::new(position(text, at), position(text, at + word.len())),
        }
    };
    let places = [
        place(FILE, code, 0),
        place(FILE, code, 1),
        place("src/b.ts", other, 0),
        place("src/b.ts", other, 1),
    ];
    let answers = Answers {
        places: vec![(Target::Usages, places.into())],
        ..Answers::default()
    };
    let (project, mut rt, _language) = window_of(project, code, answers);
    let on_the_disk = || std::fs::read_to_string(project.root().join("src/b.ts")).unwrap();
    put_caret(&mut rt, code.find("sum").unwrap());
    rt.update(|s, _| {
        convert(s).unwrap();
    });
    let expected =
        "export function sum({ a, b }: { a: number; b: number }) {}\nsum({ a: 1, b: 2 });\n";
    wait_until(&mut rt, "the function", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.edit.text == expected)
    });
    wait_until(&mut rt, "the other file", |_| {
        on_the_disk() == "import { sum } from './a';\nsum({ a: 3, b: 4 });\n"
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "cmd-z");
    wait_until(&mut rt, "the undo", |_| on_the_disk() == other);
    assert_eq!(text(&rt), code);
}

/// Without an answer of the server nothing is changed: a call of another file would be missed.
#[test]
fn n48_without_the_server_nothing_changes() {
    let code = "export function sum(a: number) {}\nsum(1);\n";
    let (_project, mut rt, language) = window_of(TestProject::new(), code, Answers::default());
    put_caret(&mut rt, code.find("sum").unwrap());
    rt.update(|s, _| {
        convert(s).unwrap();
    });
    wait_until(&mut rt, "the question to the server", |_| {
        language.asked().iter().any(|it| it.contains("Usages"))
    });
    settle(&mut rt, 10);
    assert_eq!(text(&rt), code);
}
