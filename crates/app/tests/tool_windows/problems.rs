//! N12, NV-100, LG-009 (docs/decisions/0184): the tab Project Errors of the window Problems with the built-in plugin of
//! TypeScript. The compiler is a program of the test in the place of TypeScript 7 of the project: it writes the errors of
//! a file and keeps what it was started with.

use std::{os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};

use rune::Runtime;
use webcyclone_ui::{
    State,
    editor::language::windows::PROBLEMS_WINDOW,
    testing::{TestProject, click, press_keys, settle, wait_until},
    tool_windows::content_tab_key,
};

use super::{open, support};

const PROGRAM: &str = r#"#!/bin/sh
here="$(dirname "$0")"
if [ "$1" = "--lsp" ]; then
  exec cat > /dev/null
fi
echo "$*" >> "$here/runs"
[ -s "$here/errors" ] || exit 0
cat "$here/errors"
exit 2
"#;

const OF_C: &str = "src/c.ts(3,7): error TS2322: Type 'string' is not assignable.\n  More of it.\n";

/// The directory of the program of TypeScript in the project.
fn place(project: &TestProject) -> PathBuf {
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

/// The project is checked once somebody looks at its errors, and again only when a file that is checked changed; the
/// errors of the check before go.
#[test]
fn n12_the_project_is_checked_while_its_tab_is_shown() {
    let project = with_compiler(OF_C);
    crate::trusted(&project);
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
    wait_until(&mut rt, "no errors of a file", |s| rows(s).is_empty());
    std::fs::write(project.root().join("README.md"), "Read me.\n").expect("written");
    click(&mut rt, &content_tab_key(PROBLEMS_WINDOW, "project"));
    wait_until(&mut rt, "the errors again", |s| rows(s) == found);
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
    wait_until(&mut rt, "no errors", |s| rows(s).is_empty());
}

/// The configurations that the one at the root refers to are checked too; an error that two of them find is one.
#[test]
fn n12_the_configurations_that_are_referred_to_are_checked() {
    let references = "{\"references\": [{\"path\": \"./tsconfig.app.json\"}]}";
    let project = with_compiler(OF_C)
        .file("tsconfig.json", references)
        .file("tsconfig.app.json", "{}");
    crate::trusted(&project);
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
    let off = |key: &str| with_compiler(OF_C).settings(&format!("\"{key}\" = false\n"));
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
            crate::trusted(&project);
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
    crate::trusted(&project);
    let mut rt = open(&project);
    show_the_project(&mut rt);
    wait_until(&mut rt, "the failure", |s| {
        rows(s)
            .first()
            .is_some_and(|row| row.contains("TypeScript did not check tsconfig.json (exit code 2)"))
    });
    assert_eq!(runs(&project).len(), 1);
}
