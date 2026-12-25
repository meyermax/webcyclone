//! The tests of the window Problems (docs/decisions/0184), on `rune::Runtime` without a window. Their names begin with the
//! number of the task.

use std::sync::Arc;

use rune::Runtime;
use webcyclone_core::{
    SettingsLayer,
    api::{
        commands::Argument,
        diagnostics::{Diagnostic, Diagnostics as _, RelatedPlace, Severity},
        documents::DocumentEdits,
        languages::{CodeAction, CodeActionKind, Location},
        text::{Position, Range, TextEdit},
        values::Value,
        vcs::{FileState, FileStatus},
    },
};

use super::{
    bulb::{self, BULB, Can},
    fixes::{HINT_FIX, HINT_MORE},
    inspection,
    intentions::{Line, PREVIEW_CARD},
    options::{FOLLOWED, GROUPED, NOTES, ORDER, VIEW_OPTIONS, WARNINGS},
    tree::{self, ByFile},
};
use crate::{
    code_preview::beside,
    editor::{
        bring_to_front,
        code_view::menu::item_key,
        language::{
            sample::{Answers, PROVIDER, SampleLanguage},
            windows::PROBLEMS_WINDOW,
        },
        tests::{done, id_of, open, until_text, window},
    },
    testing::{TestProject, click, element_text, press_keys, rect, select, settle, wait_until},
    tool_windows::{action_key, content_tab_key, menu_item_key, row_key, sample},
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
    // Its own name: the ones of its children are deeper.
    let name = element.lines().find_map(|line| {
        let name = line.strip_prefix("  \"name\": \"")?;
        Some(name.trim_end_matches(',').trim_end_matches('"').to_owned())
    });
    name.unwrap_or_else(|| panic!("{element}"))
}

fn tab(rt: &Runtime<State>, id: &str) -> String {
    name(rt, &content_tab_key(PROBLEMS_WINDOW, id))
}

/// The rows of the tab File with `src/b.ts` of [`three_files`] in front.
const OF_B: [&str; 4] = ["1 error, 1 warning", "src/b.ts", "  weak of b", "  of b"];

/// Three files with problems: `a.ts` and `b.ts` are open, `b.ts` in front, `c.ts` is only on the disk. The window is there:
/// a command of the core opens it, on a thread of its own.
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
    has_rows(&mut rt, &OF_B);
    (project, rt, language)
}

/// N41, NV-101: the tab File has the problems of the file in front and goes after it; its title says how many there are.
#[test]
fn n41_the_tab_file_follows_the_file_in_front() {
    let (_project, mut rt, _language) = three_files();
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
    has_rows(&mut rt, &[""]);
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

    // The last row is below the edge of the window.
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "file:a.ts"));
    press_keys(&mut rt, "end");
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
    wait_until(&mut rt, "the rows", |s| {
        s.tool_windows.rows(PROBLEMS_WINDOW).len() == 8
    });
    settle(&mut rt, 1);
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "file:src/c.ts"));
    press_keys(&mut rt, "alt-enter");
    settle(&mut rt, 5);
    assert!(rt.state.editor.named("src/c.ts").is_none());

    // Its problem is the last row, below the edge of the window.
    press_keys(&mut rt, "end");
    press_keys(&mut rt, "alt-enter");
    wait_until(&mut rt, "the file of the problem", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/c.ts")
    });
    settle(&mut rt, 5);
    assert!(
        rt.state.editor.language.tools.pick().is_none(),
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
    let of_the_place = "code-actions src/c.ts 2:0-2:0 None".to_owned();
    assert!(language.asked_for_actions().contains(&of_the_place));
    let pick = rt.state.editor.language.tools.pick().expect("the list");
    let titles: Vec<_> = pick.rows.iter().map(|(title, _)| title.as_str()).collect();
    let comments = [
        "Suppress with // @ts-ignore",
        "Suppress with // @ts-nocheck in the whole file",
    ];
    let actions = ["Make it a constant", "Extract to a function"];
    assert_eq!(titles, [actions, comments].concat());

    let edits = edits_of(&rt, "src/c.ts");
    language.says(|answers| answers.action_edits = edits);
    press_keys(&mut rt, "enter");
    until_text(&mut rt, "const a\nlet b\nlet c\n");
}

/// The list of the fixes comes because somebody looked at the file, not because the wait for it is over (10 seconds, 600
/// frames).
fn has_the_list_soon(rt: &mut Runtime<State>) {
    let has_list = |rt: &Runtime<State>| rt.state.editor.language.tools.pick().is_some();
    for _ in 0..500 {
        if has_list(rt) {
            return;
        }
        settle(rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("no list");
}

/// N13, NV-103: a provider may publish without the versions. What it said about a file that is open counts; what it said
/// about a closed one does not, until it says it again.
#[test]
fn n13_the_fixes_of_a_provider_without_versions() {
    let (_project, mut rt, language) = three_files();
    with_fixes(&language);
    settle(&mut rt, 2);
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    wait_until(&mut rt, "the rows", |s| {
        s.tool_windows.rows(PROBLEMS_WINDOW).len() == 8
    });
    settle(&mut rt, 1);
    let of_b = problem_row("src/b.ts", problem(1, Severity::Error, "of b"));
    click(&mut rt, &of_b);
    press_keys(&mut rt, "alt-enter");
    has_the_list_soon(&mut rt);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 1);
    assert!(rt.state.editor.language.tools.pick().is_none());

    click(&mut rt, &row_key(PROBLEMS_WINDOW, "file:src/c.ts"));
    press_keys(&mut rt, "end");
    press_keys(&mut rt, "alt-enter");
    wait_until(&mut rt, "the file of the problem", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/c.ts")
    });
    settle(&mut rt, 5);
    assert!(rt.state.editor.language.tools.pick().is_none());
    let of_c = vec![problem(2, Severity::Error, "of c")];
    publish(&rt, "src/c.ts", of_c);
    has_the_list_soon(&mut rt);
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
    let tools = &rt.state.editor.language.tools;
    assert!(tools.pick().is_none() && !tools.is_asking());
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

/// What the provider says is wrong with the open file, seen by the editor.
fn wrong_in_front(rt: &mut Runtime<State>, found: Vec<Diagnostic>) {
    let tab = rt.state.editor.front().expect("a tab");
    let (path, version, count) = (tab.name.clone(), tab.version, found.len());
    let diagnostics = &rt.state.project.as_ref().unwrap().services.diagnostics;
    diagnostics
        .publish(PROVIDER.into(), path, Some(version), found)
        .expect("published");
    wait_until(rt, "the problems", |s| {
        s.editor.language.problems.found().len() == count
    });
}

fn titles(rt: &Runtime<State>) -> Vec<&str> {
    let pick = rt.state.editor.language.tools.pick();
    let rows = pick.map(|pick| pick.rows.iter().map(|(title, _)| title.as_str()));
    rows.map(Iterator::collect).unwrap_or_default()
}

/// Alt+Enter, until its list is there.
fn list(rt: &mut Runtime<State>) {
    press_keys(rt, "alt-enter");
    wait_until(rt, "the list", |s| s.editor.language.tools.pick().is_some());
}

fn bulb_of(rt: &Runtime<State>) -> Option<Can> {
    bulb::shown(&rt.state.editor)
}

/// N14, NV-129: a bulb beside the line of the caret once the caret rested, red when an error there has a fix; a press
/// opens the list; typing asks nobody, and without the setting there is none.
#[test]
fn n14_the_bulb_beside_the_line_of_the_caret() {
    let (_project, mut rt, language) = started(&[("a.ts", "let a\nlet b\n")]);
    with_fixes(&language);
    open(&mut rt, "a.ts");
    settle(&mut rt, 2);
    assert_eq!(
        language.asked_for_actions(),
        [""; 0],
        "the caret rests first"
    );
    rt.frame(0.5);
    wait_until(&mut rt, "the bulb", |s| bulb::shown(&s.editor).is_some());
    assert_eq!(bulb_of(&rt), Some(Can::Do));
    settle(&mut rt, 1);
    assert_eq!(name(&rt, BULB), "Show context actions");
    let first = rect(&rt, BULB);

    // The error comes later than the caret.
    wrong_in_front(&mut rt, vec![problem(0, Severity::Error, "wrong")]);
    settle(&mut rt, 1);
    rt.frame(0.5);
    wait_until(&mut rt, "the red bulb", |s| {
        bulb::shown(&s.editor) == Some(Can::Fix)
    });
    settle(&mut rt, 1);
    assert_eq!(name(&rt, BULB), "Show fixes");
    assert_eq!(rect(&rt, BULB), first);

    click(&mut rt, BULB);
    wait_until(&mut rt, "the list", |s| {
        s.editor.language.tools.pick().is_some()
    });
    assert_eq!(titles(&rt)[0], "Make it a constant");
    press_keys(&mut rt, "escape");

    // On the other line there is no error, and the bulb goes there.
    select(&mut rt, 7..7);
    settle(&mut rt, 1);
    assert_eq!(bulb_of(&rt), None);
    language.forget_the_questions();
    rt.frame(0.5);
    wait_until(&mut rt, "the bulb of the line", |s| {
        bulb::shown(&s.editor) == Some(Can::Do)
    });
    settle(&mut rt, 1);
    assert!(rect(&rt, BULB)[1] > first[1]);
    assert_eq!(language.asked_for_actions().len(), 1);

    set(&rt, bulb::SETTING, Value::Boolean(false));
    wait_until(&mut rt, "no bulb", |s| bulb::shown(&s.editor).is_none());
    settle(&mut rt, 1);
    assert!(rt.find(BULB).is_none());
}

/// A quick fix.
fn fix(title: &str, data: &str) -> CodeAction {
    CodeAction {
        title: title.into(),
        kind: CodeActionKind::QuickFix,
        preferred: false,
        data: data.into(),
    }
}

/// The place the list of the actions is asked for.
fn at_the_caret(rt: &Runtime<State>) -> String {
    let tab = rt.state.editor.front().expect("the tab");
    let (start, end) = tab.edit.range();
    let position = |at| crate::editor::text::position(&tab.snapshot, at);
    Range::new(position(start), position(end)).to_string()
}

/// `let` of a line becomes `const`.
fn constant(rt: &Runtime<State>, line: u32) -> Vec<DocumentEdits> {
    let mut edits = edits_of(rt, "a.ts");
    edits[0].edits[0].range = Range::new(Position::new(line, 0), Position::new(line, 3));
    edits
}

/// N14, NV-130: beside the list are the lines the chosen action changes; an action that may do more than edit is not
/// asked before it is chosen; F1 turns the preview off and on.
#[test]
fn n14_the_preview_of_the_chosen_action() {
    let (_project, mut rt, language) = started(&[("a.ts", "let a\nlet b\n")]);
    open(&mut rt, "a.ts");
    let edits = constant(&rt, 0);
    language.says(|answers| {
        answers.actions = vec![
            fix("Make it a constant", "constant"),
            fix("Run a command", "command"),
        ];
        answers.previews = [("constant".to_owned(), edits)].into();
    });
    list(&mut rt);
    let lines = |s: &State| {
        let pick = s.editor.language.tools.pick();
        let preview = pick.and_then(|pick| pick.preview.as_ref());
        preview
            .map(|preview| preview.lines.clone())
            .unwrap_or_default()
    };
    wait_until(&mut rt, "the preview", |s| !lines(s).is_empty());
    let expected = [
        Line::Removed("let a".into()),
        Line::Added("const a".into()),
        Line::Same("let b".into()),
    ];
    assert_eq!(lines(&rt.state), expected);
    settle(&mut rt, 1);
    assert_eq!(name(&rt, PREVIEW_CARD), "Preview");

    press_keys(&mut rt, "f1");
    wait_until(&mut rt, "no preview", |s| lines(s).is_empty());
    settle(&mut rt, 1);
    assert!(rt.find(PREVIEW_CARD).is_none());
    assert_eq!(titles(&rt), ["Make it a constant", "Run a command"]);
    press_keys(&mut rt, "f1");
    wait_until(&mut rt, "the preview again", |s| !lines(s).is_empty());

    press_keys(&mut rt, "down");
    settle(&mut rt, 10);
    assert_eq!(lines(&rt.state), [], "of another action");
    let asked = language.asked();
    assert!(
        !asked.contains(&"resolve-action command".to_owned()),
        "{asked:?}"
    );
    assert_eq!(
        rt.state.editor.front().expect("the tab").edit.text,
        "let a\nlet b\n"
    );
}

/// N14, NV-131: one row fixes all the problems of the file with the same code, in one step of undo, and says how many of
/// them it could not fix.
#[test]
fn n14_one_fix_for_all_such_problems_of_the_file() {
    let text = "let a\nlet b\nlet c\n";
    let (_project, mut rt, language) = started(&[("a.ts", text)]);
    open(&mut rt, "a.ts");
    let other = Diagnostic {
        code: Some("1".into()),
        ..problem(1, Severity::Error, "another")
    };
    let such = |line| problem(line, Severity::Error, "never changes");
    wrong_in_front(&mut rt, vec![such(0), other, such(2)]);
    let (first, last) = (constant(&rt, 0), constant(&rt, 2));
    language.says(|answers| {
        answers.actions = vec![fix("Make it a constant", "{range}")];
    });
    let all = "Fix All Such Problems in the File (2)";
    // The provider does not say what the fix changes: it may do more than edit.
    list(&mut rt);
    assert!(!titles(&rt).contains(&all), "{:?}", titles(&rt));
    press_keys(&mut rt, "escape");
    let caret = at_the_caret(&rt);
    language.says(|answers| {
        answers.previews = [
            (caret, first.clone()),
            ("0:0-0:1".to_owned(), first.clone()),
            ("2:0-2:1".to_owned(), last),
        ]
        .into();
    });
    list(&mut rt);
    assert_eq!(titles(&rt)[..2], ["Make it a constant", all]);
    press_keys(&mut rt, "down enter");
    until_text(&mut rt, "const a\nlet b\nconst c\n");
    settle(&mut rt, 2);
    assert_eq!(rt.state.editor.language.tools.note(), None);
    press_keys(&mut rt, "cmd-z");
    until_text(&mut rt, text);

    // The second fix is in the way of the first one.
    wrong_in_front(&mut rt, vec![such(0), such(2)]);
    let first = constant(&rt, 0);
    let caret = at_the_caret(&rt);
    language.says(|answers| {
        answers.previews = [
            (caret, first.clone()),
            ("0:0-0:1".to_owned(), first.clone()),
            ("2:0-2:1".to_owned(), {
                let mut meets = first;
                meets[0].edits[0].range.start.character = 1;
                meets
            }),
        ]
        .into();
    });
    list(&mut rt);
    press_keys(&mut rt, "down enter");
    until_text(&mut rt, "const a\nlet b\nlet c\n");
    wait_until(&mut rt, "the note", |s| {
        s.editor.language.tools.note().is_some()
    });
    let note = rt.state.editor.language.tools.note().unwrap_or_default();
    assert!(note.starts_with("Fixed 1 of 2:"), "{note}");
}

/// N14, NV-124: a comment that keeps the checker silent is a row of the list, with a preview, without any action of a
/// provider too.
#[test]
fn n14_a_problem_is_suppressed_from_the_list() {
    let (_project, mut rt, _language) = started(&[("a.ts", "if (a) {\n  b()\n}\n")]);
    open(&mut rt, "a.ts");
    let wrong = Diagnostic {
        range: Range::new(Position::new(1, 2), Position::new(1, 3)),
        ..problem(1, Severity::Error, "Cannot find name 'b'.")
    };
    wrong_in_front(&mut rt, vec![wrong]);
    select(&mut rt, 11..11);
    list(&mut rt);
    let comments = [
        "Suppress with // @ts-ignore",
        "Suppress with // @ts-nocheck in the whole file",
    ];
    assert_eq!(titles(&rt), comments);
    let has_comment = |s: &State| {
        let pick = s.editor.language.tools.pick();
        let preview = pick.and_then(|pick| pick.preview.as_ref());
        let comment = Line::Added("  // @ts-ignore".into());
        preview.is_some_and(|preview| preview.lines.contains(&comment))
    };
    wait_until(&mut rt, "the preview", has_comment);
    press_keys(&mut rt, "enter");
    until_text(&mut rt, "if (a) {\n  // @ts-ignore\n  b()\n}\n");
}

fn set(rt: &Runtime<State>, key: &str, value: Value) {
    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let set = settings.set(SettingsLayer::User, key, value);
    set.expect("the setting").detach();
}

/// N41, NV-102: the button of the title opens the options: which severities the window shows, their groups and the order.
#[test]
fn n41_the_view_options_of_the_window() {
    let (_project, mut rt, _language) = started(&[("a.ts", "let a\nlet b\nlet c\n")]);
    open(&mut rt, "a.ts");
    let found = [
        problem(0, Severity::Warning, "b, a warning"),
        problem(1, Severity::Information, "a, a note"),
        problem(2, Severity::Error, "c, an error"),
    ];
    wrong_in_front(&mut rt, found.to_vec());
    press_keys(&mut rt, "cmd-6");
    let as_in_the_text = [
        "1 error, 1 warning, 1 note",
        "a.ts",
        "  b, a warning",
        "  a, a note",
        "  c, an error",
    ];
    has_rows(&mut rt, &as_in_the_text);

    // The menu shows what is so now, and an item changes it.
    settle(&mut rt, 1);
    click(&mut rt, &action_key(PROBLEMS_WINDOW, VIEW_OPTIONS));
    wait_until(&mut rt, "the menu", |s| {
        s.editor.parts.code_view.menu.is_some()
    });
    settle(&mut rt, 1);
    let menu = rt.state.editor.parts.code_view.menu.as_ref();
    let items = menu.expect("the menu").items();
    let checked: Vec<_> = items.filter(|item| item.is_checked).collect();
    let checked: Vec<_> = checked.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(checked, ["Errors", "Warnings", "Weak Warnings", "Position"]);
    // The third one: the weak warnings.
    click(&mut rt, &crate::editor::code_view::menu::item_key(2));
    let without_notes = [
        "1 error, 1 warning",
        "a.ts",
        "  b, a warning",
        "  c, an error",
    ];
    has_rows(&mut rt, &without_notes);
    set(&rt, NOTES, Value::Boolean(true));
    set(&rt, ORDER, Value::Text("name".into()));
    let by_name = [
        "1 error, 1 warning, 1 note",
        "a.ts",
        "  a, a note",
        "  b, a warning",
        "  c, an error",
    ];
    has_rows(&mut rt, &by_name);
    set(&rt, ORDER, Value::Text("severity".into()));
    let by_severity = [
        "1 error, 1 warning, 1 note",
        "a.ts",
        "  c, an error",
        "  b, a warning",
        "  a, a note",
    ];
    has_rows(&mut rt, &by_severity);

    set(&rt, GROUPED, Value::Boolean(true));
    let grouped = [
        "1 error, 1 warning, 1 note",
        "a.ts",
        "  1 error",
        "    c, an error",
        "  1 warning",
        "    b, a warning",
        "  1 note",
        "    a, a note",
    ];
    has_rows(&mut rt, &grouped);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    settle(&mut rt, 1);
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "severity:1|a.ts"));
    press_keys(&mut rt, "cmd-c");
    settle(&mut rt, 1);
    let copied = clipboard.text().map(|text| text.to_string());
    let of_the_group = "a.ts:1:1: warning ts(2322): b, a warning\n";
    assert_eq!(copied.as_deref(), Some(of_the_group));

    // A window that hides everything does not look like one without problems.
    for key in ["editor.problems-errors", WARNINGS, NOTES] {
        set(&rt, key, Value::Boolean(false));
    }
    has_rows(
        &mut rt,
        &["View Options hide all the problems there are: 3"],
    );
}

/// N41, NV-102: with Autoscroll to Source the editor shows the place of the selected problem, and the keys stay in the
/// window; without it the selection moves nothing.
#[test]
fn n41_the_editor_goes_after_the_selected_problem() {
    let (_project, mut rt, _language) = three_files();
    settle(&mut rt, 1);
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    wait_until(&mut rt, "the rows", |s| {
        s.tool_windows.rows(PROBLEMS_WINDOW).len() == 8
    });
    settle(&mut rt, 1);
    let front = |s: &State| s.editor.front().map(|tab| tab.name.clone());
    let before = front(&rt.state);
    let of_b = problem_row("src/b.ts", problem(1, Severity::Error, "of b"));
    click(&mut rt, &of_b);
    settle(&mut rt, 10);
    assert_eq!(front(&rt.state), before);

    set(&rt, FOLLOWED, Value::Boolean(true));
    wait_until(&mut rt, "the setting", |s| {
        let link = s.editor.link.as_ref().expect("the project");
        crate::editor::code_view::settings::is_on(&link.settings, FOLLOWED)
    });
    settle(&mut rt, 2);
    press_keys(&mut rt, "end");
    wait_until(&mut rt, "the place", |s| {
        let tab = s.editor.front();
        tab.is_some_and(|tab| tab.name == "src/c.ts" && tab.caret_line == 2)
    });
    let tab = rt.state.editor.front().expect("the tab");
    assert!(!tab.edit.focused, "the keys are in the window");
    let id = tab.id;
    let layout = rt.state.editor.parts.splits.layout();
    assert_eq!(layout.current().strip().preview(), Some(id));
}

/// The code beside the list is this line of `src/b.ts` with this part marked; `None`: there is none.
fn shows_code(rt: &mut Runtime<State>, expected: Option<(usize, &str)>) {
    let shown = |rt: &mut Runtime<State>| {
        let code = rt.state.beside.preview(PROBLEMS_WINDOW).expect("the code");
        let (path, line) = code.place()?;
        assert_eq!(path, "src/b.ts");
        Some((line, code.marked().concat()))
    };
    let expected = expected.map(|(line, marked)| (line, marked.to_owned()));
    for _ in 0..400 {
        if shown(rt) == expected {
            break;
        }
        settle(rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(shown(rt), expected);
    settle(rt, 1);
}

/// N7: the code of the selected row is beside the list, all that the problem covers is marked; the row of a file and the
/// one of a severity show their first problem in the order of the window, the one with the numbers nothing.
#[test]
fn n7_the_code_of_a_problem_is_beside_the_list() {
    let (_project, mut rt, _language) = three_files();
    let long = Diagnostic {
        range: Range::new(Position::new(1, 0), Position::new(1, 5)),
        ..problem(1, Severity::Error, "of b")
    };
    let weak = problem(0, Severity::Warning, "weak of b");
    publish(&rt, "src/b.ts", vec![long.clone(), weak.clone()]);
    click(&mut rt, &problem_row("src/b.ts", long));
    // As the keys and the button of the title run it: where its condition holds.
    crate::shell::run_command(&rt.state, beside::SHOW);
    wait_until(&mut rt, "the code beside the list", |s| {
        s.beside.is_on(PROBLEMS_WINDOW)
    });
    shows_code(&mut rt, Some((1, "let b")));
    let file = row_key(PROBLEMS_WINDOW, "file:src/b.ts");
    click(&mut rt, &file);
    shows_code(&mut rt, Some((0, "l")));
    set(&rt, ORDER, Value::Text("severity".into()));
    shows_code(&mut rt, Some((1, "let b")));
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "summary"));
    shows_code(&mut rt, None);

    set(&rt, GROUPED, Value::Boolean(true));
    has_rows(
        &mut rt,
        &[
            "1 error, 1 warning",
            "src/b.ts",
            "  1 error",
            "    of b",
            "  1 warning",
            "    weak of b",
        ],
    );
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "severity:1|src/b.ts"));
    shows_code(&mut rt, Some((0, "l")));
    click(&mut rt, &row_key(PROBLEMS_WINDOW, "severity:0|src/b.ts"));
    shows_code(&mut rt, Some((1, "let b")));
    // A severity that the options hide is not the first one of the file.
    set(&rt, WARNINGS, Value::Boolean(false));
    set(&rt, ORDER, Value::Text("place".into()));
    has_rows(&mut rt, &["1 error", "src/b.ts", "  1 error", "    of b"]);
    click(&mut rt, &file);
    shows_code(&mut rt, Some((1, "let b")));
    assert_eq!(rt.state.editor.tabs.len(), 2, "no tab was opened");
}

/// N44: the inspection of the uncommitted files shows the problems of these files only, and says when there are none.
#[test]
fn n44_the_uncommitted_files_are_inspected() {
    let (_project, mut rt, _language) = three_files();
    // The sample plugin of the tool windows is a provider of version control.
    let project = rt.state.project.as_ref().expect("the project");
    let size = sample::Size {
        vcs: true,
        ..sample::Size::default()
    };
    let log = sample::SampleLog::default();
    let refused = sample::register(&project.registry, &project.host, size, log);
    assert!(refused.is_empty(), "{refused:?}");
    done(&mut rt, "editor.inspect-uncommitted");
    has_rows(&mut rt, &["There are no uncommitted files"]);
    let status = |path: &str, state| FileStatus {
        path: path.into(),
        state,
    };
    let statuses = vec![
        status("a.ts", FileState::Deleted),
        status("src/c.ts", FileState::Untracked),
    ];
    let vcs = &rt.state.project.as_ref().expect("the project").services.vcs;
    vcs.set_statuses(sample::VCS, statuses)
        .expect("the statuses");
    done(&mut rt, "editor.inspect-uncommitted");
    has_rows(&mut rt, &["1 error", "src/c.ts", "  of c"]);
    assert_eq!(tab(&rt, "inspection"), "Inspection: Uncommitted Files 1");
    assert_eq!(tab(&rt, "project"), "Project Errors 4");
}

/// U50, NV-187: Inspect Code shows the problems of a scope; its menu has the scopes, the command names one. Run Again looks
/// at the scope as it is written now.
#[test]
fn u50_nv187_a_scope_is_inspected() {
    let (project, mut rt, _language) = three_files();
    let file = project.root().join(".webcyclone/scopes.toml");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let scope = |files: &str| format!("[[scope]]\nname = \"Mine\"\nfiles = [{files}]\n");
    std::fs::write(&file, scope("\"src/\", \"!b.ts\"")).unwrap();
    let written = |rt: &mut Runtime<State>, first: &'static str| {
        wait_until(rt, "the scope", |s| {
            let scope = s.editor.parts.scopes.find("Mine");
            scope.is_some_and(|scope| scope.masks[0] == first)
        });
    };
    written(&mut rt, "src/");
    done(&mut rt, "editor.inspect-code");
    settle(&mut rt, 3);
    let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
    let at = menu.items().position(|item| item.title == "Mine").unwrap();
    click(&mut rt, &item_key(at));
    has_rows(&mut rt, &["1 error", "src/c.ts", "  of c"]);
    assert_eq!(tab(&rt, "inspection"), "Inspection: Mine 1");

    std::fs::write(&file, scope("\"b.ts\"")).unwrap();
    written(&mut rt, "b.ts");
    done(&mut rt, "editor.inspect-again");
    has_rows(&mut rt, &OF_B);

    let runner = &rt.state.project.as_ref().unwrap().runner;
    let name = |name: &str| vec![Argument::new("name", name)];
    let command = || inspection::SCOPE.to_owned();
    runner.execute_by_person(command(), name("Mine")).unwrap();
    settle(&mut rt, 3);
    has_rows(&mut rt, &OF_B);
    let refused = inspection::run(&mut rt.state, inspection::SCOPE, &name("Moon"));
    let error = refused.unwrap().unwrap_err();
    assert_eq!(error.message, "there is no scope `Moon`");
    assert_eq!(error.expected, "one of `Mine`");
}
