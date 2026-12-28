//! N12, NV-100, LG-009 (docs/decisions/0184): the tab Project Errors of the window Problems with the built-in plugin of
//! TypeScript. The compiler is a program of the test in the place of TypeScript 7 of the project: it writes the errors of
//! a file and keeps what it was started with.

use std::{
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    time::{Duration, Instant},
};

use rune::Runtime;
use webcyclone_core::api::{
    diagnostics::{DiagnosticTag, Severity},
    text::{Position, Range},
};
use webcyclone_ui::{
    State,
    editor::{language::windows::PROBLEMS_WINDOW, problems::intentions::PREVIEW_CARD},
    palettes::{self, Kind},
    testing::{
        TestProject, click, element_text, open_file, press_keys, rect, select, settle, type_text,
        wait_until,
    },
    tool_windows::{action_key, content_tab_key, row_key},
};

use super::{open, support};

const PROGRAM: &str = r#"#!/bin/sh
here="$(dirname "$0")"
if [ "$1" = "--lsp" ]; then
  [ -f "$here/answers" ] && exec perl "$here/server.pl" "$here/answers" "$here/asked"
  exec cat > /dev/null
fi
echo "$*" >> "$here/runs"
[ -s "$here/errors" ] || exit 0
cat "$here/errors"
exit 2
"#;

const OF_C: &str = "src/c.ts(3,7): error TS2322: Type 'string' is not assignable.\n  More of it.\n";

/// The directory of the program of TypeScript in the project.
pub(super) fn place(project: &TestProject) -> PathBuf {
    let platform = webcyclone_builtin_lsp::platform().expect("a platform with TypeScript 7");
    let package = format!("node_modules/@typescript/typescript-{platform}");
    project.root().join(package).join("lib")
}

/// A project of two files with a configuration and the compiler that finds `errors`.
fn with_compiler(errors: &str) -> TestProject {
    let platform = webcyclone_builtin_lsp::platform().expect("a platform with TypeScript 7");
    let package = format!("node_modules/@typescript/typescript-{platform}");
    let version = "{\"version\": \"7.0.2\"}";
    let project = support::project()
        .file("tsconfig.json", "{}")
        .file("src/a.ts", "let a;\n")
        .file("src/c.ts", "let a;\nlet b;\nlet c = 1;\n")
        .file("node_modules/typescript/package.json", version)
        .file(&format!("{package}/package.json"), version)
        .file(&format!("{package}/lib/errors"), errors)
        .file(&format!("{package}/lib/tsc"), PROGRAM);
    let program = place(&project).join("tsc");
    std::fs::set_permissions(program, PermissionsExt::from_mode(0o755)).expect("executable");
    project
}

/// The same with a language server that has these answers (`support/language_server.pl`).
pub(super) fn with_server(answers: &str) -> TestProject {
    let project = with_compiler("");
    let server = include_str!("../support/language_server.pl");
    std::fs::write(place(&project).join("server.pl"), server).expect("written");
    std::fs::write(place(&project).join("answers"), answers).expect("written");
    crate::tool_windows::trusted(&project);
    project
}

/// What the compiler was started with, a line for each time.
fn runs(project: &TestProject) -> Vec<String> {
    let runs = std::fs::read_to_string(place(project).join("runs")).unwrap_or_default();
    runs.lines().map(str::to_owned).collect()
}

fn rows(s: &State) -> Vec<String> {
    s.tool_windows.rows(PROBLEMS_WINDOW)
}

/// Shows the window Problems and waits for its tabs.
fn show(rt: &mut Runtime<State>) {
    press_keys(rt, "cmd-6");
    let tab = content_tab_key(PROBLEMS_WINDOW, "project");
    for _ in 0..2_000 {
        settle(rt, 1);
        if rt.find(&tab).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the window Problems is not shown");
}

fn show_the_project(rt: &mut Runtime<State>) {
    show(rt);
    click(rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
}

/// U37: a file with errors is marked in the tree with the directories above it, and on its tab, until the errors go.
#[test]
fn u37_a_file_with_errors_is_marked_in_the_tree_and_on_its_tab() {
    let project = with_compiler(OF_C);
    crate::tool_windows::trusted(&project);
    let mut rt = open(&project);
    open_file(&mut rt, "src/c.ts");
    crate::tool_windows::double_click(&mut rt, &row_key(crate::tool_windows::TREE, "src"));
    wait_until(&mut rt, "the files of the directory", |s| {
        let rows = s.tool_windows.rows(crate::tool_windows::TREE);
        rows.iter().any(|row| row.trim() == "c.ts")
    });
    settle(&mut rt, 2);
    let tab = rt.state.editor.named("src/c.ts").expect("the tab").id;
    let of_the_tree = |path: &str| row_key(crate::tool_windows::TREE, path);
    let places = ["", "src", "src/c.ts", "src/a.ts", "tsconfig.json"].map(of_the_tree);
    let marked = |rt: &Runtime<State>| -> Vec<bool> {
        let places = places.iter().cloned().chain([format!("tab-{tab}")]);
        let said = places.map(|key| element_text(rt, &key).expect("it is drawn"));
        said.map(|said| said.contains("has errors")).collect()
    };
    assert_eq!(marked(&rt), [false; 6]);

    show_the_project(&mut rt);
    let has_errors = |s: &State| s.tool_windows.has_errors("src/c.ts");
    wait_until(&mut rt, "the errors", has_errors);
    settle(&mut rt, 2);
    assert_eq!(marked(&rt), [true, true, true, false, false, true]);

    std::fs::write(place(&project).join("errors"), "").expect("written");
    std::fs::write(project.root().join("src/c.ts"), "let c = 2;\n").expect("written");
    wait_until(&mut rt, "no errors", |s| !has_errors(s));
    settle(&mut rt, 2);
    assert_eq!(marked(&rt), [false; 6]);
}

/// The project is checked once somebody looks at its errors, and again only when a file that is checked changed; the
/// errors of the check before go.
#[test]
fn n12_the_project_is_checked_while_its_tab_is_shown() {
    let project = with_compiler(OF_C);
    crate::tool_windows::trusted(&project);
    let mut rt = open(&project);
    show(&mut rt);
    settle(&mut rt, 30);
    assert_eq!(
        runs(&project),
        [""; 0],
        "the tab of the file checks nothing"
    );

    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    let found = ["1 error", "src/c.ts", "  Type 'string' is not assignable."];
    wait_until(&mut rt, "the errors of the project", |s| rows(s) == found);
    let command = "-p tsconfig.json --noEmit --pretty false --incremental false --composite false";
    assert_eq!(runs(&project), [command]);

    // The other tab and back: nothing changed, so nothing is checked.
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "file"));
    wait_until(&mut rt, "no errors of a file", |s| rows(s) == [""]);
    std::fs::write(project.root().join("README.md"), "Read me.\n").expect("written");
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    wait_until(&mut rt, "the errors again", |s| rows(s) == found);
    // A check that begins after all waits for a pause of a second and a half before it starts the compiler.
    let seen_by = Instant::now() + Duration::from_millis(2_500);
    while Instant::now() < seen_by {
        settle(&mut rt, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(runs(&project).len(), 1);

    let of_a = "src/a.ts(1,5): error TS7034: Variable 'a' implicitly has type 'any'.\n";
    std::fs::write(place(&project).join("errors"), of_a).expect("written");
    std::fs::write(project.root().join("src/c.ts"), "let c = 2;\n").expect("written");
    let found = [
        "1 error",
        "src/a.ts",
        "  Variable 'a' implicitly has type 'any'.",
    ];
    wait_until(&mut rt, "the errors of the changed project", |s| {
        rows(s) == found
    });
    assert_eq!(runs(&project).len(), 2);

    std::fs::write(place(&project).join("errors"), "").expect("written");
    std::fs::write(project.root().join("src/a.ts"), "let a = 1;\n").expect("written");
    wait_until(&mut rt, "no errors", |s| rows(s) == [""]);
}

/// The configurations that the one at the root refers to are checked too; an error that two of them find is one.
#[test]
fn n12_the_configurations_that_are_referred_to_are_checked() {
    let references = "{\"references\": [{\"path\": \"./tsconfig.app.json\"}]}";
    let project = with_compiler(OF_C)
        .file("tsconfig.json", references)
        .file("tsconfig.app.json", "{}");
    crate::tool_windows::trusted(&project);
    let mut rt = open(&project);
    show_the_project(&mut rt);
    wait_until(&mut rt, "the errors of the project", |s| {
        rows(s) == ["1 error", "src/c.ts", "  Type 'string' is not assignable."]
    });
    let runs = runs(&project);
    let configs = runs.iter().filter_map(|run| run.split(' ').nth(1));
    assert_eq!(
        configs.collect::<Vec<_>>(),
        ["tsconfig.json", "tsconfig.app.json"]
    );
}

/// LG-009, SEC-2: a project that is not trusted, and one whose check is turned off, runs nothing and says why; so does a
/// compiler that fails.
#[test]
fn n12_a_project_that_is_not_checked_says_why() {
    let off = |key: &str| with_compiler(OF_C).settings(&format!("{key} = false\n"));
    let cases = [
        (with_compiler(OF_C), false, "is not trusted"),
        (off("lsp.project-errors"), true, "`lsp.project-errors`"),
        (
            off("lsp.typescript-server"),
            true,
            "`lsp.typescript-server`",
        ),
    ];
    for (project, is_trusted, why) in cases {
        if is_trusted {
            crate::tool_windows::trusted(&project);
        }
        let mut rt = open(&project);
        show_the_project(&mut rt);
        wait_until(&mut rt, why, |s| {
            let rows = rows(s);
            rows.len() == 1
                && rows[0].starts_with("The whole project is not checked: ")
                && rows[0].contains(why)
        });
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(runs(&project), [""; 0], "{why}");
    }

    // The person trusts it: the check comes by itself.
    let project = with_compiler(OF_C);
    let mut rt = open(&project);
    show_the_project(&mut rt);
    wait_until(&mut rt, "the reason", |s| rows(s).len() == 1);
    let trust = &rt.state.project.as_ref().expect("the project").trust;
    trust.set(true);
    wait_until(&mut rt, "the errors", |s| {
        rows(s) == ["1 error", "src/c.ts", "  Type 'string' is not assignable."]
    });

    let project = with_compiler("Segmentation fault\n");
    crate::tool_windows::trusted(&project);
    let mut rt = open(&project);
    show_the_project(&mut rt);
    wait_until(&mut rt, "the failure", |s| {
        rows(s)
            .first()
            .is_some_and(|row| row.contains("TypeScript did not check tsconfig.json (exit code 2)"))
    });
    assert_eq!(runs(&project).len(), 1);
}

/// N12: a file that was closed keeps its errors among the ones of the project, once the project was checked.
#[test]
fn n12_a_closed_file_keeps_its_errors() {
    let answers = r#"{"textDocument/diagnostic a.ts": {"items": [{
        "range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 5}},
        "severity": 1, "code": 7034, "source": "ts", "message": "It has no type."
    }]}}"#;
    let project = with_server(answers);
    let mut rt = open(&project);
    show_the_project(&mut rt);
    for _ in 0..2_000 {
        settle(&mut rt, 1);
        if runs(&project).len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(runs(&project).len(), 1);
    open_file(&mut rt, "src/a.ts");
    let found = ["1 error", "src/a.ts", "  It has no type."];
    wait_until(&mut rt, "the error of the open file", |s| rows(s) == found);
    press_keys(&mut rt, "cmd-w");
    wait_until(&mut rt, "the file is closed", |s| {
        s.editor.front().is_none()
    });
    settle(&mut rt, 30);
    std::thread::sleep(Duration::from_millis(100));
    settle(&mut rt, 30);
    assert_eq!(rows(&rt.state), found);
}

/// N43, NV-116, LG-014: an export that nothing in the project uses is a hint that is drawn pale; one that another file
/// uses is none.
#[test]
fn n43_an_export_that_nobody_uses_is_pale() {
    let project = with_server(OF_EXPORTS).file("src/a.ts", EXPORTS);
    let mut rt = open(&project);
    open_file(&mut rt, "src/a.ts");
    wait_until(&mut rt, "the hint", |s| {
        !s.editor.language.problems.found().is_empty()
    });
    let found = rt.state.editor.language.problems.found();
    let [(hint, _)] = found else {
        panic!("{found:?}");
    };
    assert_eq!(hint.message, "Nothing in the project uses 'lost'.");
    assert_eq!(hint.severity, Severity::Hint);
    assert_eq!(hint.tags, [DiagnosticTag::Unnecessary]);
    let place = Range::new(Position::new(1, 13), Position::new(1, 17));
    assert_eq!(hint.range, place);
}

/// What the server says about [`EXPORTS`]: the first one is used in another file.
const OF_EXPORTS: &str = r#"{
        "textDocument/diagnostic": {"items": []},
        "textDocument/documentSymbol a.ts": [
            {"name": "used", "kind": 14,
             "range": {"start": {"line": 0, "character": 13}, "end": {"line": 0, "character": 21}},
             "selectionRange": {"start": {"line": 0, "character": 13}, "end": {"line": 0, "character": 17}}},
            {"name": "lost", "kind": 14,
             "range": {"start": {"line": 1, "character": 13}, "end": {"line": 1, "character": 21}},
             "selectionRange": {"start": {"line": 1, "character": 13}, "end": {"line": 1, "character": 17}}}
        ],
        "textDocument/references a.ts 0:13": [
            {"uri": "{root}/src/a.ts",
             "range": {"start": {"line": 0, "character": 13}, "end": {"line": 0, "character": 17}}},
            {"uri": "{root}/src/c.ts",
             "range": {"start": {"line": 0, "character": 9}, "end": {"line": 0, "character": 13}}}
        ],
        "textDocument/references a.ts 1:13": [
            {"uri": "{root}/src/a.ts",
             "range": {"start": {"line": 1, "character": 13}, "end": {"line": 1, "character": 17}}}
        ]
    }"#;
const EXPORTS: &str = "export const used = 1;\nexport const lost = 2;\n";

/// N43: a project whose configurations the server does not know all is not judged: the usages may be in another one.
#[test]
fn n43_a_project_the_server_does_not_know_whole_is_not_judged() {
    let project = with_server(OF_EXPORTS)
        .file("other/tsconfig.json", "{}")
        .file("other/b.ts", "let b;\n")
        .file("src/a.ts", EXPORTS);
    let mut rt = open(&project);
    open_file(&mut rt, "src/a.ts");
    let asked = || std::fs::read_to_string(place(&project).join("asked")).unwrap_or_default();
    for _ in 0..600 {
        settle(&mut rt, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    let asked = asked();
    assert!(asked.contains("textDocument/diagnostic a.ts"), "{asked}");
    assert!(!asked.contains("textDocument/references"), "{asked}");
}

/// N42, NV-115: a statement that is only a call and gives a promise is a weak warning; the list at the caret waits for
/// the promise.
#[test]
fn n42_a_promise_that_nobody_waits_for() {
    let answers = r#"{
        "textDocument/diagnostic": {"items": []},
        "textDocument/hover a.ts 1:2": {"contents": {"kind": "markdown",
            "value": "```typescript\nfunction save(): Promise<void>\n```"}},
        "textDocument/hover a.ts 2:2": {"contents": {"kind": "markdown",
            "value": "```typescript\nfunction say(): void\n```\nNot a Promise<void>."}}
    }"#;
    let text = "async function run() {\n  save();\n  say();\n}\n";
    let project = with_server(answers).file("src/a.ts", text);
    let mut rt = open(&project);
    open_file(&mut rt, "src/a.ts");
    wait_until(&mut rt, "the warning", |s| {
        !s.editor.language.problems.found().is_empty()
    });
    let found = rt.state.editor.language.problems.found();
    let [(warning, _)] = found else {
        panic!("{found:?}");
    };
    assert_eq!(warning.severity, Severity::Information);
    let place = Range::new(Position::new(1, 2), Position::new(1, 6));
    assert_eq!(warning.range, place);

    let at = text.find("save").expect("the call");
    select(&mut rt, at..at);
    press_keys(&mut rt, "alt-enter");
    wait_until(&mut rt, "the list", |s| {
        s.editor.language.tools.pick().is_some()
    });
    let pick = rt.state.editor.language.tools.pick().expect("the list");
    let titles: Vec<_> = pick.rows.iter().map(|(title, _)| title.as_str()).collect();
    // The requests to an agent come after them, in a build with its plugin (L35).
    assert_eq!(
        titles[..2],
        ["Add 'await'", "Ignore the promise with 'void'"]
    );
    press_keys(&mut rt, "enter");
    let waits = text.replace("save", "await save");
    wait_until(&mut rt, "the text", |s| {
        s.editor.front().is_some_and(|tab| tab.edit.text == waits)
    });
}

/// ESLint of the tests, a script of the shell: it says what is in the file `answer` and keeps what it was asked about.
const ESLINT: &str = r#"here="$(dirname "$0")"
root="${0%/node_modules/*}"
while [ "$1" != "--" ]; do shift; done
shift
echo "$*" >> "$here/runs"
if [ -f "$here/broken" ]; then echo "Oops, no configuration" >&2; exit 2; fi
sed "s|{root}|$root|g" "$here/answer"
exit 1
"#;

/// The same project with ESLint, which `/bin/sh` runs in the place of `node`. The check while a person types is off: its script
/// is no program of `/bin/sh`, and its failure would take the place of what the inspection finds.
fn with_eslint(answer: &str) -> TestProject {
    let project = with_compiler("");
    let package = r#"{"version": "9.1.0", "bin": {"eslint": "./bin/eslint.js"}}"#;
    project
        .file("node_modules/eslint/package.json", package)
        .file("node_modules/eslint/bin/eslint.js", ESLINT)
        .file("node_modules/eslint/bin/answer", answer)
        .settings("lsp.node = \"/bin/sh\"\nlsp.eslint = \"off\"\n")
}

/// What ESLint was asked about, a line for each time.
fn linted(project: &TestProject) -> Vec<String> {
    let runs = project.root().join("node_modules/eslint/bin/runs");
    let runs = std::fs::read_to_string(runs).unwrap_or_default();
    runs.lines().map(str::to_owned).collect()
}

/// Opens the menu of Inspect Code… with its button and chooses an item.
fn inspect(rt: &mut Runtime<State>, item: usize) {
    settle(rt, 1);
    click(rt, &action_key(PROBLEMS_WINDOW, "editor.inspect-code"));
    let item = format!("code-view-menu-{item}");
    let mut waited = 0;
    while rt.find(&item).is_none() {
        waited += 1;
        assert!(waited < 1000, "the menu did not open");
        std::thread::sleep(Duration::from_millis(5));
        settle(rt, 1);
    }
    click(rt, &item);
}

const OF_A: &str = r#"[{"filePath": "{root}/src/a.ts", "messages": [
    {"ruleId": "prefer-const", "severity": 1, "message": "Use const.", "line": 1, "column": 1,
     "endLine": 1, "endColumn": 4, "fix": {"range": [0, 3], "text": "const"}}]}]"#;

/// N44, NV-119: Inspect Code… runs ESLint of the project over the file in front; what it finds is in a tab of its own,
/// with its fix; a file that was fixed and saved is looked at again, and only this one.
#[test]
fn n44_inspect_code_runs_eslint_of_the_project() {
    let project = with_eslint(OF_A);
    crate::tool_windows::trusted(&project);
    let mut rt = open(&project);
    open_file(&mut rt, "src/a.ts");
    show(&mut rt);
    let tab = content_tab_key(PROBLEMS_WINDOW, "inspection");
    assert!(rt.find(&tab).is_none(), "nothing was inspected yet");
    assert_eq!(linted(&project), [""; 0], "nobody asked");

    // The whole project, the uncommitted files, the file.
    inspect(&mut rt, 2);
    let found = ["1 warning", "src/a.ts", "  Use const."];
    wait_until(&mut rt, "what ESLint found", |s| rows(s) == found);
    assert!(rt.find(&tab).is_some());
    assert_eq!(linted(&project), ["src/a.ts"]);

    // From the window back to the text.
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    select(&mut rt, 1..1);
    press_keys(&mut rt, "alt-enter");
    wait_until(&mut rt, "the list", |s| {
        s.editor.language.tools.pick().is_some()
    });
    let pick = rt.state.editor.language.tools.pick().expect("the list");
    assert_eq!(pick.rows[0].0, "ESLint: fix 'prefer-const'");
    // What the fix changes is beside the list before it is chosen.
    for _ in 0..2_000 {
        if rt.find(PREVIEW_CARD).is_some() {
            break;
        }
        settle(&mut rt, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(rt.find(PREVIEW_CARD).is_some());
    let answer = project.root().join("node_modules/eslint/bin/answer");
    std::fs::write(answer, "[]").expect("written");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the text", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.edit.text == "const a;\n")
    });
    wait_until(&mut rt, "no problems of a text that is gone", |s| {
        rows(s) == [""]
    });
    press_keys(&mut rt, "cmd-s");
    for _ in 0..2_000 {
        settle(&mut rt, 1);
        if linted(&project).len() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(linted(&project), ["src/a.ts", "src/a.ts"]);
}

/// N44: Find Action has Inspect Code… for its name, not the command of the plugin behind it, which shows nothing; the menu
/// opens with the window Problems when that was closed.
#[test]
fn n44_find_action_opens_the_menu_of_the_inspection() {
    let project = with_eslint(OF_A);
    crate::tool_windows::trusted(&project);
    let mut rt = open(&project);
    open_file(&mut rt, "src/a.ts");
    assert!(rt.find("code-view-menu-0").is_none());
    rt.update(|s, tx| palettes::open_palette(s, Kind::FindAction, tx));
    settle(&mut rt, 2);
    type_text(&mut rt, "Inspect Code");
    settle(&mut rt, 2);
    let labels = palettes::labels(&rt.state);
    assert_eq!(
        labels.first().map(String::as_str),
        Some("Inspect Code…"),
        "{labels:?}"
    );
    assert!(
        labels.iter().all(|label| !label.contains("ESLint")),
        "{labels:?}"
    );
    press_keys(&mut rt, "enter");
    // The window comes some frames after the command, and the menu is not drawn until its button is there.
    let button = action_key(PROBLEMS_WINDOW, "editor.inspect-code");
    let mut waited = 0;
    while rt.find(&button).is_none() || rt.find("code-view-menu-0").is_none() {
        waited += 1;
        assert!(waited < 2_000, "the window and its menu did not come");
        std::thread::sleep(Duration::from_millis(5));
        settle(&mut rt, 1);
    }
    settle(&mut rt, 2);
    let ([_, y, _, height], [_, top, ..]) = (rect(&rt, &button), rect(&rt, "code-view-menu"));
    let gap = top - (y + height);
    assert!(
        (0. ..12.).contains(&gap),
        "the menu is under its button: {gap}"
    );
}

/// N44: a project that is not trusted runs nothing of its own, and the window says so; so it does when ESLint fails. Run
/// Again asks once more.
#[test]
fn n44_the_window_says_why_nothing_is_inspected() {
    let project = with_eslint(OF_A);
    let mut rt = open(&project);
    show(&mut rt);
    inspect(&mut rt, 0);
    wait_until(&mut rt, "the reason", |s| {
        rows(s).iter().any(|row| {
            row.starts_with("Not everything is inspected: ") && row.contains("not trusted")
        })
    });
    assert_eq!(linted(&project), [""; 0]);
    drop(rt);

    crate::tool_windows::trusted(&project);
    let bin = project.root().join("node_modules/eslint/bin");
    std::fs::write(bin.join("broken"), "").expect("written");
    let mut rt = open(&project);
    show(&mut rt);
    inspect(&mut rt, 0);
    wait_until(&mut rt, "the failure", |s| {
        let mut rows = rows(s).into_iter();
        rows.any(|row| row.contains("(exit code 2): Oops, no configuration"))
    });
    std::fs::remove_file(bin.join("broken")).expect("removed");
    settle(&mut rt, 1);
    click(
        &mut rt,
        &action_key(PROBLEMS_WINDOW, "editor.inspect-again"),
    );
    let found = ["1 warning", "src/a.ts", "  Use const."];
    wait_until(&mut rt, "what ESLint found", |s| rows(s) == found);
    assert_eq!(linted(&project), [".", "."]);
}
