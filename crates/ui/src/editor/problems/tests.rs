//! The tests of the window Problems (docs/decisions/0184), on `rune::Runtime` without a window. Their names begin with the
//! number of the task.

use std::sync::Arc;

use rune::Runtime;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, Diagnostics as _, Severity},
    text::{Position, Range},
};

use super::tree::{self, ByFile};
use crate::{
    editor::{
        bring_to_front,
        language::{
            sample::{Answers, PROVIDER, SampleLanguage},
            windows::PROBLEMS_WINDOW,
        },
        tests::{id_of, open, window},
    },
    testing::{TestProject, click, element_text, press_keys, settle, wait_until},
    tool_windows::{content_tab_key, row_key},
    window::State,
};

/// A project with these files and a provider of TypeScript, no file is open.
fn started(files: &[(&str, &str)]) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let files = files.iter();
    let project = files.fold(TestProject::new(), |project, (name, text)| {
        project.file(name, text)
    });
    let rt = window(&project);
    let language = SampleLanguage::new(Answers::default());
    let registry = &rt.state.project.as_ref().expect("the project").registry;
    language.register(registry).expect("the provider");
    (project, rt, language)
}

fn problem(line: u32, severity: Severity, message: &str) -> Diagnostic {
    Diagnostic {
        range: Range::new(Position::new(line, 0), Position::new(line, 1)),
        severity,
        message: message.into(),
        code: Some("2322".into()),
        source: Some("ts".into()),
        tags: Vec::new(),
        related: Vec::new(),
    }
}

/// The provider says what is wrong with a file, open or not.
fn publish(rt: &Runtime<State>, path: &str, found: Vec<Diagnostic>) {
    let diagnostics = &rt.state.project.as_ref().unwrap().services.diagnostics;
    diagnostics
        .publish(PROVIDER.into(), path.into(), None, found)
        .expect("published");
}

/// The rows of the window once they are these.
fn has_rows(rt: &mut Runtime<State>, expected: &[&str]) {
    let expected: Vec<String> = expected.iter().map(|row| (*row).to_owned()).collect();
    for _ in 0..400 {
        if rt.state.tool_windows.rows(PROBLEMS_WINDOW) == expected {
            break;
        }
        settle(rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(rt.state.tool_windows.rows(PROBLEMS_WINDOW), expected);
    settle(rt, 1);
}

fn tab(rt: &Runtime<State>, id: &str) -> String {
    element_text(rt, &content_tab_key(PROBLEMS_WINDOW, id)).expect("the tab")
}

/// Three files with problems: `a.ts` and `b.ts` are open, `b.ts` in front, `c.ts` is only on the disk.
fn three_files() -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let text = "let a\nlet b\nlet c\n";
    let (project, mut rt, language) =
        started(&[("a.ts", text), ("src/b.ts", text), ("src/c.ts", text)]);
    open(&mut rt, "a.ts");
    open(&mut rt, "src/b.ts");
    let error = Severity::Error;
    publish(&rt, "a.ts", vec![problem(0, error, "of a")]);
    let of_b = vec![
        problem(1, error, "of b"),
        problem(0, Severity::Warning, "weak of b"),
    ];
    publish(&rt, "src/b.ts", of_b);
    publish(&rt, "src/c.ts", vec![problem(2, error, "of c")]);
    press_keys(&mut rt, "cmd-6");
    (project, rt, language)
}

/// N41, NV-101: the tab File has the problems of the file in front and goes after it; its title says how many there are.
#[test]
fn n41_the_tab_file_follows_the_file_in_front() {
    let (_project, mut rt, _language) = three_files();
    let of_b = ["1 error, 1 warning", "src/b.ts", "  weak of b", "  of b"];
    has_rows(&mut rt, &of_b);
    assert_eq!(
        (tab(&rt, "file"), tab(&rt, "project")),
        ("File 2".into(), "Project Errors 4".into())
    );
    let a = id_of(&rt, "a.ts");
    rt.update(|s, _| bring_to_front(&mut s.editor, a));
    has_rows(&mut rt, &["1 error", "a.ts", "  of a"]);
    assert_eq!(tab(&rt, "file"), "File 1");
    // What is found later comes too, and a file without problems says nothing.
    publish(&rt, "a.ts", Vec::new());
    has_rows(&mut rt, &[]);
    assert_eq!(tab(&rt, "file"), "File");
}

/// N12, NV-100: the tab Project Errors has every file with problems, the ones that are not open too, and Enter opens the
/// place. The keys go from tab to tab, and the tab is kept for the next run.
#[test]
fn n12_the_tab_of_the_project_has_the_files_that_are_not_open() {
    let (_project, mut rt, _language) = three_files();
    settle(&mut rt, 2);
    assert!(crate::tool_windows::kept_content_tabs(&rt.state).is_empty());
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    let all = [
        "3 errors, 1 warning",
        "a.ts",
        "  of a",
        "src/b.ts",
        "  weak of b",
        "  of b",
        "src/c.ts",
        "  of c",
    ];
    has_rows(&mut rt, &all);
    press_keys(&mut rt, "ctrl-right");
    has_rows(
        &mut rt,
        &all[3..6]
            .iter()
            .fold(vec!["1 error, 1 warning"], |mut rows, row| {
                rows.push(row);
                rows
            }),
    );
    press_keys(&mut rt, "ctrl-left");
    has_rows(&mut rt, &all);
    assert_eq!(
        crate::tool_windows::kept_content_tabs(&rt.state),
        [(PROBLEMS_WINDOW.to_owned(), "project".to_owned())]
    );
    // Another file in front changes nothing here but the number of the other tab.
    let a = id_of(&rt, "a.ts");
    rt.update(|s, _| bring_to_front(&mut s.editor, a));
    for _ in 0..400 {
        if tab(&rt, "file") == "File 1" {
            break;
        }
        settle(&mut rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(tab(&rt, "file"), "File 1");
    has_rows(&mut rt, &all);

    let of_c = vec![problem(2, Severity::Error, "of c")];
    let of_c = tree::in_file(&ByFile::from([("src/c.ts".into(), of_c)]), "src/c.ts");
    click(&mut rt, &row_key(PROBLEMS_WINDOW, &of_c[0].id));
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the file of the problem", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "src/c.ts" && tab.edit.focus == 12)
    });
}
