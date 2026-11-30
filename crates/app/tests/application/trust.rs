//! SEC-2: the user trusts the project with a command that asks first, the mark is kept outside of the
//! project and survives a restart; REL-1: the programs of plugins end with the application.

use std::time::{Duration, Instant};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{KEEP_UNTRUSTED_ID, TRUST_ID, TRUST_PROJECT, register_builtin_plugins};
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{
        Host,
        errors::ApiError,
        processes::{ProcessCommand, ProcessOutput, Processes as _},
    },
    testing::{plugin, process, wait},
};

use crate::support::Profile;

fn trusted_projects(profile: &Profile) -> std::path::PathBuf {
    let startup = profile.startup();
    let paths: Paths = startup.paths.unwrap();
    paths.trusted_projects()
}

impl crate::support::Running {
    fn answer(&self, button: &'static str) {
        self.update(|window, cx| window.click(button, cx));
        self.settle();
    }
}

#[gpui_kit::test]
fn sec2_the_project_is_trusted_when_the_user_says_so_and_stays_trusted(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let file = trusted_projects(&profile);
    let real_root = profile.project().canonicalize().unwrap();
    {
        let running = profile.start(cx);
        assert!(
            !running.app.trust.is_trusted(),
            "not until the user says so"
        );

        running.execute(TRUST_PROJECT, Vec::new());
        let question = running.trust_question().expect("the command asks first");
        let name = real_root.file_name().unwrap().to_str().unwrap();
        assert_eq!(question, format!("Trust the project {name}?"));
        running.answer(KEEP_UNTRUSTED_ID);
        assert_eq!(running.trust_question(), None);
        assert!(!running.app.trust.is_trusted());
        assert!(!file.exists(), "nothing is remembered");

        running.execute(TRUST_PROJECT, Vec::new());
        running.answer(TRUST_ID);
        assert_eq!(running.trust_question(), None);
        assert!(running.app.trust.is_trusted());
        let text = std::fs::read_to_string(&file).unwrap();
        let root = real_root.to_str().unwrap().replace('\\', "\\\\");
        assert!(text.contains(&format!("\"{root}\"")), "{text}");
        assert!(
            !file.starts_with(profile.project()),
            "outside of the project"
        );

        // Asked again, it does not ask: it is trusted.
        running.execute(TRUST_PROJECT, Vec::new());
        assert_eq!(running.trust_question(), None);
    }
    let running = profile.start(cx);
    assert!(
        running.app.trust.is_trusted(),
        "the next start remembers it"
    );
    let other = Profile::new();
    assert!(
        !other.start(cx).app.trust.is_trusted(),
        "another project is another one"
    );
}

/// Step 13 of stage 2: the review saw a project trusted without a reason it could find. The dialog of the
/// system that asked before trusted on Return, and a second question waited behind the first one. Now
/// no key that someone types into the editor while the question appears trusts: Return and Escape close
/// it, Space and letters do nothing, the first Tab reaches "Cancel". Only Tab to "Trust Project" and Space
/// there does, on purpose.
#[gpui_kit::test]
fn sec2_no_key_typed_while_the_question_appears_trusts_the_project(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let file = trusted_projects(&profile);
    let running = profile.start(cx);
    for keys in [
        "enter",
        "space",
        "a b c",
        "escape",
        "tab enter",
        "tab space",
        "shift-tab enter",
        "cmd-enter",
    ] {
        running.execute(TRUST_PROJECT, Vec::new());
        assert!(running.trust_question().is_some(), "{keys}: asked");
        running.press(keys);
        assert!(
            !running.app.trust.is_trusted(),
            "{keys} trusted the project"
        );
        if running.trust_question().is_some() {
            running.answer(KEEP_UNTRUSTED_ID);
        }
        assert_eq!(running.trust_question(), None, "{keys}");
    }
    assert!(!file.exists(), "nothing is remembered");

    // Return closes the question also when "Trust Project" has the focus.
    running.execute(TRUST_PROJECT, Vec::new());
    running.press("tab tab enter");
    assert!(!running.app.trust.is_trusted(), "tab tab enter");
    assert_eq!(running.trust_question(), None);
    // The keyboard still trusts on purpose.
    running.execute(TRUST_PROJECT, Vec::new());
    running.press("tab tab space");
    assert!(
        running.app.trust.is_trusted(),
        "Tab to Trust Project, then Space"
    );
    assert!(file.exists());
}

/// A second command while the question is open asks nothing more: no question waits behind the one the
/// user answers.
#[gpui_kit::test]
fn sec2_one_question_at_a_time(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.execute(TRUST_PROJECT, Vec::new());
    running.execute(TRUST_PROJECT, Vec::new());
    running.answer(KEEP_UNTRUSTED_ID);
    assert_eq!(running.trust_question(), None, "a second question waited");
    running.press("enter");
    assert!(!running.app.trust.is_trusted());

    // Closed, it asks again.
    running.execute(TRUST_PROJECT, Vec::new());
    assert!(running.trust_question().is_some());
}

#[gpui_kit::test]
fn sec2_a_mark_inside_the_project_does_not_trust_it(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    let inside = profile.project().join(".webcyclone/trusted-projects.toml");
    std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
    let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
    std::fs::write(inside, text).unwrap();
    assert!(!profile.start(cx).app.trust.is_trusted());
}

const PROCESS: &str = "quitting.server";

fn with_a_process(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = register_builtin_plugins(registry, host);
    let quitting = plugin("quitting", vec![process(PROCESS).into()]);
    errors.extend(registry.register(quitting, TrustLevel::BuiltIn).err());
    errors
}

#[cfg(unix)]
#[gpui_kit::test]
fn rel1_the_programs_of_plugins_end_when_the_application_quits(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = webcyclone_app::Startup {
        register_plugins: with_a_process,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    let processes = running.app.processes.clone();
    let command = ProcessCommand {
        program: "/bin/sh".into(),
        // Ignores the end of its input.
        arguments: vec!["-c".into(), "cat; exec sleep 30".into()],
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    };
    let number = wait(processes.start(PROCESS.into(), command)).unwrap();
    std::thread::sleep(Duration::from_millis(60));
    let began = Instant::now();
    running.cx.borrow_mut().update(|cx| cx.shutdown());
    assert!(
        began.elapsed() < Duration::from_millis(500),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(processes.running_count(), 0);
    assert_eq!(
        wait(processes.read(number)).unwrap(),
        ProcessOutput::Exited(None)
    );
}
