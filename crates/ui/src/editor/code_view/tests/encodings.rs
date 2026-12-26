//! Files in the encodings of one byte in the window of a project (U57, UI-171, docs/decisions/0192).

use std::fs;

use rune::Runtime;
use webcyclone_core::{
    SettingsLayer,
    api::{commands::Argument, documents::Documents as _, settings::Settings as _, values::Value},
    documents::text_file::{Encoding, OneByte},
};

use crate::{
    editor::{
        code_view::{
            encoding::{ADD_BOM, CHOOSE},
            encodings::{OF_FILES, OTHERWISE},
        },
        menu::view::{item_key, submenu_key},
    },
    palettes,
    testing::{
        TestProject, click, headless, open_file, press_keys, settle, type_text, until_open,
        wait_until,
    },
    window::State,
};

const WINDOWS: Encoding = Encoding::OneByte(OneByte::Windows1251);
/// "Привет, мир" with an end of a line.
const HELLO: &[u8] = b"\xcf\xf0\xe8\xe2\xe5\xf2, \xec\xe8\xf0\n";

fn window(files: &[(&str, &[u8])], settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new()
        .file("a.ts", "let a;\n")
        .settings(settings);
    for (name, bytes) in files {
        fs::write(project.root().join(name), bytes).unwrap();
    }
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    settle(&mut rt, 2);
    (project, rt)
}

fn run(rt: &mut Runtime<State>, command: &str, args: Vec<Argument>) {
    let runner = &rt.state.project.as_ref().unwrap().runner;
    runner
        .execute_by_person(command.into(), args)
        .unwrap_or_else(|error| panic!("{command}: {error}"));
    settle(rt, 2);
}

/// The name, the text and the encoding of the tab in front.
fn front(s: &State) -> (&str, &str, Encoding) {
    let tab = s.editor.front().expect("a tab");
    (&tab.name, &tab.edit.text, tab.format.encoding)
}

/// The pointer goes to the line of a submenu, which opens.
fn hover(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_move(x, y);
    settle(rt, 2);
}

fn until_written(rt: &mut Runtime<State>, project: &TestProject, name: &str, bytes: &[u8]) {
    let file = project.root().join(name);
    wait_until(rt, "the file is written", |_| {
        fs::read(&file).unwrap() == bytes
    });
    settle(rt, 2);
}

fn lines(s: &State) -> Vec<String> {
    let settings = &s.project.as_ref().unwrap().settings;
    match settings.get(OF_FILES.into()) {
        Ok(Value::Texts(lines)) => lines,
        other => panic!("{other:?}"),
    }
}

/// U57, UI-171: a file that a line of the settings is about opens in its encoding and is written back in it; a letter that
/// the encoding has no byte for is not written, and the tab says so.
#[test]
fn u57_ui171_a_file_opens_and_is_saved_in_the_encoding_of_the_settings() {
    let settings = "[editor]\nfile-encodings = [\"*.txt: KOI8-R\", \"old/*.txt: windows-1251\", \"a*.txt: windows-1251\"]\nautosave = false\n";
    let (project, mut rt) = window(&[("a.txt", HELLO)], settings);
    open_file(&mut rt, "a.txt");
    assert_eq!(
        front(&rt.state),
        ("a.txt", "Привет, мир\n", WINDOWS),
        "the last line counts"
    );
    type_text(&mut rt, "Ё");
    run(&mut rt, "editor.save", Vec::new());
    until_written(&mut rt, &project, "a.txt", &[b"\xa8", HELLO].concat());

    type_text(&mut rt, "→");
    run(&mut rt, "editor.save", Vec::new());
    wait_until(&mut rt, "it is told", |s| {
        let messages = s.project.as_ref().unwrap().messages.on_screen();
        format!("{messages:?}").contains("windows-1251 has no letter `→`, which is in the line 1")
    });
    assert_eq!(
        fs::read(project.root().join("a.txt")).unwrap(),
        [b"\xa8", HELLO].concat()
    );
    assert!(
        rt.state.editor.front().unwrap().is_modified(),
        "nothing is lost"
    );
}

/// U57: a file in no known encoding asks for it, the one that reads as words first; the choice opens the file and stays in
/// the settings of the project. What a plugin reads is the same text.
#[test]
fn u57_a_file_in_an_unknown_encoding_asks_for_it() {
    let (project, mut rt) = window(&[("b.txt", HELLO)], "");
    run(
        &mut rt,
        crate::editor::plugin::OPEN_FILE,
        vec![Argument::new("path", "b.txt")],
    );
    wait_until(&mut rt, "the encodings", |s| {
        !palettes::labels(s).is_empty()
    });
    settle(&mut rt, 2);
    let first = rt.state.palettes.open.as_ref().unwrap().rows[0].clone();
    assert_eq!(first.label, "windows-1251");
    assert_eq!(first.detail.as_deref(), Some("Привет, мир"));
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the file opens", |s| s.editor.front().is_some());
    settle(&mut rt, 2);
    assert_eq!(front(&rt.state), ("b.txt", "Привет, мир\n", WINDOWS));
    assert_eq!(lines(&rt.state), ["b.txt: windows-1251"]);
    let of_the_project = project.root().join(".webcyclone/settings.toml");
    let written = fs::read_to_string(of_the_project).unwrap();
    assert!(written.contains("b.txt: windows-1251"), "{written}");
}

/// U57: every other file may have an encoding too, so nobody is asked.
#[test]
fn u57_the_other_files_have_the_encoding_of_their_setting() {
    let (_project, mut rt) = window(
        &[("c.txt", HELLO)],
        "[editor]\nother-encoding = \"windows-1251\"\n",
    );
    open_file(&mut rt, "c.txt");
    assert_eq!(front(&rt.state), ("c.txt", "Привет, мир\n", WINDOWS));
    open_file(&mut rt, "a.ts");
    assert_eq!(
        front(&rt.state).2,
        Encoding::Utf8,
        "a text of ASCII says nothing"
    );
    let documents = rt.state.project.as_ref().unwrap().host.documents.clone();
    let read = futures_lite::future::block_on(documents.read("c.txt".into()));
    assert_eq!(read.as_deref(), Ok("Привет, мир\n"));
    let settings = &rt.state.project.as_ref().unwrap().settings;
    assert!(
        settings
            .set(SettingsLayer::User, OTHERWISE, "cp1251")
            .is_err()
    );
}

/// ED-156, UI-83: the list over the encoding of the status bar reads the file again in another encoding, and converts it;
/// what is chosen is kept, so the file opens so again.
#[test]
fn u57_ed156_the_list_reads_the_file_again_and_converts_it() {
    let settings = "[editor]\nother-encoding = \"KOI8-R\"\n";
    let (project, mut rt) = window(&[("d.txt", HELLO)], settings);
    open_file(&mut rt, "d.txt");
    assert_eq!(front(&rt.state).2, Encoding::OneByte(OneByte::Koi8R));
    run(&mut rt, CHOOSE, Vec::new());
    hover(&mut rt, &submenu_key("reload-in-another"));
    click(&mut rt, &item_key("reload-windows-1251"));
    wait_until(&mut rt, "it is read again", |s| {
        front(s).1 == "Привет, мир\n"
    });
    assert_eq!(front(&rt.state).2, WINDOWS);
    wait_until(&mut rt, "it is kept", |s| {
        lines(s) == ["d.txt: windows-1251"]
    });
    assert_eq!(
        fs::read(project.root().join("d.txt")).unwrap(),
        HELLO,
        "only read"
    );

    // Into UTF-8, whose bytes say it themselves, and back.
    run(&mut rt, CHOOSE, Vec::new());
    click(&mut rt, &item_key("encoding-utf-8"));
    until_written(&mut rt, &project, "d.txt", "Привет, мир\n".as_bytes());
    wait_until(&mut rt, "the line is of UTF-8", |s| {
        lines(s) == ["d.txt: UTF-8"]
    });
    run(&mut rt, ADD_BOM, Vec::new());
    until_written(
        &mut rt,
        &project,
        "d.txt",
        "\u{feff}Привет, мир\n".as_bytes(),
    );
    type_text(&mut rt, "→");
    run(&mut rt, CHOOSE, Vec::new());
    hover(&mut rt, &submenu_key("convert-to-another"));
    click(&mut rt, &item_key("encoding-windows-1251"));
    settle(&mut rt, 2);
    assert_eq!(front(&rt.state).2, Encoding::Utf8WithBom, "it has no arrow");
}
