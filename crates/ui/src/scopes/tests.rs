//! The scopes in the window (U50, NV-187, UI-180, docs/decisions/0193). The search in a scope, the notes and the problems
//! of one are tested beside theirs: `crates/app/tests/find/within.rs`, `crates/app/tests/palettes/todo.rs`,
//! `crates/ui/src/editor/problems/tests.rs`.

use std::{fs, path::Path};

use rune::Runtime;

use super::*;
use crate::testing::{TestProject, headless, settle, until_open, wait_until};

const OF_THE_PROJECT: &str = ".webcyclone/scopes.toml";

const MINE: &str = "\
[[scope]]
name = \"Source\"
files = [\"mine/\"]
color = \"red\"

[[scope]]
name = \"Docs\"
files = [\"docs/\", \"*.md\"]
color = \"blue\"
";

const OURS: &str = "\
[[scope]]
name = \"Source\"
files = [\"src/\", \"!*.spec.ts\"]
color = \"green\"

[[scope]]
name = \"Specs\"
files = [\"*.spec.ts\"]
";

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    settle(&mut rt, 2);
    rt
}

fn names(s: &State) -> Vec<&str> {
    let scopes = s.editor.parts.scopes.all().iter();
    scopes.map(|scope| scope.name.as_str()).collect()
}

fn until_named(rt: &mut Runtime<State>, expected: &[&str]) {
    wait_until(rt, "the scopes are read", |s| names(s) == expected);
}

/// NV-187, UI-180: the scopes of the project come before the ones of the person, and its scope stands for theirs with the
/// name; both files are read again when they change.
#[test]
fn u50_nv187_the_scopes_of_the_project_and_of_the_person() {
    let project = TestProject::new().file(OF_THE_PROJECT, OURS);
    let mine = project.paths().config_dir().join(FILE);
    fs::write(&mine, MINE).unwrap();
    let mut rt = window(&project);
    until_named(&mut rt, &["Source", "Specs", "Docs"]);
    let source = |s: &State| s.editor.parts.scopes.find("Source").unwrap().masks.clone();
    assert_eq!(source(&rt.state), ["src/", "!*.spec.ts"]);

    fs::remove_file(project.root().join(OF_THE_PROJECT)).unwrap();
    until_named(&mut rt, &["Source", "Docs"]);
    assert_eq!(source(&rt.state), ["mine/"]);

    // One that is wrong is left out and said, the other stays.
    let wrong = MINE.replace("color = \"red\"", "color = \"pink\"");
    fs::write(&mine, wrong).unwrap();
    until_named(&mut rt, &["Docs"]);
    let errors = &rt.state.editor.parts.scopes.errors;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].place.ends_with("scopes.toml, line 4"),
        "{errors:?}"
    );
    fs::write(&mine, MINE).unwrap();
    until_named(&mut rt, &["Source", "Docs"]);
    assert!(rt.state.editor.parts.scopes.errors.is_empty());
}

/// NV-187: a file has the color of the first scope with a color that has it, and so has a directory that is in the scope
/// as a whole.
#[test]
fn u50_nv187_a_scope_gives_its_files_a_color() {
    let project = TestProject::new().file(OF_THE_PROJECT, OURS);
    fs::write(project.paths().config_dir().join(FILE), MINE).unwrap();
    let mut rt = window(&project);
    until_named(&mut rt, &["Source", "Specs", "Docs"]);
    let s = &rt.state;
    let [green, blue] = [ColorRole::AnsiGreen, ColorRole::AnsiBlue].map(|role| tint(&s.look, role));
    assert_eq!(background(s, "src/a.ts", false), Some(green));
    // The first one with a color: this file is of both.
    assert_eq!(background(s, "src/a.md", false), Some(green));
    assert_eq!(background(s, "README.md", false), Some(blue));
    assert_eq!(background(s, "src/a.spec.ts", false), None, "no color");
    assert_eq!(background(s, "lib/a.ts", false), None);
    for (directory, color) in [
        ("src", Some(green)),
        ("src/deep", Some(green)),
        ("docs", Some(blue)),
        ("lib", None),
        ("", None),
    ] {
        assert_eq!(background(s, directory, true), color, "{directory}");
    }
}

/// NV-187: the project itself has no color, not even when a scope has every file of it.
#[test]
fn u50_nv187_the_project_has_no_color() {
    let all = "[[scope]]\nname = \"All\"\nfiles = [\"*\"]\ncolor = \"red\"\n";
    let project = TestProject::new().file(OF_THE_PROJECT, all);
    let mut rt = window(&project);
    until_named(&mut rt, &["All"]);
    let red = tint(&rt.state.look, ColorRole::AnsiRed);
    assert_eq!(background(&rt.state, "src", true), Some(red));
    assert_eq!(background(&rt.state, "", true), None);
}

/// UI-180: Edit Scopes and Edit Scopes of the Project open the file in the window, made with an example when there is none; one
/// that is there stays as it is.
#[test]
fn u50_ui180_the_files_of_the_scopes_open() {
    for (command, of_the_project) in [(EDIT, false), (EDIT_OF_THE_PROJECT, true)] {
        for there in [None, Some("# mine\n")] {
            let project = TestProject::new();
            let file = match of_the_project {
                true => project.root().join(OF_THE_PROJECT),
                false => project.paths().config_dir().join(FILE),
            };
            if let Some(text) = there {
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(&file, text).unwrap();
            }
            let mut rt = window(&project);
            let runner = &rt.state.project.as_ref().unwrap().runner;
            runner
                .execute_by_person(command.into(), Vec::new())
                .unwrap();
            wait_until(&mut rt, "the file opens", |s| s.editor.front().is_some());
            let front = rt.state.editor.front().unwrap();
            assert_eq!(Path::new(&front.name).is_relative(), of_the_project);
            // The root of the project may have another name in the window: `/private` of macOS.
            let same = |path: &Path| path.canonicalize().unwrap();
            let opened = project.root().join(&front.name);
            assert_eq!(same(&opened), same(&file), "{command}");
            assert_eq!(project.opened_outside(), Vec::<PathBuf>::new());
            let text = fs::read_to_string(&file).unwrap();
            assert_eq!(text, there.unwrap_or(NEW_FILE), "{command}");
        }
    }
}
