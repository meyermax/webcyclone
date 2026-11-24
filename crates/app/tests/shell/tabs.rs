//! Editor tabs: the command `editor.open-file`.

use gpui_kit::{Focusable as _, TestAppContext, test::TestWindowExt as _};
use webcyclone_core::api::commands::Argument;
use webcyclone_editor::{EDITOR_TAB_ID, OPEN_FILE};

use crate::harness::{self, Shell};

const SOURCE: &str = "const привет = '👋';\nexport default привет;\n";

fn open(test: &str, files: &[(&str, &[u8])], cx: &mut TestAppContext) -> Shell {
    let shell = harness::open_project(test, Vec::new(), |_| {}, cx);
    for (path, text) in files {
        let path = shell.project.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    shell
}

fn open_file(shell: &Shell, path: &str, cx: &mut TestAppContext) -> Result<(), String> {
    let result = shell.run(OPEN_FILE, "path", path, cx);
    result.map_err(|error| {
        assert!(error.place.contains(path), "{error}");
        error.code
    })
}

/// The file in the tab in front.
fn in_front(shell: &Shell, cx: &mut TestAppContext) -> Option<String> {
    shell.update(cx, |window, _| {
        let tab = window.try_find(EDITOR_TAB_ID)?;
        Some(tab.label().unwrap_or_default().to_owned())
    })
}

fn tab_count(shell: &Shell, cx: &mut TestAppContext) -> usize {
    cx.update(|cx| shell.main_window.read(cx).tab_count(cx))
}

#[gpui_kit::test]
fn ed1_a_file_opens_in_a_tab_with_the_language_of_its_extension(cx: &mut TestAppContext) {
    let files = [
        ("src/main.ts", SOURCE),
        ("a.css", "a {}"),
        ("notes", "text"),
    ];
    let files = files.map(|(path, text)| (path, text.as_bytes()));
    let shell = open("open", &files, cx);
    assert_eq!(in_front(&shell, cx), None);

    for (path, name, language) in [
        ("src/main.ts", "main.ts", "typescript"),
        ("a.css", "a.css", "css"),
        ("notes", "notes", "text"),
    ] {
        open_file(&shell, path, cx).unwrap();
        assert_eq!(in_front(&shell, cx).as_deref(), Some(name));
        let tab = shell.tab(path, cx).expect("it is open");
        cx.update(|cx| {
            assert_eq!(tab.read(cx).path(), path);
            let editor = tab.read(cx).editor().read(cx);
            assert_eq!(editor.language_name().as_ref(), language);
        });
    }
    let tab = shell.tab("src/main.ts", cx).unwrap();
    let text = cx.update(|cx| tab.read(cx).editor().read(cx).text().to_string());
    assert_eq!(text, SOURCE);
    assert_eq!(tab_count(&shell, cx), 3);
}

#[gpui_kit::test]
fn ui2_the_editor_gets_the_focus_and_the_text_that_is_typed(cx: &mut TestAppContext) {
    let shell = open("focus", &[("a.ts", b"let a;")], cx);
    open_file(&shell, "a.ts", cx).unwrap();
    let tab = shell.tab("a.ts", cx).unwrap();
    shell.update(cx, |window, cx| {
        let focus = tab.read(cx).focus_handle(cx);
        assert!(focus.is_focused(window));
        window.input("// ", cx);
    });
    let text = cx.update(|cx| tab.read(cx).editor().read(cx).text().to_string());
    assert_eq!(text, "// let a;");
}

#[gpui_kit::test]
fn ui2_a_file_that_is_open_gets_no_second_tab(cx: &mut TestAppContext) {
    let shell = open("again", &[("a.ts", b"a"), ("b.ts", b"b")], cx);
    open_file(&shell, "a.ts", cx).unwrap();
    let first = shell.tab("a.ts", cx).unwrap();
    open_file(&shell, "b.ts", cx).unwrap();
    assert_eq!(in_front(&shell, cx).as_deref(), Some("b.ts"));

    // The tab is what the user sees, whatever happened to the file.
    std::fs::remove_file(shell.project.join("a.ts")).unwrap();
    open_file(&shell, "a.ts", cx).unwrap();
    assert_eq!(in_front(&shell, cx).as_deref(), Some("a.ts"));
    assert_eq!(tab_count(&shell, cx), 2);
    assert_eq!(shell.tab("a.ts", cx), Some(first.clone()));
    shell.update(cx, |window, cx| {
        assert!(first.read(cx).focus_handle(cx).is_focused(window));
    });
}

/// Commands run at the same time.
#[gpui_kit::test]
fn ui2_a_file_opened_twice_at_once_gets_one_tab(cx: &mut TestAppContext) {
    let shell = open("twice", &[("a.ts", b"a")], cx);
    for _ in 0..5 {
        let args = vec![Argument::new("path", "a.ts")];
        shell.calls.run_command(OPEN_FILE, args).unwrap().detach();
    }
    shell.settle(cx);
    assert_eq!(tab_count(&shell, cx), 1);
    assert_eq!(shell.registry.stats("editor").unwrap().errors, 0);
}

#[gpui_kit::test]
fn ag6_what_cannot_be_opened_is_an_error_and_the_window_is_whole(cx: &mut TestAppContext) {
    let files: [(&str, &[u8]); 3] = [
        ("src/a.ts", b"a"),
        ("image.png", b"\x89PNG\r\n\x1a\n\xff"),
        ("good.ts", b"good"),
    ];
    let shell = open("errors", &files, cx);
    open_file(&shell, "good.ts", cx).unwrap();
    for (path, code) in [
        ("missing.ts", "editor.file-not-found"),
        ("missing/a.ts", "editor.file-not-found"),
        ("src/a.ts/b.ts", "editor.file-not-found"),
        ("src", "editor.is-directory"),
        ("", "editor.is-directory"),
        ("image.png", "editor.not-text"),
        ("../errors/good.ts", "project.outside-root"),
        ("./good.ts", "project.invalid-path"),
        ("src//a.ts", "project.invalid-path"),
        ("src/", "project.invalid-path"),
        ("/etc/hosts", "project.outside-root"),
        ("a\0b", "project.invalid-path"),
    ] {
        assert_eq!(open_file(&shell, path, cx), Err(code.to_owned()), "{path}");
        assert_eq!(in_front(&shell, cx).as_deref(), Some("good.ts"));
    }
    assert_eq!(tab_count(&shell, cx), 1);
    open_file(&shell, "src/a.ts", cx).unwrap();
    assert_eq!(in_front(&shell, cx).as_deref(), Some("a.ts"));
}

/// A pipe would keep the thread until somebody writes to it.
#[cfg(unix)]
#[gpui_kit::test]
fn rel1_a_pipe_is_not_read(cx: &mut TestAppContext) {
    let shell = open("pipe", &[], cx);
    let pipe = shell.project.join("pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    let error = open_file(&shell, "pipe", cx);
    assert_eq!(error, Err("editor.not-a-file".to_owned()));
}

/// The conclusion of stage 0: wrapping lays out every line of a file before the first frame.
#[gpui_kit::test]
fn ed1_long_lines_are_not_wrapped(cx: &mut TestAppContext) {
    let text = format!("{}\nend\n", "long ".repeat(1000));
    let shell = open("wrap", &[("a.txt", text.as_bytes())], cx);
    open_file(&shell, "a.txt", cx).unwrap();
    let tab = shell.tab("a.txt", cx).unwrap();
    shell.update(cx, |_, cx| {
        let editor = tab.read(cx).editor().read(cx);
        let top = |offset: usize| {
            let bounds = editor.range_to_bounds(&(offset..offset + 1));
            bounds.expect("it is drawn").top()
        };
        let second_line = top(text.find("end").unwrap()) - top(0);
        assert_eq!(Some(second_line), editor.line_height(), "one row below");
    });
}

#[gpui_kit::test]
fn ag6_the_path_is_required(cx: &mut TestAppContext) {
    let shell = open("arguments", &[], cx);
    let error = shell
        .calls
        .run_command(OPEN_FILE, Vec::new())
        .err()
        .unwrap();
    assert_eq!(error.code, "commands.invalid-arguments");
    let title = shell.registry.text("editor", "commands.open_file", "en");
    assert_eq!(title, "Open File");
}
