//! The types of files a person describes, the page of the settings about the types and the first line of a script, in the
//! window (L14, docs/decisions/0207).

use std::{fs, path::Path};

use rune::Runtime;

use super::{
    own_types::EDIT,
    types_page::{ADD_ID, PATTERN_ID, names_key, remove_key, type_key},
};
use crate::{
    editor::{
        code,
        data::own_type::FILE,
        tests::{done, front_text, open, run, window},
    },
    settings_window::{self, Page},
    testing::{TestProject, click, element_text, press_keys, rect, settle, type_text, wait_until},
    window::State,
};

const LOG: &str = "[[type]]\nname = \"Access Log\"\nfiles = [\"*.log\"]\nline-comment = \"%\"\nkeywords = [\"FATAL\"]\n";

fn language(rt: &Runtime<State>) -> String {
    let front = rt.state.editor.front().expect("a text in front");
    front.language.clone()
}

/// LG-002: the type of the person is a language with its comments and its words as soon as the file says it, for the
/// open files too, and its files are texts again when it is gone. A name another language has is refused.
#[test]
fn l14_lg002_a_type_of_the_person_is_a_language() {
    let project = TestProject::new()
        .file("a.log", "FATAL 1\n")
        .file("b.ts", "1;\n");
    let file = project.paths().config_dir().join(FILE);
    let mut rt = window(&project);
    open(&mut rt, "b.ts");
    open(&mut rt, "a.log");
    assert_eq!(language(&rt), "plaintext");
    fs::write(&file, LOG).unwrap();
    let is = |wanted: &'static str| {
        move |s: &State| s.editor.front().is_some_and(|tab| tab.language == wanted)
    };
    wait_until(&mut rt, "the type is read", is("access-log"));
    run(&rt, "editor.comment-line", Vec::new());
    settle(&mut rt, 3);
    assert_eq!(front_text(&rt), "% FATAL 1\n");
    let kinds = |text: &str| code::kinds_of("access-log", text).len();
    assert_eq!((kinds("FATAL 1"), kinds("% FATAL 1")), (2, 1));
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    assert_eq!(registry.language_of("x/b.LOG"), "access-log");

    // A type of the name of a language is left out and said, the other one stays.
    let taken = "[[type]]\nname = \"YAML\"\nfiles = [\"*.ts\"]\n";
    fs::write(&file, format!("{taken}{LOG}")).unwrap();
    wait_until(&mut rt, "the wrong type is said", |s| {
        s.editor.parts.kinds.own_types.errors().len() == 1
    });
    assert_eq!(language(&rt), "access-log");
    assert_eq!(registry.language_of("b.ts"), "typescript");

    fs::remove_file(&file).unwrap();
    wait_until(&mut rt, "it is a text again", is("plaintext"));
    assert!(rt.state.editor.parts.kinds.own_types.errors().is_empty());
}

/// UI-170: the page has every type with its names; a pattern goes to the type that is chosen, holds for the open files at
/// once and is taken back with its cross.
#[test]
fn l14_ui170_the_page_gives_a_type_the_names_of_its_files() {
    let project = TestProject::new().file("a.foo", "a: 1\n");
    let mut rt = window(&project);
    open(&mut rt, "a.foo");
    rt.update(|s, tx| settings_window::open_at(s, Page::FILE_TYPES, tx));
    settle(&mut rt, 3);
    for (id, name) in [
        ("typescript", "*.ts, *.mts, *.cts"),
        ("dockerfile", "Dockerfile"),
    ] {
        let line = element_text(&rt, &type_key(id)).unwrap_or_else(|| panic!("no line of {id}"));
        assert!(line.contains(name), "{line}");
    }
    // The names of a type that has many go on in the next lines: nothing of them is cut off.
    let [left, _, width, _] = rect(&rt, &type_key("dockerfile"));
    let [names, _, long, height] = rect(&rt, &names_key("dockerfile"));
    assert!(names + long <= left + width + 0.5, "{names} {long}");
    assert!(height > rect(&rt, &names_key("typescript"))[3], "{height}");

    // Without a type nothing is added.
    click(&mut rt, PATTERN_ID);
    type_text(&mut rt, "*.foo");
    click(&mut rt, ADD_ID);
    settle(&mut rt, 2);
    assert_eq!(language(&rt), "plaintext");
    rt.update(|s, _| s.editor.parts.kinds.types_page.choose("dotenv"));
    click(&mut rt, PATTERN_ID);
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the file has the type", |s| {
        s.editor.front().is_some_and(|tab| tab.language == "dotenv")
    });
    settle(&mut rt, 2);
    click(&mut rt, &remove_key("*.foo"));
    wait_until(&mut rt, "the file is a text", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.language == "plaintext")
    });
}

/// UI-170: a script without an extension is known by its first line, the settings of a tool by what they look like, and
/// the usual names with an ending of the person by their beginning.
#[test]
fn l14_ui170_the_first_line_says_the_language() {
    let project = TestProject::new()
        .file("bin/deploy", "#!/usr/bin/env bash\nls\n")
        .file(".prettierrc", "{ \"semi\": false }\n")
        .file(".env.staging.eu", "A=1\n")
        .file("Dockerfile.worker", "FROM a\n")
        .file("LICENSE", "MIT\n");
    let mut rt = window(&project);
    for (path, wanted) in [
        ("bin/deploy", "shellscript"),
        (".prettierrc", "jsonc"),
        (".env.staging.eu", "dotenv"),
        ("Dockerfile.worker", "dockerfile"),
        ("LICENSE", "plaintext"),
    ] {
        open(&mut rt, path);
        assert_eq!(language(&rt), wanted, "{path}");
    }
}

/// LG-002: the command makes the file with an example and opens it.
#[test]
fn l14_lg002_the_file_of_the_types_opens() {
    let project = TestProject::new().file("a.ts", "1;\n");
    let file = project.paths().config_dir().join(FILE);
    let mut rt = window(&project);
    done(&mut rt, EDIT);
    let is_there = |s: &State| {
        let front = s.editor.front();
        front.is_some_and(|tab| Path::new(&tab.name) == file)
    };
    wait_until(&mut rt, "the file is made and opens", is_there);
    // The button of the page puts the settings away: the file would open under them.
    open(&mut rt, "a.ts");
    rt.update(|s, tx| settings_window::open_at(s, Page::FILE_TYPES, tx));
    settle(&mut rt, 3);
    click(&mut rt, super::types_page::EDIT_ID);
    wait_until(&mut rt, "the file opens from the page", is_there);
    assert!(!rt.state.settings_window.is_open());
    assert!(fs::read_to_string(&file).unwrap().contains("# [[type]]"));
}
