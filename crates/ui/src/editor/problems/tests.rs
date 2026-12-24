//! The tests of the window Problems (docs/decisions/0184), on `rune::Runtime` without a window. Their names begin with the
//! number of the task.

use std::sync::Arc;

use rune::Runtime;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, Diagnostics as _, RelatedPlace, Severity},
    documents::DocumentEdits,
    languages::{CodeAction, CodeActionKind, Location},
    text::{Position, Range, TextEdit},
};

use super::{
    fixes::{HINT_FIX, HINT_MORE},
    tree::{self, ByFile},
};
use crate::{
    editor::{
        bring_to_front,
        language::{
            sample::{Answers, PROVIDER, SampleLanguage},
            windows::PROBLEMS_WINDOW,
        },
        tests::{id_of, open, until_text, window},
    },
    testing::{TestProject, click, element_text, press_keys, settle, wait_until},
    tool_windows::{content_tab_key, menu_item_key, row_key},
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

/// What the element with this key is called.
fn name(rt: &Runtime<State>, key: &str) -> String {
    let element = element_text(rt, key).unwrap_or_else(|| panic!("no {key}"));
    let name = element.lines().find_map(|line| {
        let name = line.trim().strip_prefix("\"name\": \"")?;
        Some(name.trim_end_matches(',').trim_end_matches('"').to_owned())
    });
    name.unwrap_or_else(|| panic!("{element}"))
}

fn tab(rt: &Runtime<State>, id: &str) -> String {
    name(rt, &content_tab_key(PROBLEMS_WINDOW, id))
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

/// The action the provider knows, and what it does: the first line of `src/c.ts` becomes `const a`.
fn with_fixes(language: &SampleLanguage) {
    let action = |title: &str, kind| CodeAction {
        title: title.into(),
        kind,
        preferred: false,
        data: title.into(),
    };
    language.says(|answers| {
        answers.actions = vec![
            action("Extract to a function", CodeActionKind::Refactoring),
            action("Make it a constant", CodeActionKind::QuickFix),
        ];
    });
}

fn edits_of(rt: &Runtime<State>, path: &str) -> Vec<DocumentEdits> {
    let tab = rt.state.editor.named(path).expect("the tab");
    vec![DocumentEdits {
        path: path.into(),
        version: Some(tab.version),
        edits: vec![TextEdit {
            range: Range::new(Position::new(0, 0), Position::new(0, 3)),
            new_text: "const".into(),
        }],
    }]
}

fn problem_row(path: &str, found: Diagnostic) -> String {
    let rows = tree::in_file(&ByFile::from([(path.into(), vec![found])]), path);
    row_key(PROBLEMS_WINDOW, &rows[0].id)
}

/// N13, NV-103: ⌥↩ on a problem of the window opens its file at the place and, once the file was looked at, the fixes the
/// provider knows there; on the row of a file it does nothing.
#[test]
fn n13_the_fixes_of_a_problem_from_the_window() {
    let (_project, mut rt, language) = three_files();
    with_fixes(&language);
    settle(&mut rt, 2);
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    let of_c = problem_row("src/c.ts", problem(2, Severity::Error, "of c"));
    wait_until(&mut rt, "the rows", |s| {
        s.tool_windows.rows(PROBLEMS_WINDOW).len() == 8
    });
    settle(&mut rt, 1);
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "file:src/c.ts"));
    press_keys(&mut rt, "alt-enter");
    settle(&mut rt, 5);
    assert!(rt.state.editor.named("src/c.ts").is_none());

    click(&mut rt, &of_c);
    press_keys(&mut rt, "alt-enter");
    wait_until(&mut rt, "the file of the problem", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/c.ts")
    });
    settle(&mut rt, 5);
    let asked = |language: &SampleLanguage| {
        let asked = language.asked().into_iter();
        let asked = asked.filter(|question| question.starts_with("code-actions"));
        asked.collect::<Vec<_>>()
    };
    assert_eq!(
        asked(&language),
        [""; 0],
        "nobody has looked at the file yet"
    );
    let version = rt.state.editor.front().expect("the tab").version;
    let diagnostics = &rt.state.project.as_ref().unwrap().services.diagnostics;
    let found = vec![problem(2, Severity::Error, "of c")];
    diagnostics
        .publish(PROVIDER.into(), "src/c.ts".into(), Some(version), found)
        .expect("published");
    wait_until(&mut rt, "the list", |s| {
        s.editor.language.tools.pick().is_some()
    });
    assert_eq!(asked(&language), ["code-actions src/c.ts 2:0-2:0 None"]);
    let pick = rt.state.editor.language.tools.pick().expect("the list");
    let titles: Vec<_> = pick.rows.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(titles, ["Make it a constant", "Extract to a function"]);

    let edits = edits_of(&rt, "src/c.ts");
    language.says(|answers| answers.action_edits = edits);
    press_keys(&mut rt, "enter");
    until_text(&mut rt, "const a\nlet b\nlet c\n");
}

/// N13, NV-103: a person who goes on to another file before the list came does not get it there.
#[test]
fn n13_the_fixes_do_not_come_to_another_file() {
    let (_project, mut rt, language) = three_files();
    with_fixes(&language);
    let of_b = problem_row("src/b.ts", problem(1, Severity::Error, "of b"));
    settle(&mut rt, 1);
    let a = id_of(&rt, "a.ts");
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    wait_until(&mut rt, "the rows", |s| {
        s.tool_windows.rows(PROBLEMS_WINDOW).len() == 8
    });
    settle(&mut rt, 1);
    rt.update(|s, _| bring_to_front(&mut s.editor, a));
    click(&mut rt, &of_b);
    press_keys(&mut rt, "alt-enter");
    wait_until(&mut rt, "the file of the problem", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/b.ts")
    });
    settle(&mut rt, 1);
    rt.update(|s, _| bring_to_front(&mut s.editor, a));
    settle(&mut rt, 1);
    let b = id_of(&rt, "src/b.ts");
    rt.update(|s, _| bring_to_front(&mut s.editor, b));
    rt.frame(11.);
    settle(&mut rt, 5);
    let asked = language.asked();
    assert!(
        !asked.iter().any(|it| it.starts_with("code-actions")),
        "{asked:?}"
    );
}

/// N13, NV-105: ⌘C and the item of the menu copy the text of a problem, of a file or of all of them, as a line of a
/// compiler with the whole message; the row of a problem opens into the rest of it.
#[test]
fn n13_the_text_of_the_problems_is_copied() {
    let (_project, mut rt, _language) = three_files();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let long = Diagnostic {
        related: vec![RelatedPlace {
            location: Location {
                path: "src/b.ts".into(),
                range: Range::at(Position::new(1, 4)),
            },
            message: "It is declared here.".into(),
        }],
        ..problem(0, Severity::Error, "Not assignable.\n  Types differ.")
    };
    publish(&rt, "src/c.ts", Vec::new());
    publish(&rt, "a.ts", vec![long.clone()]);
    settle(&mut rt, 1);
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    let folded = [
        "2 errors, 1 warning",
        "a.ts",
        "  Not assignable.",
        "src/b.ts",
        "  weak of b",
        "  of b",
    ];
    has_rows(&mut rt, &folded);
    let copied = || clipboard.text().map(|text| text.to_string());
    let of_a = "a.ts:1:1: error ts(2322): Not assignable.\n  Types differ.\n  src/b.ts:2:5: It is declared here.\n";
    let of_b = "src/b.ts:1:1: warning ts(2322): weak of b\nsrc/b.ts:2:1: error ts(2322): of b\n";

    let row = problem_row("a.ts", long);
    click(&mut rt, &row);
    press_keys(&mut rt, "cmd-c");
    settle(&mut rt, 1);
    assert_eq!(copied().as_deref(), Some(of_a));
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "file:src/b.ts"));
    press_keys(&mut rt, "cmd-c");
    settle(&mut rt, 1);
    assert_eq!(copied().as_deref(), Some(of_b));
    let (x, y) = rt
        .find(&row_key(PROBLEMS_WINDOW, "summary"))
        .expect("the summary");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 2);
    click(
        &mut rt,
        &menu_item_key(PROBLEMS_WINDOW, "editor.copy-problems"),
    );
    settle(&mut rt, 1);
    assert_eq!(copied(), Some(format!("{of_a}{of_b}")));

    click(&mut rt, &row);
    press_keys(&mut rt, "right");
    let open = [
        "2 errors, 1 warning",
        "a.ts",
        "  Not assignable.",
        "    Types differ.",
        "    It is declared here.",
        "src/b.ts",
        "  weak of b",
        "  of b",
    ];
    has_rows(&mut rt, &open);
}

/// The hint of the problem of the first line, with what can be done about it.
fn hint(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        let tab = s.editor.front().expect("a tab");
        let (range, problems) = (0..1, vec!["wrong".to_owned()]);
        assert_eq!(tab.name, "a.ts");
        s.editor.language.show_hover(range, problems);
    });
    wait_until(rt, "what can be done", |s| {
        let hint = s.editor.parts.problems.hint.as_ref();
        hint.is_some_and(|hint| hint.has_actions())
    });
    settle(rt, 1);
}

/// N13, NV-109: the hint of an error has its first fix, by the pointer or by ⌥⇧↩, and the way to the others.
#[test]
fn n13_the_hint_has_the_first_fix() {
    let text = "let a\nlet b\n";
    let (_project, mut rt, language) = started(&[("a.ts", text)]);
    with_fixes(&language);
    open(&mut rt, "a.ts");
    let version = rt.state.editor.front().expect("the tab").version;
    let diagnostics = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .services
        .diagnostics
        .clone();
    let wrong = problem(0, Severity::Error, "wrong");
    let published = diagnostics.publish(PROVIDER.into(), "a.ts".into(), Some(version), vec![wrong]);
    published.expect("published");
    wait_until(&mut rt, "the problem", |s| {
        !s.editor.language.problems.is_empty()
    });
    let edits = edits_of(&rt, "a.ts");
    language.says(|answers| answers.action_edits = edits);

    hint(&mut rt);
    assert_eq!(name(&rt, HINT_FIX), "Make it a constant");
    assert_eq!(name(&rt, HINT_MORE), "More Actions…");
    click(&mut rt, HINT_MORE);
    wait_until(&mut rt, "the list", |s| {
        s.editor.language.tools.pick().is_some()
    });
    assert!(rt.state.editor.language.hover().is_none());
    press_keys(&mut rt, "escape");
    settle(&mut rt, 1);

    hint(&mut rt);
    click(&mut rt, HINT_FIX);
    until_text(&mut rt, "const a\nlet b\n");
    assert!(rt.state.editor.language.tools.pick().is_none(), "no list");
    assert!(rt.state.editor.language.hover().is_none());

    // Without a hint the key makes the first fix at the caret, and says so when there is none.
    language.says(|answers| {
        answers.actions.pop();
    });
    press_keys(&mut rt, "alt-shift-enter");
    wait_until(&mut rt, "the note", |s| {
        s.editor.language.tools.note().is_some()
    });
    let note = rt.state.editor.language.tools.note();
    assert_eq!(note, Some("There is no quick fix here"));
}
