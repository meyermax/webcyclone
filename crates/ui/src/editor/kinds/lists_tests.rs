//! The tests of the indentation and of the type of a file in the window (E52, docs/decisions/0177): on `rune::Runtime`
//! without a screen.

use rune::Runtime;
use webcyclone_core::api::{documents::Documents as _, settings::Settings as _, values::Value};

use super::{lists, types::FILE_TYPES};
use crate::{
    editor::{
        menu::view::item_key,
        plugin,
        tests::{documents, done, front_text, open, window},
    },
    shell::status_bar::INDENTATION_KEY,
    testing::{TestProject, click, element_text, press_keys, select, settle, wait_until},
    window::State,
};

fn started(files: &[(&str, &str)]) -> (TestProject, Runtime<State>) {
    let mut project = TestProject::new().settings("[editor]\nautosave = false\n");
    for (name, text) in files {
        project = project.file(name, text);
    }
    let mut rt = window(&project);
    for (name, _) in files {
        open(&mut rt, name);
    }
    (project, rt)
}

/// What the status bar says of the indentation.
fn indentation(rt: &Runtime<State>) -> String {
    let item = element_text(rt, INDENTATION_KEY).expect("the item of the status bar");
    let label = item
        .lines()
        .find_map(|line| line.trim().strip_prefix("\"name\": \""));
    let label = label.expect("its text").trim_end_matches(',');
    label.trim_end_matches('"').to_owned()
}

fn language(rt: &Runtime<State>) -> &str {
    &rt.state.editor.front().expect("a text in front").language
}

fn chooses(rt: &mut Runtime<State>, row: &str) {
    assert!(rt.state.editor.parts.menu.open.is_some(), "the list");
    click(rt, &item_key(row));
    settle(rt, 2);
    assert!(rt.state.editor.parts.menu.open.is_none(), "it closes");
}

#[test]
fn e52_a_file_is_typed_on_with_its_own_indentation() {
    let (_project, mut rt) = started(&[
        (".editorconfig", "[*.css]\nindent_size = 3\n"),
        ("a.css", "a {\n  b: c;\n}\n"),
        ("none.ts", "one\n"),
        ("tabs.ts", "if (a) {\n\tb();\n}\n"),
        ("two.ts", "if (a) {\n  b();\n}\n"),
    ]);
    assert_eq!(indentation(&rt), "2 spaces");
    press_keys(&mut rt, "tab");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "  if (a) {\n  b();\n}\n");
    open(&mut rt, "tabs.ts");
    assert_eq!(indentation(&rt), "Tab");
    open(&mut rt, "none.ts");
    assert_eq!(indentation(&rt), "4 spaces", "nothing says another one");
    // What `.editorconfig` says is stronger than the text.
    open(&mut rt, "a.css");
    assert_eq!(indentation(&rt), "3 spaces");
}

/// The settings are about the files that say nothing, and may keep the text of a file from saying it.
#[test]
fn e52_the_settings_say_the_indentation_of_the_other_files() {
    let project = |settings: &str| {
        let project = TestProject::new()
            .settings(&format!("[editor]\nautosave = false\n{settings}"))
            .file(".editorconfig", "[*.css]\nindent_style = space\n")
            .file("a.css", "a\n")
            .file("none.ts", "one\n")
            .file("two.ts", "if (a) {\n  b();\n}\n");
        let mut rt = window(&project);
        let said = ["none.ts", "two.ts", "a.css"].map(|name| {
            open(&mut rt, name);
            indentation(&rt)
        });
        (project, said)
    };
    let (_project, said) = project("indent-size = 3\nindent-with-tabs = true\n");
    assert_eq!(said, ["Tab", "2 spaces", "3 spaces"]);
    let (_project, said) = project("indent-size = 8\ndetect-indents = false\n");
    assert_eq!(said, ["8 spaces", "8 spaces", "8 spaces"]);
    let (_project, said) = project("indent-size = 99\n");
    assert_eq!(said, ["4 spaces", "2 spaces", "4 spaces"]);
}

#[test]
fn e52_the_item_of_the_status_bar_changes_the_indentation() {
    let (_project, mut rt) = started(&[("two.ts", "if (a) {\n  b();\n}\n")]);
    click(&mut rt, INDENTATION_KEY);
    wait_until(&mut rt, "the list", |s| s.editor.parts.menu.open.is_some());
    settle(&mut rt, 2);
    chooses(&mut rt, "spaces-8");
    assert_eq!(indentation(&rt), "8 spaces");
    let told = documents(&rt).open_documents()[0].indentation;
    assert_eq!((told.size, told.tabs), (8, false), "the plugins hear of it");
    assert_eq!(front_text(&rt), "if (a) {\n  b();\n}\n", "the text stays");
    press_keys(&mut rt, "tab");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "        if (a) {\n  b();\n}\n");
    done(&mut rt, lists::CHOOSE_INDENTATION);
    chooses(&mut rt, "tabs");
    assert_eq!(indentation(&rt), "Tab");
}

#[test]
fn e52_the_indents_are_converted() {
    let text = "if (a) {\n  b(\n    c);\n}\n";
    let (_project, mut rt) = started(&[("two.ts", text)]);
    done(&mut rt, lists::CONVERT_TO_TABS);
    assert_eq!(front_text(&rt), "if (a) {\n\tb(\n\t\tc);\n}\n");
    assert_eq!(indentation(&rt), "Tab");
    // From the list, where Convert Indents is a command.
    done(&mut rt, lists::CHOOSE_INDENTATION);
    chooses(&mut rt, lists::CONVERT_TO_SPACES);
    wait_until(&mut rt, "the spaces", |s| {
        s.editor.front().is_some_and(|tab| &*tab.edit.text == text)
    });
    settle(&mut rt, 2);
    assert_eq!(indentation(&rt), "2 spaces");
    // Only the lines that are selected; the file is typed on as it was.
    select(&mut rt, 9..12);
    done(&mut rt, lists::CONVERT_TO_TABS);
    assert_eq!(front_text(&rt), "if (a) {\n\tb(\n    c);\n}\n");
    assert_eq!(indentation(&rt), "2 spaces");
    done(&mut rt, plugin::UNDO);
    assert_eq!(front_text(&rt), text, "one step of undo");
}

#[test]
fn e52_the_lines_are_indented_by_the_brackets_around_them() {
    let (_project, mut rt) = started(&[("two.ts", "if (a) {\n  b();\n      c();\nd();\n}\n")]);
    // The line of the caret, then the selected ones.
    select(&mut rt, 20..20);
    press_keys(&mut rt, "ctrl-alt-i");
    let indented = "if (a) {\n  b();\n  c();\nd();\n}\n";
    wait_until(&mut rt, "the line", |s| {
        s.editor
            .front()
            .is_some_and(|tab| &*tab.edit.text == indented)
    });
    select(&mut rt, 0..indented.len());
    done(&mut rt, lists::AUTO_INDENT_LINES);
    assert_eq!(front_text(&rt), "if (a) {\n  b();\n  c();\n  d();\n}\n");
}

#[test]
fn e52_the_person_says_the_type_of_a_file() {
    let (_project, mut rt) = started(&[("b.foo", "1\n"), ("a.foo", "1\n")]);
    assert_eq!(language(&rt), "plaintext");
    done(&mut rt, lists::OVERRIDE_FILE_TYPE);
    chooses(&mut rt, &lists::type_row("typescript"));
    assert_eq!(language(&rt), "typescript");
    // The plugins hear of it.
    let open_ones = documents(&rt).open_documents();
    let told = open_ones.iter().find(|document| document.path == "a.foo");
    assert_eq!(told.map(|told| told.language.as_str()), Some("typescript"));
    open(&mut rt, "b.foo");
    assert_eq!(language(&rt), "plaintext", "the other file is as it was");
    // It holds when the file opens again.
    open(&mut rt, "a.foo");
    let id = rt.state.editor.front.unwrap();
    crate::editor::ask_to_close(&mut rt.state.editor, id);
    settle(&mut rt, 2);
    open(&mut rt, "a.foo");
    assert_eq!(language(&rt), "typescript");
    done(&mut rt, lists::OVERRIDE_FILE_TYPE);
    chooses(&mut rt, "by-the-name");
    assert_eq!(language(&rt), "plaintext");
}

#[test]
fn e52_every_file_like_this_one_has_the_type() {
    let (_project, mut rt) = started(&[("b.foo", "1\n"), ("c.txt", "1\n"), ("a.foo", "1\n")]);
    done(&mut rt, lists::ASSOCIATE_WITH_FILE_TYPE);
    chooses(&mut rt, &lists::type_row("css"));
    let setting = |rt: &Runtime<State>| {
        let settings = &rt.state.project.as_ref().unwrap().settings;
        settings.get(FILE_TYPES.into())
    };
    assert_eq!(setting(&rt), Ok(Value::Text("*.foo = css".into())));
    for (name, wanted) in [("a.foo", "css"), ("b.foo", "css"), ("c.txt", "plaintext")] {
        open(&mut rt, name);
        assert_eq!(language(&rt), wanted, "{name}");
    }
    open(&mut rt, "b.foo");
    done(&mut rt, lists::ASSOCIATE_WITH_FILE_TYPE);
    chooses(&mut rt, "by-the-name");
    assert_eq!(setting(&rt), Ok(Value::Text(String::new())));
    assert_eq!(language(&rt), "plaintext");
}
