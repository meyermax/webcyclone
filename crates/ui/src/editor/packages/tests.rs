//! The packages in the window (R26, RN-86, RN-87): what is marked in `package.json`, what fixes it, what is offered. How the
//! package manager runs is in `crates/app/tests/terminal/tools.rs`, with a terminal.

use rune::{Key, Runtime};
use webcyclone_core::api::diagnostics::Diagnostic;

use super::plugin::CHANGED;
use crate::{
    editor::language::{
        COMPLETE,
        tests::{answered, labels, press, put_caret, text},
    },
    testing::{TestProject, headless, open_file, press_keys, settle, until_open, wait_until},
    window::State,
};

const FILE: &str = r#"{
  "name": "shop",
  "dependencies": {
    "react": "~18.2.0",
    "vite": "^5.0.0",
    "zod": "^3.1.0"
  },
  "devDependencies": {
    "": ""
  }
}
"#;

fn installed(version: &str) -> String {
    format!("{{\"version\": \"{version}\"}}")
}

/// `react` is another version, `vite` is not there, `zod` is what the file says.
fn project() -> TestProject {
    TestProject::new()
        .file("package.json", FILE)
        .file("pnpm-lock.yaml", "")
        .file("node_modules/react/package.json", &installed("17.0.2"))
        .file("node_modules/zod/package.json", &installed("3.22.1"))
        .file(
            "node_modules/@types/node/package.json",
            &installed("20.1.0"),
        )
}

fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    rt
}

fn found(s: &State) -> Vec<Diagnostic> {
    let services = &s.project.as_ref().expect("a project").services;
    let published = services.diagnostics.of("package.json").into_iter();
    let all = published.flat_map(|published| published.diagnostics.to_vec());
    all.collect()
}

fn said(s: &State) -> Vec<String> {
    let found = found(s).into_iter();
    found.map(|problem| problem.message).collect()
}

fn is_offered(s: &State) -> bool {
    let cards = &s.shell.cards.notifications;
    cards.iter().any(|card| card.id == CHANGED)
}

fn fixes(rt: &Runtime<State>) -> Vec<String> {
    let pick = rt.state.editor.language.tools.pick();
    let rows = pick.map(|pick| pick.rows.iter().map(|(title, _)| title.clone()));
    rows.into_iter().flatten().collect()
}

/// The list at the caret, by its command: its keys are not the same on every system.
fn complete(rt: &mut Runtime<State>) {
    let runner = rt.state.project.as_ref().expect("a project").runner.clone();
    runner
        .execute_by_person(COMPLETE.into(), Vec::new())
        .expect("the command");
    settle(rt, 2);
    answered(rt);
}

/// RN-87, LG-110: a package that is not there is marked at its name, another version at the range; a fix takes the version
/// that is there. When all is as the file says, nothing is marked.
#[test]
fn r26_rn87_what_is_not_installed_is_marked() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "package.json");
    wait_until(&mut rt, "the marks", |s| found(s).len() == 2);
    assert_eq!(
        said(&rt.state),
        [
            "The installed version of react is 17.0.2",
            "Package vite is not installed"
        ]
    );
    let places: Vec<(u32, u32, u32)> = found(&rt.state)
        .iter()
        .map(|it| {
            (
                it.range.start.line,
                it.range.start.character,
                it.range.end.character,
            )
        })
        .collect();
    assert_eq!(places, [(3, 14, 21), (4, 5, 9)]);

    put_caret(&mut rt, FILE.find("18.2").unwrap());
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    let fixes = fixes(&rt);
    assert_eq!(
        fixes[..2],
        ["Run pnpm install", "Change to ~17.0.2"],
        "{fixes:?}"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(text(&rt), FILE.replace("~18.2.0", "~17.0.2"));
    wait_until(&mut rt, "one mark", |s| found(s).len() == 1);

    // The package comes, whoever installs it.
    let project = project.file("node_modules/vite/package.json", &installed("5.4.0"));
    wait_until(&mut rt, "no marks", |s| found(s).is_empty());
    drop(project);
}

/// RN-86: the card is for a project that is trusted, once for the same difference, and goes when the packages are there.
#[test]
fn r26_rn86_the_install_is_offered() {
    let project = project();
    let mut rt = window(&project);
    settle(&mut rt, 60);
    assert!(!is_offered(&rt.state), "nothing is installed without trust");
    rt.state.project.as_ref().unwrap().trust.set(true);
    wait_until(&mut rt, "the card", is_offered);
    let card = &rt.state.shell.cards.notifications;
    let card = card.iter().find(|card| card.id == CHANGED).unwrap();
    assert_eq!(
        card.text,
        "The installed packages are not the ones of package.json"
    );
    let project = project
        .file("node_modules/react/package.json", &installed("18.2.7"))
        .file("node_modules/vite/package.json", &installed("5.4.0"));
    wait_until(&mut rt, "the card goes", |s| !is_offered(s));
    drop(project);
}

/// RN-87, without the registry: the names that are installed and not in the file yet, the versions that are there.
#[test]
fn r26_rn87_what_is_there_is_offered() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "package.json");
    let name = FILE.find("\"\": \"\"").unwrap() + 1;
    put_caret(&mut rt, name);
    complete(&mut rt);
    assert_eq!(labels(&rt), ["@types/node"], "the others are in the file");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert!(text(&rt).contains("\"@types/node\": \"\""), "{}", text(&rt));
    let version = text(&rt).find("node\": \"").unwrap() + "node\": \"".len();
    put_caret(&mut rt, version);
    complete(&mut rt);
    assert_eq!(labels(&rt), ["^20.1.0", "~20.1.0", "20.1.0"]);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert!(
        text(&rt).contains("\"@types/node\": \"^20.1.0\""),
        "{}",
        text(&rt)
    );
}

/// RN-87, LG-109: a package with a newer version, as the check of the day found it, has a fix that names the version; the
/// others have none.
#[test]
fn r26_rn87_the_latest_version_is_a_fix() {
    let project = project();
    let mut rt = window(&project);
    open_file(&mut rt, "package.json");
    let latest = [("zod", "4.1.0"), ("elsewhere", "9.0.0")];
    let latest = latest.map(|(name, version)| (name.to_owned(), version.to_owned()));
    let packages = &rt.state.project.as_ref().unwrap().packages;
    packages.learn_the_latest(latest.into());
    let update = "Update to the latest version, ^4.1.0";
    let fixes_at = |rt: &mut Runtime<State>, place: &str| {
        put_caret(rt, FILE.find(place).unwrap() + 1);
        press_keys(rt, "alt-enter");
        answered(rt);
        let fixes = fixes(rt);
        if !fixes.iter().any(|fix| fix == update) {
            press(rt, Key::Escape);
        }
        fixes
    };
    let of_another = fixes_at(&mut rt, "vite");
    assert!(
        !of_another.iter().any(|fix| fix == update),
        "{of_another:?}"
    );
    let of_it = fixes_at(&mut rt, "zod");
    assert_eq!(of_it[0], update, "{of_it:?}");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(text(&rt), FILE.replace("^3.1.0", "^4.1.0"));
}

/// N29, RN-87: with the check of the versions switched off the fix goes, though a check had found the version before.
#[cfg(unix)]
#[test]
fn n29_r26_the_versions_go_with_the_setting() {
    use std::{fs, os::unix::fs::PermissionsExt as _, time::Duration};

    use webcyclone_core::SettingsLayer;

    use crate::editor::language::package::latest::{Pace, SETTING};

    let directory = tempfile::tempdir().unwrap();
    let pnpm = directory.path().join("pnpm");
    let answer = r#"{"zod": {"current": "3.1.0", "latest": "4.1.0"}}"#;
    fs::write(&pnpm, format!("#!/bin/sh\necho '{answer}'\nexit 1\n")).unwrap();
    fs::set_permissions(&pnpm, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", directory.path().display());
    let project = project().with_user_path(path);
    let mut rt = window(&project);
    rt.state.project.as_ref().unwrap().trust.set(true);
    rt.state.editor.parts.packages.pace = Some(Pace {
        first: Duration::ZERO,
        look: Duration::from_millis(5),
        every: Duration::from_secs(3600),
    });
    let is_known = |s: &State| s.editor.parts.packages.of("zod").is_some();
    wait_until(&mut rt, "the versions", is_known);
    open_file(&mut rt, "package.json");
    let offers = |rt: &mut Runtime<State>| {
        put_caret(rt, FILE.find("zod").unwrap() + 1);
        press_keys(rt, "alt-enter");
        answered(rt);
        let fixes = fixes(rt);
        press(rt, Key::Escape);
        settle(rt, 2);
        let mut fixes = fixes.iter();
        fixes.any(|fix| fix == "Update to the latest version, ^4.1.0")
    };
    assert!(offers(&mut rt));
    let settings = &rt.state.project.as_ref().unwrap().settings;
    let off = settings.set(SettingsLayer::User, SETTING, false);
    off.unwrap().detach();
    wait_until(&mut rt, "nothing is known", |s| !is_known(s));
    assert!(!offers(&mut rt));
}
