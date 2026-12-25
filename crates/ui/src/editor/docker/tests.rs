//! A Dockerfile in the window (R31), with a program `docker` of the test.

use std::{fs, os::unix::fs::PermissionsExt as _};

use rune::Runtime;

use super::mark_key;
use crate::{
    editor::tests::{open, typed, window},
    navigation::STRUCTURE,
    testing::{TestProject, element, press_keys, settle, wait_until},
    window::State,
};

const FILE: &str = "api/Dockerfile";
const TEXT: &str =
    "FROM node:22 AS build\nRUM npm ci\nFROM nginx AS web\nCOPY --from=build /a /b\n";

/// A project whose `docker` knows two images.
fn project() -> TestProject {
    let project = TestProject::new().file(FILE, TEXT);
    let program = project.root().join("docker-of-the-test");
    let script = "#!/bin/sh\n[ \"$1 $2\" = 'image ls' ] && printf 'team/api:1\\nteam/web:2\\n<none>:<none>\\n'\n";
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let settings = format!("[docker]\npath = {:?}\n", program.display().to_string());
    project.settings(&settings)
}

fn opened(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    open(&mut rt, FILE);
    settle(&mut rt, 2);
    rt
}

fn put_caret(rt: &mut Runtime<State>, at: usize) {
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

/// R31, RN-109: a Dockerfile has its language, what is wrong in it is told, each image it builds has a mark, and
/// Structure has its stages.
#[test]
fn r31_rn109_a_dockerfile_is_code() {
    let project = project();
    let mut rt = opened(&project);
    assert_eq!(rt.state.editor.front().unwrap().language, "dockerfile");
    let problems = |s: &State| -> Vec<String> {
        let project = s.project.as_ref().unwrap();
        let found = project.services.diagnostics.of(FILE);
        found
            .iter()
            .flat_map(|published| published.diagnostics.iter())
            .map(|problem| problem.message.clone())
            .collect()
    };
    wait_until(&mut rt, "the problem", |s| {
        problems(s) == ["There is no instruction RUM"]
    });
    let label = |rt: &Runtime<State>, at: usize| element(rt, &mark_key(at)).label.clone();
    assert_eq!(label(&rt, 0).as_deref(), Some("Build Image"));
    let second = TEXT.find("FROM nginx").unwrap();
    assert_eq!(label(&rt, second).as_deref(), Some("Build Stage web"));
    put_caret(&mut rt, TEXT.find("M npm").unwrap() + 1);
    press_keys(&mut rt, "backspace");
    typed(&mut rt, "N");
    wait_until(&mut rt, "nothing is wrong", |s| problems(s).is_empty());
    press_keys(&mut rt, "escape");
    press_keys(&mut rt, "cmd-7");
    wait_until(&mut rt, "the symbols", |s| {
        s.tool_windows.rows(STRUCTURE) == ["build", "  RUN", "web", "  COPY"]
    });
}

/// R31, LG-071: the images that the computer has are offered in a project that the person trusts; without trust the
/// program is not asked.
#[test]
fn r31_lg071_the_images_of_the_computer() {
    let project = project();
    let mut rt = opened(&project);
    let offers = |s: &State, name: &str| {
        let labels = s.editor.language.completion_labels();
        labels.iter().any(|label| label == name)
    };
    put_caret(&mut rt, TEXT.len());
    typed(&mut rt, "FROM ngin");
    wait_until(&mut rt, "the usual images", |s| offers(s, "nginx"));
    press_keys(&mut rt, "escape");
    rt.state.project.as_ref().unwrap().trust.set(true);
    typed(&mut rt, "\nFROM team/");
    wait_until(&mut rt, "the images of the computer", |s| {
        s.editor.language.completion_labels() == ["team/api:1", "team/web:2"]
    });
}
