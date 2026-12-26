//! The scripts of the shell in the window (L25, docs/decisions/0208), with programs of the test in the place of ShellCheck and
//! of shfmt.

use std::{fs, os::unix::fs::PermissionsExt as _};

use rune::{Key, Runtime};
use webcyclone_core::api::diagnostics::{Diagnostic, Severity};

use super::plugin::{EXPLAIN, LANGUAGE};
use crate::{
    editor::{
        language::tests::{answered, press, put_caret},
        menu::view::items,
        runs::{launch::Phase, margin::mark_key},
        test_runs::tests::with_a_terminal,
        tests::{front_text, open, until_text, window},
    },
    testing::{TestProject, click, element, press_keys, select, settle, wait_until},
    window::State,
};

const FILE: &str = "bin/deploy.sh";
const TEXT: &str = "#!/bin/sh\necho   $1\n";
/// Double quote the first argument.
const ANSWER: &str = r#"{"comments":[{"line":2,"endLine":2,"column":8,"endColumn":10,"level":"info","code":2086,"message":"Double quote to prevent globbing.","fix":{"replacements":[{"line":2,"endLine":2,"precedence":2,"insertionPoint":"afterEnd","column":8,"replacement":"\"","endColumn":8},{"line":2,"endLine":2,"precedence":2,"insertionPoint":"beforeStart","column":10,"replacement":"\"","endColumn":10}]}}]}"#;

/// A project with both programs, which name their own `PATH`, as the one of the tests is empty: the first one finds something in a script with `   $1` in it, the second one takes blanks
/// away.
fn project() -> TestProject {
    let project = TestProject::new().file(FILE, TEXT);
    let check = format!(
        "#!/bin/sh\nPATH=/usr/bin:/bin\necho \"$PWD $*\" >> \"$(dirname \"$0\")/asked\"\nif grep -q '   $1'; then printf '%s' '{ANSWER}'; exit 1; fi\nprintf '%s' '{{\"comments\":[]}}'\n"
    );
    let format = "#!/bin/sh\nPATH=/usr/bin:/bin\necho \"$*\" >> \"$(dirname \"$0\")/asked\"\nexec tr -s ' '\n";
    let mut settings = String::from("[shell]\n");
    for (name, key, script) in [
        ("check-of-the-test", "shellcheck-path", check.as_str()),
        ("format-of-the-test", "shfmt-path", format),
    ] {
        let program = project.root().join(name);
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        settings += &format!("{key} = {:?}\n", program.display().to_string());
    }
    project.settings(&settings)
}

/// Until the person says so, nothing runs in a project.
fn trusted(rt: &mut Runtime<State>) {
    rt.state.project.as_ref().unwrap().trust.set(true);
    settle(rt, 2);
}

fn found(s: &State) -> Vec<Diagnostic> {
    let services = &s.project.as_ref().expect("a project").services;
    let published = services.diagnostics.of(FILE).into_iter();
    let all = published.flat_map(|published| published.diagnostics.to_vec());
    all.collect()
}

fn asked(project: &TestProject) -> String {
    fs::read_to_string(project.root().join("asked")).unwrap_or_default()
}

/// L25, LG-072, RN-21: what ShellCheck finds is marked, its fix mends it, and then nothing is marked.
#[test]
fn l25_lg072_rn21_shellcheck_looks_at_a_script() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, FILE);
    settle(&mut rt, 60);
    assert_eq!(asked(&project), "", "nobody trusts the project yet");
    trusted(&mut rt);
    wait_until(&mut rt, "the mark", |s| found(s).len() == 1);
    let problem = found(&rt.state).remove(0);
    assert_eq!(problem.severity, Severity::Information);
    assert_eq!(problem.code.as_deref(), Some("SC2086"));
    let asked = asked(&project);
    assert!(
        asked
            .trim_end()
            .ends_with("/bin --format=json1 --external-sources -"),
        "in the directory of the script: {asked}"
    );
    put_caret(&mut rt, TEXT.find("$1").unwrap());
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(front_text(&rt), "#!/bin/sh\necho   \"$1\"\n");
    wait_until(&mut rt, "no marks", |s| found(s).is_empty());
}

/// L25, LG-072: Reformat Code asks shfmt with the indentation of the file, for a selection only its lines.
#[test]
fn l25_lg072_shfmt_formats_a_script() {
    let project = project();
    let mut rt = window(&project);
    trusted(&mut rt);
    open(&mut rt, FILE);
    press_keys(&mut rt, "alt-cmd-l");
    until_text(&mut rt, "#!/bin/sh\necho $1\n");
    let asked = asked(&project);
    let blanks = rt.state.editor.front().unwrap().indentation;
    assert!(!blanks.tabs && blanks.size > 0, "{blanks:?}");
    let blanks = format!("--indent={} ", blanks.size);
    assert!(asked.contains(&blanks), "{asked}");
    assert!(asked.contains("--filename=deploy.sh -"), "{asked}");

    let two = "a   b\n    c   d\n";
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.text = two.into();
        s.editor.touched();
    });
    settle(&mut rt, 2);
    select(&mut rt, 8..14);
    press_keys(&mut rt, "alt-cmd-l");
    until_text(&mut rt, "a   b\n    c d\n");
}

/// L25, LG-072: a file with tabs gets a tab for each level, which is no blanks for shfmt.
#[test]
fn l25_lg072_shfmt_writes_the_tabs_of_a_file() {
    let project = project().file(".editorconfig", "[*.sh]\nindent_style = tab\n");
    let mut rt = window(&project);
    trusted(&mut rt);
    open(&mut rt, FILE);
    press_keys(&mut rt, "alt-cmd-l");
    until_text(&mut rt, "#!/bin/sh\necho $1\n");
    let asked = asked(&project);
    assert!(asked.contains("--indent=0 "), "{asked}");
}

/// L25: without the programs nothing is marked, and Reformat Code leaves the text as it is; a script of zsh is not asked
/// about.
#[test]
fn l25_without_the_programs() {
    let none =
        "[shell]\nshellcheck-path = \"/no/such/program\"\nshfmt-path = \"/no/such/program\"\n";
    let project = TestProject::new().file(FILE, TEXT).settings(none);
    let mut rt = window(&project);
    trusted(&mut rt);
    open(&mut rt, FILE);
    press_keys(&mut rt, "alt-cmd-l");
    let note = |s: &State| s.editor.language.tools.note().map(str::to_owned);
    wait_until(&mut rt, "why it is not formatted", |s| note(s).is_some());
    let note = note(&rt.state).unwrap();
    assert!(note.contains("shfmt is not installed"), "{note}");
    assert_eq!(front_text(&rt), TEXT);
    assert_eq!(found(&rt.state), []);
}

/// L25, LG-072: the menu of a script has the page that explains a command, the one of another text has not.
#[test]
fn l25_lg072_the_menu_explains_a_command() {
    let project = TestProject::new().file(FILE, TEXT).file("a.ts", "");
    let mut rt = window(&project);
    let has = |rt: &Runtime<State>| items(&rt.state).iter().any(|it| it.command == EXPLAIN);
    open(&mut rt, FILE);
    assert!(has(&rt));
    open(&mut rt, "a.ts");
    assert!(!has(&rt));
}

/// L25, RN-21: the arrow before the first line runs the script; the settings of a shell have none.
#[test]
fn l25_rn21_the_arrow_of_a_script() {
    let project = TestProject::new()
        .file(FILE, "#!/bin/sh\nexit 3\n")
        .file(".bashrc", "a=1\n")
        .with_user_path("/usr/bin:/bin".into())
        .with_plugins(with_a_terminal, |_, _| Default::default());
    let mut rt = window(&project);
    trusted(&mut rt);
    open(&mut rt, ".bashrc");
    assert_eq!(rt.state.editor.front().unwrap().language, LANGUAGE);
    assert!(rt.find(&mark_key(0)).is_none());
    open(&mut rt, FILE);
    let label = |rt: &Runtime<State>| element(rt, &mark_key(0)).label.clone().unwrap();
    assert_eq!(label(&rt), "Run “deploy.sh”");
    click(&mut rt, &mark_key(0));
    wait_until(&mut rt, "the end of the script", |s| {
        let launches = s.project.as_ref().unwrap().runs.launches.lock();
        let mut all = launches.all().iter();
        all.any(|it| it.name == "deploy.sh" && matches!(it.phase, Phase::Over(Some(3))))
    });
    settle(&mut rt, 2);
    assert_eq!(label(&rt), "Run “deploy.sh”: failed the last time");
}
