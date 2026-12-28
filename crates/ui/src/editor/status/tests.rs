//! The items of the status bar when they are pressed (U39, docs/decisions/0191).

use std::fs;

use rune::Runtime;
use webcyclone_core::{
    ELEMENT, ELEMENTS,
    api::{commands::Argument, documents::Documents as _},
};

use super::{
    directory::{CHANGE, CLOSE, of_the_tab},
    indents::{CONFIGURE, From, OPEN, TOGGLE_DETECTION, TOGGLE_EDITORCONFIG},
    line_breaks::{CHOOSE, CR, CRLF, LF},
};
use crate::{
    editor::{
        go_to_line,
        kinds::lists::CHOOSE_INDENTATION,
        menu::view::item_key,
        tests::{documents, open, window},
    },
    menus::Line,
    settings_window::pages::Page,
    shell::status_bar::{CARET_KEY, INDENTATION_KEY, LINE_BREAKS_KEY},
    testing::{
        TestProject, click, element, focused, press_keys, settle, shown_in_menu, type_text,
        wait_until,
    },
    window::{State, run_command},
};

fn project() -> TestProject {
    TestProject::new().settings("[editor]\nautosave = false\n")
}

fn on_disk(project: &TestProject, name: &str) -> String {
    fs::read_to_string(project.root().join(name)).unwrap()
}

fn runs(rt: &mut Runtime<State>, command: &str, args: Vec<Argument>) {
    rt.update(|s, tx| assert_eq!(run_command(s, command, args, tx), Ok(()), "{command}"));
    settle(rt, 2);
}

fn is_written(rt: &mut Runtime<State>) {
    wait_until(rt, "the file is written", |s| {
        let tab = s.editor.front();
        tab.is_some_and(|tab| !tab.saving && !tab.is_modified())
    });
    settle(rt, 2);
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    element(rt, key).label.unwrap_or_default()
}

fn lines(rt: &Runtime<State>) -> Vec<Line> {
    let open = rt.state.editor.parts.menu.open.as_ref();
    open.expect("the list").lines().to_vec()
}

/// The titles of the open list; what is beside one after `: `.
fn listed(rt: &Runtime<State>) -> Vec<String> {
    let lines = lines(rt);
    let titles = shown_in_menu(&lines).into_iter().zip(&lines);
    let titles = titles.map(|(title, line)| match line {
        Line::Item(item) => match &item.detail {
            Some(detail) => format!("{title}: {detail}"),
            None => title,
        },
        _ => title,
    });
    titles.collect()
}

fn chooses(rt: &mut Runtime<State>, row: &str) {
    click(rt, &item_key(row));
    settle(rt, 2);
    assert!(rt.state.editor.parts.menu.open.is_none(), "it closes");
}

/// UI-81: a press on the place of the caret asks for another one, also when the text has not the focus.
#[test]
fn u39_ui81_a_press_on_the_place_of_the_caret_opens_go_to_line() {
    let project = project().file("a.ts", "one\ntwo\nthree\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    crate::testing::until_open(&mut rt);
    for _ in 0..2 {
        click(&mut rt, CARET_KEY);
        wait_until(&mut rt, "the bar", |s| s.editor.go_to_line.is_some());
        settle(&mut rt, 2);
        assert_eq!(focused(&mut rt).as_deref(), Some(go_to_line::FIELD));
        type_text(&mut rt, "3:2");
        press_keys(&mut rt, "enter");
        settle(&mut rt, 2);
        assert_eq!(label(&rt, CARET_KEY), "3:2");
        // The second time from elsewhere. Two presses in half a second are a double one.
        rt.update(|s, _| s.shell.places.focus_moved(crate::shell::Focus::Elsewhere));
        settle(&mut rt, 40);
    }
}

/// ED-155: the list over the item writes the file with the chosen line breaks; the text stays the same.
#[test]
fn u39_ed155_a_press_on_the_line_breaks_changes_the_ones_of_the_file() {
    let project = project().file("a.txt", "one\r\ntwo\r\n");
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    assert_eq!(label(&rt, LINE_BREAKS_KEY), "CRLF");
    click(&mut rt, LINE_BREAKS_KEY);
    wait_until(&mut rt, "the list", |s| s.editor.parts.menu.open.is_some());
    settle(&mut rt, 2);
    assert_eq!(
        listed(&rt),
        [
            "CRLF - Windows (\\r\\n): current",
            "LF - Unix and macOS (\\n)",
            "CR - Classic Mac OS (\\r)"
        ]
    );
    chooses(&mut rt, LF);
    is_written(&mut rt);
    assert_eq!(on_disk(&project, "a.txt"), "one\ntwo\n");
    assert_eq!(label(&rt, LINE_BREAKS_KEY), "LF");
    assert!(rt.state.editor.front().unwrap().conflict.is_none());
    // What was typed since the last save goes with it.
    type_text(&mut rt, "x");
    runs(&mut rt, CR, Vec::new());
    is_written(&mut rt);
    assert_eq!(on_disk(&project, "a.txt"), "xone\rtwo\r");
    // The ones the file has write nothing.
    type_text(&mut rt, "y");
    runs(&mut rt, CR, Vec::new());
    settle(&mut rt, 10);
    assert_eq!(on_disk(&project, "a.txt"), "xone\rtwo\r");
    runs(&mut rt, CRLF, Vec::new());
    is_written(&mut rt);
    assert_eq!(on_disk(&project, "a.txt"), "xyone\r\ntwo\r\n");
}

/// ED-155: a file with several kinds of line breaks gets one of them, also the one it is said to have.
#[test]
fn u39_ed155_mixed_line_breaks_become_the_chosen_ones() {
    let project = project().file("a.txt", "one\ntwo\r\nthree\n");
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    assert_eq!(label(&rt, LINE_BREAKS_KEY), "LF");
    assert!(!rt.state.editor.front().unwrap().is_modified());
    runs(&mut rt, CHOOSE, Vec::new());
    chooses(&mut rt, LF);
    is_written(&mut rt);
    assert_eq!(on_disk(&project, "a.txt"), "one\ntwo\nthree\n");
}

/// ED-155: somebody else changed the line breaks of an open file: a save keeps the new ones.
#[test]
fn u39_ed155_the_line_breaks_of_the_disk_are_read_again() {
    let project = project().file("a.txt", "one\ntwo\n");
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    fs::write(project.root().join("a.txt"), "one\r\nTWO\r\n").unwrap();
    wait_until(&mut rt, "the text of the disk", |s| {
        let tab = s.editor.front();
        tab.is_some_and(|tab| *tab.edit.text == *"one\nTWO\n")
    });
    settle(&mut rt, 2);
    assert_eq!(label(&rt, LINE_BREAKS_KEY), "CRLF");
    assert!(!rt.state.editor.front().unwrap().is_modified());
}

/// UI-82: on a directory of the tree the person is asked once for all of its files, with how many of them change; what
/// has no line breaks, other ones already or is no text stays, and so does what is of others.
#[test]
fn u39_ui82_the_line_breaks_of_a_directory_change_after_a_question() {
    let project = project()
        .file("src/a.txt", "a\r\nb\r\n")
        .file("src/in/b.txt", "a\r\nb\n")
        .file("src/open.txt", "o\r\n")
        .file("src/lf.txt", "a\n")
        .file("src/one-line.txt", "a")
        .file("src/picture.bin", "\0\r\n")
        .file("src/node_modules/x/c.txt", "c\r\n")
        .file("other.txt", "o\r\n");
    let mut rt = window(&project);
    open(&mut rt, "src/open.txt");
    let ask = |rt: &mut Runtime<State>, path: &str| {
        runs(rt, LF, vec![Argument::new(ELEMENT, path)]);
        wait_until(rt, "the card", |s| {
            s.editor.parts.status.directory.said().is_some()
        });
        // The card springs in.
        settle(rt, 30);
        rt.state.editor.parts.status.directory.said().unwrap()
    };
    let (title, detail) = ask(&mut rt, "src");
    assert_eq!(title, "Change the line breaks to LF?");
    assert_eq!(
        detail,
        "3 files of src change on the disk. Undo does not take it back."
    );
    click(&mut rt, CLOSE);
    settle(&mut rt, 10);
    assert_eq!(on_disk(&project, "src/a.txt"), "a\r\nb\r\n", "nothing yet");

    ask(&mut rt, "src");
    click(&mut rt, CHANGE);
    is_written(&mut rt);
    let root = project.root().to_owned();
    wait_until(&mut rt, "the files of the disk", |_| {
        let read = |name: &str| fs::read_to_string(root.join(name)).unwrap();
        read("src/a.txt") == "a\nb\n" && read("src/in/b.txt") == "a\nb\n"
    });
    settle(&mut rt, 2);
    assert_eq!(on_disk(&project, "src/open.txt"), "o\n");
    assert_eq!(of_the_tab(&rt.state.editor, "src/open.txt"), Some("LF"));
    for (name, text) in [
        ("src/one-line.txt", "a"),
        ("src/picture.bin", "\0\r\n"),
        ("src/node_modules/x/c.txt", "c\r\n"),
        ("other.txt", "o\r\n"),
    ] {
        assert_eq!(on_disk(&project, name), text, "{name}");
    }
    assert!(rt.state.editor.parts.status.directory.said().is_none());

    let (title, detail) = ask(&mut rt, "src");
    assert_eq!(title, "Nothing to change");
    assert_eq!(
        detail,
        "Every text of src has LF already, or only one line."
    );
    press_keys(&mut rt, "escape");
    settle(&mut rt, 30);
    assert!(rt.state.editor.parts.status.directory.said().is_none());
    // Of several rows each file counts once.
    let rows = ["src/in", "src/in/b.txt", "src/lf.txt"].map(str::to_owned);
    let rows = vec![
        Argument::new(ELEMENT, "src/in"),
        Argument::new(ELEMENTS, Vec::from(rows)),
    ];
    runs(&mut rt, CRLF, rows);
    wait_until(&mut rt, "the card", |s| {
        s.editor.parts.status.directory.said().is_some()
    });
    settle(&mut rt, 30);
    let (_, detail) = rt.state.editor.parts.status.directory.said().unwrap();
    assert_eq!(
        detail,
        "2 files of 3 selected items change on the disk. Undo does not take it back."
    );
    press_keys(&mut rt, "escape");
    settle(&mut rt, 30);
    assert_eq!(on_disk(&project, "src/lf.txt"), "a\n");
    // One file is asked for by its name: no question.
    runs(&mut rt, LF, vec![Argument::new(ELEMENT, "other.txt")]);
    wait_until(&mut rt, "the file", |_| {
        fs::read_to_string(root.join("other.txt")).unwrap() == "o\n"
    });
    assert!(rt.state.editor.parts.status.directory.said().is_none());
}

/// UI-82, ED-155: a file of a library is not among the ones that change with others, and its own command asks as any edit of it
/// does; a file with several kinds of line breaks changes on the disk too, also to the one it is said to have.
#[test]
fn u39_ui82_the_files_of_a_library_stay() {
    let library = "node_modules/x/c.txt";
    let project = project()
        .file("src/a.txt", "a\r\nb\r\n")
        .file("src/mixed.txt", "one\ntwo\r\nthree\n")
        .file(library, "c\r\nd\r\n");
    let mut rt = window(&project);
    let rows = ["src/a.txt", library].map(str::to_owned);
    let rows = vec![
        Argument::new(ELEMENT, "src/a.txt"),
        Argument::new(ELEMENTS, Vec::from(rows)),
    ];
    runs(&mut rt, LF, rows);
    wait_until(&mut rt, "the card", |s| {
        s.editor.parts.status.directory.said().is_some()
    });
    settle(&mut rt, 30);
    click(&mut rt, CHANGE);
    let root = project.root().to_owned();
    let has = |name: &str, text: &str| fs::read_to_string(root.join(name)).unwrap() == text;
    wait_until(&mut rt, "the file of the project", |_| {
        has("src/a.txt", "a\nb\n")
    });
    settle(&mut rt, 30);
    assert!(has(library, "c\r\nd\r\n"));

    // The answer about the directory comes when another one is asked for already: nobody waits for it.
    rt.update(|s, tx| {
        for path in ["src", "src/mixed.txt"] {
            let ran = run_command(s, LF, vec![Argument::new(ELEMENT, path)], tx);
            assert_eq!(ran, Ok(()));
        }
    });
    wait_until(&mut rt, "one kind of line breaks", |_| {
        has("src/mixed.txt", "one\ntwo\nthree\n")
    });
    std::thread::sleep(std::time::Duration::from_millis(100));
    settle(&mut rt, 5);
    assert!(rt.state.editor.parts.status.directory.said().is_none());

    open(&mut rt, library);
    runs(&mut rt, LF, Vec::new());
    settle(&mut rt, 10);
    assert_eq!(label(&rt, LINE_BREAKS_KEY), "CRLF");
    assert!(has(library, "c\r\nd\r\n"));
}

fn from(rt: &Runtime<State>) -> From {
    rt.state.editor.front().unwrap().parts.status.from
}

fn until(rt: &mut Runtime<State>, said: &str, wanted: From) {
    wait_until(rt, &format!("{said}, {wanted:?}"), |s| {
        let tab = s.editor.front();
        tab.is_some_and(|tab| tab.parts.status.from == wanted)
    });
    settle(rt, 2);
    assert_eq!(label(rt, INDENTATION_KEY), said);
}

/// UI-84, NV-186: the item says how the file is indented and what says so; its list turns that off, and the open files
/// follow at once.
#[test]
fn u39_ui84_the_indentation_says_where_it_comes_from() {
    let project = project()
        .file(".editorconfig", "[*.css]\nindent_size = 3\n")
        .file("a.css", "a {\n  b: c;\n}\n")
        .file("none.ts", "one\n")
        .file("two.ts", "if (a) {\n  b();\n}\n");
    let mut rt = window(&project);
    for (name, said, wanted) in [
        ("none.ts", "4 spaces", From::Settings),
        ("two.ts", "2 spaces", From::Text),
        ("a.css", "3 spaces", From::EditorConfig),
    ] {
        open(&mut rt, name);
        assert_eq!(
            (label(&rt, INDENTATION_KEY).as_str(), from(&rt)),
            (said, wanted)
        );
    }
    runs(&mut rt, CHOOSE_INDENTATION, Vec::new());
    let shown = listed(&rt);
    assert_eq!(shown[1], "3 spaces: from .editorconfig");
    assert_eq!(
        shown[shown.len() - 4..],
        [
            "—",
            "Open .editorconfig",
            "Disable EditorConfig Support",
            "Configure Indents…"
        ]
    );
    chooses(&mut rt, TOGGLE_EDITORCONFIG);
    until(&mut rt, "2 spaces", From::Text);
    let told = documents(&rt).open_documents();
    let told = told.iter().find(|document| document.path == "a.css");
    assert_eq!(told.unwrap().indentation.size, 2, "the plugins hear of it");

    runs(&mut rt, CHOOSE_INDENTATION, Vec::new());
    let shown = listed(&rt);
    assert_eq!(
        shown[shown.len() - 4..],
        [
            "—",
            "Enable EditorConfig Support",
            "Disable Indent Detection",
            "Configure Indents…"
        ]
    );
    chooses(&mut rt, TOGGLE_DETECTION);
    until(&mut rt, "4 spaces", From::Settings);
    // What the person chose for the file stays, whatever is turned.
    open(&mut rt, "two.ts");
    until(&mut rt, "4 spaces", From::Settings);
    runs(&mut rt, CHOOSE_INDENTATION, Vec::new());
    chooses(&mut rt, "spaces-8");
    until(&mut rt, "8 spaces", From::Person);
    runs(&mut rt, TOGGLE_EDITORCONFIG, Vec::new());
    runs(&mut rt, TOGGLE_DETECTION, Vec::new());
    open(&mut rt, "a.css");
    until(&mut rt, "3 spaces", From::EditorConfig);
    open(&mut rt, "two.ts");
    until(&mut rt, "8 spaces", From::Person);
}

/// ED-4, U39: another `.editorconfig` on the disk holds for the open files at once, and the plugins hear of it: one that
/// comes, one that says something else, one that goes. What the person chose for a file stays.
#[test]
fn u39_ed4_the_open_files_follow_editorconfig_on_the_disk() {
    let project = project()
        .file("src/a.ts", "one\n")
        .file("src/b.ts", "two\n");
    let mut rt = window(&project);
    open(&mut rt, "src/b.ts");
    runs(&mut rt, CHOOSE_INDENTATION, Vec::new());
    chooses(&mut rt, "spaces-8");
    until(&mut rt, "8 spaces", From::Person);
    open(&mut rt, "src/a.ts");
    until(&mut rt, "4 spaces", From::Settings);

    let config = project.root().join(".editorconfig");
    fs::write(&config, "[*.ts]\nindent_size = 3\n").unwrap();
    until(&mut rt, "3 spaces", From::EditorConfig);
    let told = documents(&rt).open_documents();
    let told = told.iter().find(|document| document.path == "src/a.ts");
    assert_eq!(told.unwrap().indentation.size, 3, "the plugins hear of it");
    fs::write(&config, "[*.ts]\nindent_style = tab\n").unwrap();
    wait_until(&mut rt, "the tabs", |s| {
        s.editor.front().is_some_and(|tab| tab.indentation.tabs)
    });
    // A nearer one says more.
    let nearer = project.root().join("src/.editorconfig");
    fs::write(&nearer, "[*.ts]\nindent_style = space\nindent_size = 5\n").unwrap();
    wait_until(&mut rt, "the nearer one", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.indentation.size == 5)
    });
    open(&mut rt, "src/b.ts");
    until(&mut rt, "8 spaces", From::Person);

    open(&mut rt, "src/a.ts");
    fs::remove_file(&nearer).unwrap();
    fs::remove_file(&config).unwrap();
    until(&mut rt, "4 spaces", From::Settings);
}

/// NV-186: the file `.editorconfig` that says the indentation opens, not a nearer one that says something else; so does
/// the page of the settings.
#[test]
fn u39_nv186_the_file_and_the_page_that_say_it_open() {
    let project = project()
        .file(".editorconfig", "[*]\nindent_size = 3\n")
        .file("src/.editorconfig", "[*]\nend_of_line = lf\n")
        .file("src/a.ts", "one\n");
    let mut rt = window(&project);
    open(&mut rt, "src/a.ts");
    runs(&mut rt, OPEN, Vec::new());
    wait_until(&mut rt, "the file .editorconfig", |s| {
        let tab = s.editor.front();
        tab.is_some_and(|tab| tab.name == ".editorconfig")
    });
    runs(&mut rt, CONFIGURE, Vec::new());
    let page = rt.state.settings_window.page();
    assert_eq!(page, Some(&Page::Own("code-style")));
}
